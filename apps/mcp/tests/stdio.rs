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
    assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 5);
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
