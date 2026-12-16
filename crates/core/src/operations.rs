//! Pure workspace operations, independent of the prototype Board backup format.
//! Callers authenticate the actor and supply stable, nonzero IDs. Object IDs
//! are unique within a workspace and kind; operation IDs span all its actors.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU64;

pub type Id = NonZeroU64;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Role {
    Owner,
    Editor,
    Viewer,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub workspace: Id,
    pub operation: Id,
    pub expected_revision: u64,
    pub action: Action,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Action {
    /// None revokes access. The founding owner cannot be replaced.
    SetMember {
        user: Id,
        role: Option<Role>,
    },
    CreateProject {
        project: Id,
        states: Vec<Id>,
    },
    Create {
        project: Id,
        item: Id,
        title: String,
        state: Id,
        rank: i64,
    },
    Edit {
        project: Id,
        item: Id,
        title: String,
        description: String,
    },
    Move {
        project: Id,
        item: Id,
        state: Id,
        rank: i64,
    },
    Comment {
        project: Id,
        item: Id,
        body: String,
    },
    Delete {
        project: Id,
        item: Id,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Item {
    pub id: Id,
    pub author: Id,
    pub title: String,
    pub description: String,
    pub state: Id,
    pub rank: i64,
    pub comments: Vec<Comment>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Comment {
    pub author: Id,
    pub body: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    WrongWorkspace,
    Forbidden,
    OperationConflict,
    Stale { current: u64 },
    RevisionExhausted,
    DuplicateId,
    InvalidState,
    InvalidText,
    NotFound,
    Deleted,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct Project {
    states: BTreeSet<Id>,
    items: BTreeMap<Id, Item>,
    deleted: BTreeSet<Id>,
}

impl Project {
    fn item(&mut self, id: Id) -> Result<&mut Item, Error> {
        if self.deleted.contains(&id) {
            return Err(Error::Deleted);
        }
        self.items.get_mut(&id).ok_or(Error::NotFound)
    }

    fn validate_state(&self, state: Id) -> Result<(), Error> {
        if self.states.contains(&state) {
            Ok(())
        } else {
            Err(Error::InvalidState)
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Workspace {
    id: Id,
    revision: u64,
    members: BTreeMap<Id, Role>,
    projects: BTreeMap<Id, Project>,
    receipts: BTreeMap<Id, (Id, Command, u64)>,
}

fn text(value: &str) -> Result<String, Error> {
    super::nonempty(value)
        .map(String::from)
        .map_err(|_| Error::InvalidText)
}

impl Workspace {
    pub fn new(id: Id, owner: Id) -> Self {
        Self {
            id,
            revision: 0,
            members: BTreeMap::from([(owner, Role::Owner)]),
            projects: BTreeMap::new(),
            receipts: BTreeMap::new(),
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn role(&self, workspace: Id, actor: Id) -> Result<Role, Error> {
        if workspace != self.id {
            return Err(Error::WrongWorkspace);
        }
        self.members.get(&actor).copied().ok_or(Error::Forbidden)
    }

    /// All members can read all projects. Rank ties use ascending item ID,
    /// independent of insertion order, locale, pointer width or hash seed.
    pub fn items(&self, workspace: Id, actor: Id, project: Id) -> Result<Vec<&Item>, Error> {
        self.role(workspace, actor)?;
        let project = self.projects.get(&project).ok_or(Error::NotFound)?;
        let mut items: Vec<_> = project.items.values().collect();
        items.sort_unstable_by_key(|item| (item.rank, item.id));
        Ok(items)
    }

    /// Return the original commit revision on an exact retry, even after
    /// intervening writes. Recheck current permissions before consulting receipts.
    pub fn apply(&mut self, actor: Id, command: Command) -> Result<u64, Error> {
        let role = self.role(command.workspace, actor)?;
        let admin = matches!(
            command.action,
            Action::SetMember { .. } | Action::CreateProject { .. }
        );
        if role == Role::Viewer || (admin && role != Role::Owner) {
            return Err(Error::Forbidden);
        }
        if let Some((author, original, revision)) = self.receipts.get(&command.operation) {
            return if *author == actor && *original == command {
                Ok(*revision)
            } else {
                Err(Error::OperationConflict)
            };
        }
        if self.revision != command.expected_revision {
            return Err(Error::Stale {
                current: self.revision,
            });
        }
        let next = self
            .revision
            .checked_add(1)
            .ok_or(Error::RevisionExhausted)?;
        self.execute(actor, &command.action)?;
        self.receipts
            .insert(command.operation, (actor, command, next));
        self.revision = next;
        Ok(next)
    }

    fn project(&mut self, id: Id) -> Result<&mut Project, Error> {
        self.projects.get_mut(&id).ok_or(Error::NotFound)
    }

    // Finish every fallible check before mutating the relevant collection.
    fn execute(&mut self, actor: Id, action: &Action) -> Result<(), Error> {
        match action {
            Action::SetMember { user, role } => {
                if self.members.get(user) == Some(&Role::Owner) || *role == Some(Role::Owner) {
                    return Err(Error::Forbidden);
                }
                if let Some(role) = role {
                    self.members.insert(*user, *role);
                } else {
                    self.members.remove(user).ok_or(Error::NotFound)?;
                }
            }
            Action::CreateProject { project, states } => {
                if self.projects.contains_key(project) {
                    return Err(Error::DuplicateId);
                }
                let unique: BTreeSet<_> = states.iter().copied().collect();
                if states.is_empty()
                    || unique.len() != states.len()
                    || self
                        .projects
                        .values()
                        .any(|p| !p.states.is_disjoint(&unique))
                {
                    return Err(Error::InvalidState);
                }
                self.projects.insert(
                    *project,
                    Project {
                        states: unique,
                        ..Project::default()
                    },
                );
            }
            Action::Create {
                project,
                item,
                title,
                state,
                rank,
            } => {
                if self
                    .projects
                    .values()
                    .any(|p| p.items.contains_key(item) || p.deleted.contains(item))
                {
                    return Err(Error::DuplicateId);
                }
                let project = self.project(*project)?;
                project.validate_state(*state)?;
                let title = text(title)?;
                project.items.insert(
                    *item,
                    Item {
                        id: *item,
                        author: actor,
                        title,
                        description: String::new(),
                        state: *state,
                        rank: *rank,
                        comments: Vec::new(),
                    },
                );
            }
            Action::Edit {
                project,
                item,
                title,
                description,
            } => {
                let item = self.project(*project)?.item(*item)?;
                item.title = text(title)?;
                item.description.clone_from(description);
            }
            Action::Move {
                project,
                item,
                state,
                rank,
            } => {
                let project = self.project(*project)?;
                project.validate_state(*state)?;
                let item = project.item(*item)?;
                item.state = *state;
                item.rank = *rank;
            }
            Action::Comment {
                project,
                item,
                body,
            } => {
                self.project(*project)?.item(*item)?.comments.push(Comment {
                    author: actor,
                    body: text(body)?,
                });
            }
            Action::Delete { project, item } => {
                let project = self.project(*project)?;
                project.item(*item)?;
                project.items.remove(item);
                project.deleted.insert(*item);
            }
        }
        Ok(())
    }
}
