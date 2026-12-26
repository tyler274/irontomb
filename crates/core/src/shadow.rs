//! Pure, I/O-free dual-run shadow parity auditor, 7-day cutover summary
//! evaluator, and rollback drill verifier (`DAB-1022`, `DAB-1012`).
//!
//! Strictly read-only, deterministic, WASM-safe, and `#![forbid(unsafe_code)]`.
//! Never triggers automatic archiving of Linear workspaces.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::migration::LinearMigrationBundle;

/// Minimum number of consecutive clean shadow-sync days required for cutover.
pub const REQUIRED_SHADOW_DAYS: u32 = 7;
/// Strict upper bound (exclusive) for rollback drill SLA: 15 minutes (`900` seconds).
pub const ROLLBACK_SLA_MAX_SECS: u64 = 15 * 60;

/// Mirror direction code for `ExternalToCanonical` (pre-cutover or rolled back).
pub const DIR_EXTERNAL_TO_CANONICAL: u8 = 0;
/// Mirror direction code for `CanonicalToExternal` (post-cutover shadow).
pub const DIR_CANONICAL_TO_EXTERNAL: u8 = 1;
/// Mirror direction code for `Frozen` (maintenance / read-only barrier).
pub const DIR_FROZEN: u8 = 2;

/// External forge or tracker mirrored during dual-run shadow operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MirrorTarget {
    /// Linear workspace mirror.
    Linear,
    /// GitHub issues/PR mirror.
    GitHub,
    /// GitLab issues/MR mirror.
    GitLab,
    /// Codeberg issues/PR mirror.
    Codeberg,
}

impl MirrorTarget {
    /// All supported external shadow mirror targets.
    pub const ALL: [Self; 4] = [Self::Linear, Self::GitHub, Self::GitLab, Self::Codeberg];

    /// Stable lowercase identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::GitHub => "github",
            Self::GitLab => "gitlab",
            Self::Codeberg => "codeberg",
        }
    }
}

/// Active direction of shadow synchronization.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MirrorDirection {
    /// External tracker is authoritative; IronTomb shadows reads.
    ExternalToCanonical,
    /// IronTomb is authoritative; external trackers receive one-way mirror.
    CanonicalToExternal,
    /// Mirroring temporarily halted during snapshot/restore transition.
    Frozen,
}

impl MirrorDirection {
    /// Stable numeric code matching Verus/Kani models.
    #[must_use]
    pub const fn as_code(self) -> u8 {
        match self {
            Self::ExternalToCanonical => DIR_EXTERNAL_TO_CANONICAL,
            Self::CanonicalToExternal => DIR_CANONICAL_TO_EXTERNAL,
            Self::Frozen => DIR_FROZEN,
        }
    }

    /// Decodes a numeric direction code, returning `None` for invalid values.
    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            DIR_EXTERNAL_TO_CANONICAL => Some(Self::ExternalToCanonical),
            DIR_CANONICAL_TO_EXTERNAL => Some(Self::CanonicalToExternal),
            DIR_FROZEN => Some(Self::Frozen),
            _ => None,
        }
    }
}

/// Pure scalar rollback transition matching the Verus proof.
///
/// Flips `CanonicalToExternal` (or `Frozen`) cleanly back to `ExternalToCanonical`
/// without ever permitting an automatic Linear archive action.
#[must_use]
pub const fn rollback_direction_code(current: u8) -> u8 {
    match current {
        DIR_EXTERNAL_TO_CANONICAL | DIR_CANONICAL_TO_EXTERNAL | DIR_FROZEN => {
            DIR_EXTERNAL_TO_CANONICAL
        }
        _ => DIR_FROZEN,
    }
}

/// Pure-Rust FIPS 180-4 SHA-256 returning lowercase 64-character hex digest.
///
/// Keeps `irontomb-core` dependency-free and WASM-safe without altering
/// `Cargo.lock` or `nix/cache/Cargo.lock.sha256`.
#[must_use]
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];

    #[inline]
    fn compress_block(h: &mut [u32; 8], chunk: &[u8; 64], w: &mut [u32; 64]) {
        for (i, word) in w.iter_mut().take(16).enumerate() {
            let b = i * 4;
            *word = u32::from_be_bytes([chunk[b], chunk[b + 1], chunk[b + 2], chunk[b + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = *h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    // Stream full 64-byte blocks directly from `data` with zero heap copy;
    // only the final 1..=2 padded blocks live in a stack buffer.
    let mut w = [0u32; 64];
    let (chunks, remainder) = data.as_chunks::<64>();
    for chunk in chunks {
        compress_block(&mut h, chunk, &mut w);
    }

    let mut tail = [0u8; 128];
    let rem_len = remainder.len();
    tail[..rem_len].copy_from_slice(remainder);
    tail[rem_len] = 0x80;
    let total_tail = if rem_len < 56 { 64 } else { 128 };
    let bit_len = (data.len() as u64).wrapping_mul(8);
    tail[total_tail - 8..total_tail].copy_from_slice(&bit_len.to_be_bytes());
    let (tail_blocks, _) = tail[..total_tail].as_chunks::<64>();
    for chunk in tail_blocks {
        compress_block(&mut h, chunk, &mut w);
    }

    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for word in h {
        for byte in word.to_be_bytes() {
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
    }
    out
}

/// Canonical comparable digest of one issue across IronTomb and an external mirror.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShadowIssueRecord {
    /// Human ticket key (for example `"DAB-1022"`).
    pub identifier: String,
    /// Current workflow state label.
    pub status: String,
    /// Optional parent issue identifier (resolved from external ID when available).
    pub parent_identifier: Option<String>,
    /// Count of attached comments.
    pub comment_count: usize,
    /// Sorted unique label names.
    pub labels: BTreeSet<String>,
    /// Sorted unique outgoing relation keys (`"<kind>:<target_identifier>"`).
    pub relations: BTreeSet<String>,
    /// SHA-256 hex digest of the serialized `ai_continuation_prompt` payload (if present).
    pub continuation_prompt_sha256: Option<String>,
}

/// Read-only snapshot captured from either canonical IronTomb DB or an external mirror.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShadowMirrorSnapshot {
    /// Source target (`Linear`, `GitHub`, `GitLab`, `Codeberg`).
    pub target: MirrorTarget,
    /// Total issue records captured (kept explicit for independent count checks).
    pub declared_issue_count: usize,
    /// Per-issue canonical records keyed by ticket identifier.
    pub issues: BTreeMap<String, ShadowIssueRecord>,
}

impl ShadowMirrorSnapshot {
    /// Builds a read-only shadow snapshot directly from a validated [`LinearMigrationBundle`].
    #[must_use]
    pub fn from_migration_bundle(target: MirrorTarget, bundle: &LinearMigrationBundle) -> Self {
        let id_to_key: BTreeMap<&str, &str> = bundle
            .issues
            .iter()
            .map(|i| (i.external_id.as_str(), i.identifier.as_str()))
            .collect();

        let mut comment_counts: BTreeMap<&str, usize> = BTreeMap::new();
        for c in &bundle.comments {
            *comment_counts
                .entry(c.issue_external_id.as_str())
                .or_insert(0) += 1;
        }

        let mut relation_sets: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
        for r in &bundle.relations {
            let to_key = id_to_key
                .get(r.to_issue_external_id.as_str())
                .copied()
                .unwrap_or(r.to_issue_external_id.as_str());
            relation_sets
                .entry(r.from_issue_external_id.as_str())
                .or_default()
                .insert(format!("{}:{to_key}", r.kind.as_str()));
        }

        let mut issues = BTreeMap::new();
        for issue in &bundle.issues {
            let parent_identifier = issue
                .parent_external_id
                .as_deref()
                .map(|pid| id_to_key.get(pid).copied().unwrap_or(pid).to_string());
            let labels: BTreeSet<String> = issue.labels.iter().cloned().collect();
            let relations = relation_sets
                .remove(issue.external_id.as_str())
                .unwrap_or_default();
            let comment_count = comment_counts
                .get(issue.external_id.as_str())
                .copied()
                .unwrap_or(0);
            let continuation_prompt_sha256 = issue.ai_continuation_prompt.as_ref().map(|p| {
                let bytes = serde_json::to_vec(p).unwrap_or_default();
                sha256_hex(&bytes)
            });
            issues.insert(
                issue.identifier.clone(),
                ShadowIssueRecord {
                    identifier: issue.identifier.clone(),
                    status: issue.status.clone(),
                    parent_identifier,
                    comment_count,
                    labels,
                    relations,
                    continuation_prompt_sha256,
                },
            );
        }

        Self {
            target,
            declared_issue_count: bundle.issues.len(),
            issues,
        }
    }
}

/// Specific parity discrepancy observed during a read-only shadow audit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParityMismatchKind {
    /// Declared aggregate issue count differed between canonical DB and mirror.
    IssueCountMismatch,
    /// Issue existed in canonical DB but was missing from the mirror.
    MissingInMirror,
    /// Issue existed in the mirror but was missing from canonical DB.
    ExtraInMirror,
    /// Workflow state differed.
    StateMismatch,
    /// Parent sub-issue relationship differed.
    ParentMismatch,
    /// Comment count differed.
    CommentCountMismatch,
    /// Label set differed.
    LabelSetMismatch,
    /// Relation set differed.
    RelationSetMismatch,
    /// `ai_continuation_prompt` SHA-256 digest differed.
    ContinuationDigestMismatch,
}

/// One deterministic parity mismatch record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParityMismatch {
    /// Issue identifier, or `"*"` for snapshot-wide mismatches.
    pub identifier: String,
    /// Category of discrepancy.
    pub kind: ParityMismatchKind,
    /// Concise human-readable summary.
    pub detail: String,
}

/// Result of one read-only parity comparison between canonical DB and one mirror.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParityAuditReport {
    /// Mirror target audited.
    pub target: MirrorTarget,
    /// Canonical DB issue count.
    pub canonical_issues: usize,
    /// Mirrored snapshot issue count.
    pub mirrored_issues: usize,
    /// Detected discrepancies in deterministic sorted order.
    pub mismatches: Vec<ParityMismatch>,
    /// True iff `mismatches.is_empty()`.
    pub zero_drift: bool,
}

/// Compares a canonical IronTomb snapshot against an external mirror snapshot
/// across issue counts, states, parents, relations, comments, labels, and
/// `ai_continuation_prompt` SHA-256 digests without mutating either input.
#[must_use]
pub fn audit_shadow_parity(
    canonical: &ShadowMirrorSnapshot,
    mirrored: &ShadowMirrorSnapshot,
) -> ParityAuditReport {
    let mut mismatches = Vec::new();

    if canonical.declared_issue_count != mirrored.declared_issue_count
        || canonical.issues.len() != canonical.declared_issue_count
        || mirrored.issues.len() != mirrored.declared_issue_count
    {
        mismatches.push(ParityMismatch {
            identifier: "*".to_string(),
            kind: ParityMismatchKind::IssueCountMismatch,
            detail: format!(
                "canonical declared={}/actual={}, mirrored declared={}/actual={}",
                canonical.declared_issue_count,
                canonical.issues.len(),
                mirrored.declared_issue_count,
                mirrored.issues.len()
            ),
        });
    }

    for (id, c) in &canonical.issues {
        let Some(m) = mirrored.issues.get(id) else {
            mismatches.push(ParityMismatch {
                identifier: id.clone(),
                kind: ParityMismatchKind::MissingInMirror,
                detail: format!(
                    "present in canonical DB, missing in {}",
                    mirrored.target.as_str()
                ),
            });
            continue;
        };

        if c.status != m.status {
            mismatches.push(ParityMismatch {
                identifier: id.clone(),
                kind: ParityMismatchKind::StateMismatch,
                detail: format!("canonical={}, mirrored={}", c.status, m.status),
            });
        }
        if c.parent_identifier != m.parent_identifier {
            mismatches.push(ParityMismatch {
                identifier: id.clone(),
                kind: ParityMismatchKind::ParentMismatch,
                detail: format!(
                    "canonical={:?}, mirrored={:?}",
                    c.parent_identifier, m.parent_identifier
                ),
            });
        }
        if c.comment_count != m.comment_count {
            mismatches.push(ParityMismatch {
                identifier: id.clone(),
                kind: ParityMismatchKind::CommentCountMismatch,
                detail: format!(
                    "canonical={}, mirrored={}",
                    c.comment_count, m.comment_count
                ),
            });
        }
        if c.labels != m.labels {
            mismatches.push(ParityMismatch {
                identifier: id.clone(),
                kind: ParityMismatchKind::LabelSetMismatch,
                detail: "label sets differ".to_string(),
            });
        }
        if c.relations != m.relations {
            mismatches.push(ParityMismatch {
                identifier: id.clone(),
                kind: ParityMismatchKind::RelationSetMismatch,
                detail: "relation sets differ".to_string(),
            });
        }
        if c.continuation_prompt_sha256 != m.continuation_prompt_sha256 {
            mismatches.push(ParityMismatch {
                identifier: id.clone(),
                kind: ParityMismatchKind::ContinuationDigestMismatch,
                detail: "ai_continuation_prompt SHA-256 digest differs".to_string(),
            });
        }
    }

    for id in mirrored.issues.keys() {
        if !canonical.issues.contains_key(id) {
            mismatches.push(ParityMismatch {
                identifier: id.clone(),
                kind: ParityMismatchKind::ExtraInMirror,
                detail: format!(
                    "present in {}, missing in canonical DB",
                    mirrored.target.as_str()
                ),
            });
        }
    }

    let zero_drift = mismatches.is_empty();
    ParityAuditReport {
        target: mirrored.target,
        canonical_issues: canonical.issues.len(),
        mirrored_issues: mirrored.issues.len(),
        mismatches,
        zero_drift,
    }
}

/// Pure scalar rollback drill verifier matching the Verus proof.
#[must_use]
pub const fn verify_rollback_drill_raw(
    hashes_match: bool,
    lost_writes: u64,
    elapsed_secs: u64,
    direction_after_code: u8,
) -> bool {
    hashes_match
        && lost_writes == 0
        && elapsed_secs < ROLLBACK_SLA_MAX_SECS
        && direction_after_code == DIR_EXTERNAL_TO_CANONICAL
}

/// Outcome of one synthetic staging rollback drill.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RollbackDrillReport {
    /// SHA-256 hex digest of source backup archive before restore.
    pub snapshot_sha256: String,
    /// SHA-256 hex digest of restored staging archive after reopen.
    pub restored_sha256: String,
    /// Mirror direction before rollback flip.
    pub direction_before: MirrorDirection,
    /// Mirror direction after rollback flip.
    pub direction_after: MirrorDirection,
    /// Elapsed drill duration in seconds.
    pub elapsed_secs: u64,
    /// Expected write count prior to rollback.
    pub canonical_writes_before: u64,
    /// Verified write count present in restored staging DB.
    pub restored_writes_after: u64,
    /// Number of lost writes detected (`0` required).
    pub lost_writes: u64,
    /// True iff `elapsed_secs < ROLLBACK_SLA_MAX_SECS`.
    pub within_sla: bool,
    /// True iff hash match, zero lost writes, `<15m` SLA, and direction flip all passed.
    pub passed: bool,
}

/// Returns `true` iff `digest` is a 64-character lowercase hexadecimal SHA-256 string.
#[must_use]
pub fn is_valid_sha256_hex(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Evaluates rollback drill telemetry without mutating external state.
#[must_use]
pub fn evaluate_rollback_drill(
    snapshot_sha256: String,
    restored_sha256: String,
    direction_before: MirrorDirection,
    direction_after: MirrorDirection,
    elapsed_secs: u64,
    canonical_writes_before: u64,
    restored_writes_after: u64,
) -> RollbackDrillReport {
    let hashes_match = is_valid_sha256_hex(&snapshot_sha256)
        && is_valid_sha256_hex(&restored_sha256)
        && snapshot_sha256 == restored_sha256;
    let lost_writes = canonical_writes_before.saturating_sub(restored_writes_after);
    let within_sla = elapsed_secs < ROLLBACK_SLA_MAX_SECS;
    let passed = verify_rollback_drill_raw(
        hashes_match,
        lost_writes,
        elapsed_secs,
        direction_after.as_code(),
    );
    RollbackDrillReport {
        snapshot_sha256,
        restored_sha256,
        direction_before,
        direction_after,
        elapsed_secs,
        canonical_writes_before,
        restored_writes_after,
        lost_writes,
        within_sla,
        passed,
    }
}

/// One day's aggregated shadow-sync parity telemetry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShadowDaySample {
    /// Zero-based day index (`0..7`).
    pub day_index: u32,
    /// Parity audit reports recorded for all active mirrors on this day.
    pub reports: Vec<ParityAuditReport>,
    /// Total write operations observed on this day.
    pub writes_observed: u64,
    /// Total write operations lost on this day (`0` required).
    pub writes_lost: u64,
}

/// Final cutover gate recommendation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CutoverDecision {
    /// Ready for manual human-approved cutover (never auto-archives Linear).
    Approved,
    /// Fail-closed rejection; keep dual-run shadow active.
    Rejected,
}

/// Pure scalar cutover predicate matching the Verus proof.
#[must_use]
pub const fn is_cutover_approved_raw(
    unique_days: u32,
    total_mismatches: u64,
    total_writes_lost: u64,
    rollback_drill_passed: bool,
    rollback_elapsed_secs: u64,
) -> bool {
    unique_days >= REQUIRED_SHADOW_DAYS
        && total_mismatches == 0
        && total_writes_lost == 0
        && rollback_drill_passed
        && rollback_elapsed_secs < ROLLBACK_SLA_MAX_SECS
}

/// Summary report emitted by [`evaluate_seven_day_shadow_cutover`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShadowCutoverSummary {
    /// Number of unique shadow-audit days evaluated.
    pub unique_days_audited: u32,
    /// Total parity mismatches across all days and mirrors.
    pub total_mismatches: u64,
    /// Total lost writes observed across all days and rollback drill.
    pub total_writes_lost: u64,
    /// Whether the staging rollback drill passed within `<15m` SLA.
    pub rollback_drill_passed: bool,
    /// Rollback drill duration in seconds (if provided).
    pub rollback_elapsed_secs: Option<u64>,
    /// Always `false`: automatic archiving of Linear workspaces is prohibited.
    pub archive_linear_allowed: bool,
    /// Final gate decision.
    pub decision: CutoverDecision,
    /// Deterministic list of rejection reasons (empty iff `Approved`).
    pub rejection_reasons: Vec<String>,
}

/// Evaluates a 7-day dual-run shadow audit and optional staging rollback drill.
///
/// Fails closed on fewer than 7 distinct days, empty daily reports, any parity
/// mismatch, any lost write, missing/failed rollback drill, or drill elapsed
/// time `>= 900s`. Always enforces `archive_linear_allowed == false`.
#[must_use]
pub fn evaluate_seven_day_shadow_cutover(
    days: &[ShadowDaySample],
    rollback_report: Option<&RollbackDrillReport>,
) -> ShadowCutoverSummary {
    let mut seen_days = BTreeSet::new();
    let mut duplicate_day = false;
    let mut empty_day_reports = false;
    let mut total_mismatches = 0u64;
    let mut total_writes_lost = 0u64;

    let mut report_inconsistency = false;
    for day in days {
        if !seen_days.insert(day.day_index) {
            duplicate_day = true;
        }
        if day.reports.is_empty() {
            empty_day_reports = true;
        }
        for report in &day.reports {
            total_mismatches = total_mismatches.saturating_add(report.mismatches.len() as u64);
            if report.mismatches.is_empty()
                && (!report.zero_drift || report.canonical_issues != report.mirrored_issues)
            {
                report_inconsistency = true;
            }
        }
        total_writes_lost = total_writes_lost.saturating_add(day.writes_lost);
    }

    let unique_days_audited = seen_days.len() as u32;
    let (rollback_drill_passed, rollback_elapsed_secs) = match rollback_report {
        Some(r) => {
            total_writes_lost = total_writes_lost.saturating_add(r.lost_writes);
            (r.passed, Some(r.elapsed_secs))
        }
        None => (false, None),
    };

    let mut rejection_reasons = Vec::new();
    if unique_days_audited < REQUIRED_SHADOW_DAYS {
        rejection_reasons.push(format!(
            "requires {REQUIRED_SHADOW_DAYS} unique shadow days, got {unique_days_audited}"
        ));
    }
    if duplicate_day {
        rejection_reasons.push("duplicate shadow day_index detected".to_string());
    }
    if empty_day_reports {
        rejection_reasons.push("one or more shadow days contained zero parity reports".to_string());
    }
    if total_mismatches > 0 {
        rejection_reasons.push(format!(
            "detected {total_mismatches} shadow parity mismatches"
        ));
    }
    if report_inconsistency {
        rejection_reasons
            .push("shadow parity report metadata contradicts empty mismatch list".to_string());
    }
    if total_writes_lost > 0 {
        rejection_reasons.push(format!("detected {total_writes_lost} lost writes"));
    }
    match rollback_report {
        None => rejection_reasons.push("missing staging rollback drill report".to_string()),
        Some(r) if !r.passed => {
            rejection_reasons.push(format!(
                "staging rollback drill failed (elapsed={}s, lost={}, within_sla={})",
                r.elapsed_secs, r.lost_writes, r.within_sla
            ));
        }
        Some(_) => {}
    }

    let raw_ok = is_cutover_approved_raw(
        unique_days_audited,
        total_mismatches,
        total_writes_lost,
        rollback_drill_passed,
        rollback_elapsed_secs.unwrap_or(ROLLBACK_SLA_MAX_SECS),
    );
    let decision = if raw_ok && rejection_reasons.is_empty() {
        CutoverDecision::Approved
    } else {
        CutoverDecision::Rejected
    };

    ShadowCutoverSummary {
        unique_days_audited,
        total_mismatches,
        total_writes_lost,
        rollback_drill_passed,
        rollback_elapsed_secs,
        archive_linear_allowed: false,
        decision,
        rejection_reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_snapshot(target: MirrorTarget) -> ShadowMirrorSnapshot {
        let mut issues = BTreeMap::new();
        issues.insert(
            "DAB-1022".to_string(),
            ShadowIssueRecord {
                identifier: "DAB-1022".to_string(),
                status: "In Progress".to_string(),
                parent_identifier: Some("DAB-1012".to_string()),
                comment_count: 2,
                labels: BTreeSet::from(["shadow".to_string()]),
                relations: BTreeSet::from(["blocks:DAB-1023".to_string()]),
                continuation_prompt_sha256: Some(sha256_hex(b"prompt-v1")),
            },
        );
        ShadowMirrorSnapshot {
            target,
            declared_issue_count: 1,
            issues,
        }
    }

    #[test]
    fn sha256_matches_fips_known_answers() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn parity_audit_detects_all_drift_categories() {
        let canonical = sample_snapshot(MirrorTarget::Linear);
        let clean = audit_shadow_parity(&canonical, &canonical);
        assert!(clean.zero_drift);

        let mut drifted = sample_snapshot(MirrorTarget::GitHub);
        let entry = drifted.issues.get_mut("DAB-1022").unwrap();
        entry.status = "Done".to_string();
        entry.parent_identifier = None;
        entry.comment_count = 3;
        entry.labels.insert("extra".to_string());
        entry.relations.clear();
        entry.continuation_prompt_sha256 = Some(sha256_hex(b"prompt-v2"));
        drifted.declared_issue_count = 2;

        let report = audit_shadow_parity(&canonical, &drifted);
        assert!(!report.zero_drift);
        let kinds: Vec<_> = report.mismatches.iter().map(|m| &m.kind).collect();
        assert!(kinds.contains(&&ParityMismatchKind::IssueCountMismatch));
        assert!(kinds.contains(&&ParityMismatchKind::StateMismatch));
        assert!(kinds.contains(&&ParityMismatchKind::ParentMismatch));
        assert!(kinds.contains(&&ParityMismatchKind::CommentCountMismatch));
        assert!(kinds.contains(&&ParityMismatchKind::LabelSetMismatch));
        assert!(kinds.contains(&&ParityMismatchKind::RelationSetMismatch));
        assert!(kinds.contains(&&ParityMismatchKind::ContinuationDigestMismatch));
    }

    #[test]
    fn seven_day_cutover_approves_clean_and_never_archives_linear() {
        let canonical = sample_snapshot(MirrorTarget::Linear);
        let report = audit_shadow_parity(&canonical, &sample_snapshot(MirrorTarget::GitHub));
        let days: Vec<ShadowDaySample> = (0..7)
            .map(|d| ShadowDaySample {
                day_index: d,
                reports: vec![report.clone()],
                writes_observed: 10,
                writes_lost: 0,
            })
            .collect();
        let digest = sha256_hex(b"archive-bytes");
        let drill = evaluate_rollback_drill(
            digest.clone(),
            digest,
            MirrorDirection::CanonicalToExternal,
            MirrorDirection::ExternalToCanonical,
            120,
            70,
            70,
        );
        assert!(drill.passed);

        let approved = evaluate_seven_day_shadow_cutover(&days, Some(&drill));
        assert_eq!(approved.decision, CutoverDecision::Approved);
        assert!(!approved.archive_linear_allowed);
        assert!(approved.rejection_reasons.is_empty());

        // Reject on 6 days.
        let short = evaluate_seven_day_shadow_cutover(&days[..6], Some(&drill));
        assert_eq!(short.decision, CutoverDecision::Rejected);
        assert!(!short.archive_linear_allowed);

        // Reject on SLA boundary (elapsed == 900s).
        let slow_drill = evaluate_rollback_drill(
            sha256_hex(b"a"),
            sha256_hex(b"a"),
            MirrorDirection::CanonicalToExternal,
            MirrorDirection::ExternalToCanonical,
            ROLLBACK_SLA_MAX_SECS,
            70,
            70,
        );
        assert!(!slow_drill.passed);
        let rejected = evaluate_seven_day_shadow_cutover(&days, Some(&slow_drill));
        assert_eq!(rejected.decision, CutoverDecision::Rejected);
        assert!(!rejected.archive_linear_allowed);

        // Reject non-hex / tampered digest strings even when equal.
        let tampered_drill = evaluate_rollback_drill(
            "tampered".to_string(),
            "tampered".to_string(),
            MirrorDirection::CanonicalToExternal,
            MirrorDirection::ExternalToCanonical,
            10,
            70,
            70,
        );
        assert!(!tampered_drill.passed);

        // Reject report metadata tampering (zero_drift=false with empty mismatches).
        let mut tampered_report = report.clone();
        tampered_report.zero_drift = false;
        let mut tampered_days = days.clone();
        tampered_days[0].reports = vec![tampered_report];
        let tampered_cutover = evaluate_seven_day_shadow_cutover(&tampered_days, Some(&drill));
        assert_eq!(tampered_cutover.decision, CutoverDecision::Rejected);
    }
}
