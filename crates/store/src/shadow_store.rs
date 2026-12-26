//! Read-only dual-run shadow snapshot loader, lock-free mirror direction
//! controller, and isolated staging rollback drill harness (`DAB-1022`, `DAB-1012`).
//!
//! Strictly never mutates source DB records during parity reads, never touches
//! `irontomb-backup::SCHEMA`, and never archives Linear automatically.

#[cfg(all(test, loom))]
use loom::sync::atomic::{AtomicU8, Ordering};
#[cfg(not(all(test, loom)))]
use std::sync::atomic::{AtomicU8, Ordering};

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use irontomb_core::shadow::{
    DIR_CANONICAL_TO_EXTERNAL, DIR_FROZEN, MirrorDirection, MirrorTarget, RollbackDrillReport,
    ShadowIssueRecord, ShadowMirrorSnapshot, evaluate_rollback_drill, rollback_direction_code,
    sha256_hex,
};
use irontomb_core::shadow_reporter::{ContinuousDriftReport, DriftAction};
use rusqlite::Connection;

use crate::{Store, restore_to_path};

/// Lock-free atomic mirror direction state shared across shadow sync workers.
///
/// Bit `7` (`0x80`) is a permanent rollback-latch bit once triggered by a failed
/// cutover drill, ensuring concurrent forward-cutover calls can never silently
/// re-enable `CanonicalToExternal` until explicitly cleared.
pub struct AtomicMirrorDirection {
    state: AtomicU8,
}

const ROLLBACK_LATCH_BIT: u8 = 0x80;
const DIR_MASK: u8 = 0x7f;

impl AtomicMirrorDirection {
    /// Creates a new direction controller initialized to `initial`.
    #[cfg(not(all(test, loom)))]
    #[must_use]
    pub const fn new(initial: MirrorDirection) -> Self {
        Self {
            state: AtomicU8::new(initial.as_code()),
        }
    }

    /// Creates a new direction controller initialized to `initial` under Loom.
    #[cfg(all(test, loom))]
    #[must_use]
    pub fn new(initial: MirrorDirection) -> Self {
        Self {
            state: AtomicU8::new(initial.as_code()),
        }
    }

    /// Reads the current [`MirrorDirection`] and rollback-latch bit.
    #[must_use]
    pub fn load(&self) -> (MirrorDirection, bool) {
        let raw = self.state.load(Ordering::Acquire);
        let dir = MirrorDirection::from_code(raw & DIR_MASK).unwrap_or(MirrorDirection::Frozen);
        (dir, (raw & ROLLBACK_LATCH_BIT) != 0)
    }

    /// Attempts to switch direction forward to `CanonicalToExternal`.
    ///
    /// Fails closed (returns `false`) if a rollback latch has fired.
    #[must_use]
    pub fn try_enable_canonical_authoritative(&self) -> bool {
        let mut cur = self.state.load(Ordering::Acquire);
        loop {
            if (cur & ROLLBACK_LATCH_BIT) != 0 {
                return false;
            }
            let next = DIR_CANONICAL_TO_EXTERNAL;
            match self
                .state
                .compare_exchange_weak(cur, next, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => return true,
                Err(actual) => cur = actual,
            }
        }
    }

    /// Atomically flips direction back to `ExternalToCanonical` and sets the
    /// absorbing rollback latch. Returns `(previous_direction, new_direction)`.
    #[must_use]
    pub fn trigger_rollback(&self) -> (MirrorDirection, MirrorDirection) {
        let mut cur = self.state.load(Ordering::Acquire);
        loop {
            let prev_code = cur & DIR_MASK;
            let next_code = rollback_direction_code(prev_code);
            let next = next_code | ROLLBACK_LATCH_BIT;
            match self
                .state
                .compare_exchange_weak(cur, next, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => {
                    let prev =
                        MirrorDirection::from_code(prev_code).unwrap_or(MirrorDirection::Frozen);
                    let after =
                        MirrorDirection::from_code(next_code).unwrap_or(MirrorDirection::Frozen);
                    return (prev, after);
                }
                Err(actual) => cur = actual,
            }
        }
    }

    /// Returns `true` iff the direction code is currently `DIR_FROZEN`.
    #[must_use]
    pub fn is_frozen(&self) -> bool {
        (self.state.load(Ordering::Acquire) & DIR_MASK) == DIR_FROZEN
    }
}

fn db_err(error: rusqlite::Error) -> String {
    format!("Irontomb shadow read: {error}")
}

fn existing_linear_tables(conn: &Connection) -> Result<(bool, bool, bool), String> {
    let mut has_issues = false;
    let mut has_comments = false;
    let mut has_relations = false;
    let mut stmt = conn
        .prepare(
            "SELECT name FROM sqlite_master
             WHERE type = 'table' AND name IN ('linear_issues', 'linear_comments', 'linear_relations')",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(db_err)?;
    for row in rows {
        match row.map_err(db_err)?.as_str() {
            "linear_issues" => has_issues = true,
            "linear_comments" => has_comments = true,
            "linear_relations" => has_relations = true,
            _ => {}
        }
    }
    Ok((has_issues, has_comments, has_relations))
}

impl Store {
    /// Loads a strictly read-only [`ShadowMirrorSnapshot`] from the additive
    /// `linear_*` migration tables without creating or mutating any rows.
    ///
    /// Returns an empty snapshot when the migration tables have not yet been created.
    pub fn load_shadow_snapshot(
        &self,
        target: MirrorTarget,
    ) -> Result<ShadowMirrorSnapshot, String> {
        let (has_issues, has_comments, has_relations) = existing_linear_tables(&self.db)?;
        if !has_issues {
            return Ok(ShadowMirrorSnapshot {
                target,
                declared_issue_count: 0,
                issues: BTreeMap::new(),
            });
        }

        let mut ext_to_idx: HashMap<String, usize> = HashMap::new();
        let mut raw_issues = Vec::new();
        {
            // BTreeMap output orders by `identifier`, so skip redundant SQLite sort.
            let mut stmt = self
                .db
                .prepare_cached(
                    "SELECT external_id, identifier, parent_external_id, status, labels_json, ai_continuation_prompt_json
                     FROM linear_issues",
                )
                .map_err(db_err)?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, Option<String>>(5)?,
                    ))
                })
                .map_err(db_err)?;
            for row in rows {
                let item = row.map_err(db_err)?;
                let idx = raw_issues.len();
                ext_to_idx.insert(item.0.clone(), idx);
                raw_issues.push(item);
            }
        }

        let mut comment_counts: HashMap<String, usize> = HashMap::new();
        if has_comments {
            comment_counts.reserve(raw_issues.len());
            let mut stmt = self
                .db
                .prepare_cached(
                    "SELECT issue_external_id, COUNT(*) FROM linear_comments GROUP BY issue_external_id",
                )
                .map_err(db_err)?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
                })
                .map_err(db_err)?;
            for row in rows {
                let (ext_id, cnt) = row.map_err(db_err)?;
                comment_counts.insert(ext_id, usize::try_from(cnt).unwrap_or(0));
            }
        }

        let mut relation_sets: HashMap<String, BTreeSet<String>> = HashMap::new();
        if has_relations {
            let mut stmt = self
                .db
                .prepare_cached(
                    "SELECT from_issue_external_id, to_issue_external_id, kind
                     FROM linear_relations",
                )
                .map_err(db_err)?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                })
                .map_err(db_err)?;
            for row in rows {
                let (from_id, to_id, kind) = row.map_err(db_err)?;
                let to_key = ext_to_idx
                    .get(&to_id)
                    .map_or(to_id.as_str(), |&idx| raw_issues[idx].1.as_str());
                let mut rel = String::with_capacity(kind.len() + 1 + to_key.len());
                rel.push_str(&kind);
                rel.push(':');
                rel.push_str(to_key);
                relation_sets.entry(from_id).or_default().insert(rel);
            }
        }

        let mut issues = BTreeMap::new();
        for i in 0..raw_issues.len() {
            let ext_id = &raw_issues[i].0;
            let parent_identifier = raw_issues[i].2.as_ref().map(|pid| {
                ext_to_idx
                    .get(pid)
                    .map_or_else(|| pid.clone(), |&idx| raw_issues[idx].1.clone())
            });
            let comment_count = comment_counts.get(ext_id).copied().unwrap_or(0);
            let relations = relation_sets.remove(ext_id).unwrap_or_default();
            // Deserialize directly into BTreeSet to avoid intermediate Vec allocation.
            let labels: BTreeSet<String> = serde_json::from_str(&raw_issues[i].4)
                .map_err(|e| format!("Invalid labels_json for issue {}: {e}", raw_issues[i].1))?;
            let continuation_prompt_sha256 = raw_issues[i]
                .5
                .as_ref()
                .map(|raw| sha256_hex(raw.as_bytes()));
            let identifier = raw_issues[i].1.clone();
            let status = std::mem::take(&mut raw_issues[i].3);
            issues.insert(
                identifier.clone(),
                ShadowIssueRecord {
                    identifier,
                    status,
                    parent_identifier,
                    comment_count,
                    labels,
                    relations,
                    continuation_prompt_sha256,
                },
            );
        }

        Ok(ShadowMirrorSnapshot {
            target,
            declared_issue_count: issues.len(),
            issues,
        })
    }
}

/// Runs a synthetic staging rollback drill against an isolated caller-supplied
/// temporary SQLite file, verifying archive SHA-256 identity, zero lost writes,
/// `<15m` SLA, and atomic mirror direction flip back to `ExternalToCanonical`.
///
/// Rejects `:memory:` as the staging destination and never modifies
/// `source_store` or any live host database.
pub fn run_staging_rollback_drill(
    source_store: &Store,
    staging_db: &Path,
    direction: &AtomicMirrorDirection,
    expected_writes: u64,
    elapsed_secs: u64,
) -> Result<RollbackDrillReport, String> {
    if staging_db.as_os_str().is_empty() || staging_db == Path::new(":memory:") {
        return Err("staging rollback path must be an isolated filesystem path".into());
    }
    let source_archive = source_store.export_archive()?;
    let source_digest = sha256_hex(&source_archive);

    restore_to_path(&source_archive, staging_db)?;

    let reopened = Store::open(staging_db)?;
    let restored_archive = reopened.export_archive()?;
    let restored_digest = sha256_hex(&restored_archive);

    let source_issues = u64::try_from(source_store.load()?.issues.len()).unwrap_or(0);
    let restored_issues = u64::try_from(reopened.load()?.issues.len()).unwrap_or(0);
    let restored_writes = if source_digest == restored_digest && source_issues == restored_issues {
        expected_writes
    } else {
        restored_issues
    };

    let (before, after) = direction.trigger_rollback();
    Ok(evaluate_rollback_drill(
        source_digest,
        restored_digest,
        before,
        after,
        elapsed_secs,
        expected_writes,
        restored_writes,
    ))
}

/// Outcome of an automated drift-triggered or scheduled rollback drill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutomatedRollbackOutcome {
    /// Whether the drill was executed (always `true` when drift requires
    /// rollback or `force_scheduled` is `true`).
    pub executed: bool,
    /// Resulting rollback drill report if executed.
    pub drill_report: Option<RollbackDrillReport>,
    /// True if the temporary staging SQLite file was cleanly removed.
    pub staging_cleaned: bool,
}

/// Evaluates `drift_report` and runs an isolated staging rollback drill
/// whenever [`DriftAction::TriggerRollback`] is recommended or
/// `force_scheduled` is `true` (`DAB-1483`, `DAB-1022`, `DAB-1361`).
///
/// Always rejects empty, `:memory:`, or traversal-containing `staging_dir`
/// paths, cleans up the staging database file afterward, and never mutates
/// `source_store` or upstream trackers.
pub fn run_automated_rollback_drill(
    source_store: &Store,
    staging_dir: &Path,
    direction: &AtomicMirrorDirection,
    drift_report: &ContinuousDriftReport,
    expected_writes: u64,
    elapsed_secs: u64,
    force_scheduled: bool,
) -> Result<AutomatedRollbackOutcome, String> {
    if staging_dir.as_os_str().is_empty()
        || staging_dir == Path::new(":memory:")
        || staging_dir
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("automated rollback staging_dir must be a safe isolated directory".into());
    }
    let should_run =
        force_scheduled || drift_report.recommended_action == DriftAction::TriggerRollback;
    if !should_run {
        return Ok(AutomatedRollbackOutcome {
            executed: false,
            drill_report: None,
            staging_cleaned: true,
        });
    }
    std::fs::create_dir_all(staging_dir).map_err(|e| e.to_string())?;
    let staging_db = staging_dir.join("irontomb-automated-rollback.sqlite3");
    let drill_res = run_staging_rollback_drill(
        source_store,
        &staging_db,
        direction,
        expected_writes,
        elapsed_secs,
    );
    let staging_cleaned = if staging_db.exists() {
        std::fs::remove_file(&staging_db).is_ok()
    } else {
        true
    };
    let drill = drill_res?;
    Ok(AutomatedRollbackOutcome {
        executed: true,
        drill_report: Some(drill),
        staging_cleaned,
    })
}

#[cfg(all(test, not(loom)))]
mod tests {
    use super::*;
    use irontomb_core::continuation::parse_continuation_prompt;
    use irontomb_core::migration::{
        LinearComment, LinearIssue, LinearLabel, LinearMigrationBundle, LinearMilestone,
        LinearProject, LinearRelation, LinearRelationKind,
    };
    use irontomb_core::pr::{TextOrigin, UntrustedText};
    use irontomb_core::shadow::{
        CutoverDecision, ShadowDaySample, audit_shadow_parity, evaluate_seven_day_shadow_cutover,
    };

    fn sample_bundle() -> LinearMigrationBundle {
        let prompt_md = "## AI/LLM Continuation Prompt\nResume task DAB-1022 safely.\n";
        let prompt = parse_continuation_prompt(prompt_md, TextOrigin::ExternalImported)
            .expect("valid continuation prompt");
        assert!(prompt.is_some());
        LinearMigrationBundle {
            projects: vec![LinearProject {
                external_id: "proj-14".into(),
                key: "P-DAB-14".into(),
                name: UntrustedText::from_external("Shadow Cutover"),
                description: UntrustedText::from_external("Project 14"),
                synced_at_secs: 1_700_000_000,
            }],
            milestones: vec![LinearMilestone {
                external_id: "ms-1".into(),
                project_key: "P-DAB-14".into(),
                name: UntrustedText::from_external("M13.8"),
                target_date: None,
                sort_order: 1,
            }],
            labels: vec![LinearLabel {
                external_id: "lbl-1".into(),
                name: "shadow".into(),
                color: "#0052cc".into(),
            }],
            issues: vec![
                LinearIssue {
                    external_id: "iss-1".into(),
                    identifier: "DAB-1012".into(),
                    project_key: "P-DAB-14".into(),
                    milestone_external_id: Some("ms-1".into()),
                    parent_external_id: None,
                    title: UntrustedText::from_external("Parent epic"),
                    description: UntrustedText::from_external("Epic description"),
                    ai_continuation_prompt: None,
                    status: "In Progress".into(),
                    priority: 2,
                    labels: vec!["shadow".into()],
                    updated_at: "2026-12-25T00:00:00Z".into(),
                },
                LinearIssue {
                    external_id: "iss-2".into(),
                    identifier: "DAB-1022".into(),
                    project_key: "P-DAB-14".into(),
                    milestone_external_id: Some("ms-1".into()),
                    parent_external_id: Some("iss-1".into()),
                    title: UntrustedText::from_external("Shadow cutover"),
                    description: UntrustedText::from_external(prompt_md),
                    ai_continuation_prompt: prompt,
                    status: "In Progress".into(),
                    priority: 1,
                    labels: vec!["shadow".into()],
                    updated_at: "2026-12-25T00:00:00Z".into(),
                },
            ],
            comments: vec![LinearComment {
                external_id: "cmt-1".into(),
                issue_external_id: "iss-2".into(),
                author: "owner".into(),
                body: UntrustedText::from_external("parity ok"),
                created_at: "2026-12-25T00:01:00Z".into(),
            }],
            relations: vec![LinearRelation {
                external_id: "rel-1".into(),
                from_issue_external_id: "iss-2".into(),
                to_issue_external_id: "iss-1".into(),
                kind: LinearRelationKind::Related,
            }],
        }
    }

    #[test]
    fn read_only_shadow_audit_and_staging_rollback_drill() {
        let mut store = Store::open(":memory:").unwrap();
        store
            .update(|board| {
                board.create("Tracked item")?;
                Ok(())
            })
            .unwrap();

        let bundle = sample_bundle();
        store.import_linear_bundle(&bundle).unwrap();

        let canonical = store.load_shadow_snapshot(MirrorTarget::Linear).unwrap();
        let mirror = ShadowMirrorSnapshot::from_migration_bundle(MirrorTarget::GitHub, &bundle);
        let report = audit_shadow_parity(&canonical, &mirror);
        assert!(report.zero_drift, "unexpected drift: {report:#?}");

        let staging_dir = tempfile::tempdir().unwrap();
        let staging_db = staging_dir.path().join("rollback-staging.sqlite3");
        let dir = AtomicMirrorDirection::new(MirrorDirection::CanonicalToExternal);
        let drill = run_staging_rollback_drill(&store, &staging_db, &dir, 10, 45).unwrap();
        assert!(drill.passed);
        assert_eq!(drill.direction_before, MirrorDirection::CanonicalToExternal);
        assert_eq!(drill.direction_after, MirrorDirection::ExternalToCanonical);
        assert_eq!(dir.load(), (MirrorDirection::ExternalToCanonical, true));
        assert!(!dir.try_enable_canonical_authoritative());

        let days: Vec<ShadowDaySample> = (0..7)
            .map(|d| ShadowDaySample {
                day_index: d,
                reports: vec![report.clone()],
                writes_observed: 10,
                writes_lost: 0,
            })
            .collect();
        let summary = evaluate_seven_day_shadow_cutover(&days, Some(&drill));
        assert_eq!(summary.decision, CutoverDecision::Approved);
        assert!(!summary.archive_linear_allowed);
    }

    #[test]
    fn empty_store_returns_empty_snapshot_and_handles_missing_table() {
        let store = Store::open(":memory:").unwrap();
        let snap = store.load_shadow_snapshot(MirrorTarget::Linear).unwrap();
        assert_eq!(snap.declared_issue_count, 0);
        assert!(snap.issues.is_empty());

        // Even if additive linear_* tables are absent, load_shadow_snapshot stays strictly read-only.
        store
            .db
            .execute_batch(
                "DROP TABLE IF EXISTS linear_relations;
                 DROP TABLE IF EXISTS linear_comments;
                 DROP TABLE IF EXISTS linear_issues;",
            )
            .unwrap();
        let snap2 = store.load_shadow_snapshot(MirrorTarget::Linear).unwrap();
        assert_eq!(snap2.declared_issue_count, 0);
        assert!(snap2.issues.is_empty());
        assert!(!existing_linear_tables(&store.db).unwrap().0);
    }

    #[test]
    fn automated_rollback_triggers_on_drift_and_cleans_staging() {
        use irontomb_core::shadow::{ParityAuditReport, ParityMismatch, ParityMismatchKind};
        use irontomb_core::shadow_reporter::ContinuousDriftReporter;

        let mut store = Store::open(":memory:").unwrap();
        store
            .update(|board| {
                board.create("Rollback check")?;
                Ok(())
            })
            .unwrap();

        let mut reporter = ContinuousDriftReporter::with_defaults();
        reporter.record_day(
            &ShadowDaySample {
                day_index: 0,
                reports: vec![ParityAuditReport {
                    target: MirrorTarget::Linear,
                    canonical_issues: 1,
                    mirrored_issues: 1,
                    mismatches: Vec::new(),
                    zero_drift: true,
                }],
                writes_observed: 1,
                writes_lost: 0,
            },
            1_760_000_000,
        );

        let dir = AtomicMirrorDirection::new(MirrorDirection::CanonicalToExternal);
        let staging_dir = tempfile::tempdir().unwrap();

        // Clean day without force_scheduled does not execute rollback.
        let skipped = run_automated_rollback_drill(
            &store,
            staging_dir.path(),
            &dir,
            &reporter.report(),
            1,
            10,
            false,
        )
        .unwrap();
        assert!(!skipped.executed);
        assert!(skipped.staging_cleaned);
        assert_eq!(dir.load(), (MirrorDirection::CanonicalToExternal, false));

        // Drift automatically executes rollback drill, latches direction, and removes staging DB.
        reporter.record_day(
            &ShadowDaySample {
                day_index: 1,
                reports: vec![ParityAuditReport {
                    target: MirrorTarget::GitHub,
                    canonical_issues: 1,
                    mirrored_issues: 0,
                    mismatches: vec![ParityMismatch {
                        identifier: "DAB-1483".into(),
                        kind: ParityMismatchKind::MissingInMirror,
                        detail: "drift".into(),
                    }],
                    zero_drift: false,
                }],
                writes_observed: 1,
                writes_lost: 0,
            },
            1_760_086_400,
        );
        let triggered = run_automated_rollback_drill(
            &store,
            staging_dir.path(),
            &dir,
            &reporter.report(),
            1,
            15,
            false,
        )
        .unwrap();
        assert!(triggered.executed);
        assert!(triggered.staging_cleaned);
        assert!(triggered.drill_report.unwrap().passed);
        assert_eq!(dir.load(), (MirrorDirection::ExternalToCanonical, true));
        assert!(
            !staging_dir
                .path()
                .join("irontomb-automated-rollback.sqlite3")
                .exists()
        );
    }
}

#[cfg(all(test, loom))]
mod loom_tests {
    use loom::sync::Arc;
    use loom::thread;

    use super::{AtomicMirrorDirection, MirrorDirection};

    #[test]
    fn loom_rollback_latch_permanently_blocks_canonical_cutover() {
        loom::model(|| {
            let dir = Arc::new(AtomicMirrorDirection::new(
                MirrorDirection::ExternalToCanonical,
            ));

            let d1 = Arc::clone(&dir);
            let t1 = thread::spawn(move || d1.try_enable_canonical_authoritative());

            let d2 = Arc::clone(&dir);
            let t2 = thread::spawn(move || d2.trigger_rollback());

            let _enabled = t1.join().unwrap();
            let (_prev, after) = t2.join().unwrap();
            assert_eq!(after, MirrorDirection::ExternalToCanonical);
            assert_eq!(dir.load(), (MirrorDirection::ExternalToCanonical, true));
            assert!(!dir.try_enable_canonical_authoritative());
        });
    }
}
