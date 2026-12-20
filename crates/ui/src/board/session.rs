use super::adapter::{Adapter, MemoryAdapter};
use super::fixture::{BoardFixture, id};
use super::model::{BoardView, Card, Column, Key, sort_cards};
use irontomb_core::operations::{Action, Command, Id, Workspace};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    workspace: u64,
    owner: u64,
    actor: u64,
    viewer: u64,
    project: u64,
    next_operation: u64,
    next_item: u64,
    reject_item: Option<u64>,
    reject_state: Option<u64>,
    columns: Vec<(u64, String)>,
    cards: Vec<CardRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CardRecord {
    id: u64,
    title: String,
    description: String,
    state: u64,
    rank: i64,
}

pub struct Session<A: Adapter> {
    adapter: A,
    workspace: Id,
    owner: Id,
    actor: Id,
    viewer: Id,
    project: Id,
    columns: Vec<Column>,
    visible: BoardView,
    error: Option<String>,
    next_operation: u64,
    next_item: u64,
    focus: Option<Id>,
    reject_move: Option<(Id, Id)>,
}

impl<A: Adapter> Session<A> {
    pub fn open(
        adapter: A,
        workspace: Id,
        owner: Id,
        actor: Id,
        viewer: Id,
        project: Id,
        columns: Vec<Column>,
    ) -> Result<Self, String> {
        let cards = adapter.load(actor, project)?;
        let next_item = cards
            .iter()
            .map(|card| card.id.get())
            .max()
            .unwrap_or(0)
            .saturating_add(1)
            .max(1);
        let next_operation = adapter.revision().saturating_add(1).max(1);
        let focus = cards.first().map(|card| card.id);
        Ok(Self {
            visible: BoardView {
                columns: columns.clone(),
                cards,
            },
            adapter,
            workspace,
            owner,
            actor,
            viewer,
            project,
            columns,
            error: None,
            next_operation,
            next_item,
            focus,
            reject_move: None,
        })
    }

    pub fn view(&self) -> &BoardView {
        &self.visible
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn actor(&self) -> Id {
        self.actor
    }

    pub fn set_actor(&mut self, actor: Id) -> Result<(), String> {
        let cards = self.adapter.load(actor, self.project)?;
        self.actor = actor;
        self.visible.cards = cards;
        self.error = None;
        Ok(())
    }

    pub fn adapter(&self) -> &A {
        &self.adapter
    }

    pub fn set_reject_move(&mut self, reject: Option<(Id, Id)>) {
        self.reject_move = reject;
    }

    fn command(&mut self, action: Action) -> Command {
        let operation = self.next_operation;
        self.next_operation = self.next_operation.saturating_add(1);
        Command {
            workspace: self.workspace,
            operation: id(operation),
            expected_revision: self.adapter.revision(),
            action,
        }
    }

    fn refresh(&mut self) -> Result<(), String> {
        self.visible.cards = self.adapter.load(self.actor, self.project)?;
        sort_cards(&mut self.visible.cards);
        Ok(())
    }

    fn commit(&mut self, optimistic: BoardView, action: Action) -> Result<(), String> {
        let previous = self.visible.clone();
        self.visible = optimistic;
        self.error = None;
        let command = self.command(action);
        match self.adapter.apply(self.actor, command) {
            Ok(()) => self.refresh(),
            Err(message) => {
                self.visible = previous;
                self.error = Some(message.clone());
                Err(message)
            }
        }
    }

    pub fn create(&mut self, title: &str, state: Id) -> Result<Id, String> {
        let item = id(self.next_item);
        let rank = self
            .visible
            .cards
            .iter()
            .map(|card| card.rank)
            .max()
            .unwrap_or(0)
            + 1;
        let mut optimistic = self.visible.clone();
        optimistic.cards.push(Card {
            id: item,
            title: title.trim().into(),
            description: String::new(),
            state,
            rank,
        });
        sort_cards(&mut optimistic.cards);
        self.commit(
            optimistic,
            Action::Create {
                project: self.project,
                item,
                title: title.into(),
                state,
                rank,
            },
        )?;
        self.next_item += 1;
        self.focus = Some(item);
        Ok(item)
    }

    pub fn edit(&mut self, item: Id, title: &str, description: &str) -> Result<(), String> {
        let mut optimistic = self.visible.clone();
        let Some(card) = optimistic.cards.iter_mut().find(|card| card.id == item) else {
            let message = "That work item is not on this board.".to_string();
            self.error = Some(message.clone());
            return Err(message);
        };
        card.title = title.trim().into();
        card.description = description.into();
        self.commit(
            optimistic,
            Action::Edit {
                project: self.project,
                item,
                title: title.into(),
                description: description.into(),
            },
        )
    }

    pub fn move_to(&mut self, item: Id, state: Id) -> Result<(), String> {
        let rank = self
            .visible
            .card(item)
            .ok_or_else(|| "That work item is not on this board.".to_string())?
            .rank;
        let mut optimistic = self.visible.clone();
        let card = optimistic
            .cards
            .iter_mut()
            .find(|card| card.id == item)
            .expect("card exists");
        card.state = state;
        sort_cards(&mut optimistic.cards);
        self.commit(
            optimistic,
            Action::Move {
                project: self.project,
                item,
                state,
                rank,
            },
        )
    }

    pub fn key(&mut self, key: Key) -> Result<(), String> {
        let Some(focus) = self
            .focus
            .or_else(|| self.visible.cards.first().map(|card| card.id))
        else {
            return Ok(());
        };
        self.focus = Some(focus);
        match key {
            Key::ArrowUp | Key::ArrowDown => {
                let ids = self.visible.ordered_ids();
                let Some(index) = ids.iter().position(|id| *id == focus.get()) else {
                    return Ok(());
                };
                let next = match key {
                    Key::ArrowUp => index.saturating_sub(1),
                    _ => (index + 1).min(ids.len().saturating_sub(1)),
                };
                self.focus = Some(id(ids[next]));
                Ok(())
            }
            Key::ArrowLeft | Key::ArrowRight => {
                let card = self
                    .visible
                    .card(focus)
                    .ok_or_else(|| "That work item is not on this board.".to_string())?;
                let Some(index) = self
                    .columns
                    .iter()
                    .position(|column| column.id == card.state)
                else {
                    return Err("That column is not on this board.".into());
                };
                let next = match key {
                    Key::ArrowLeft => index.saturating_sub(1),
                    _ => (index + 1).min(self.columns.len().saturating_sub(1)),
                };
                if next == index {
                    return Ok(());
                }
                self.move_to(focus, self.columns[next].id)
            }
        }
    }

    pub fn persist(&self) -> Result<String, String> {
        let snapshot = Snapshot {
            workspace: self.workspace.get(),
            owner: self.owner.get(),
            actor: self.actor.get(),
            viewer: self.viewer.get(),
            project: self.project.get(),
            next_operation: self.next_operation,
            next_item: self.next_item,
            reject_item: self.reject_move.map(|(item, _)| item.get()),
            reject_state: self.reject_move.map(|(_, state)| state.get()),
            columns: self
                .columns
                .iter()
                .map(|column| (column.id.get(), column.label.clone()))
                .collect(),
            cards: self
                .visible
                .cards
                .iter()
                .map(|card| CardRecord {
                    id: card.id.get(),
                    title: card.title.clone(),
                    description: card.description.clone(),
                    state: card.state.get(),
                    rank: card.rank,
                })
                .collect(),
        };
        serde_json::to_string(&snapshot).map_err(|error| error.to_string())
    }
}

fn rebuild(snapshot: &Snapshot) -> Result<MemoryAdapter, String> {
    let mut workspace = Workspace::new(id(snapshot.workspace), id(snapshot.owner));
    let mut operation = 1u64;
    let apply = |workspace: &mut Workspace, operation: &mut u64, action: Action| {
        let command = Command {
            workspace: id(snapshot.workspace),
            operation: id(*operation),
            expected_revision: workspace.revision(),
            action,
        };
        workspace
            .apply(id(snapshot.owner), command)
            .map_err(|error| format!("{error:?}"))?;
        *operation += 1;
        Ok::<(), String>(())
    };
    if snapshot.viewer != snapshot.owner {
        apply(
            &mut workspace,
            &mut operation,
            Action::SetMember {
                user: id(snapshot.viewer),
                role: Some(irontomb_core::operations::Role::Viewer),
            },
        )?;
    }
    apply(
        &mut workspace,
        &mut operation,
        Action::CreateProject {
            project: id(snapshot.project),
            states: snapshot
                .columns
                .iter()
                .map(|(id_value, _)| id(*id_value))
                .collect(),
        },
    )?;
    for card in &snapshot.cards {
        apply(
            &mut workspace,
            &mut operation,
            Action::Create {
                project: id(snapshot.project),
                item: id(card.id),
                title: card.title.clone(),
                state: id(card.state),
                rank: card.rank,
            },
        )?;
        if !card.description.is_empty() {
            apply(
                &mut workspace,
                &mut operation,
                Action::Edit {
                    project: id(snapshot.project),
                    item: id(card.id),
                    title: card.title.clone(),
                    description: card.description.clone(),
                },
            )?;
        }
    }
    let adapter = match (snapshot.reject_item, snapshot.reject_state) {
        (Some(item), Some(state)) => {
            MemoryAdapter::rejecting(id(snapshot.workspace), workspace, id(item), id(state))
        }
        _ => MemoryAdapter::new(id(snapshot.workspace), workspace),
    };
    Ok(adapter)
}

pub fn open_fixture(fixture: &BoardFixture) -> Result<Session<MemoryAdapter>, String> {
    let mut session = Session::open(
        fixture.adapter(),
        id(fixture.workspace),
        id(fixture.owner),
        id(fixture.owner),
        id(fixture.viewer),
        id(fixture.project),
        fixture.columns(),
    )?;
    session.set_reject_move(Some((
        id(fixture.reject_move.item),
        id(fixture.reject_move.state),
    )));
    Ok(session)
}

pub fn reload_offline(json: &str) -> Result<Session<MemoryAdapter>, String> {
    let snapshot: Snapshot = serde_json::from_str(json).map_err(|error| error.to_string())?;
    let adapter = rebuild(&snapshot)?;
    let columns = snapshot
        .columns
        .iter()
        .map(|(id_value, label)| Column {
            id: id(*id_value),
            label: label.clone(),
        })
        .collect();
    let mut session = Session::open(
        adapter,
        id(snapshot.workspace),
        id(snapshot.owner),
        id(snapshot.actor),
        id(snapshot.viewer),
        id(snapshot.project),
        columns,
    )?;
    session.next_operation = snapshot.next_operation.max(session.adapter.revision() + 1);
    session.next_item = snapshot.next_item;
    session.set_reject_move(match (snapshot.reject_item, snapshot.reject_state) {
        (Some(item), Some(state)) => Some((id(item), id(state))),
        _ => None,
    });
    Ok(session)
}
