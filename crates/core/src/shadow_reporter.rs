//! Continuous `DAB-1022`/`DAB-1361` shadow-drift reporter and automated
//! rollback-drill trigger policy (`DAB-1483`, `[M29.3]`).
//!
//! Pure, I/O-free, WASM-safe, and `#![forbid(unsafe_code)]`.
//! Linear, GitHub, and upstream C git remain 100% authoritative:
//! `archive_linear_allowed` and `shadow_outbound_writes_allowed` are
//! permanently `false`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::cutover_verifier::MAX_CUTOVER_CHECKPOINTS;
use crate::shadow::{ParityAuditReport, REQUIRED_SHADOW_DAYS, ShadowDaySample};

/// Action code: keep inbound-only shadow sync running.
pub const DRIFT_ACTION_CONTINUE_SHADOW: u8 = 0;
/// Action code: immediately trigger an automated staging rollback drill and
/// latch mirror direction back to `ExternalToCanonical`.
pub const DRIFT_ACTION_TRIGGER_ROLLBACK: u8 = 1;
/// Action code: 7 clean consecutive unique days reached; eligible for manual
/// operator review only (never auto-cutover or auto-archive).
pub const DRIFT_ACTION_MANUAL_CUTOVER_ELIGIBLE: u8 = 2;

/// Severity classification emitted for one drift audit sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriftSeverity {
    /// Zero mismatches and zero lost writes.
    Clean,
    /// Non-blocking observation (e.g., fewer than 7 days accumulated).
    PendingSoak,
    /// Any parity mismatch, metadata inconsistency, or lost write detected.
    CriticalDrift,
}

/// Recommended operational response computed by [`ContinuousDriftReporter`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriftAction {
    /// Keep inbound-only shadow sync active.
    ContinueShadow,
    /// Run automated staging rollback drill and latch `ExternalToCanonical`.
    TriggerRollback,
    /// Clean 7-day history observed; manual human review permitted.
    EligibleForManualCutover,
}

impl DriftAction {
    /// Compact numeric code matching the Verus specification.
    #[must_use]
    pub const fn as_code(self) -> u8 {
        match self {
            Self::ContinueShadow => DRIFT_ACTION_CONTINUE_SHADOW,
            Self::TriggerRollback => DRIFT_ACTION_TRIGGER_ROLLBACK,
            Self::EligibleForManualCutover => DRIFT_ACTION_MANUAL_CUTOVER_ELIGIBLE,
        }
    }
}

/// Pure scalar drift-action kernel matching the Verus specification.
///
/// Any parity mismatch, lost write, or duplicate/empty day inconsistency
/// immediately returns [`DRIFT_ACTION_TRIGGER_ROLLBACK`].
#[must_use]
pub const fn evaluate_drift_action_raw(
    unique_clean_days: u32,
    total_mismatches: u64,
    total_writes_lost: u64,
    metadata_inconsistent: bool,
) -> u8 {
    if total_mismatches > 0 || total_writes_lost > 0 || metadata_inconsistent {
        DRIFT_ACTION_TRIGGER_ROLLBACK
    } else if unique_clean_days >= REQUIRED_SHADOW_DAYS {
        DRIFT_ACTION_MANUAL_CUTOVER_ELIGIBLE
    } else {
        DRIFT_ACTION_CONTINUE_SHADOW
    }
}

/// Configuration for [`ContinuousDriftReporter`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DriftReporterConfig {
    /// Maximum daily checkpoints retained in memory (capped at [`MAX_CUTOVER_CHECKPOINTS`]).
    pub max_history: usize,
    /// Required consecutive clean unique days before flagging manual review.
    pub required_clean_days: u32,
}

impl Default for DriftReporterConfig {
    fn default() -> Self {
        Self {
            max_history: MAX_CUTOVER_CHECKPOINTS,
            required_clean_days: REQUIRED_SHADOW_DAYS,
        }
    }
}

/// One timestamped daily drift summary recorded by the continuous reporter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DriftEntry {
    /// Monotonic zero-based day index.
    pub day_index: u32,
    /// Unix timestamp (seconds) supplied by the caller.
    pub recorded_at_secs: u64,
    /// Total parity mismatches across all mirrors on this day.
    pub mismatch_count: u64,
    /// Total writes observed on this day.
    pub writes_observed: u64,
    /// Total writes lost on this day.
    pub writes_lost: u64,
    /// Computed severity classification.
    pub severity: DriftSeverity,
}

/// Aggregate continuous drift report safe for logs, telemetry, and JSON output.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContinuousDriftReport {
    /// Number of unique day indices retained.
    pub unique_days_observed: u32,
    /// Number of consecutive clean days ending at the newest sample.
    pub consecutive_clean_days: u32,
    /// Cumulative mismatches across retained history.
    pub total_mismatches: u64,
    /// Cumulative lost writes across retained history.
    pub total_writes_lost: u64,
    /// `true` if any day had inconsistent report metadata or duplicate index.
    pub metadata_inconsistent: bool,
    /// Recommended action derived fail-closed from the metrics above.
    pub recommended_action: DriftAction,
    /// Permanently `false`: Linear auto-archive is prohibited.
    pub archive_linear_allowed: bool,
    /// Permanently `false`: outbound writes during shadow mode are prohibited.
    pub shadow_outbound_writes_allowed: bool,
    /// Per-day summary entries in recording order.
    pub entries: Vec<DriftEntry>,
}

/// Deterministic, bounded continuous drift reporter (`DAB-1022`, `DAB-1361`).
#[derive(Clone, Debug)]
pub struct ContinuousDriftReporter {
    config: DriftReporterConfig,
    seen_days: BTreeSet<u32>,
    entries: Vec<DriftEntry>,
    metadata_inconsistent: bool,
}

impl ContinuousDriftReporter {
    /// Creates an empty drift reporter with bounded history.
    #[must_use]
    pub fn new(config: DriftReporterConfig) -> Self {
        let clamped_max = config.max_history.clamp(1, MAX_CUTOVER_CHECKPOINTS);
        Self {
            config: DriftReporterConfig {
                max_history: clamped_max,
                required_clean_days: config.required_clean_days.max(REQUIRED_SHADOW_DAYS),
            },
            seen_days: BTreeSet::new(),
            entries: Vec::new(),
            metadata_inconsistent: false,
        }
    }

    /// Creates a reporter using [`DriftReporterConfig::default`].
    #[must_use]
    pub fn with_defaults() -> Self {
        Self::new(DriftReporterConfig::default())
    }

    /// Records one [`ShadowDaySample`] at caller-supplied timestamp `recorded_at_secs`.
    ///
    /// Fails closed by marking `metadata_inconsistent = true` on duplicate day
    /// indices, empty report lists, or contradictory `zero_drift` flags.
    pub fn record_day(&mut self, sample: &ShadowDaySample, recorded_at_secs: u64) -> DriftEntry {
        if !self.seen_days.insert(sample.day_index) || sample.reports.is_empty() {
            self.metadata_inconsistent = true;
        }
        let mut mismatch_count = 0u64;
        for report in &sample.reports {
            if is_report_inconsistent(report) {
                self.metadata_inconsistent = true;
            }
            mismatch_count = mismatch_count.saturating_add(report.mismatches.len() as u64);
        }

        let severity = if mismatch_count > 0 || sample.writes_lost > 0 || self.metadata_inconsistent
        {
            DriftSeverity::CriticalDrift
        } else {
            DriftSeverity::PendingSoak
        };

        let entry = DriftEntry {
            day_index: sample.day_index,
            recorded_at_secs,
            mismatch_count,
            writes_observed: sample.writes_observed,
            writes_lost: sample.writes_lost,
            severity,
        };

        if self.entries.len() >= self.config.max_history {
            let removed = self.entries.remove(0);
            self.seen_days.remove(&removed.day_index);
        }
        self.entries.push(entry.clone());
        entry
    }

    /// Produces a deterministic [`ContinuousDriftReport`] over retained history.
    #[must_use]
    pub fn report(&self) -> ContinuousDriftReport {
        let mut total_mismatches = 0u64;
        let mut total_writes_lost = 0u64;
        for e in &self.entries {
            total_mismatches = total_mismatches.saturating_add(e.mismatch_count);
            total_writes_lost = total_writes_lost.saturating_add(e.writes_lost);
        }

        let mut consecutive_clean_days = 0u32;
        for e in self.entries.iter().rev() {
            if e.mismatch_count == 0 && e.writes_lost == 0 && !self.metadata_inconsistent {
                consecutive_clean_days = consecutive_clean_days.saturating_add(1);
            } else {
                break;
            }
        }

        let action_code = evaluate_drift_action_raw(
            consecutive_clean_days,
            total_mismatches,
            total_writes_lost,
            self.metadata_inconsistent,
        );
        let recommended_action = match action_code {
            DRIFT_ACTION_TRIGGER_ROLLBACK => DriftAction::TriggerRollback,
            DRIFT_ACTION_MANUAL_CUTOVER_ELIGIBLE
                if consecutive_clean_days >= self.config.required_clean_days =>
            {
                DriftAction::EligibleForManualCutover
            }
            _ => DriftAction::ContinueShadow,
        };

        let entries = if recommended_action == DriftAction::EligibleForManualCutover {
            self.entries
                .iter()
                .map(|e| {
                    let mut clean = e.clone();
                    if clean.mismatch_count == 0 && clean.writes_lost == 0 {
                        clean.severity = DriftSeverity::Clean;
                    }
                    clean
                })
                .collect()
        } else {
            self.entries.clone()
        };

        ContinuousDriftReport {
            unique_days_observed: self.seen_days.len() as u32,
            consecutive_clean_days,
            total_mismatches,
            total_writes_lost,
            metadata_inconsistent: self.metadata_inconsistent,
            recommended_action,
            archive_linear_allowed: false,
            shadow_outbound_writes_allowed: false,
            entries,
        }
    }

    /// Serializes the current [`ContinuousDriftReport`] as deterministic JSON.
    pub fn report_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(&self.report()).map_err(|e| e.to_string())
    }
}

fn is_report_inconsistent(report: &ParityAuditReport) -> bool {
    report.mismatches.is_empty()
        && (!report.zero_drift || report.canonical_issues != report.mirrored_issues)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shadow::{MirrorTarget, ParityMismatch, ParityMismatchKind};

    fn clean_parity() -> ParityAuditReport {
        ParityAuditReport {
            target: MirrorTarget::Linear,
            canonical_issues: 5,
            mirrored_issues: 5,
            mismatches: Vec::new(),
            zero_drift: true,
        }
    }

    fn drifted_parity() -> ParityAuditReport {
        ParityAuditReport {
            target: MirrorTarget::GitHub,
            canonical_issues: 5,
            mirrored_issues: 4,
            mismatches: vec![ParityMismatch {
                identifier: "DAB-1483".to_string(),
                kind: ParityMismatchKind::MissingInMirror,
                detail: "missing in mirror".to_string(),
            }],
            zero_drift: false,
        }
    }

    #[test]
    fn seven_clean_days_marks_manual_review_only() {
        let mut reporter = ContinuousDriftReporter::with_defaults();
        for d in 0..7 {
            let sample = ShadowDaySample {
                day_index: d,
                reports: vec![clean_parity()],
                writes_observed: 12,
                writes_lost: 0,
            };
            reporter.record_day(&sample, 1_760_000_000 + u64::from(d) * 86_400);
        }
        let report = reporter.report();
        assert_eq!(report.unique_days_observed, 7);
        assert_eq!(report.consecutive_clean_days, 7);
        assert_eq!(report.total_mismatches, 0);
        assert_eq!(report.total_writes_lost, 0);
        assert!(!report.metadata_inconsistent);
        assert_eq!(
            report.recommended_action,
            DriftAction::EligibleForManualCutover
        );
        assert!(!report.archive_linear_allowed);
        assert!(!report.shadow_outbound_writes_allowed);
        assert!(
            reporter
                .report_json()
                .unwrap()
                .contains("\"eligible_for_manual_cutover\"")
        );
    }

    #[test]
    fn drift_or_duplicate_day_triggers_rollback() {
        let mut reporter = ContinuousDriftReporter::with_defaults();
        reporter.record_day(
            &ShadowDaySample {
                day_index: 0,
                reports: vec![clean_parity()],
                writes_observed: 10,
                writes_lost: 0,
            },
            1_760_000_000,
        );
        reporter.record_day(
            &ShadowDaySample {
                day_index: 1,
                reports: vec![drifted_parity()],
                writes_observed: 10,
                writes_lost: 0,
            },
            1_760_086_400,
        );
        let report = reporter.report();
        assert_eq!(report.recommended_action, DriftAction::TriggerRollback);
        assert_eq!(report.total_mismatches, 1);
        assert_eq!(report.consecutive_clean_days, 0);
        assert!(!report.archive_linear_allowed);
        assert!(!report.shadow_outbound_writes_allowed);

        // Duplicate day index also fails closed.
        let mut dup = ContinuousDriftReporter::with_defaults();
        for _ in 0..2 {
            dup.record_day(
                &ShadowDaySample {
                    day_index: 0,
                    reports: vec![clean_parity()],
                    writes_observed: 1,
                    writes_lost: 0,
                },
                1_760_000_000,
            );
        }
        assert!(dup.report().metadata_inconsistent);
        assert_eq!(
            dup.report().recommended_action,
            DriftAction::TriggerRollback
        );
    }

    #[test]
    fn contradictory_metadata_and_empty_reports_fail_closed() {
        let mut bad = ContinuousDriftReporter::with_defaults();
        bad.record_day(
            &ShadowDaySample {
                day_index: 0,
                reports: vec![ParityAuditReport {
                    target: MirrorTarget::Linear,
                    canonical_issues: 2,
                    mirrored_issues: 1,
                    mismatches: Vec::new(),
                    zero_drift: true,
                }],
                writes_observed: 2,
                writes_lost: 0,
            },
            1_760_000_000,
        );
        assert!(bad.report().metadata_inconsistent);
        assert_eq!(
            bad.report().recommended_action,
            DriftAction::TriggerRollback
        );
    }
}
