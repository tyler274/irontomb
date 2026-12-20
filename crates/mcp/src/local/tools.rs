use super::hydrate::{load, write_items};
use super::{load_archive, parse_id, save_archive};
use irontomb_backup::{Archive, Receipt};
use irontomb_core::operations::{Action, Command, Error, Id};
use irontomb_store::Store;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchArgs {
    actor: u64,
    query: Option<String>,
    project: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateArgs {
    actor: u64,
    operation: u64,
    expected_revision: u64,
    project: u64,
    item: u64,
    title: String,
    state: u64,
    rank: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateArgs {
    actor: u64,
    operation: u64,
    expected_revision: u64,
    project: u64,
    item: u64,
    title: String,
    description: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CommentArgs {
    actor: u64,
    operation: u64,
    expected_revision: u64,
    project: u64,
    item: u64,
    body: String,
}

pub fn tools() -> Value {
    let id = json!({"type":"integer","minimum":1});
    let text = json!({"type":"string"});
    let tool = |name: &str, description: &str, properties: Value, required: &[&str]| {
        json!({"name":name,"description":description,"inputSchema":{
            "type":"object","properties":properties,"required":required,"additionalProperties":false
        }})
    };
    json!({"tools":[
        tool("search", "Find work items by text.", json!({"actor":id,"query":text,"project":id}), &["actor"]),
        tool("create", "Create a work item with a caller-supplied ID.", json!({
            "actor":id,"operation":id,"expected_revision":{"type":"integer","minimum":0},
            "project":id,"item":id,"title":text,"state":id,"rank":{"type":"integer"}
        }), &["actor","operation","expected_revision","project","item","title","state","rank"]),
        tool("update", "Replace a work item title and description.", json!({
            "actor":id,"operation":id,"expected_revision":{"type":"integer","minimum":0},
            "project":id,"item":id,"title":text,"description":text
        }), &["actor","operation","expected_revision","project","item","title","description"]),
        tool("comment", "Append a comment to a work item.", json!({
            "actor":id,"operation":id,"expected_revision":{"type":"integer","minimum":0},
            "project":id,"item":id,"body":text
        }), &["actor","operation","expected_revision","project","item","body"])
    ]})
}

fn structured(error: Error) -> Value {
    match error {
        Error::Stale { current } => json!({"code":"Stale","current":current}),
        other => json!({"code": format!("{other:?}")}),
    }
}

fn item_json(item: &irontomb_core::operations::Item, project: Id, revision: u64) -> Value {
    json!({
        "id": item.id.get(),
        "project": project.get(),
        "author": item.author.get(),
        "title": item.title,
        "description": item.description,
        "state": item.state.get(),
        "rank": item.rank,
        "revision": revision,
        "comments": item.comments.iter().map(|comment| json!({
            "author": comment.author.get(),
            "body": comment.body
        })).collect::<Vec<_>>()
    })
}

fn find_item(
    loaded: &super::hydrate::Loaded,
    workspace: Id,
    actor: Id,
    project: Id,
    item: Id,
) -> Result<&irontomb_core::operations::Item, Error> {
    loaded
        .workspace
        .items(workspace, actor, project)?
        .into_iter()
        .find(|candidate| candidate.id == item)
        .ok_or(Error::NotFound)
}

fn search(store: &Store, args: SearchArgs) -> Result<Value, Value> {
    let actor =
        parse_id(args.actor).map_err(|message| json!({"code":"Invalid","message":message}))?;
    let archive =
        load_archive(store).map_err(|message| json!({"code":"Store","message":message}))?;
    let loaded =
        load(&archive.payload).map_err(|message| json!({"code":"Store","message":message}))?;
    let query = args.query.unwrap_or_default().trim().to_lowercase();
    let matches = |text: &str| query.is_empty() || text.to_lowercase().contains(&query);
    let mut found = Vec::new();
    let projects: Vec<_> = if let Some(project) = args.project {
        vec![parse_id(project).map_err(|message| json!({"code":"Invalid","message":message}))?]
    } else {
        archive
            .payload
            .projects
            .iter()
            .map(|project| project.id)
            .collect()
    };
    for project in projects {
        let items = loaded
            .workspace
            .items(archive.payload.workspace, actor, project)
            .map_err(structured)?;
        for item in items {
            if matches(&item.title)
                || matches(&item.description)
                || item.comments.iter().any(|comment| matches(&comment.body))
                || item.id.get().to_string() == query
            {
                found.push(item_json(item, project, loaded.workspace.revision()));
            }
        }
    }
    Ok(json!({"revision": loaded.workspace.revision(), "items": found}))
}

fn mutate(store: &mut Store, actor: Id, command: Command) -> Result<Value, Value> {
    let archive =
        load_archive(store).map_err(|message| json!({"code":"Store","message":message}))?;
    let mut loaded =
        load(&archive.payload).map_err(|message| json!({"code":"Store","message":message}))?;
    let before = archive.clone();
    match loaded.workspace.apply(actor, command.clone()) {
        Ok(revision) => {
            if !loaded
                .receipts
                .iter()
                .any(|receipt| receipt.operation == command.operation)
            {
                loaded.receipts.push(Receipt {
                    operation: command.operation,
                    actor,
                    revision,
                    command: command.clone(),
                });
            }
            let mut payload = archive.payload;
            write_items(&mut payload, &loaded)
                .map_err(|message| json!({"code":"Store","message":message}))?;
            let next = Archive::from_payload(payload)
                .map_err(|message| json!({"code":"Store","message":message}))?;
            save_archive(store, &next)
                .map_err(|message| json!({"code":"Store","message":message}))?;
            let project = match &command.action {
                Action::Create { project, .. }
                | Action::Edit { project, .. }
                | Action::Comment { project, .. } => *project,
                _ => return Err(json!({"code":"Invalid","message":"Unsupported action"})),
            };
            let item_id = match &command.action {
                Action::Create { item, .. }
                | Action::Edit { item, .. }
                | Action::Comment { item, .. } => *item,
                _ => return Err(json!({"code":"Invalid","message":"Unsupported action"})),
            };
            let item = find_item(&loaded, command.workspace, actor, project, item_id)
                .map_err(structured)?;
            Ok(item_json(item, project, revision))
        }
        Err(error) => {
            let unchanged =
                load_archive(store).map_err(|message| json!({"code":"Store","message":message}))?;
            if unchanged.payload != before.payload {
                return Err(
                    json!({"code":"Store","message":"Rejected write changed stored state"}),
                );
            }
            Err(structured(error))
        }
    }
}

pub fn call(store: &mut Store, name: &str, arguments: Value) -> Result<Value, Value> {
    match name {
        "search" => {
            let args = serde_json::from_value(arguments)
                .map_err(|error| json!({"code":"Invalid","message":error.to_string()}))?;
            search(store, args)
        }
        "create" => {
            let args: CreateArgs = serde_json::from_value(arguments)
                .map_err(|error| json!({"code":"Invalid","message":error.to_string()}))?;
            let archive =
                load_archive(store).map_err(|message| json!({"code":"Store","message":message}))?;
            mutate(
                store,
                parse_id(args.actor)
                    .map_err(|message| json!({"code":"Invalid","message":message}))?,
                Command {
                    workspace: archive.payload.workspace,
                    operation: parse_id(args.operation)
                        .map_err(|message| json!({"code":"Invalid","message":message}))?,
                    expected_revision: args.expected_revision,
                    action: Action::Create {
                        project: parse_id(args.project)
                            .map_err(|message| json!({"code":"Invalid","message":message}))?,
                        item: parse_id(args.item)
                            .map_err(|message| json!({"code":"Invalid","message":message}))?,
                        title: args.title,
                        state: parse_id(args.state)
                            .map_err(|message| json!({"code":"Invalid","message":message}))?,
                        rank: args.rank,
                    },
                },
            )
        }
        "update" => {
            let args: UpdateArgs = serde_json::from_value(arguments)
                .map_err(|error| json!({"code":"Invalid","message":error.to_string()}))?;
            let archive =
                load_archive(store).map_err(|message| json!({"code":"Store","message":message}))?;
            mutate(
                store,
                parse_id(args.actor)
                    .map_err(|message| json!({"code":"Invalid","message":message}))?,
                Command {
                    workspace: archive.payload.workspace,
                    operation: parse_id(args.operation)
                        .map_err(|message| json!({"code":"Invalid","message":message}))?,
                    expected_revision: args.expected_revision,
                    action: Action::Edit {
                        project: parse_id(args.project)
                            .map_err(|message| json!({"code":"Invalid","message":message}))?,
                        item: parse_id(args.item)
                            .map_err(|message| json!({"code":"Invalid","message":message}))?,
                        title: args.title,
                        description: args.description,
                    },
                },
            )
        }
        "comment" => {
            let args: CommentArgs = serde_json::from_value(arguments)
                .map_err(|error| json!({"code":"Invalid","message":error.to_string()}))?;
            let archive =
                load_archive(store).map_err(|message| json!({"code":"Store","message":message}))?;
            mutate(
                store,
                parse_id(args.actor)
                    .map_err(|message| json!({"code":"Invalid","message":message}))?,
                Command {
                    workspace: archive.payload.workspace,
                    operation: parse_id(args.operation)
                        .map_err(|message| json!({"code":"Invalid","message":message}))?,
                    expected_revision: args.expected_revision,
                    action: Action::Comment {
                        project: parse_id(args.project)
                            .map_err(|message| json!({"code":"Invalid","message":message}))?,
                        item: parse_id(args.item)
                            .map_err(|message| json!({"code":"Invalid","message":message}))?,
                        body: args.body,
                    },
                },
            )
        }
        _ => Err(json!({"code":"Invalid","message":"Unknown tool"})),
    }
}
