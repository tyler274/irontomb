use irontomb_core::pr::{
    CiCheckRun, CiStatus, DiffHunk, InlineReviewComment, PrState, PullRequest, ReviewVerdict,
    UntrustedText, build_continuation_prompt, build_side_by_side_rows, sanitize_https_url,
};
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
    PrList {
        state: Option<PrState>,
    },
    PrCreate {
        id: u64,
        number: u64,
        title: String,
        body: String,
        author: String,
        head_ref: String,
        head_oid: String,
        base_ref: String,
        work_item_refs: Option<Vec<String>>,
    },
    PrDiff {
        pull_request_id: u64,
        hunk: Option<DiffHunk>,
    },
    PrReviewComment {
        id: u64,
        pull_request_id: u64,
        hunk_id: u64,
        line_number: u32,
        author: String,
        body: String,
        verdict: ReviewVerdict,
    },
    PrChecks {
        pull_request_id: u64,
        check_id: Option<u64>,
        commit_oid: Option<String>,
        name: Option<String>,
        status: Option<CiStatus>,
        summary: Option<String>,
        details_url: Option<String>,
    },
    PrContinuationPrompt {
        pull_request_id: u64,
    },
}

fn tools() -> Value {
    let id = json!({"type":"integer","minimum":1});
    let status = json!({"type":"string","enum":Status::ALL});
    let pr_state = json!({"type":"string","enum":["open","draft","merged","closed"]});
    let ci_status = json!({"type":"string","enum":["queued","running","success","failure","cancelled","skipped"]});
    let verdict = json!({"type":"string","enum":["comment","approved","changes_requested"]});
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
        tool("comment", "Append a comment to an issue.", json!({"id":id,"body":text}), &["id","body"]),
        tool("pr_list", "List stored pull requests, optionally filtered by state.", json!({"state":pr_state}), &[]),
        tool("pr_create", "Create or update a pull request (stored as external untrusted text).", json!({
            "id":id,"number":id,"title":text,"body":text,"author":text,
            "head_ref":text,"head_oid":text,"base_ref":text,
            "work_item_refs":{"type":"array","items":text}
        }), &["id","number","title","body","author","head_ref","head_oid","base_ref"]),
        tool("pr_diff", "List diff hunks and paired side-by-side rows for a PR; optionally upsert a hunk.", json!({
            "pull_request_id":id,"hunk":{"type":"object"}
        }), &["pull_request_id"]),
        tool("pr_review_comment", "Add an inline review comment (stored as external untrusted text).", json!({
            "id":id,"pull_request_id":id,"hunk_id":id,"line_number":id,"author":text,"body":text,"verdict":verdict
        }), &["id","pull_request_id","hunk_id","line_number","author","body","verdict"]),
        tool("pr_checks", "List or record a CI check run and evaluate the fail-closed merge gate (non-owner).", json!({
            "pull_request_id":id,"check_id":id,"commit_oid":text,"name":text,
            "status":ci_status,"summary":text,"details_url":text
        }), &["pull_request_id"]),
        tool("pr_continuation_prompt", "Return a fenced data-only AI continuation prompt panel for a PR.", json!({
            "pull_request_id":id
        }), &["pull_request_id"])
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
    match tool {
        Tool::Search { query, status } => {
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
        Tool::PrList { state } => return Ok(json!(db.list_pull_requests(state)?)),
        Tool::PrCreate {
            id,
            number,
            title,
            body,
            author,
            head_ref,
            head_oid,
            base_ref,
            work_item_refs,
        } => {
            let pr = PullRequest {
                id,
                number,
                state: PrState::Open,
                title: UntrustedText::from_external(title),
                body: UntrustedText::from_external(body),
                author,
                head_ref,
                head_oid,
                base_ref,
                work_item_refs: work_item_refs.unwrap_or_default(),
                revision: 1,
            };
            db.upsert_pull_request(&pr)?;
            return Ok(json!(pr));
        }
        Tool::PrDiff {
            pull_request_id,
            hunk,
        } => {
            if let Some(h) = hunk {
                db.upsert_diff_hunk(&h)?;
            }
            let hunks = db.list_diff_hunks(pull_request_id)?;
            let views: Vec<Value> = hunks
                .iter()
                .map(|h| {
                    json!({
                        "hunk": h,
                        "side_by_side": build_side_by_side_rows(h)
                    })
                })
                .collect();
            return Ok(json!(views));
        }
        Tool::PrReviewComment {
            id,
            pull_request_id,
            hunk_id,
            line_number,
            author,
            body,
            verdict,
        } => {
            let comment = InlineReviewComment {
                id,
                pull_request_id,
                hunk_id,
                line_number,
                author,
                body: UntrustedText::from_external(body),
                verdict,
                resolved: false,
                created_at_secs: 0,
            };
            db.add_inline_review_comment(&comment)?;
            return Ok(json!(comment));
        }
        Tool::PrChecks {
            pull_request_id,
            check_id,
            commit_oid,
            name,
            status,
            summary,
            details_url,
        } => {
            if let (Some(id), Some(oid), Some(name), Some(status), Some(summary)) =
                (check_id, commit_oid, name, status, summary)
            {
                let check = CiCheckRun {
                    id,
                    pull_request_id,
                    commit_oid: oid,
                    name,
                    status,
                    summary: UntrustedText::from_bot(summary),
                    details_url: sanitize_https_url(details_url.as_deref()),
                };
                db.upsert_ci_check_run(&check)?;
            }
            let pr = db
                .get_pull_request(pull_request_id)?
                .ok_or_else(|| format!("Pull request {pull_request_id} not found"))?;
            let checks = db.list_ci_check_runs(pull_request_id)?;
            // MCP tool calls are never treated as verified owner merge approvals.
            let gate = db.evaluate_pr_merge_gate(pull_request_id, false, &pr.head_oid)?;
            return Ok(json!({"checks": checks, "merge_gate": gate}));
        }
        Tool::PrContinuationPrompt { pull_request_id } => {
            let pr = db
                .get_pull_request(pull_request_id)?
                .ok_or_else(|| format!("Pull request {pull_request_id} not found"))?;
            let comments = db.list_inline_review_comments(pull_request_id)?;
            let checks = db.list_ci_check_runs(pull_request_id)?;
            return Ok(json!({
                "untrusted_data_only": true,
                "prompt": build_continuation_prompt(&pr, &comments, &checks)
            }));
        }
        _ => {}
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
            _ => unreachable!(),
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
