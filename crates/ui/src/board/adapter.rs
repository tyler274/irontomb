use super::model::{Card, sort_cards};
use irontomb_core::operations::{Action, Command, Error, Id, Item, Workspace};

pub trait Adapter {
    fn revision(&self) -> u64;
    fn load(&self, actor: Id, project: Id) -> Result<Vec<Card>, String>;
    fn apply(&mut self, actor: Id, command: Command) -> Result<(), String>;
}

#[derive(Clone, Debug)]
pub struct MemoryAdapter {
    workspace_id: Id,
    workspace: Workspace,
    reject_move: Option<(Id, Id)>,
}

impl MemoryAdapter {
    pub fn new(workspace_id: Id, workspace: Workspace) -> Self {
        Self {
            workspace_id,
            workspace,
            reject_move: None,
        }
    }

    pub fn rejecting(workspace_id: Id, workspace: Workspace, item: Id, state: Id) -> Self {
        Self {
            workspace_id,
            workspace,
            reject_move: Some((item, state)),
        }
    }

    pub fn workspace(&self) -> &Workspace {
        &self.workspace
    }
}

fn card(item: &Item) -> Card {
    Card {
        id: item.id,
        title: item.title.clone(),
        description: item.description.clone(),
        state: item.state,
        rank: item.rank,
    }
}

pub fn explain(error: Error) -> String {
    match error {
        Error::Forbidden => "You cannot change this board.".into(),
        Error::Stale { current } => format!("Board changed; current revision {current}."),
        Error::InvalidState => "That column is not on this board.".into(),
        Error::InvalidText => "Title cannot be blank.".into(),
        Error::NotFound => "That work item is not on this board.".into(),
        Error::Deleted => "That work item was deleted.".into(),
        Error::WrongWorkspace => "Wrong workspace.".into(),
        Error::OperationConflict => "That operation was already used.".into(),
        Error::RevisionExhausted => "Revision space is exhausted.".into(),
        Error::DuplicateId => "That identifier is already used.".into(),
    }
}

impl Adapter for MemoryAdapter {
    fn revision(&self) -> u64 {
        self.workspace.revision()
    }

    fn load(&self, actor: Id, project: Id) -> Result<Vec<Card>, String> {
        let mut cards: Vec<_> = self
            .workspace
            .items(self.workspace_id, actor, project)
            .map_err(explain)?
            .into_iter()
            .map(card)
            .collect();
        sort_cards(&mut cards);
        Ok(cards)
    }

    fn apply(&mut self, actor: Id, command: Command) -> Result<(), String> {
        if let (
            Some((item, state)),
            Action::Move {
                item: moved,
                state: target,
                ..
            },
        ) = (self.reject_move, &command.action)
            && *moved == item
            && *target == state
        {
            return Err("Move rejected.".into());
        }
        self.workspace
            .apply(actor, command)
            .map(|_| ())
            .map_err(explain)
    }
}
