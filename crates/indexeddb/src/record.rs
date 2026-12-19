use crate::error::StoreError;
use irontomb_core::operations::{Action, Command, Id, Item, Role, Workspace};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const SCHEMA_VERSION: u32 = 2;
pub const PREVIOUS_SCHEMA: u32 = 1;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogEntry {
    pub actor: Id,
    pub command: Command,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceRecord {
    pub schema: u32,
    pub workspace: Id,
    pub owner: Id,
    pub revision: u64,
    pub log: Vec<LogEntry>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyMember {
    user: Id,
    role: Role,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyItem {
    id: Id,
    author: Id,
    title: String,
    description: String,
    state: Id,
    rank: i64,
    comments: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyProject {
    id: Id,
    states: Vec<Id>,
    items: Vec<LegacyItem>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyRecord {
    schema: u32,
    workspace: Id,
    owner: Id,
    revision: u64,
    members: Vec<LegacyMember>,
    projects: Vec<LegacyProject>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ItemSnapshot {
    pub id: Id,
    pub author: Id,
    pub title: String,
    pub description: String,
    pub state: Id,
    pub rank: i64,
    pub comments: Vec<(Id, String)>,
}

impl From<&Item> for ItemSnapshot {
    fn from(item: &Item) -> Self {
        Self {
            id: item.id,
            author: item.author,
            title: item.title.clone(),
            description: item.description.clone(),
            state: item.state,
            rank: item.rank,
            comments: item
                .comments
                .iter()
                .map(|comment| (comment.author, comment.body.clone()))
                .collect(),
        }
    }
}

fn id(value: u64) -> Result<Id, StoreError> {
    Id::new(value).ok_or(StoreError::Corrupt)
}

pub fn replay(record: &WorkspaceRecord) -> Result<Workspace, StoreError> {
    if record.schema != SCHEMA_VERSION {
        return Err(StoreError::Corrupt);
    }
    let mut workspace = Workspace::new(record.workspace, record.owner);
    for entry in &record.log {
        workspace.apply(entry.actor, entry.command.clone())?;
    }
    if workspace.revision() != record.revision {
        return Err(StoreError::Corrupt);
    }
    Ok(workspace)
}

pub fn encode(record: &WorkspaceRecord) -> Result<String, StoreError> {
    replay(record)?;
    serde_json::to_string(record).map_err(|_| StoreError::Corrupt)
}

pub fn decode(text: &str) -> Result<WorkspaceRecord, StoreError> {
    let record: WorkspaceRecord = serde_json::from_str(text).map_err(|_| StoreError::Corrupt)?;
    replay(&record)?;
    Ok(record)
}

pub fn migrate_v1(text: &str) -> Result<WorkspaceRecord, StoreError> {
    let legacy: LegacyRecord = serde_json::from_str(text).map_err(|_| StoreError::Corrupt)?;
    if legacy.schema != PREVIOUS_SCHEMA {
        return Err(StoreError::Corrupt);
    }
    let mut seen_members = BTreeSet::new();
    if !legacy
        .members
        .iter()
        .any(|member| member.user == legacy.owner && member.role == Role::Owner)
    {
        return Err(StoreError::Corrupt);
    }
    let mut workspace = Workspace::new(legacy.workspace, legacy.owner);
    let mut log = Vec::new();
    let mut operation = u64::from(u32::MAX) + 1;
    let apply = |workspace: &mut Workspace,
                 log: &mut Vec<LogEntry>,
                 operation: &mut u64,
                 actor: Id,
                 action: Action|
     -> Result<(), StoreError> {
        let command = Command {
            workspace: legacy.workspace,
            operation: id(*operation)?,
            expected_revision: workspace.revision(),
            action,
        };
        workspace.apply(actor, command.clone())?;
        log.push(LogEntry { actor, command });
        *operation = operation.checked_add(1).ok_or(StoreError::Corrupt)?;
        Ok(())
    };

    for member in &legacy.members {
        if !seen_members.insert(member.user) {
            return Err(StoreError::Corrupt);
        }
        if member.user == legacy.owner {
            if member.role != Role::Owner {
                return Err(StoreError::Corrupt);
            }
            continue;
        }
        if member.role == Role::Owner {
            return Err(StoreError::Corrupt);
        }
        apply(
            &mut workspace,
            &mut log,
            &mut operation,
            legacy.owner,
            Action::SetMember {
                user: member.user,
                role: Some(member.role),
            },
        )?;
    }

    let mut seen_projects = BTreeSet::new();
    let mut seen_items = BTreeSet::new();
    for project in &legacy.projects {
        if !seen_projects.insert(project.id) {
            return Err(StoreError::Corrupt);
        }
        apply(
            &mut workspace,
            &mut log,
            &mut operation,
            legacy.owner,
            Action::CreateProject {
                project: project.id,
                states: project.states.clone(),
            },
        )?;
        let mut items = project.items.clone();
        items.sort_by_key(|item| item.id);
        for item in items {
            if !seen_items.insert(item.id) {
                return Err(StoreError::Corrupt);
            }
            apply(
                &mut workspace,
                &mut log,
                &mut operation,
                item.author,
                Action::Create {
                    project: project.id,
                    item: item.id,
                    title: item.title.clone(),
                    state: item.state,
                    rank: item.rank,
                },
            )?;
            if !item.description.is_empty() {
                apply(
                    &mut workspace,
                    &mut log,
                    &mut operation,
                    item.author,
                    Action::Edit {
                        project: project.id,
                        item: item.id,
                        title: item.title.clone(),
                        description: item.description.clone(),
                    },
                )?;
            }
            for body in &item.comments {
                apply(
                    &mut workspace,
                    &mut log,
                    &mut operation,
                    item.author,
                    Action::Comment {
                        project: project.id,
                        item: item.id,
                        body: body.clone(),
                    },
                )?;
            }
        }
    }

    Ok(WorkspaceRecord {
        schema: SCHEMA_VERSION,
        workspace: legacy.workspace,
        owner: legacy.owner,
        revision: workspace.revision(),
        log,
    })
}

pub fn empty_record(workspace: Id, owner: Id) -> WorkspaceRecord {
    WorkspaceRecord {
        schema: SCHEMA_VERSION,
        workspace,
        owner,
        revision: 0,
        log: Vec::new(),
    }
}

pub fn ordered_items(
    workspace: &Workspace,
    workspace_id: Id,
    actor: Id,
    project: Id,
) -> Result<Vec<ItemSnapshot>, StoreError> {
    Ok(workspace
        .items(workspace_id, actor, project)?
        .into_iter()
        .map(ItemSnapshot::from)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../../tests/browser/storage/previous_schema_v1.json");

    #[test]
    fn previous_schema_tied_ranks_keep_stable_ids_and_order() {
        let record = migrate_v1(FIXTURE).unwrap();
        let workspace = replay(&record).unwrap();
        let items =
            ordered_items(&workspace, record.workspace, record.owner, id(10).unwrap()).unwrap();
        assert_eq!(
            items
                .iter()
                .map(|item| (item.id.get(), item.rank, item.title.as_str()))
                .collect::<Vec<_>>(),
            [(40, 7, "earlier"), (50, 7, "later")]
        );
        assert_eq!(items[0].description, "kept");
        assert_eq!(items[0].comments, [(id(1).unwrap(), "note".into())]);
        let encoded = encode(&record).unwrap();
        assert_eq!(decode(&encoded).unwrap(), record);
        assert!(
            record
                .log
                .iter()
                .all(|entry| entry.command.operation.get() > u64::from(u32::MAX))
        );
    }

    #[test]
    fn corrupt_previous_schema_is_rejected() {
        assert_eq!(migrate_v1("{}"), Err(StoreError::Corrupt));
        assert_eq!(
            migrate_v1(&FIXTURE.replace("\"schema\": 1", "\"schema\": 9")),
            Err(StoreError::Corrupt)
        );
    }
}
