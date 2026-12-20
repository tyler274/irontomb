use super::adapter::MemoryAdapter;
use super::model::Column;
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
pub struct CardFixture {
    pub id: u64,
    pub title: String,
    pub rank: i64,
    pub state: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RejectMove {
    pub item: u64,
    pub state: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardFixture {
    pub workspace: u64,
    pub owner: u64,
    pub viewer: u64,
    pub project: u64,
    pub columns: Vec<ColumnFixture>,
    pub cards: Vec<CardFixture>,
    pub reject_move: RejectMove,
}

pub fn id(value: u64) -> Id {
    Id::new(value).expect("fixture ids are nonzero")
}

pub fn synthetic_fixture() -> BoardFixture {
    BoardFixture {
        workspace: 1,
        owner: 1,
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
        cards: vec![
            CardFixture {
                id: 50,
                title: "beta".into(),
                rank: 7,
                state: 11,
            },
            CardFixture {
                id: 40,
                title: "alpha".into(),
                rank: 7,
                state: 11,
            },
        ],
        reject_move: RejectMove {
            item: 50,
            state: 13,
        },
    }
}

impl BoardFixture {
    pub fn columns(&self) -> Vec<Column> {
        self.columns
            .iter()
            .map(|column| Column {
                id: id(column.id),
                label: column.label.clone(),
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
            Action::CreateProject {
                project: id(self.project),
                states: self.columns.iter().map(|column| id(column.id)).collect(),
            },
        );
        for card in &self.cards {
            apply(
                self.owner,
                Action::Create {
                    project: id(self.project),
                    item: id(card.id),
                    title: card.title.clone(),
                    state: id(card.state),
                    rank: card.rank,
                },
            );
        }
        workspace
    }

    pub fn adapter(&self) -> MemoryAdapter {
        MemoryAdapter::rejecting(
            id(self.workspace),
            self.workspace_state(),
            id(self.reject_move.item),
            id(self.reject_move.state),
        )
    }
}
