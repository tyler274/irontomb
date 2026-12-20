use irontomb_backup::{Archive, Comment, Item, Member, Payload, Project, Receipt};
use irontomb_core::operations::{Action, Id, Role, Workspace};
use irontomb_indexeddb::{LogEntry, WorkspaceRecord, decode, migrate_v1, replay};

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

fn apply_logged(
    workspace: &mut Workspace,
    receipts: &mut Vec<Receipt>,
    next_operation: &mut u64,
    actor: Id,
    action: Action,
    workspace_id: Id,
) -> Result<(), String> {
    let operation = Id::new(*next_operation).ok_or("Operation identifiers must be positive")?;
    *next_operation = next_operation
        .checked_add(1)
        .ok_or("Operation identifiers exhausted")?;
    let command = irontomb_core::operations::Command {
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

pub fn workspace_from_payload(payload: &Payload) -> Result<Workspace, String> {
    replay(&record_from_payload(payload)?).map_err(|error| format!("{error:?}"))
}

pub fn record_from_payload(payload: &Payload) -> Result<WorkspaceRecord, String> {
    payload.validate()?;
    let owner = owner_of(payload)?;
    let mut workspace = Workspace::new(payload.workspace, owner);
    let mut receipts = Vec::new();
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
    Ok(WorkspaceRecord {
        schema: irontomb_indexeddb::SCHEMA_VERSION,
        workspace: payload.workspace,
        owner,
        revision: workspace.revision(),
        log: receipts
            .into_iter()
            .map(|receipt| LogEntry {
                actor: receipt.actor,
                command: receipt.command,
            })
            .collect(),
    })
}

pub fn payload_from_record(record: &WorkspaceRecord) -> Result<Payload, String> {
    let workspace = replay(record).map_err(|error| format!("{error:?}"))?;
    let mut members = vec![Member {
        user: record.owner,
        role: Role::Owner,
    }];
    let mut projects = Vec::new();
    for entry in &record.log {
        match &entry.command.action {
            Action::SetMember { user, role } => {
                members.retain(|member| member.user != *user);
                if let Some(role) = role {
                    members.push(Member {
                        user: *user,
                        role: *role,
                    });
                }
            }
            Action::CreateProject { project, states } => {
                projects.push(Project {
                    id: *project,
                    states: states.clone(),
                });
            }
            _ => {}
        }
    }
    let mut items = Vec::new();
    for project in &projects {
        for item in workspace
            .items(record.workspace, record.owner, project.id)
            .map_err(command_error)?
        {
            items.push(Item {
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
                    .map(|comment| Comment {
                        author: comment.author,
                        body: comment.body.clone(),
                    })
                    .collect(),
            });
        }
    }
    let mut receipts = Vec::new();
    let mut replayed = Workspace::new(record.workspace, record.owner);
    for entry in &record.log {
        let revision = replayed
            .apply(entry.actor, entry.command.clone())
            .map_err(command_error)?;
        receipts.push(Receipt {
            operation: entry.command.operation,
            actor: entry.actor,
            revision,
            command: entry.command.clone(),
        });
    }
    let payload = Payload {
        workspace: record.workspace,
        revision: record.revision,
        members,
        projects,
        items,
        relations: Vec::new(),
        assets: Vec::new(),
        receipts,
    };
    payload.validate()?;
    Ok(payload)
}

pub fn archive_from_browser_backup(text: &str) -> Result<Archive, String> {
    if let Ok(archive) = Archive::from_json(text) {
        return Ok(archive);
    }
    let record = decode(text)
        .or_else(|_| migrate_v1(text))
        .map_err(|_| "Browser backup is truncated or unsupported")?;
    Archive::from_payload(payload_from_record(&record)?)
}
