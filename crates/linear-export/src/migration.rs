//! Full idempotent importer for projects `P-DAB-14`..`P-DAB-27` (milestones,
//! issues, sub-issues, comments, labels, relations, and extracted
//! `ai_continuation_prompt` blocks).
//!
//! Strictly wraps every imported text field in
//! [`irontomb_core::pr::UntrustedText::from_external`].

use irontomb_core::continuation::parse_continuation_prompt;
use irontomb_core::migration::{
    LinearComment, LinearIssue, LinearLabel, LinearMigrationBundle, LinearMilestone, LinearProject,
    LinearRelation, LinearRelationKind, MigrationSummary,
};
use irontomb_core::pr::{TextOrigin, UntrustedText};
use irontomb_store::Store;
use serde::Deserialize;

/// Exact ordered list of the 14 target Linear project keys.
pub const TARGET_PROJECT_KEYS: [&str; 14] = [
    "P-DAB-14", "P-DAB-15", "P-DAB-16", "P-DAB-17", "P-DAB-18", "P-DAB-19", "P-DAB-20", "P-DAB-21",
    "P-DAB-22", "P-DAB-23", "P-DAB-24", "P-DAB-25", "P-DAB-26", "P-DAB-27",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProject {
    external_id: String,
    key: String,
    name: String,
    #[serde(default)]
    description: String,
    synced_at_secs: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMilestone {
    external_id: String,
    project_key: String,
    name: String,
    target_date: Option<String>,
    sort_order: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLabel {
    external_id: String,
    name: String,
    color: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawIssue {
    external_id: String,
    identifier: String,
    project_key: String,
    milestone_external_id: Option<String>,
    parent_external_id: Option<String>,
    title: String,
    #[serde(default)]
    description: String,
    status: String,
    priority: u8,
    #[serde(default)]
    labels: Vec<String>,
    updated_at: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawComment {
    external_id: String,
    issue_external_id: String,
    author: String,
    body: String,
    created_at: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRelation {
    external_id: String,
    from_issue_external_id: String,
    to_issue_external_id: String,
    kind: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBundle {
    projects: Vec<RawProject>,
    #[serde(default)]
    milestones: Vec<RawMilestone>,
    #[serde(default)]
    labels: Vec<RawLabel>,
    #[serde(default)]
    issues: Vec<RawIssue>,
    #[serde(default)]
    comments: Vec<RawComment>,
    #[serde(default)]
    relations: Vec<RawRelation>,
}

/// Parses an anonymized/exported Linear migration JSON payload into a
/// validated [`LinearMigrationBundle`], wrapping all imported text strictly as
/// [`UntrustedText::from_external`] and extracting typed
/// `ai_continuation_prompt` blocks from issue descriptions.
pub fn parse_linear_migration_json(raw: &str) -> Result<LinearMigrationBundle, String> {
    let parsed: RawBundle = serde_json::from_str(raw).map_err(|e| format!("Invalid JSON: {e}"))?;

    let projects = parsed
        .projects
        .into_iter()
        .map(|p| LinearProject {
            external_id: p.external_id,
            key: p.key,
            name: UntrustedText::from_external(p.name),
            description: UntrustedText::from_external(p.description),
            synced_at_secs: p.synced_at_secs,
        })
        .collect();

    let milestones = parsed
        .milestones
        .into_iter()
        .map(|m| LinearMilestone {
            external_id: m.external_id,
            project_key: m.project_key,
            name: UntrustedText::from_external(m.name),
            target_date: m.target_date,
            sort_order: m.sort_order,
        })
        .collect();

    let labels = parsed
        .labels
        .into_iter()
        .map(|l| LinearLabel {
            external_id: l.external_id,
            name: l.name,
            color: l.color,
        })
        .collect();

    let mut issues = Vec::with_capacity(parsed.issues.len());
    for i in parsed.issues {
        let prompt = parse_continuation_prompt(&i.description, TextOrigin::ExternalImported)?;
        issues.push(LinearIssue {
            external_id: i.external_id,
            identifier: i.identifier,
            project_key: i.project_key,
            milestone_external_id: i.milestone_external_id,
            parent_external_id: i.parent_external_id,
            title: UntrustedText::from_external(i.title),
            description: UntrustedText::from_external(i.description),
            ai_continuation_prompt: prompt,
            status: i.status,
            priority: i.priority,
            labels: i.labels,
            updated_at: i.updated_at,
        });
    }

    let comments = parsed
        .comments
        .into_iter()
        .map(|c| LinearComment {
            external_id: c.external_id,
            issue_external_id: c.issue_external_id,
            author: c.author,
            body: UntrustedText::from_external(c.body),
            created_at: c.created_at,
        })
        .collect();

    let mut relations = Vec::with_capacity(parsed.relations.len());
    for r in parsed.relations {
        relations.push(LinearRelation {
            external_id: r.external_id,
            from_issue_external_id: r.from_issue_external_id,
            to_issue_external_id: r.to_issue_external_id,
            kind: LinearRelationKind::parse(&r.kind)?,
        });
    }

    let bundle = LinearMigrationBundle {
        projects,
        milestones,
        labels,
        issues,
        comments,
        relations,
    };
    bundle.validate(true)?;
    Ok(bundle)
}

/// Runs an idempotent full import of `bundle` into the IronTomb SQLite store.
pub fn run_idempotent_import(
    store: &mut Store,
    bundle: &LinearMigrationBundle,
) -> Result<MigrationSummary, String> {
    store.import_linear_bundle(bundle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn imports_all_14_projects_idempotently_and_extracts_prompts() {
        let projects: Vec<_> = TARGET_PROJECT_KEYS
            .iter()
            .enumerate()
            .map(|(idx, key)| {
                json!({
                    "external_id": format!("proj-{idx}"),
                    "key": key,
                    "name": format!("Synthetic project {key}"),
                    "description": "Anonymized test project",
                    "synced_at_secs": 1_700_000_000u64 + idx as u64
                })
            })
            .collect();

        let payload = json!({
            "projects": projects,
            "milestones": [
                {
                    "external_id": "ms-14",
                    "project_key": "P-DAB-14",
                    "name": "M13.7 synthetic milestone",
                    "target_date": "2027-01-01",
                    "sort_order": 1
                }
            ],
            "labels": [
                {
                    "external_id": "lbl-1",
                    "name": "migration",
                    "color": "#0052cc"
                }
            ],
            "issues": [
                {
                    "external_id": "iss-parent",
                    "identifier": "DAB-9001",
                    "project_key": "P-DAB-14",
                    "milestone_external_id": "ms-14",
                    "parent_external_id": null,
                    "title": "Synthetic parent issue",
                    "description": "# Summary\nParent text.\n\n## AI/LLM Continuation Prompt\nLoad synthetic fixture.\n```md\n## Not a split\n```\nVerify idempotency.\n\n## Trailing\nIgnored.\n",
                    "status": "In Progress",
                    "priority": 2,
                    "labels": ["migration"],
                    "updated_at": "2026-12-24T00:00:00Z"
                },
                {
                    "external_id": "iss-child",
                    "identifier": "DAB-9002",
                    "project_key": "P-DAB-27",
                    "milestone_external_id": null,
                    "parent_external_id": "iss-parent",
                    "title": "Synthetic sub-issue",
                    "description": "No continuation prompt here.",
                    "status": "Todo",
                    "priority": 3,
                    "labels": [],
                    "updated_at": "2026-12-24T00:00:00Z"
                }
            ],
            "comments": [
                {
                    "external_id": "cmt-1",
                    "issue_external_id": "iss-parent",
                    "author": "anon-user",
                    "body": "Synthetic comment body",
                    "created_at": "2026-12-24T01:00:00Z"
                }
            ],
            "relations": [
                {
                    "external_id": "rel-1",
                    "from_issue_external_id": "iss-parent",
                    "to_issue_external_id": "iss-child",
                    "kind": "blocks"
                }
            ]
        });

        let raw = serde_json::to_string(&payload).unwrap();
        let bundle = parse_linear_migration_json(&raw).expect("valid bundle");
        assert_eq!(bundle.projects.len(), 14);
        assert!(bundle.issues[0].ai_continuation_prompt.is_some());
        assert_eq!(
            bundle.issues[0]
                .ai_continuation_prompt
                .as_ref()
                .unwrap()
                .body
                .origin(),
            TextOrigin::ExternalImported
        );
        assert!(bundle.issues[1].ai_continuation_prompt.is_none());

        let mut store = Store::open(":memory:").unwrap();
        let first = run_idempotent_import(&mut store, &bundle).expect("first import");
        assert_eq!(
            first,
            MigrationSummary {
                projects: 14,
                milestones: 1,
                labels: 1,
                issues: 2,
                sub_issues: 1,
                prompts_extracted: 1,
                comments: 1,
                relations: 1,
            }
        );

        let second = run_idempotent_import(&mut store, &bundle).expect("second import");
        assert_eq!(second, first);
    }

    #[test]
    fn rejects_out_of_scope_project_key() {
        let payload = json!({
            "projects": [
                {
                    "external_id": "proj-x",
                    "key": "P-DAB-99",
                    "name": "Out of range",
                    "synced_at_secs": 1
                }
            ]
        });
        assert!(parse_linear_migration_json(&payload.to_string()).is_err());
    }
}
