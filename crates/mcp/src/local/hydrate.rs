use super::parse_id;
use irontomb_backup::{Payload, Receipt};
use irontomb_core::operations::{Action, Command, Id, Role, Workspace};

pub struct Loaded {
    pub workspace: Workspace,
    pub receipts: Vec<Receipt>,
}

fn command_error(error: irontomb_core::operations::Error) -> String {
    format!("{error:?}")
}

fn owner_of(payload: &Payload) -> Result<Id, String> {
    payload
        .members
        .iter()
        .find(|member| member.role == Role::Owner)
        .map(|member| member.user)
        .ok_or_else(|| "Workspace must have exactly one owner".into())
}

fn items_match(workspace: &Workspace, payload: &Payload, owner: Id) -> bool {
    for member in &payload.members {
        if workspace.role(payload.workspace, member.user) != Ok(member.role) {
            return false;
        }
    }
    let mut seen = 0usize;
    for project in &payload.projects {
        let Ok(items) = workspace.items(payload.workspace, owner, project.id) else {
            return false;
        };
        seen += items.len();
        for item in items {
            let Some(stored) = payload
                .items
                .iter()
                .find(|candidate| candidate.id == item.id)
            else {
                return false;
            };
            if stored.project != project.id
                || stored.author != item.author
                || stored.title != item.title
                || stored.description != item.description
                || stored.state != item.state
                || stored.rank != item.rank
                || stored.comments.len() != item.comments.len()
                || stored
                    .comments
                    .iter()
                    .zip(&item.comments)
                    .any(|(left, right)| left.author != right.author || left.body != right.body)
            {
                return false;
            }
        }
    }
    seen == payload.items.len()
}

fn replay(payload: &Payload) -> Option<Loaded> {
    if payload.receipts.is_empty() {
        return None;
    }
    let owner = owner_of(payload).ok()?;
    let mut workspace = Workspace::new(payload.workspace, owner);
    let mut receipts = payload.receipts.clone();
    receipts.sort_by_key(|receipt| receipt.revision);
    for receipt in &receipts {
        workspace
            .apply(receipt.actor, receipt.command.clone())
            .ok()?;
    }
    Some(Loaded {
        workspace,
        receipts,
    })
}

fn next_operation(receipts: &[Receipt]) -> u64 {
    let floor = u64::from(u32::MAX) + 1;
    receipts
        .iter()
        .map(|receipt| receipt.operation.get())
        .max()
        .map(|value| value.saturating_add(1).max(floor))
        .unwrap_or(floor)
}

fn apply_logged(
    workspace: &mut Workspace,
    receipts: &mut Vec<Receipt>,
    next_operation: &mut u64,
    actor: Id,
    action: Action,
    workspace_id: Id,
) -> Result<(), String> {
    let operation = parse_id(*next_operation)?;
    *next_operation = next_operation
        .checked_add(1)
        .ok_or_else(|| "Operation identifiers exhausted".to_string())?;
    let command = Command {
        workspace: workspace_id,
        operation,
        expected_revision: workspace.revision(),
        action,
    };
    let revision = workspace
        .apply(actor, command.clone())
        .map_err(command_error)?;
    receipts.push(Receipt {
        operation,
        actor,
        revision,
        command,
    });
    Ok(())
}

fn comments_are_prefix(
    stored: &[irontomb_backup::Comment],
    live: &[irontomb_core::operations::Comment],
) -> bool {
    live.len() <= stored.len()
        && live
            .iter()
            .zip(stored)
            .all(|(left, right)| left.author == right.author && left.body == right.body)
}

fn catch_up(payload: &Payload, mut loaded: Loaded) -> Result<Loaded, String> {
    let owner = owner_of(payload)?;
    let mut next_operation = next_operation(&loaded.receipts);
    for member in &payload.members {
        if member.user == owner {
            continue;
        }
        if loaded.workspace.role(payload.workspace, member.user) != Ok(member.role) {
            apply_logged(
                &mut loaded.workspace,
                &mut loaded.receipts,
                &mut next_operation,
                owner,
                Action::SetMember {
                    user: member.user,
                    role: Some(member.role),
                },
                payload.workspace,
            )?;
        }
    }
    for project in &payload.projects {
        if loaded
            .workspace
            .items(payload.workspace, owner, project.id)
            .is_err()
        {
            apply_logged(
                &mut loaded.workspace,
                &mut loaded.receipts,
                &mut next_operation,
                owner,
                Action::CreateProject {
                    project: project.id,
                    states: project.states.clone(),
                },
                payload.workspace,
            )?;
        }
    }
    for project in &payload.projects {
        let live: Vec<_> = loaded
            .workspace
            .items(payload.workspace, owner, project.id)
            .map_err(command_error)?
            .into_iter()
            .map(|item| item.id)
            .collect();
        for item_id in live {
            if !payload
                .items
                .iter()
                .any(|item| item.id == item_id && item.project == project.id)
            {
                apply_logged(
                    &mut loaded.workspace,
                    &mut loaded.receipts,
                    &mut next_operation,
                    owner,
                    Action::Delete {
                        project: project.id,
                        item: item_id,
                    },
                    payload.workspace,
                )?;
            }
        }
    }
    let mut items = payload.items.clone();
    items.sort_by_key(|item| item.id);
    for item in items {
        let existing = loaded
            .workspace
            .items(payload.workspace, owner, item.project)
            .map_err(command_error)?
            .into_iter()
            .find(|candidate| candidate.id == item.id)
            .cloned();
        match existing {
            None => {
                apply_logged(
                    &mut loaded.workspace,
                    &mut loaded.receipts,
                    &mut next_operation,
                    item.author,
                    Action::Create {
                        project: item.project,
                        item: item.id,
                        title: item.title.clone(),
                        state: item.state,
                        rank: item.rank,
                    },
                    payload.workspace,
                )?;
                if !item.description.is_empty() {
                    apply_logged(
                        &mut loaded.workspace,
                        &mut loaded.receipts,
                        &mut next_operation,
                        item.author,
                        Action::Edit {
                            project: item.project,
                            item: item.id,
                            title: item.title.clone(),
                            description: item.description.clone(),
                        },
                        payload.workspace,
                    )?;
                }
                for comment in &item.comments {
                    apply_logged(
                        &mut loaded.workspace,
                        &mut loaded.receipts,
                        &mut next_operation,
                        comment.author,
                        Action::Comment {
                            project: item.project,
                            item: item.id,
                            body: comment.body.clone(),
                        },
                        payload.workspace,
                    )?;
                }
            }
            Some(current) => {
                if current.author != item.author {
                    return Err("Desktop edit changed an item author".into());
                }
                if current.title != item.title || current.description != item.description {
                    apply_logged(
                        &mut loaded.workspace,
                        &mut loaded.receipts,
                        &mut next_operation,
                        item.author,
                        Action::Edit {
                            project: item.project,
                            item: item.id,
                            title: item.title.clone(),
                            description: item.description.clone(),
                        },
                        payload.workspace,
                    )?;
                }
                if current.state != item.state || current.rank != item.rank {
                    apply_logged(
                        &mut loaded.workspace,
                        &mut loaded.receipts,
                        &mut next_operation,
                        item.author,
                        Action::Move {
                            project: item.project,
                            item: item.id,
                            state: item.state,
                            rank: item.rank,
                        },
                        payload.workspace,
                    )?;
                }
                if !comments_are_prefix(&item.comments, &current.comments) {
                    return Err("Desktop edit rewrote existing comments".into());
                }
                for comment in item.comments.iter().skip(current.comments.len()) {
                    apply_logged(
                        &mut loaded.workspace,
                        &mut loaded.receipts,
                        &mut next_operation,
                        comment.author,
                        Action::Comment {
                            project: item.project,
                            item: item.id,
                            body: comment.body.clone(),
                        },
                        payload.workspace,
                    )?;
                }
            }
        }
    }
    if items_match(&loaded.workspace, payload, owner) {
        Ok(loaded)
    } else {
        Err("Caught-up workspace does not match the stored snapshot".into())
    }
}

fn synthesize(payload: &Payload) -> Result<Loaded, String> {
    let owner = owner_of(payload)?;
    let mut workspace = Workspace::new(payload.workspace, owner);
    let mut receipts = Vec::new();
    // Keep synthesized receipts out of the caller-supplied operation ID space.
    let mut next_operation = u64::from(u32::MAX) + 1;
    for member in &payload.members {
        if member.user == owner {
            if member.role != Role::Owner {
                return Err("Workspace owner role is invalid".into());
            }
            continue;
        }
        apply_logged(
            &mut workspace,
            &mut receipts,
            &mut next_operation,
            owner,
            Action::SetMember {
                user: member.user,
                role: Some(member.role),
            },
            payload.workspace,
        )?;
    }
    for project in &payload.projects {
        apply_logged(
            &mut workspace,
            &mut receipts,
            &mut next_operation,
            owner,
            Action::CreateProject {
                project: project.id,
                states: project.states.clone(),
            },
            payload.workspace,
        )?;
    }
    let mut items = payload.items.clone();
    items.sort_by_key(|item| item.id);
    for item in items {
        apply_logged(
            &mut workspace,
            &mut receipts,
            &mut next_operation,
            item.author,
            Action::Create {
                project: item.project,
                item: item.id,
                title: item.title.clone(),
                state: item.state,
                rank: item.rank,
            },
            payload.workspace,
        )?;
        if !item.description.is_empty() {
            apply_logged(
                &mut workspace,
                &mut receipts,
                &mut next_operation,
                item.author,
                Action::Edit {
                    project: item.project,
                    item: item.id,
                    title: item.title.clone(),
                    description: item.description.clone(),
                },
                payload.workspace,
            )?;
        }
        for comment in &item.comments {
            apply_logged(
                &mut workspace,
                &mut receipts,
                &mut next_operation,
                comment.author,
                Action::Comment {
                    project: item.project,
                    item: item.id,
                    body: comment.body.clone(),
                },
                payload.workspace,
            )?;
        }
    }
    Ok(Loaded {
        workspace,
        receipts,
    })
}

pub fn load(payload: &Payload) -> Result<Loaded, String> {
    payload.validate()?;
    if let Some(loaded) = replay(payload) {
        let owner = owner_of(payload)?;
        if loaded.workspace.revision() == payload.revision
            && items_match(&loaded.workspace, payload, owner)
        {
            return Ok(loaded);
        }
        if let Ok(caught) = catch_up(payload, loaded) {
            return Ok(caught);
        }
    }
    synthesize(payload)
}

pub fn write_items(payload: &mut Payload, loaded: &Loaded) -> Result<(), String> {
    let owner = owner_of(payload)?;
    let mut items = Vec::new();
    for project in &payload.projects {
        for item in loaded
            .workspace
            .items(payload.workspace, owner, project.id)
            .map_err(command_error)?
        {
            items.push(irontomb_backup::Item {
                id: item.id,
                project: project.id,
                author: item.author,
                title: item.title.clone(),
                description: item.description.clone(),
                state: item.state,
                rank: item.rank,
                comments: item
                    .comments
                    .iter()
                    .map(|comment| irontomb_backup::Comment {
                        author: comment.author,
                        body: comment.body.clone(),
                    })
                    .collect(),
            });
        }
    }
    payload.items = items;
    payload.revision = loaded.workspace.revision();
    payload.receipts = loaded.receipts.clone();
    payload.validate()
}
