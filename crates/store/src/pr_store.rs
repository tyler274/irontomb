//! SQLite persistence for pull requests, diff hunks, inline review comments,
//! CI check runs, and merge-queue entries (`DAB-1015`, `DAB-1012`).
//!
//! Stored in additive tables created via `CREATE TABLE IF NOT EXISTS` so
//! existing `irontomb-backup` archives and `user_version` checks remain
//! completely backwards compatible.

#[cfg(all(test, loom))]
use loom::sync::atomic::{AtomicU64, Ordering};
#[cfg(not(all(test, loom)))]
use std::sync::atomic::{AtomicU64, Ordering};

use irontomb_core::pr::{
    CiCheckRun, CiStatus, DiffHunk, DiffLine, InlineReviewComment, MergeGateDecision,
    MergeQueueEntry, MergeQueueStatus, PrState, PullRequest, ReviewVerdict, UntrustedText,
    evaluate_merge_gate, sanitize_https_url, validate_diff_path,
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::Store;

fn db_error(error: rusqlite::Error) -> String {
    format!("Irontomb database: {error}")
}

/// Ensures additive PR/review/CI/merge-queue tables exist in SQLite without
/// changing `irontomb-backup::SCHEMA`.
pub fn ensure_pr_tables(connection: &Connection) -> Result<(), String> {
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS pull_requests (
                id INTEGER PRIMARY KEY,
                number INTEGER NOT NULL UNIQUE,
                state TEXT NOT NULL,
                title_json TEXT NOT NULL,
                body_json TEXT NOT NULL,
                author TEXT NOT NULL,
                head_ref TEXT NOT NULL,
                head_oid TEXT NOT NULL,
                base_ref TEXT NOT NULL,
                work_item_refs_json TEXT NOT NULL,
                revision INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS diff_hunks (
                id INTEGER PRIMARY KEY,
                pull_request_id INTEGER NOT NULL REFERENCES pull_requests(id),
                path TEXT NOT NULL,
                old_start INTEGER NOT NULL,
                old_count INTEGER NOT NULL,
                new_start INTEGER NOT NULL,
                new_count INTEGER NOT NULL,
                lines_json TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS inline_review_comments (
                id INTEGER PRIMARY KEY,
                pull_request_id INTEGER NOT NULL REFERENCES pull_requests(id),
                hunk_id INTEGER NOT NULL REFERENCES diff_hunks(id),
                line_number INTEGER NOT NULL,
                author TEXT NOT NULL,
                body_json TEXT NOT NULL,
                verdict TEXT NOT NULL,
                resolved INTEGER NOT NULL,
                created_at_secs INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS ci_check_runs (
                id INTEGER PRIMARY KEY,
                pull_request_id INTEGER NOT NULL REFERENCES pull_requests(id),
                commit_oid TEXT NOT NULL,
                name TEXT NOT NULL,
                status TEXT NOT NULL,
                summary_json TEXT NOT NULL,
                details_url TEXT
             );
             CREATE TABLE IF NOT EXISTS merge_queue_entries (
                id INTEGER PRIMARY KEY,
                pull_request_id INTEGER NOT NULL REFERENCES pull_requests(id),
                position INTEGER NOT NULL,
                status TEXT NOT NULL,
                head_oid TEXT NOT NULL,
                queued_at_secs INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_pull_requests_state_num
                ON pull_requests(state, number);
             CREATE INDEX IF NOT EXISTS idx_diff_hunks_pr_path_id
                ON diff_hunks(pull_request_id, path, id);
             CREATE INDEX IF NOT EXISTS idx_inline_comments_pr_created_id
                ON inline_review_comments(pull_request_id, created_at_secs, id);
             CREATE INDEX IF NOT EXISTS idx_ci_check_runs_pr_name_id
                ON ci_check_runs(pull_request_id, name, id);
             CREATE INDEX IF NOT EXISTS idx_merge_queue_pos_id
                ON merge_queue_entries(position, id);
             CREATE INDEX IF NOT EXISTS idx_merge_queue_pr_id
                ON merge_queue_entries(pull_request_id);",
        )
        .map_err(db_error)
}

/// Lock-free monotonic epoch fence coordinating concurrent PR head updates and
/// merge-gate evaluations.
pub struct AtomicMergeGateFence {
    epoch: AtomicU64,
}

impl AtomicMergeGateFence {
    /// Initializes the fence at epoch `0`.
    #[cfg(not(all(test, loom)))]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            epoch: AtomicU64::new(0),
        }
    }

    /// Initializes the fence at epoch `0`.
    #[cfg(all(test, loom))]
    #[must_use]
    pub fn new() -> Self {
        Self {
            epoch: AtomicU64::new(0),
        }
    }

    /// Reads the current revision epoch with `Acquire`.
    #[must_use]
    pub fn current(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    /// Advances the epoch monotonically on head push, returning the new epoch.
    pub fn advance(&self) -> u64 {
        self.epoch.fetch_add(1, Ordering::AcqRel).saturating_add(1)
    }

    /// Confirms the gate evaluation saw an unmodified revision epoch.
    #[must_use]
    pub fn commit_if_fresh(&self, observed: u64) -> bool {
        self.epoch
            .compare_exchange(
                observed,
                observed.saturating_add(1),
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }
}

impl Default for AtomicMergeGateFence {
    fn default() -> Self {
        Self::new()
    }
}

fn encode_text(text: &UntrustedText) -> Result<String, String> {
    serde_json::to_string(text).map_err(|e| e.to_string())
}

fn decode_text(raw: &str) -> Result<UntrustedText, String> {
    serde_json::from_str(raw).map_err(|e| format!("Invalid stored UntrustedText: {e}"))
}

fn decode_pr_row(row: &rusqlite::Row<'_>) -> Result<PullRequest, String> {
    let state_raw: String = row.get(2).map_err(db_error)?;
    let title_json: String = row.get(3).map_err(db_error)?;
    let body_json: String = row.get(4).map_err(db_error)?;
    let refs_json: String = row.get(9).map_err(db_error)?;
    Ok(PullRequest {
        id: row.get::<_, i64>(0).map_err(db_error)? as u64,
        number: row.get::<_, i64>(1).map_err(db_error)? as u64,
        state: PrState::parse(&state_raw)?,
        title: decode_text(&title_json)?,
        body: decode_text(&body_json)?,
        author: row.get(5).map_err(db_error)?,
        head_ref: row.get(6).map_err(db_error)?,
        head_oid: row.get(7).map_err(db_error)?,
        base_ref: row.get(8).map_err(db_error)?,
        work_item_refs: serde_json::from_str(&refs_json).map_err(|e| e.to_string())?,
        revision: row.get::<_, i64>(10).map_err(db_error)? as u64,
    })
}

impl Store {
    /// Inserts or updates a [`PullRequest`], rejecting zero IDs or blank titles.
    pub fn upsert_pull_request(&mut self, pr: &PullRequest) -> Result<(), String> {
        if pr.id == 0 || pr.number == 0 {
            return Err("Pull request id and number must be positive".into());
        }
        if pr.title.display_only().trim().is_empty() {
            return Err("Pull request title cannot be blank".into());
        }
        self.db
            .execute(
                "INSERT INTO pull_requests
                    (id, number, state, title_json, body_json, author, head_ref, head_oid, base_ref, work_item_refs_json, revision)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(id) DO UPDATE SET
                    number = excluded.number,
                    state = excluded.state,
                    title_json = excluded.title_json,
                    body_json = excluded.body_json,
                    author = excluded.author,
                    head_ref = excluded.head_ref,
                    head_oid = excluded.head_oid,
                    base_ref = excluded.base_ref,
                    work_item_refs_json = excluded.work_item_refs_json,
                    revision = excluded.revision",
                params![
                    pr.id as i64,
                    pr.number as i64,
                    pr.state.as_str(),
                    encode_text(&pr.title)?,
                    encode_text(&pr.body)?,
                    pr.author,
                    pr.head_ref,
                    pr.head_oid,
                    pr.base_ref,
                    serde_json::to_string(&pr.work_item_refs).map_err(|e| e.to_string())?,
                    pr.revision as i64,
                ],
            )
            .map_err(db_error)?;
        Ok(())
    }

    /// Loads one pull request by primary key.
    pub fn get_pull_request(&self, id: u64) -> Result<Option<PullRequest>, String> {
        let mut stmt = self
            .db
            .prepare_cached(
                "SELECT id, number, state, title_json, body_json, author, head_ref, head_oid, base_ref, work_item_refs_json, revision
                 FROM pull_requests WHERE id = ?1",
            )
            .map_err(db_error)?;
        let raw = stmt
            .query_row([id as i64], |row| Ok(decode_pr_row(row)))
            .optional()
            .map_err(db_error)?;
        raw.transpose()
    }

    /// Lists pull requests ordered by number, optionally filtered by state.
    pub fn list_pull_requests(&self, state: Option<PrState>) -> Result<Vec<PullRequest>, String> {
        let mut out = Vec::new();
        if let Some(st) = state {
            let mut stmt = self
                .db
                .prepare(
                    "SELECT id, number, state, title_json, body_json, author, head_ref, head_oid, base_ref, work_item_refs_json, revision
                     FROM pull_requests WHERE state = ?1 ORDER BY number",
                )
                .map_err(db_error)?;
            let rows = stmt
                .query_map([st.as_str()], |row| Ok(decode_pr_row(row)))
                .map_err(db_error)?;
            for row in rows {
                out.push(row.map_err(db_error)??);
            }
        } else {
            let mut stmt = self
                .db
                .prepare(
                    "SELECT id, number, state, title_json, body_json, author, head_ref, head_oid, base_ref, work_item_refs_json, revision
                     FROM pull_requests ORDER BY number",
                )
                .map_err(db_error)?;
            let rows = stmt
                .query_map([], |row| Ok(decode_pr_row(row)))
                .map_err(db_error)?;
            for row in rows {
                out.push(row.map_err(db_error)??);
            }
        }
        Ok(out)
    }

    /// Inserts or updates a [`DiffHunk`] after validating its relative path.
    pub fn upsert_diff_hunk(&mut self, hunk: &DiffHunk) -> Result<(), String> {
        if hunk.id == 0 || hunk.pull_request_id == 0 {
            return Err("Diff hunk ids must be positive".into());
        }
        validate_diff_path(&hunk.path)?;
        let lines_json = serde_json::to_string(&hunk.lines).map_err(|e| e.to_string())?;
        self.db
            .execute(
                "INSERT INTO diff_hunks
                    (id, pull_request_id, path, old_start, old_count, new_start, new_count, lines_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET
                    pull_request_id = excluded.pull_request_id,
                    path = excluded.path,
                    old_start = excluded.old_start,
                    old_count = excluded.old_count,
                    new_start = excluded.new_start,
                    new_count = excluded.new_count,
                    lines_json = excluded.lines_json",
                params![
                    hunk.id as i64,
                    hunk.pull_request_id as i64,
                    hunk.path,
                    hunk.old_start,
                    hunk.old_count,
                    hunk.new_start,
                    hunk.new_count,
                    lines_json,
                ],
            )
            .map_err(db_error)?;
        Ok(())
    }

    /// Lists diff hunks for a pull request ordered by path and ID.
    pub fn list_diff_hunks(&self, pull_request_id: u64) -> Result<Vec<DiffHunk>, String> {
        let mut stmt = self
            .db
            .prepare_cached(
                "SELECT id, pull_request_id, path, old_start, old_count, new_start, new_count, lines_json
                 FROM diff_hunks WHERE pull_request_id = ?1 ORDER BY path, id",
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map([pull_request_id as i64], |row| {
                let lines_json: String = row.get(7)?;
                let lines: Vec<DiffLine> = serde_json::from_str(&lines_json).map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        7,
                        rusqlite::types::Type::Text,
                        Box::new(e),
                    )
                })?;
                Ok(DiffHunk {
                    id: row.get::<_, i64>(0)? as u64,
                    pull_request_id: row.get::<_, i64>(1)? as u64,
                    path: row.get(2)?,
                    old_start: row.get(3)?,
                    old_count: row.get(4)?,
                    new_start: row.get(5)?,
                    new_count: row.get(6)?,
                    lines,
                })
            })
            .map_err(db_error)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(db_error)?);
        }
        Ok(out)
    }

    /// Appends an [`InlineReviewComment`] linked to a diff hunk.
    pub fn add_inline_review_comment(
        &mut self,
        comment: &InlineReviewComment,
    ) -> Result<(), String> {
        if comment.id == 0 || comment.pull_request_id == 0 || comment.hunk_id == 0 {
            return Err("Review comment ids must be positive".into());
        }
        if comment.body.display_only().trim().is_empty() {
            return Err("Review comment body cannot be blank".into());
        }
        let hunk_pr_id: Option<i64> = self
            .db
            .query_row(
                "SELECT pull_request_id FROM diff_hunks WHERE id = ?1",
                [comment.hunk_id as i64],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error)?;
        if hunk_pr_id != Some(comment.pull_request_id as i64) {
            return Err("Review comment hunk does not belong to pull request".into());
        }
        self.db
            .execute(
                "INSERT INTO inline_review_comments
                    (id, pull_request_id, hunk_id, line_number, author, body_json, verdict, resolved, created_at_secs)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    comment.id as i64,
                    comment.pull_request_id as i64,
                    comment.hunk_id as i64,
                    comment.line_number,
                    comment.author,
                    encode_text(&comment.body)?,
                    comment.verdict.as_str(),
                    i64::from(comment.resolved),
                    comment.created_at_secs as i64,
                ],
            )
            .map_err(db_error)?;
        Ok(())
    }

    /// Marks an inline review comment resolved or unresolved.
    pub fn resolve_inline_review_comment(
        &mut self,
        comment_id: u64,
        resolved: bool,
    ) -> Result<(), String> {
        let updated = self
            .db
            .execute(
                "UPDATE inline_review_comments SET resolved = ?2 WHERE id = ?1",
                params![comment_id as i64, i64::from(resolved)],
            )
            .map_err(db_error)?;
        if updated == 0 {
            return Err(format!("Review comment {comment_id} not found"));
        }
        Ok(())
    }

    /// Lists inline review comments for a pull request ordered chronologically.
    pub fn list_inline_review_comments(
        &self,
        pull_request_id: u64,
    ) -> Result<Vec<InlineReviewComment>, String> {
        let mut stmt = self
            .db
            .prepare_cached(
                "SELECT id, pull_request_id, hunk_id, line_number, author, body_json, verdict, resolved, created_at_secs
                 FROM inline_review_comments WHERE pull_request_id = ?1 ORDER BY created_at_secs, id",
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map([pull_request_id as i64], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, u32>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, i64>(7)?,
                    row.get::<_, i64>(8)?,
                ))
            })
            .map_err(db_error)?;
        let mut out = Vec::new();
        for row in rows {
            let (id, pr_id, hunk_id, line_number, author, body_json, verdict, resolved, ts) =
                row.map_err(db_error)?;
            out.push(InlineReviewComment {
                id: id as u64,
                pull_request_id: pr_id as u64,
                hunk_id: hunk_id as u64,
                line_number,
                author,
                body: decode_text(&body_json)?,
                verdict: ReviewVerdict::parse(&verdict)?,
                resolved: resolved != 0,
                created_at_secs: ts as u64,
            });
        }
        Ok(out)
    }

    /// Inserts or updates a [`CiCheckRun`], restricting `details_url` to HTTPS.
    pub fn upsert_ci_check_run(&mut self, check: &CiCheckRun) -> Result<(), String> {
        if check.id == 0 || check.pull_request_id == 0 {
            return Err("Check run ids must be positive".into());
        }
        let safe_url = sanitize_https_url(check.details_url.as_deref());
        self.db
            .execute(
                "INSERT INTO ci_check_runs
                    (id, pull_request_id, commit_oid, name, status, summary_json, details_url)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(id) DO UPDATE SET
                    commit_oid = excluded.commit_oid,
                    name = excluded.name,
                    status = excluded.status,
                    summary_json = excluded.summary_json,
                    details_url = excluded.details_url",
                params![
                    check.id as i64,
                    check.pull_request_id as i64,
                    check.commit_oid,
                    check.name,
                    check.status.as_str(),
                    encode_text(&check.summary)?,
                    safe_url,
                ],
            )
            .map_err(db_error)?;
        Ok(())
    }

    /// Lists CI check runs attached to a pull request ordered by name.
    pub fn list_ci_check_runs(&self, pull_request_id: u64) -> Result<Vec<CiCheckRun>, String> {
        let mut stmt = self
            .db
            .prepare_cached(
                "SELECT id, pull_request_id, commit_oid, name, status, summary_json, details_url
                 FROM ci_check_runs WHERE pull_request_id = ?1 ORDER BY name, id",
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map([pull_request_id as i64], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, Option<String>>(6)?,
                ))
            })
            .map_err(db_error)?;
        let mut out = Vec::new();
        for row in rows {
            let (id, pr_id, commit_oid, name, status, summary_json, details_url) =
                row.map_err(db_error)?;
            out.push(CiCheckRun {
                id: id as u64,
                pull_request_id: pr_id as u64,
                commit_oid,
                name,
                status: CiStatus::parse(&status)?,
                summary: decode_text(&summary_json)?,
                details_url,
            });
        }
        Ok(out)
    }

    /// Inserts or updates a [`MergeQueueEntry`].
    pub fn enqueue_merge_queue_entry(&mut self, entry: &MergeQueueEntry) -> Result<(), String> {
        if entry.id == 0 || entry.pull_request_id == 0 {
            return Err("Merge queue entry ids must be positive".into());
        }
        self.db
            .execute(
                "INSERT INTO merge_queue_entries
                    (id, pull_request_id, position, status, head_oid, queued_at_secs)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(id) DO UPDATE SET
                    position = excluded.position,
                    status = excluded.status,
                    head_oid = excluded.head_oid,
                    queued_at_secs = excluded.queued_at_secs",
                params![
                    entry.id as i64,
                    entry.pull_request_id as i64,
                    entry.position,
                    entry.status.as_str(),
                    entry.head_oid,
                    entry.queued_at_secs as i64,
                ],
            )
            .map_err(db_error)?;
        Ok(())
    }

    /// Lists merge queue entries in FIFO position order.
    pub fn list_merge_queue(&self) -> Result<Vec<MergeQueueEntry>, String> {
        let mut stmt = self
            .db
            .prepare_cached(
                "SELECT id, pull_request_id, position, status, head_oid, queued_at_secs
                 FROM merge_queue_entries ORDER BY position, id",
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, u32>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            })
            .map_err(db_error)?;
        let mut out = Vec::new();
        for row in rows {
            let (id, pr_id, position, status, head_oid, ts) = row.map_err(db_error)?;
            out.push(MergeQueueEntry {
                id: id as u64,
                pull_request_id: pr_id as u64,
                position,
                status: MergeQueueStatus::parse(&status)?,
                head_oid,
                queued_at_secs: ts as u64,
            });
        }
        Ok(out)
    }

    /// Evaluates the fail-closed merge gate for a stored pull request.
    pub fn evaluate_pr_merge_gate(
        &self,
        pull_request_id: u64,
        actor_is_owner: bool,
        expected_head_oid: &str,
    ) -> Result<MergeGateDecision, String> {
        let pr = self
            .get_pull_request(pull_request_id)?
            .ok_or_else(|| format!("Pull request {pull_request_id} not found"))?;
        let comments = self.list_inline_review_comments(pull_request_id)?;
        let checks = self.list_ci_check_runs(pull_request_id)?;
        Ok(evaluate_merge_gate(
            &pr,
            &comments,
            &checks,
            actor_is_owner,
            expected_head_oid,
        ))
    }
}

#[cfg(all(test, not(loom)))]
mod tests {
    use super::*;
    use irontomb_core::pr::DiffLineKind;

    #[test]
    fn roundtrips_pr_diff_review_checks_and_merge_queue() {
        let mut store = Store::open(":memory:").unwrap();
        let pr = PullRequest {
            id: 1,
            number: 101,
            state: PrState::Open,
            title: UntrustedText::from_external("Wire PR review"),
            body: UntrustedText::from_external("Synthetic description"),
            author: "dev".into(),
            head_ref: "refs/heads/pr-101".into(),
            head_oid: "abcdef0123456789".into(),
            base_ref: "refs/heads/main".into(),
            work_item_refs: vec!["DAB-1015".into()],
            revision: 1,
        };
        store.upsert_pull_request(&pr).unwrap();
        assert_eq!(
            store.list_pull_requests(Some(PrState::Open)).unwrap().len(),
            1
        );

        let hunk = DiffHunk {
            id: 10,
            pull_request_id: 1,
            path: "crates/core/src/pr.rs".into(),
            old_start: 1,
            old_count: 1,
            new_start: 1,
            new_count: 1,
            lines: vec![DiffLine {
                old_line: Some(1),
                new_line: Some(1),
                kind: DiffLineKind::Context,
                content: UntrustedText::from_external("pub mod pr;"),
            }],
        };
        store.upsert_diff_hunk(&hunk).unwrap();
        assert_eq!(store.list_diff_hunks(1).unwrap().len(), 1);

        let comment = InlineReviewComment {
            id: 20,
            pull_request_id: 1,
            hunk_id: 10,
            line_number: 1,
            author: "owner".into(),
            body: UntrustedText::from_canonical_owner("approved"),
            verdict: ReviewVerdict::Approved,
            resolved: false,
            created_at_secs: 5,
        };
        store.add_inline_review_comment(&comment).unwrap();
        store
            .upsert_ci_check_run(&CiCheckRun {
                id: 30,
                pull_request_id: 1,
                commit_oid: pr.head_oid.clone(),
                name: "verus".into(),
                status: CiStatus::Success,
                summary: UntrustedText::from_bot("5 verified"),
                details_url: Some("javascript:alert(1)".into()),
            })
            .unwrap();
        assert_eq!(store.list_ci_check_runs(1).unwrap()[0].details_url, None);

        // Unresolved comment still blocks merge.
        assert!(matches!(
            store.evaluate_pr_merge_gate(1, true, &pr.head_oid).unwrap(),
            MergeGateDecision::Blocked(_)
        ));
        store.resolve_inline_review_comment(20, true).unwrap();
        assert_eq!(
            store.evaluate_pr_merge_gate(1, true, &pr.head_oid).unwrap(),
            MergeGateDecision::Allowed
        );

        store
            .enqueue_merge_queue_entry(&MergeQueueEntry {
                id: 40,
                pull_request_id: 1,
                position: 1,
                status: MergeQueueStatus::Ready,
                head_oid: pr.head_oid.clone(),
                queued_at_secs: 6,
            })
            .unwrap();
        assert_eq!(store.list_merge_queue().unwrap().len(), 1);

        // Comment on PR #2 must not attach to a diff hunk belonging to PR #1.
        let mut pr2 = pr.clone();
        pr2.id = 2;
        pr2.number = 102;
        store.upsert_pull_request(&pr2).unwrap();
        let cross_comment = InlineReviewComment {
            id: 99,
            pull_request_id: 2,
            hunk_id: 10,
            line_number: 1,
            author: "reviewer".into(),
            body: UntrustedText::from_external("cross-pr note"),
            verdict: ReviewVerdict::Comment,
            resolved: false,
            created_at_secs: 7,
        };
        assert!(store.add_inline_review_comment(&cross_comment).is_err());
    }
}

#[cfg(all(test, loom))]
mod loom_tests {
    use loom::sync::Arc;
    use loom::thread;

    use super::AtomicMergeGateFence;

    #[test]
    fn loom_stale_head_advance_rejects_merge_commit() {
        loom::model(|| {
            let fence = Arc::new(AtomicMergeGateFence::new());
            let observed = fence.current();

            let f_push = Arc::clone(&fence);
            let t_push = thread::spawn(move || f_push.advance());

            let f_merge = Arc::clone(&fence);
            let t_merge = thread::spawn(move || f_merge.commit_if_fresh(observed));

            let push_epoch = t_push.join().unwrap();
            let merged = t_merge.join().unwrap();
            assert!(push_epoch >= 1);
            assert!(fence.current() >= 1);
            if merged {
                assert!(push_epoch >= 2 || fence.current() >= 2);
            }
        });
    }
}
