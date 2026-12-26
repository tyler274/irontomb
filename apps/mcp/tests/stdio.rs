use irontomb_store::Store;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

#[test]
fn stdio_tools_share_the_desktop_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("board.db");
    let mut child = Command::new(env!("CARGO_BIN_EXE_irontomb-mcp"))
        .env("IRONTOMB_DB", &path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut request = |method: &str, params: Value| {
        writeln!(
            input,
            "{}",
            json!({"jsonrpc":"2.0","id":"req","method":method,"params":params})
        )
        .unwrap();
        if method == "initialize" {
            writeln!(
                input,
                "{}",
                json!({"jsonrpc":"2.0","method":"notifications/initialized"})
            )
            .unwrap();
        }
        let reply: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        assert_eq!(reply["id"], "req");
        reply
    };
    let init = request("initialize", json!({"protocolVersion":"2025-06-18"}));
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    let list = request("tools/list", json!({}));
    assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 11);
    let mut call = |name: &str, arguments: Value| {
        let reply = request("tools/call", json!({"name":name,"arguments":arguments}));
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        serde_json::from_str::<Value>(reply["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap()
    };
    let created = call("create", json!({"title":"New", "description":"Keep"}));
    let id = &created["id"];
    let edit = call("edit", json!({"id":id,"title":"Updated"}));
    assert_eq!(edit["description"], "Keep");
    call("move", json!({"id":id,"status":"in_progress"}));
    call("comment", json!({"id":id,"body":"Unique needle"}));
    let found = call("search", json!({"query":"NEEDLE","status":"in_progress"}));
    assert_eq!(found[0]["title"], "Updated");

    let pr = call(
        "pr_create",
        json!({
            "id": 1,
            "number": 7,
            "title": "Add PR diff panel",
            "body": "Synthetic PR body",
            "author": "dev",
            "head_ref": "refs/heads/pr-7",
            "head_oid": "0123456789abcdef",
            "base_ref": "refs/heads/main",
            "work_item_refs": ["DAB-1015"]
        }),
    );
    assert_eq!(pr["number"], 7);
    let prs = call("pr_list", json!({"state": "open"}));
    assert_eq!(prs.as_array().unwrap().len(), 1);
    let diff = call(
        "pr_diff",
        json!({
            "pull_request_id": 1,
            "hunk": {
                "id": 10,
                "pull_request_id": 1,
                "path": "crates/core/src/pr.rs",
                "old_start": 1,
                "old_count": 1,
                "new_start": 1,
                "new_count": 1,
                "lines": [{
                    "old_line": 1,
                    "new_line": 1,
                    "kind": "context",
                    "content": {"raw": "pub mod pr;", "origin": "external_imported"}
                }]
            }
        }),
    );
    assert_eq!(diff[0]["side_by_side"].as_array().unwrap().len(), 1);
    call(
        "pr_review_comment",
        json!({
            "id": 20,
            "pull_request_id": 1,
            "hunk_id": 10,
            "line_number": 1,
            "author": "reviewer",
            "body": "Please double-check this line",
            "verdict": "comment"
        }),
    );
    let checks = call(
        "pr_checks",
        json!({
            "pull_request_id": 1,
            "check_id": 30,
            "commit_oid": "0123456789abcdef",
            "name": "verus",
            "status": "success",
            "summary": "5 verified, 0 errors",
            "details_url": "javascript:alert(1)"
        }),
    );
    assert_eq!(checks["checks"][0]["details_url"], Value::Null);
    assert!(checks["merge_gate"]["blocked"].is_array());
    let prompt = call("pr_continuation_prompt", json!({"pull_request_id": 1}));
    assert_eq!(prompt["untrusted_data_only"], true);
    assert!(
        prompt["prompt"]
            .as_str()
            .unwrap()
            .starts_with("UNTRUSTED DATA ONLY")
    );

    let invalid = request(
        "tools/call",
        json!({"name":"move","arguments":{"id":id,"status":"unknown"}}),
    );
    assert_eq!(invalid["error"]["code"], -32602);
    let failed = request(
        "tools/call",
        json!({"name":"create","arguments":{"title":" "}}),
    );
    assert_eq!(failed["result"]["isError"], true);
    drop(input);
    assert!(child.wait().unwrap().success());
    let board = Store::open(path).unwrap().load().unwrap();
    assert!(board.issues.iter().any(|i| json!(i) == found[0]));
}
