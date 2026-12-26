//! Shared canonical entities for full idempotent Linear-to-IronTomb migration
//! of projects `P-DAB-14`..`P-DAB-27` (`DAB-1021`, `DAB-1012`).
//!
//! Pure, I/O-free, and strictly `#![forbid(unsafe_code)]`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::continuation::AiContinuationPrompt;
use crate::pr::UntrustedText;

/// Minimum project suffix in the target migration range (`P-DAB-14`).
pub const PROJECT_RANGE_MIN: u16 = 14;
/// Maximum project suffix in the target migration range (`P-DAB-27`).
pub const PROJECT_RANGE_MAX: u16 = 27;
/// Exact count of projects in `P-DAB-14`..=`P-DAB-27`.
pub const PROJECT_KEY_COUNT: usize = (PROJECT_RANGE_MAX - PROJECT_RANGE_MIN + 1) as usize;

/// Checks whether `key` falls strictly inside `P-DAB-14`..=`P-DAB-27`.
#[must_use]
pub fn is_target_project_key(key: &str) -> bool {
    let Some(suffix) = key.strip_prefix("P-DAB-") else {
        return false;
    };
    if suffix.len() != 2 || !suffix.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    suffix
        .parse::<u16>()
        .is_ok_and(|n| (PROJECT_RANGE_MIN..=PROJECT_RANGE_MAX).contains(&n))
}

/// Pure scalar project-range predicate matching the Verus proof.
#[must_use]
pub const fn is_project_number_in_range(num: u16) -> bool {
    num >= PROJECT_RANGE_MIN && num <= PROJECT_RANGE_MAX
}

/// Imported Linear project metadata.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinearProject {
    /// Stable external UUID or opaque ID.
    pub external_id: String,
    /// Project key (for example `"P-DAB-14"`).
    pub key: String,
    /// Display name (isolated as untrusted text).
    pub name: UntrustedText,
    /// Description (isolated as untrusted text).
    pub description: UntrustedText,
    /// Sync timestamp (Unix epoch seconds).
    pub synced_at_secs: u64,
}

/// Imported Linear project milestone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinearMilestone {
    /// Stable external ID.
    pub external_id: String,
    /// Owning project key.
    pub project_key: String,
    /// Milestone name (isolated as untrusted text).
    pub name: UntrustedText,
    /// Optional ISO-8601 target date string.
    pub target_date: Option<String>,
    /// Deterministic display order.
    pub sort_order: u32,
}

/// Imported Linear label.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinearLabel {
    /// Stable external ID.
    pub external_id: String,
    /// Label name.
    pub name: String,
    /// RGB hex color string (for example `"#0052cc"`).
    pub color: String,
}

/// Imported Linear issue or sub-issue with optional extracted continuation prompt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinearIssue {
    /// Stable external ID.
    pub external_id: String,
    /// Human ticket key (for example `"DAB-1021"`).
    pub identifier: String,
    /// Owning project key.
    pub project_key: String,
    /// Optional milestone external ID.
    pub milestone_external_id: Option<String>,
    /// Optional parent issue external ID (for sub-issues).
    pub parent_external_id: Option<String>,
    /// Issue title (isolated as untrusted text).
    pub title: UntrustedText,
    /// Issue markdown description (isolated as untrusted text).
    pub description: UntrustedText,
    /// Structured continuation prompt extracted from `description`.
    pub ai_continuation_prompt: Option<AiContinuationPrompt>,
    /// Workflow state label.
    pub status: String,
    /// Numeric priority (`0` = none .. `4` = low).
    pub priority: u8,
    /// Attached label names.
    pub labels: Vec<String>,
    /// Last updated ISO-8601 timestamp string.
    pub updated_at: String,
}

/// Imported Linear comment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinearComment {
    /// Stable external ID.
    pub external_id: String,
    /// Owning issue external ID.
    pub issue_external_id: String,
    /// Comment author identifier.
    pub author: String,
    /// Comment body (isolated as untrusted text).
    pub body: UntrustedText,
    /// Creation ISO-8601 timestamp string.
    pub created_at: String,
}

/// Relation kind between two imported Linear issues.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinearRelationKind {
    /// `from` blocks `to`.
    Blocks,
    /// `from` is blocked by `to`.
    BlockedBy,
    /// Symmetric relationship.
    Related,
    /// `from` duplicates `to`.
    Duplicate,
}

impl LinearRelationKind {
    /// Stable SQL label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Blocks => "blocks",
            Self::BlockedBy => "blocked_by",
            Self::Related => "related",
            Self::Duplicate => "duplicate",
        }
    }

    /// Parses a stored SQL/JSON label.
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "blocks" => Ok(Self::Blocks),
            "blocked_by" => Ok(Self::BlockedBy),
            "related" => Ok(Self::Related),
            "duplicate" => Ok(Self::Duplicate),
            _ => Err(format!("Unknown relation kind: {raw}")),
        }
    }
}

/// Imported directional issue relation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinearRelation {
    /// Stable external ID.
    pub external_id: String,
    /// Source issue external ID.
    pub from_issue_external_id: String,
    /// Target issue external ID.
    pub to_issue_external_id: String,
    /// Relation classification.
    pub kind: LinearRelationKind,
}

/// Validated, self-contained Linear migration bundle ready for idempotent import.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinearMigrationBundle {
    /// Projects (`P-DAB-14`..`P-DAB-27`).
    pub projects: Vec<LinearProject>,
    /// Milestones across those projects.
    pub milestones: Vec<LinearMilestone>,
    /// Labels referenced by issues.
    pub labels: Vec<LinearLabel>,
    /// Issues and sub-issues.
    pub issues: Vec<LinearIssue>,
    /// Comments attached to issues.
    pub comments: Vec<LinearComment>,
    /// Issue-to-issue relations.
    pub relations: Vec<LinearRelation>,
}

/// Counts observed after an idempotent migration import.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationSummary {
    /// Total projects stored after import.
    pub projects: usize,
    /// Total milestones stored after import.
    pub milestones: usize,
    /// Total labels stored after import.
    pub labels: usize,
    /// Total issues (including sub-issues) stored after import.
    pub issues: usize,
    /// Total sub-issues (`parent_external_id.is_some()`) stored after import.
    pub sub_issues: usize,
    /// Total issues carrying an extracted `ai_continuation_prompt`.
    pub prompts_extracted: usize,
    /// Total comments stored after import.
    pub comments: usize,
    /// Total relations stored after import.
    pub relations: usize,
}

impl LinearMigrationBundle {
    /// Validates uniqueness, non-canonical imported provenance, referential
    /// integrity, and optional strict `P-DAB-14`..=`P-DAB-27` project scoping.
    pub fn validate(&self, strict_project_scope: bool) -> Result<(), String> {
        let mut project_keys = BTreeSet::new();
        let mut project_ids = BTreeSet::new();
        for p in &self.projects {
            if p.external_id.trim().is_empty() || p.key.trim().is_empty() {
                return Err("Project external_id and key must be non-empty".into());
            }
            if strict_project_scope && !is_target_project_key(&p.key) {
                return Err(format!("Project key out of P-DAB-14..27 scope: {}", p.key));
            }
            if p.name.origin().is_canonical_owner() || p.description.origin().is_canonical_owner() {
                return Err("Imported project text cannot be CanonicalOwner".into());
            }
            if !project_ids.insert(&p.external_id) || !project_keys.insert(&p.key) {
                return Err(format!("Duplicate project: {}", p.key));
            }
        }

        let mut milestone_ids = BTreeSet::new();
        for m in &self.milestones {
            if m.external_id.trim().is_empty() || !project_keys.contains(&m.project_key) {
                return Err(format!(
                    "Milestone {} references unknown project {}",
                    m.external_id, m.project_key
                ));
            }
            if m.name.origin().is_canonical_owner() {
                return Err("Imported milestone text cannot be CanonicalOwner".into());
            }
            if !milestone_ids.insert(&m.external_id) {
                return Err(format!(
                    "Duplicate milestone external_id: {}",
                    m.external_id
                ));
            }
        }

        let mut label_ids = BTreeSet::new();
        for l in &self.labels {
            if l.external_id.trim().is_empty() || l.name.trim().is_empty() {
                return Err("Label external_id and name must be non-empty".into());
            }
            if !label_ids.insert(&l.external_id) {
                return Err(format!("Duplicate label external_id: {}", l.external_id));
            }
        }

        let mut issue_ids = BTreeSet::new();
        let mut issue_identifiers = BTreeSet::new();
        for i in &self.issues {
            if i.external_id.trim().is_empty() || i.identifier.trim().is_empty() {
                return Err("Issue external_id and identifier must be non-empty".into());
            }
            if !project_keys.contains(&i.project_key) {
                return Err(format!(
                    "Issue {} references unknown project {}",
                    i.identifier, i.project_key
                ));
            }
            if let Some(mid) = &i.milestone_external_id
                && !milestone_ids.contains(mid)
            {
                return Err(format!(
                    "Issue {} references unknown milestone {mid}",
                    i.identifier
                ));
            }
            if i.title.origin().is_canonical_owner() || i.description.origin().is_canonical_owner()
            {
                return Err("Imported issue text cannot be CanonicalOwner".into());
            }
            if let Some(prompt) = &i.ai_continuation_prompt
                && prompt.body.origin().is_canonical_owner()
            {
                return Err("Imported continuation prompt cannot be CanonicalOwner".into());
            }
            if !issue_ids.insert(&i.external_id) || !issue_identifiers.insert(&i.identifier) {
                return Err(format!("Duplicate issue: {}", i.identifier));
            }
        }

        for i in &self.issues {
            if let Some(parent) = &i.parent_external_id {
                if parent == &i.external_id {
                    return Err(format!("Issue {} cannot be its own parent", i.identifier));
                }
                if !issue_ids.contains(parent) {
                    return Err(format!(
                        "Sub-issue {} references unknown parent {parent}",
                        i.identifier
                    ));
                }
            }
        }

        let mut comment_ids = BTreeSet::new();
        for c in &self.comments {
            if c.external_id.trim().is_empty() || !issue_ids.contains(&c.issue_external_id) {
                return Err(format!(
                    "Comment {} references unknown issue {}",
                    c.external_id, c.issue_external_id
                ));
            }
            if c.body.origin().is_canonical_owner() {
                return Err("Imported comment text cannot be CanonicalOwner".into());
            }
            if !comment_ids.insert(&c.external_id) {
                return Err(format!("Duplicate comment external_id: {}", c.external_id));
            }
        }

        let mut relation_ids = BTreeSet::new();
        for r in &self.relations {
            if r.external_id.trim().is_empty() {
                return Err("Relation external_id must be non-empty".into());
            }
            if r.from_issue_external_id == r.to_issue_external_id {
                return Err(format!("Self-relation rejected: {}", r.external_id));
            }
            if !issue_ids.contains(&r.from_issue_external_id)
                || !issue_ids.contains(&r.to_issue_external_id)
            {
                return Err(format!(
                    "Relation {} references unknown issue",
                    r.external_id
                ));
            }
            if !relation_ids.insert(&r.external_id) {
                return Err(format!("Duplicate relation external_id: {}", r.external_id));
            }
        }

        Ok(())
    }
}

#[cfg(all(test, not(loom)))]
mod tests {
    use super::*;

    #[test]
    fn validates_exact_project_range_p_dab_14_to_27() {
        assert_eq!(PROJECT_KEY_COUNT, 14);
        assert!(is_target_project_key("P-DAB-14"));
        assert!(is_target_project_key("P-DAB-27"));
        assert!(!is_target_project_key("P-DAB-13"));
        assert!(!is_target_project_key("P-DAB-28"));
        assert!(!is_target_project_key("DAB-14"));
    }
}
