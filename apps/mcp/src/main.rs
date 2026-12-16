use irontomb_core::{Board, Status};
use irontomb_store::Store;
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};

#[derive(Deserialize)]
#[serde(
    tag = "name",
    content = "arguments",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum Tool {
    Search {
        query: Option<String>,
        status: Option<Status>,
    },
    Create {
        title: String,
        description: Option<String>,
    },
    Move {
        id: u64,
        status: Status,
    },
    Edit {
        id: u64,
        title: Option<String>,
        description: Option<String>,
    },
    Comment {
        id: u64,
        body: String,
    },
}

fn tools() -> Value {
    let id = json!({"type":"integer","minimum":1});
    let status = json!({"type":"string","enum":Status::ALL});
    let text = json!({"type":"string"});
    let tool = |name: &str, description: &str, properties: Value, required: &[&str]| {
        json!({"name":name,"description":description,"inputSchema":{
            "type":"object","properties":properties,"required":required,"additionalProperties":false
        }})
    };
    json!({"tools":[
        tool("search", "Find issues by text and/or status; omit both to list all.", json!({"query":text,"status":status}), &[]),
        tool("create", "Create a to-do issue.", json!({"title":text,"description":text}), &["title"]),
        tool("move", "Move an issue to a different status.", json!({"id":id,"status":status}), &["id","status"]),
        tool("edit", "Update the title, description, or both.", json!({"id":id,"title":text,"description":text}), &["id"]),
        tool("comment", "Append a comment to an issue.", json!({"id":id,"body":text}), &["id","body"])
    ]})
}

fn issue(board: &Board, id: u64) -> Result<&irontomb_core::Issue, String> {
    board
        .issues
        .iter()
        .find(|i| i.id == id)
        .ok_or_else(|| format!("Issue {id} not found"))
}

fn call(db: &mut Store, tool: Tool) -> Result<Value, String> {
    if let Tool::Search { query, status } = tool {
        let board = db.load()?;
        let query = query.unwrap_or_default().trim().to_lowercase();
        let matches = |s: &str| s.to_lowercase().contains(&query);
        return Ok(json!(
            board
                .issues
                .iter()
                .filter(|i| {
                    status.is_none_or(|s| i.status == s)
                        && (matches(&i.title)
                            || matches(&i.description)
                            || i.comments.iter().any(|s| matches(s))
                            || i.id.to_string() == query)
                })
                .collect::<Vec<_>>()
        ));
    }
    db.update(|board| {
        let id = match tool {
            Tool::Create { title, description } => {
                let id = board.create(&title)?;
                if let Some(description) = description {
                    board.edit(id, &title, &description)?;
                }
                id
            }
            Tool::Move { id, status } => {
                board.move_to(id, status)?;
                id
            }
            Tool::Edit {
                id,
                title,
                description,
            } => {
                if title.is_none() && description.is_none() {
                    return Err("Supply title or description".into());
                }
                let current = issue(board, id)?;
                let title = title.unwrap_or_else(|| current.title.clone());
                let description = description.unwrap_or_else(|| current.description.clone());
                board.edit(id, &title, &description)?;
                id
            }
            Tool::Comment { id, body } => {
                board.comment(id, &body)?;
                id
            }
            Tool::Search { .. } => unreachable!(),
        };
        Ok(json!(issue(board, id)?))
    })
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn respond(db: &mut Store, line: &str) -> Option<Value> {
    let Ok(request) = serde_json::from_str::<Value>(line) else {
        return Some(error(&Value::Null, -32700, "Parse error"));
    };
    let id = &request["id"];
    if request["jsonrpc"] != "2.0" || !request["method"].is_string() {
        return Some(error(&Value::Null, -32600, "Invalid request"));
    }
    request.get("id")?; // Notifications never receive a reply or mutate the board.
    let mut params = request["params"].clone();
    let result = match request["method"].as_str()? {
        "initialize" => {
            let version = params["protocolVersion"]
                .as_str()
                .filter(|v| matches!(*v, "2024-11-05" | "2025-03-26" | "2025-06-18"))
                .unwrap_or("2025-11-25");
            json!({"protocolVersion":version,"capabilities":{"tools":{}},
                "serverInfo":{"name":"irontomb-mcp","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => tools(),
        "tools/call" => {
            let Some(object) = params.as_object_mut() else {
                return Some(error(id, -32602, "Expected tool parameters"));
            };
            object.remove("_meta");
            object.entry("arguments").or_insert_with(|| json!({}));
            let tool = match serde_json::from_value(params) {
                Ok(tool) => tool,
                Err(e) => return Some(error(id, -32602, &e.to_string())),
            };
            let (failed, text) = match call(db, tool) {
                Ok(value) => (false, value.to_string()),
                Err(message) => (true, message),
            };
            json!({"content":[{"type":"text","text":text}],"isError":failed})
        }
        _ => return Some(error(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

fn main() -> Result<(), String> {
    let mut db = Store::configured()?;
    let mut output = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        if let Some(reply) = respond(&mut db, &line.map_err(|e| e.to_string())?) {
            writeln!(output, "{reply}")
                .and_then(|_| output.flush())
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
