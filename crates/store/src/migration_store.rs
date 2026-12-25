//! Backwards-compatible SQLite persistence for idempotent Linear-to-IronTomb
//! migration bundles (`DAB-1021`, `DAB-1012`).
//!
//! Creates additive tables via `CREATE TABLE IF NOT EXISTS` and upgrades any
//! pre-existing `linear_issues` table lacking `ai_continuation_prompt_json`
//! without altering `irontomb-backup::SCHEMA`.

#[cfg(all(test, loom))]
use loom::sync::atomic::{AtomicU64, Ordering};
#[cfg(not(all(test, loom)))]
use std::sync::atomic::{AtomicU64, Ordering};

use irontomb_core::migration::{LinearMigrationBundle, MigrationSummary};
use rusqlite::{Connection, TransactionBehavior, params};

use crate::Store;

fn db_error(error: rusqlite::Error) -> String {
    format!("Irontomb database: {error}")
}

fn column_exists(connection: &Connection, table: &str, column: &str) -> Result<bool, String> {
    let mut stmt = connection
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(db_error)?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(db_error)?;
    for row in rows {
        if row.map_err(db_error)? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Ensures additive Linear migration tables exist and upgrades older
/// `linear_issues` schemas to include `ai_continuation_prompt_json`.
pub fn ensure_migration_tables(connection: &Connection) -> Result<(), String> {
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS linear_projects (
                external_id TEXT PRIMARY KEY,
                project_key TEXT NOT NULL UNIQUE,
                name_json TEXT NOT NULL,
                description_json TEXT NOT NULL,
                synced_at_secs INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS linear_milestones (
                external_id TEXT PRIMARY KEY,
                project_key TEXT NOT NULL REFERENCES linear_projects(project_key),
                name_json TEXT NOT NULL,
                target_date TEXT,
                sort_order INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS linear_labels (
                external_id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                color TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS linear_issues (
                external_id TEXT PRIMARY KEY,
                identifier TEXT NOT NULL UNIQUE,
                project_key TEXT NOT NULL REFERENCES linear_projects(project_key),
                milestone_external_id TEXT REFERENCES linear_milestones(external_id),
                parent_external_id TEXT,
                title_json TEXT NOT NULL,
                description_json TEXT NOT NULL,
                ai_continuation_prompt_json TEXT,
                status TEXT NOT NULL,
                priority INTEGER NOT NULL,
                labels_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS linear_comments (
                external_id TEXT PRIMARY KEY,
                issue_external_id TEXT NOT NULL REFERENCES linear_issues(external_id),
                author TEXT NOT NULL,
                body_json TEXT NOT NULL,
                created_at TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS linear_relations (
                external_id TEXT PRIMARY KEY,
                from_issue_external_id TEXT NOT NULL REFERENCES linear_issues(external_id),
                to_issue_external_id TEXT NOT NULL REFERENCES linear_issues(external_id),
                kind TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_linear_comments_issue
                ON linear_comments(issue_external_id);
             CREATE INDEX IF NOT EXISTS idx_linear_relations_from
                ON linear_relations(from_issue_external_id);
             CREATE INDEX IF NOT EXISTS idx_linear_relations_to
                ON linear_relations(to_issue_external_id);
             CREATE INDEX IF NOT EXISTS idx_linear_issues_status
                ON linear_issues(status);",
        )
        .map_err(db_error)?;

    if !column_exists(connection, "linear_issues", "ai_continuation_prompt_json")? {
        connection
            .execute_batch("ALTER TABLE linear_issues ADD COLUMN ai_continuation_prompt_json TEXT;")
            .map_err(db_error)?;
    }

    Ok(())
}

/// Lock-free fence preventing overlapping migration writes and tracking a
/// monotonic completion epoch.
pub struct AtomicMigrationFence {
    state: AtomicU64,
}

impl AtomicMigrationFence {
    /// Initializes an unlocked fence at epoch `0`.
    #[cfg(not(all(test, loom)))]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: AtomicU64::new(0),
        }
    }

    /// Initializes an unlocked fence at epoch `0`.
    #[cfg(all(test, loom))]
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: AtomicU64::new(0),
        }
    }

    /// Attempts to claim the exclusive migration slot (even -> odd).
    #[must_use]
    pub fn try_begin(&self) -> Option<u64> {
        let cur = self.state.load(Ordering::Acquire);
        if cur & 1 == 1 {
            return None;
        }
        self.state
            .compare_exchange(
                cur,
                cur.saturating_add(1),
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .ok()
            .map(|prev| prev.saturating_add(1))
    }

    /// Releases the exclusive migration slot (odd -> even), advancing epoch.
    pub fn finish(&self) -> u64 {
        self.state.fetch_add(1, Ordering::AcqRel).saturating_add(1)
    }

    /// Returns the raw fence word (even = idle, odd = active).
    #[must_use]
    pub fn raw(&self) -> u64 {
        self.state.load(Ordering::Acquire)
    }
}

impl Default for AtomicMigrationFence {
    fn default() -> Self {
        Self::new()
    }
}

fn count(connection: &Connection, sql: &str) -> Result<usize, String> {
    let n: i64 = connection
        .query_row(sql, [], |row| row.get(0))
        .map_err(db_error)?;
    usize::try_from(n).map_err(|_| "Row count overflow".into())
}

impl Store {
    /// Atomically and idempotently imports a validated
    /// [`LinearMigrationBundle`] into SQLite, returning total persisted counts.
    pub fn import_linear_bundle(
        &mut self,
        bundle: &LinearMigrationBundle,
    ) -> Result<MigrationSummary, String> {
        bundle.validate(true)?;

        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;

        for p in &bundle.projects {
            tx.execute(
                "INSERT INTO linear_projects (external_id, project_key, name_json, description_json, synced_at_secs)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(external_id) DO UPDATE SET
                    project_key = excluded.project_key,
                    name_json = excluded.name_json,
                    description_json = excluded.description_json,
                    synced_at_secs = excluded.synced_at_secs",
                params![
                    p.external_id,
                    p.key,
                    serde_json::to_string(&p.name).map_err(|e| e.to_string())?,
                    serde_json::to_string(&p.description).map_err(|e| e.to_string())?,
                    p.synced_at_secs as i64,
                ],
            )
            .map_err(db_error)?;
        }

        for m in &bundle.milestones {
            tx.execute(
                "INSERT INTO linear_milestones (external_id, project_key, name_json, target_date, sort_order)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(external_id) DO UPDATE SET
                    project_key = excluded.project_key,
                    name_json = excluded.name_json,
                    target_date = excluded.target_date,
                    sort_order = excluded.sort_order",
                params![
                    m.external_id,
                    m.project_key,
                    serde_json::to_string(&m.name).map_err(|e| e.to_string())?,
                    m.target_date,
                    m.sort_order,
                ],
            )
            .map_err(db_error)?;
        }

        for l in &bundle.labels {
            tx.execute(
                "INSERT INTO linear_labels (external_id, name, color)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(external_id) DO UPDATE SET
                    name = excluded.name,
                    color = excluded.color",
                params![l.external_id, l.name, l.color],
            )
            .map_err(db_error)?;
        }

        for i in &bundle.issues {
            let prompt_json = match &i.ai_continuation_prompt {
                Some(p) => Some(serde_json::to_string(p).map_err(|e| e.to_string())?),
                None => None,
            };
            tx.execute(
                "INSERT INTO linear_issues
                    (external_id, identifier, project_key, milestone_external_id, parent_external_id,
                     title_json, description_json, ai_continuation_prompt_json, status, priority, labels_json, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(external_id) DO UPDATE SET
                    identifier = excluded.identifier,
                    project_key = excluded.project_key,
                    milestone_external_id = excluded.milestone_external_id,
                    parent_external_id = excluded.parent_external_id,
                    title_json = excluded.title_json,
                    description_json = excluded.description_json,
                    ai_continuation_prompt_json = excluded.ai_continuation_prompt_json,
                    status = excluded.status,
                    priority = excluded.priority,
                    labels_json = excluded.labels_json,
                    updated_at = excluded.updated_at",
                params![
                    i.external_id,
                    i.identifier,
                    i.project_key,
                    i.milestone_external_id,
                    i.parent_external_id,
                    serde_json::to_string(&i.title).map_err(|e| e.to_string())?,
                    serde_json::to_string(&i.description).map_err(|e| e.to_string())?,
                    prompt_json,
                    i.status,
                    i.priority,
                    serde_json::to_string(&i.labels).map_err(|e| e.to_string())?,
                    i.updated_at,
                ],
            )
            .map_err(db_error)?;
        }

        for c in &bundle.comments {
            tx.execute(
                "INSERT INTO linear_comments (external_id, issue_external_id, author, body_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(external_id) DO UPDATE SET
                    issue_external_id = excluded.issue_external_id,
                    author = excluded.author,
                    body_json = excluded.body_json,
                    created_at = excluded.created_at",
                params![
                    c.external_id,
                    c.issue_external_id,
                    c.author,
                    serde_json::to_string(&c.body).map_err(|e| e.to_string())?,
                    c.created_at,
                ],
            )
            .map_err(db_error)?;
        }

        for r in &bundle.relations {
            tx.execute(
                "INSERT INTO linear_relations (external_id, from_issue_external_id, to_issue_external_id, kind)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(external_id) DO UPDATE SET
                    from_issue_external_id = excluded.from_issue_external_id,
                    to_issue_external_id = excluded.to_issue_external_id,
                    kind = excluded.kind",
                params![
                    r.external_id,
                    r.from_issue_external_id,
                    r.to_issue_external_id,
                    r.kind.as_str(),
                ],
            )
            .map_err(db_error)?;
        }

        let summary = MigrationSummary {
            projects: count(&tx, "SELECT COUNT(*) FROM linear_projects")?,
            milestones: count(&tx, "SELECT COUNT(*) FROM linear_milestones")?,
            labels: count(&tx, "SELECT COUNT(*) FROM linear_labels")?,
            issues: count(&tx, "SELECT COUNT(*) FROM linear_issues")?,
            sub_issues: count(
                &tx,
                "SELECT COUNT(*) FROM linear_issues WHERE parent_external_id IS NOT NULL",
            )?,
            prompts_extracted: count(
                &tx,
                "SELECT COUNT(*) FROM linear_issues WHERE ai_continuation_prompt_json IS NOT NULL",
            )?,
            comments: count(&tx, "SELECT COUNT(*) FROM linear_comments")?,
            relations: count(&tx, "SELECT COUNT(*) FROM linear_relations")?,
        };

        tx.commit().map_err(db_error)?;
        Ok(summary)
    }

    /// Reads the current persisted Linear migration counts.
    pub fn linear_migration_summary(&self) -> Result<MigrationSummary, String> {
        Ok(MigrationSummary {
            projects: count(&self.db, "SELECT COUNT(*) FROM linear_projects")?,
            milestones: count(&self.db, "SELECT COUNT(*) FROM linear_milestones")?,
            labels: count(&self.db, "SELECT COUNT(*) FROM linear_labels")?,
            issues: count(&self.db, "SELECT COUNT(*) FROM linear_issues")?,
            sub_issues: count(
                &self.db,
                "SELECT COUNT(*) FROM linear_issues WHERE parent_external_id IS NOT NULL",
            )?,
            prompts_extracted: count(
                &self.db,
                "SELECT COUNT(*) FROM linear_issues WHERE ai_continuation_prompt_json IS NOT NULL",
            )?,
            comments: count(&self.db, "SELECT COUNT(*) FROM linear_comments")?,
            relations: count(&self.db, "SELECT COUNT(*) FROM linear_relations")?,
        })
    }
}

#[cfg(all(test, not(loom)))]
mod tests {
    use super::*;

    #[test]
    fn upgrades_legacy_linear_issues_table_without_prompt_column() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE linear_projects (
                external_id TEXT PRIMARY KEY,
                project_key TEXT NOT NULL UNIQUE,
                name_json TEXT NOT NULL,
                description_json TEXT NOT NULL,
                synced_at_secs INTEGER NOT NULL
             );
             CREATE TABLE linear_issues (
                external_id TEXT PRIMARY KEY,
                identifier TEXT NOT NULL UNIQUE,
                project_key TEXT NOT NULL,
                milestone_external_id TEXT,
                parent_external_id TEXT,
                title_json TEXT NOT NULL,
                description_json TEXT NOT NULL,
                status TEXT NOT NULL,
                priority INTEGER NOT NULL,
                labels_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
             );",
        )
        .unwrap();
        assert!(!column_exists(&conn, "linear_issues", "ai_continuation_prompt_json").unwrap());
        ensure_migration_tables(&conn).unwrap();
        assert!(column_exists(&conn, "linear_issues", "ai_continuation_prompt_json").unwrap());
    }
}

#[cfg(all(test, loom))]
mod loom_tests {
    use loom::sync::Arc;
    use loom::thread;

    use super::AtomicMigrationFence;

    #[test]
    fn loom_migration_fence_allows_at_most_one_active_importer() {
        loom::model(|| {
            let fence = Arc::new(AtomicMigrationFence::new());
            let f1 = Arc::clone(&fence);
            let t1 = thread::spawn(move || {
                if f1.try_begin().is_some() {
                    let end = f1.finish();
                    assert_eq!(end & 1, 0);
                    true
                } else {
                    false
                }
            });

            let f2 = Arc::clone(&fence);
            let t2 = thread::spawn(move || {
                if f2.try_begin().is_some() {
                    let end = f2.finish();
                    assert_eq!(end & 1, 0);
                    true
                } else {
                    false
                }
            });

            let a = t1.join().unwrap();
            let b = t2.join().unwrap();
            assert!(a || b);
            assert_eq!(fence.raw() & 1, 0);
        });
    }
}
