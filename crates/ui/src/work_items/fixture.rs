use super::model::{Attachment, ItemRecord};
use irontomb_core::operations::{Action, Command, Id, Role, Workspace};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnFixture {
    pub id: u64,
    pub label: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemFixture {
    pub id: u64,
    pub title: String,
    pub description: String,
    pub rank: i64,
    pub state: u64,
    pub restricted: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkItemFixture {
    pub workspace: u64,
    pub owner: u64,
    pub editor: u64,
    pub viewer: u64,
    pub project: u64,
    pub columns: Vec<ColumnFixture>,
    pub items: Vec<ItemFixture>,
    pub attachment: Attachment,
    pub interrupted_draft: DraftFixture,
    pub concurrent_edit: ConcurrentFixture,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftFixture {
    pub item: u64,
    pub title: String,
    pub description: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConcurrentFixture {
    pub item: u64,
    pub remote_title: String,
    pub remote_description: String,
    pub local_title: String,
    pub local_description: String,
}

pub fn id(value: u64) -> Id {
    Id::new(value).expect("fixture ids are nonzero")
}

pub fn synthetic_fixture() -> WorkItemFixture {
    WorkItemFixture {
        workspace: 1,
        owner: 1,
        editor: 3,
        viewer: 2,
        project: 10,
        columns: vec![
            ColumnFixture {
                id: 11,
                label: "To do".into(),
            },
            ColumnFixture {
                id: 12,
                label: "In progress".into(),
            },
            ColumnFixture {
                id: 13,
                label: "Done".into(),
            },
        ],
        items: vec![
            ItemFixture {
                id: 40,
                title: "alpha".into(),
                description: "kept".into(),
                rank: 7,
                state: 11,
                restricted: false,
            },
            ItemFixture {
                id: 50,
                title: "beta".into(),
                description: "locked".into(),
                rank: 7,
                state: 11,
                restricted: true,
            },
        ],
        attachment: Attachment {
            id: 70,
            name: "notes.txt".into(),
            mime: "text/plain".into(),
            size: 12,
            digest: "sha256:notes".into(),
            uri: "local:notes.txt".into(),
        },
        interrupted_draft: DraftFixture {
            item: 40,
            title: "alpha-draft".into(),
            description: "unsaved".into(),
        },
        concurrent_edit: ConcurrentFixture {
            item: 40,
            remote_title: "alpha-remote".into(),
            remote_description: "from-peer".into(),
            local_title: "alpha-local".into(),
            local_description: "from-draft".into(),
        },
    }
}

impl WorkItemFixture {
    pub fn records(&self) -> Vec<ItemRecord> {
        self.items
            .iter()
            .map(|item| ItemRecord {
                id: item.id,
                title: item.title.clone(),
                description: item.description.clone(),
                state: item.state,
                rank: item.rank,
                revision: 1,
                restricted: item.restricted,
                comments: Vec::new(),
                attachments: Vec::new(),
                activity: vec![super::model::Activity {
                    sequence: 1,
                    actor: self.owner,
                    kind: super::model::ActivityKind::Created,
                    detail: item.title.clone(),
                }],
            })
            .collect()
    }

    pub fn workspace_state(&self) -> Workspace {
        let mut workspace = Workspace::new(id(self.workspace), id(self.owner));
        let mut operation = 1u64;
        let mut apply = |actor: u64, action: Action| {
            let command = Command {
                workspace: id(self.workspace),
                operation: id(operation),
                expected_revision: workspace.revision(),
                action,
            };
            workspace
                .apply(id(actor), command)
                .expect("synthetic fixture command");
            operation += 1;
        };
        apply(
            self.owner,
            Action::SetMember {
                user: id(self.viewer),
                role: Some(Role::Viewer),
            },
        );
        apply(
            self.owner,
            Action::SetMember {
                user: id(self.editor),
                role: Some(Role::Editor),
            },
        );
        apply(
            self.owner,
            Action::CreateProject {
                project: id(self.project),
                states: self.columns.iter().map(|column| id(column.id)).collect(),
            },
        );
        for item in &self.items {
            apply(
                self.owner,
                Action::Create {
                    project: id(self.project),
                    item: id(item.id),
                    title: item.title.clone(),
                    state: id(item.state),
                    rank: item.rank,
                },
            );
            if !item.description.is_empty() {
                apply(
                    self.owner,
                    Action::Edit {
                        project: id(self.project),
                        item: id(item.id),
                        title: item.title.clone(),
                        description: item.description.clone(),
                    },
                );
            }
        }
        workspace
    }
}
