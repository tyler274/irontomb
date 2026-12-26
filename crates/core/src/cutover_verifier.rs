//! Lossless Linear-to-Irontomb cutover verifier enforcing exact snapshot parity,
//! minimum 7-day clean shadow history, zero lost writes, rollback drill SLA,
//! valid SHA-256 pre/post digests, and permanent manual-only archive safety
//! (`DAB-1361`, `DAB-1022`).

use serde::{Deserialize, Serialize};

use crate::shadow::{
    MirrorDirection, REQUIRED_SHADOW_DAYS, ROLLBACK_SLA_MAX_SECS, ShadowDaySample,
    ShadowMirrorSnapshot, audit_shadow_parity, evaluate_rollback_drill,
    evaluate_seven_day_shadow_cutover, is_valid_sha256_hex,
};

/// Upper bound on daily parity checkpoints retained in a single cutover audit.
pub const MAX_CUTOVER_CHECKPOINTS: usize = 64;

/// Cutover lifecycle stage code: initial shadow observation.
pub const CUTOVER_PHASE_SHADOWING: u8 = 0;
/// Cutover lifecycle stage code: exact snapshot parity confirmed.
pub const CUTOVER_PHASE_PARITY_VERIFIED: u8 = 1;
/// Cutover lifecycle stage code: staging rollback drill verified within SLA.
pub const CUTOVER_PHASE_ROLLBACK_VERIFIED: u8 = 2;
/// Cutover lifecycle stage code: eligible for manual operator cutover.
pub const CUTOVER_PHASE_READY_MANUAL: u8 = 3;
/// Cutover lifecycle stage code: fail-closed rejection (absorbing for this audit).
pub const CUTOVER_PHASE_REJECTED: u8 = 4;

/// Lifecycle phase emitted by [`verify_lossless_linear_cutover`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CutoverPhase {
    /// Still accumulating clean daily shadow parity reports.
    Shadowing,
    /// Snapshot parity matched with zero drift.
    ParityVerified,
    /// Staging rollback drill passed within `<900s` SLA.
    RollbackVerified,
    /// All lossless checks passed; eligible for manual operator cutover only.
    ReadyForManualCutover,
    /// Rejected fail-closed due to drift, missing data, SLA miss, or bad digest.
    Rejected,
}

impl CutoverPhase {
    /// Numeric phase code matching Verus/Kani specifications.
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Shadowing => CUTOVER_PHASE_SHADOWING,
            Self::ParityVerified => CUTOVER_PHASE_PARITY_VERIFIED,
            Self::RollbackVerified => CUTOVER_PHASE_ROLLBACK_VERIFIED,
            Self::ReadyForManualCutover => CUTOVER_PHASE_READY_MANUAL,
            Self::Rejected => CUTOVER_PHASE_REJECTED,
        }
    }
}

/// Pure scalar fail-closed gate for lossless Linear-to-Irontomb cutover.
#[must_use]
pub const fn is_lossless_cutover_approved(
    clean_days: u32,
    mismatches: u64,
    lost_writes: u64,
    rollback_secs: u64,
    digests_match: bool,
    linear_issue_count: usize,
) -> bool {
    linear_issue_count > 0
        && clean_days >= REQUIRED_SHADOW_DAYS
        && mismatches == 0
        && lost_writes == 0
        && rollback_secs < ROLLBACK_SLA_MAX_SECS
        && digests_match
}

/// Pure scalar transition check guaranteeing `Rejected` is absorbing.
#[must_use]
pub const fn is_valid_cutover_transition(from: u8, to: u8) -> bool {
    if from >= CUTOVER_PHASE_REJECTED || to > CUTOVER_PHASE_REJECTED {
        return false;
    }
    if to == CUTOVER_PHASE_REJECTED {
        return true;
    }
    matches!(
        (from, to),
        (CUTOVER_PHASE_SHADOWING, CUTOVER_PHASE_PARITY_VERIFIED)
            | (
                CUTOVER_PHASE_PARITY_VERIFIED,
                CUTOVER_PHASE_ROLLBACK_VERIFIED
            )
            | (CUTOVER_PHASE_ROLLBACK_VERIFIED, CUTOVER_PHASE_READY_MANUAL)
    )
}

/// Inputs bundled for a complete lossless Linear-to-Irontomb cutover audit.
pub struct LosslessCutoverEvidence<'a> {
    /// Authoritative Linear shadow snapshot.
    pub linear_snapshot: &'a ShadowMirrorSnapshot,
    /// Candidate canonical Irontomb snapshot.
    pub irontomb_snapshot: &'a ShadowMirrorSnapshot,
    /// Daily parity audit history (must cover at least [`REQUIRED_SHADOW_DAYS`]).
    pub daily_samples: &'a [ShadowDaySample],
    /// Pre-rollback archive SHA-256 hex digest (64 lowercase hex chars).
    pub pre_export_sha256: &'a str,
    /// Post-restore archive SHA-256 hex digest (64 lowercase hex chars).
    pub post_restore_sha256: &'a str,
    /// Observed rollback drill duration in seconds (must be `< 900`).
    pub rollback_duration_secs: u64,
    /// Canonical writes captured before rollback drill.
    pub writes_before: u64,
    /// Writes verified after restoring staging archive.
    pub writes_after: u64,
}

/// Deterministic, fail-closed audit verdict for lossless cutover readiness.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CutoverVerdict {
    /// Resulting cutover phase.
    pub phase: CutoverPhase,
    /// `true` iff every lossless invariant passed.
    pub approved: bool,
    /// Permanently `false`: automated archiving of Linear is never permitted.
    pub archive_linear_allowed: bool,
    /// Total mismatches observed across direct snapshot parity and daily logs.
    pub mismatches_total: u64,
    /// Number of Linear issues verified identical in Irontomb.
    pub verified_issues: usize,
    /// Ordered fail-closed rejection reasons (empty iff `approved`).
    pub failure_reasons: Vec<String>,
}

/// Executes a strictly read-only, fail-closed lossless Linear-to-Irontomb cutover audit.
#[must_use]
pub fn verify_lossless_linear_cutover(evidence: &LosslessCutoverEvidence<'_>) -> CutoverVerdict {
    let mut failure_reasons = Vec::new();
    let linear_count = evidence.linear_snapshot.declared_issue_count;

    if evidence.daily_samples.len() > MAX_CUTOVER_CHECKPOINTS {
        failure_reasons.push("daily_samples exceeds MAX_CUTOVER_CHECKPOINTS".to_string());
    }
    if linear_count == 0 {
        failure_reasons.push("linear_snapshot is empty (declared_issue_count == 0)".to_string());
    }

    let parity = audit_shadow_parity(evidence.irontomb_snapshot, evidence.linear_snapshot);
    let mut mismatches_total = parity.mismatches.len() as u64;
    if !parity.zero_drift {
        failure_reasons.push(format!(
            "snapshot parity mismatch count={}",
            parity.mismatches.len()
        ));
    }

    let digests_valid_and_equal = is_valid_sha256_hex(evidence.pre_export_sha256)
        && is_valid_sha256_hex(evidence.post_restore_sha256)
        && evidence.pre_export_sha256 == evidence.post_restore_sha256;
    if !digests_valid_and_equal {
        failure_reasons.push("pre/post rollback SHA-256 digests invalid or mismatched".to_string());
    }

    let drill = evaluate_rollback_drill(
        evidence.pre_export_sha256.to_string(),
        evidence.post_restore_sha256.to_string(),
        MirrorDirection::CanonicalToExternal,
        MirrorDirection::ExternalToCanonical,
        evidence.rollback_duration_secs,
        evidence.writes_before,
        evidence.writes_after,
    );
    if !drill.passed {
        failure_reasons.push(format!(
            "rollback drill failed (lost_writes={}, elapsed_secs={}, within_sla={})",
            drill.lost_writes, drill.elapsed_secs, drill.within_sla
        ));
    }

    let seven_day = evaluate_seven_day_shadow_cutover(evidence.daily_samples, Some(&drill));
    mismatches_total = mismatches_total.saturating_add(seven_day.total_mismatches);
    if seven_day.unique_days_audited < REQUIRED_SHADOW_DAYS {
        failure_reasons.push(format!(
            "insufficient clean shadow days: {} < {}",
            seven_day.unique_days_audited, REQUIRED_SHADOW_DAYS
        ));
    }

    let approved = failure_reasons.is_empty()
        && is_lossless_cutover_approved(
            seven_day.unique_days_audited,
            mismatches_total,
            drill.lost_writes,
            evidence.rollback_duration_secs,
            digests_valid_and_equal,
            linear_count,
        )
        && !seven_day.archive_linear_allowed;

    let phase = if approved {
        CutoverPhase::ReadyForManualCutover
    } else {
        CutoverPhase::Rejected
    };

    CutoverVerdict {
        phase,
        approved,
        archive_linear_allowed: false,
        mismatches_total,
        verified_issues: if parity.zero_drift { linear_count } else { 0 },
        failure_reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shadow::{MirrorTarget, ShadowIssueRecord, sha256_hex};
    use std::collections::{BTreeMap, BTreeSet};

    fn sample_snapshot(target: MirrorTarget, status: &str) -> ShadowMirrorSnapshot {
        let mut issues = BTreeMap::new();
        issues.insert(
            "DAB-1361".to_string(),
            ShadowIssueRecord {
                identifier: "DAB-1361".to_string(),
                status: status.to_string(),
                parent_identifier: Some("DAB-1012".to_string()),
                comment_count: 2,
                labels: BTreeSet::from(["track".to_string()]),
                relations: BTreeSet::new(),
                continuation_prompt_sha256: Some(sha256_hex(b"prompt-75i")),
            },
        );
        ShadowMirrorSnapshot {
            target,
            declared_issue_count: 1,
            issues,
        }
    }

    fn clean_days(
        linear: &ShadowMirrorSnapshot,
        irontomb: &ShadowMirrorSnapshot,
    ) -> Vec<ShadowDaySample> {
        let report = audit_shadow_parity(irontomb, linear);
        (0..7)
            .map(|day_index| ShadowDaySample {
                day_index,
                reports: vec![report.clone()],
                writes_observed: 100,
                writes_lost: 0,
            })
            .collect()
    }

    #[test]
    fn approves_lossless_cutover_and_forbids_auto_archive() {
        let linear = sample_snapshot(MirrorTarget::Linear, "in_progress");
        let irontomb = sample_snapshot(MirrorTarget::Linear, "in_progress");
        let digest = sha256_hex(b"archive-v1");
        let days = clean_days(&linear, &irontomb);
        let verdict = verify_lossless_linear_cutover(&LosslessCutoverEvidence {
            linear_snapshot: &linear,
            irontomb_snapshot: &irontomb,
            daily_samples: &days,
            pre_export_sha256: &digest,
            post_restore_sha256: &digest,
            rollback_duration_secs: 42,
            writes_before: 100,
            writes_after: 100,
        });
        assert!(verdict.approved);
        assert_eq!(verdict.phase, CutoverPhase::ReadyForManualCutover);
        assert!(!verdict.archive_linear_allowed);
        assert_eq!(verdict.verified_issues, 1);
        assert!(verdict.failure_reasons.is_empty());
    }

    #[test]
    fn rejects_drift_bad_digest_lost_writes_and_sla_miss() {
        let linear = sample_snapshot(MirrorTarget::Linear, "in_progress");
        let drifted = sample_snapshot(MirrorTarget::Linear, "done");
        let digest = sha256_hex(b"archive-v1");
        let bad_digest = sha256_hex(b"archive-v2");
        let days = clean_days(&linear, &drifted);
        let verdict = verify_lossless_linear_cutover(&LosslessCutoverEvidence {
            linear_snapshot: &linear,
            irontomb_snapshot: &drifted,
            daily_samples: &days,
            pre_export_sha256: &digest,
            post_restore_sha256: &bad_digest,
            rollback_duration_secs: ROLLBACK_SLA_MAX_SECS,
            writes_before: 100,
            writes_after: 99,
        });
        assert!(!verdict.approved);
        assert_eq!(verdict.phase, CutoverPhase::Rejected);
        assert!(!verdict.archive_linear_allowed);
        assert_eq!(verdict.verified_issues, 0);
        assert_eq!(verdict.failure_reasons.len(), 3);
        assert!(verdict.failure_reasons[0].contains("parity mismatch"));
        assert!(verdict.failure_reasons[1].contains("SHA-256"));
        assert!(verdict.failure_reasons[2].contains("lost_writes=1"));

        let empty = ShadowMirrorSnapshot {
            target: MirrorTarget::Linear,
            declared_issue_count: 0,
            issues: BTreeMap::new(),
        };
        let empty_days = clean_days(&empty, &empty);
        let v_empty = verify_lossless_linear_cutover(&LosslessCutoverEvidence {
            linear_snapshot: &empty,
            irontomb_snapshot: &empty,
            daily_samples: &empty_days,
            pre_export_sha256: &digest,
            post_restore_sha256: &digest,
            rollback_duration_secs: 10,
            writes_before: 1,
            writes_after: 1,
        });
        assert!(!v_empty.approved);
    }
}
