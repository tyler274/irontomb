use irontomb_backup::{
    Archive, Comment, Item, Member, Payload, Project, Relation, RelationKind, encode_base64,
    fixture_linked_workspace, sha256_hex,
};
use irontomb_core::operations::{Id, Role};
use irontomb_store::Store;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

fn id(value: u64) -> Id {
    Id::new(value).unwrap()
}

fn two_project_archive() -> Archive {
    let base = fixture_linked_workspace().unwrap();
    let mut payload = base.payload;
    payload.members.push(Member {
        user: id(3),
        role: Role::Viewer,
    });
    payload.projects.push(Project {
        id: id(20),
        states: vec![id(21), id(22)],
    });
    payload.items.push(Item {
        id: id(60),
        project: id(20),
        author: id(1),
        title: "Gamma".into(),
        description: "second project".into(),
        state: id(21),
        rank: 1,
        comments: vec![Comment {
            author: id(2),
            body: "linked".into(),
        }],
    });
    payload.relations.push(Relation {
        id: id(71),
        kind: RelationKind::Related,
        from: id(50),
        to: id(60),
    });
    Archive::from_payload(payload).unwrap()
}

struct Client {
    child: std::process::Child,
    input: std::process::ChildStdin,
    lines: std::io::Lines<BufReader<std::process::ChildStdout>>,
}

impl Client {
    fn start(path: &std::path::Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_irontomb-mcp-local"))
            .env("IRONTOMB_DB", path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut client = Self {
            child,
            input,
            lines,
        };
        let init = client.request("initialize", json!({"protocolVersion":"2025-06-18"}));
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        client
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        writeln!(
            self.input,
            "{}",
            json!({"jsonrpc":"2.0","id":"req","method":method,"params":params})
        )
        .unwrap();
        if method == "initialize" {
            writeln!(
                self.input,
                "{}",
                json!({"jsonrpc":"2.0","method":"notifications/initialized"})
            )
            .unwrap();
        }
        let reply: Value = serde_json::from_str(&self.lines.next().unwrap().unwrap()).unwrap();
        assert_eq!(reply["id"], "req");
        reply
    }

    fn call(&mut self, name: &str, arguments: Value) -> Value {
        self.request("tools/call", json!({"name":name,"arguments":arguments}))
    }

    fn ok(&mut self, name: &str, arguments: Value) -> Value {
        let reply = self.call(name, arguments);
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    }

    fn err(&mut self, name: &str, arguments: Value) -> Value {
        let reply = self.call(name, arguments);
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn restore(path: &std::path::Path, archive: &Archive) {
    let mut store = Store::open(path).unwrap();
    store.restore_archive(&archive.to_vec().unwrap()).unwrap();
}

fn payload(path: &std::path::Path) -> Payload {
    Archive::from_slice(&Store::open(path).unwrap().export_archive().unwrap())
        .unwrap()
        .payload
}

#[test]
fn local_search_observes_desktop_changes_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("board.sqlite3");
    restore(&path, &two_project_archive());
    {
        let mut client = Client::start(&path);
        let found = client.ok("search", json!({"actor":1,"query":"Gamma"}));
        assert_eq!(found["items"][0]["id"], 60);
        assert_eq!(found["items"][0]["author"], 1);
        let revision = found["revision"].as_u64().unwrap();
        client.ok(
            "comment",
            json!({
                "actor":1,"operation":940,"expected_revision":revision,
                "project":10,"item":40,"body":"mcp-before-desktop"
            }),
        );
    }
    let mut changed = payload(&path);
    assert!(!changed.receipts.is_empty());
    changed
        .items
        .iter_mut()
        .find(|item| item.id == id(40))
        .unwrap()
        .title = "Alpha desktop".into();
    restore(&path, &Archive::from_payload(changed).unwrap());
    let mut client = Client::start(&path);
    let found = client.ok("search", json!({"actor":1,"query":"desktop"}));
    assert_eq!(found["items"][0]["id"], 40);
    assert_eq!(found["items"][0]["title"], "Alpha desktop");
    assert_eq!(found["items"][0]["author"], 1);
}

#[test]
fn local_writes_retain_ids_and_authors() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("board.sqlite3");
    restore(&path, &two_project_archive());
    let mut client = Client::start(&path);
    let revision = client.ok("search", json!({"actor":2,"query":""}))["revision"]
        .as_u64()
        .unwrap();
    let created = client.ok(
        "create",
        json!({
            "actor":2,"operation":900,"expected_revision":revision,
            "project":20,"item":61,"title":"Delta","state":21,"rank":2
        }),
    );
    assert_eq!(created["id"], 61);
    assert_eq!(created["author"], 2);
    let updated = client.ok(
        "update",
        json!({
            "actor":2,"operation":901,"expected_revision":created["revision"],
            "project":20,"item":61,"title":"Delta edited","description":"kept"
        }),
    );
    assert_eq!(updated["id"], 61);
    assert_eq!(updated["author"], 2);
    let commented = client.ok(
        "comment",
        json!({
            "actor":2,"operation":902,"expected_revision":updated["revision"],
            "project":20,"item":61,"body":"from editor"
        }),
    );
    assert_eq!(commented["comments"][0]["author"], 2);
    let stored = payload(&path);
    let item = stored.items.iter().find(|item| item.id == id(61)).unwrap();
    assert_eq!(item.author, id(2));
    assert_eq!(item.comments[0].author, id(2));
}

#[test]
fn local_retries_do_not_duplicate_comments() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("board.sqlite3");
    restore(&path, &two_project_archive());
    let mut client = Client::start(&path);
    let revision = client.ok("search", json!({"actor":1}))["revision"]
        .as_u64()
        .unwrap();
    let args = json!({
        "actor":1,"operation":910,"expected_revision":revision,
        "project":10,"item":40,"body":"once"
    });
    let first = client.ok("comment", args.clone());
    let second = client.ok("comment", args);
    assert_eq!(first["revision"], second["revision"]);
    let stored = payload(&path);
    let item = stored.items.iter().find(|item| item.id == id(40)).unwrap();
    assert_eq!(
        item.comments
            .iter()
            .filter(|comment| comment.body == "once")
            .count(),
        1
    );
}

#[test]
fn local_retries_after_desktop_edit_do_not_duplicate_comments() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("board.sqlite3");
    restore(&path, &two_project_archive());
    let args = {
        let mut client = Client::start(&path);
        let revision = client.ok("search", json!({"actor":1}))["revision"]
            .as_u64()
            .unwrap();
        let args = json!({
            "actor":1,"operation":910,"expected_revision":revision,
            "project":10,"item":40,"body":"once"
        });
        client.ok("comment", args.clone());
        args
    };
    let mut changed = payload(&path);
    changed
        .items
        .iter_mut()
        .find(|item| item.id == id(40))
        .unwrap()
        .title = "Alpha desktop".into();
    restore(&path, &Archive::from_payload(changed).unwrap());
    let mut client = Client::start(&path);
    let found = client.ok("search", json!({"actor":1,"query":"desktop"}));
    assert_eq!(found["items"][0]["title"], "Alpha desktop");
    let retry = client.ok("comment", args);
    assert_eq!(retry["title"], "Alpha desktop");
    let stored = payload(&path);
    let item = stored.items.iter().find(|item| item.id == id(40)).unwrap();
    assert_eq!(item.title, "Alpha desktop");
    assert_eq!(
        item.comments
            .iter()
            .filter(|comment| comment.body == "once")
            .count(),
        1
    );
}

#[test]
fn local_duplicate_create_request_keeps_one_item() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("board.sqlite3");
    restore(&path, &two_project_archive());
    let mut client = Client::start(&path);
    let revision = client.ok("search", json!({"actor":1}))["revision"]
        .as_u64()
        .unwrap();
    let args = json!({
        "actor":1,"operation":920,"expected_revision":revision,
        "project":10,"item":41,"title":"Once","state":11,"rank":3
    });
    let first = client.ok("create", args.clone());
    let second = client.ok("create", args);
    assert_eq!(first["id"], 41);
    assert_eq!(second["id"], 41);
    assert_eq!(
        payload(&path)
            .items
            .iter()
            .filter(|item| item.id == id(41))
            .count(),
        1
    );
}

#[test]
fn local_invalid_or_forbidden_requests_leave_state_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("board.sqlite3");
    restore(&path, &two_project_archive());
    let mut client = Client::start(&path);
    let before = payload(&path);
    let revision = client.ok("search", json!({"actor":1}))["revision"]
        .as_u64()
        .unwrap();
    let stale = client.err(
        "update",
        json!({
            "actor":1,"operation":930,"expected_revision":0,
            "project":10,"item":40,"title":"stale","description":"nope"
        }),
    );
    assert_eq!(stale["code"], "Stale");
    let denied = client.err(
        "comment",
        json!({
            "actor":3,"operation":931,"expected_revision":revision,
            "project":10,"item":40,"body":"viewer"
        }),
    );
    assert_eq!(denied["code"], "Forbidden");
    let invalid = client.err(
        "create",
        json!({
            "actor":1,"operation":932,"expected_revision":revision,
            "project":10,"item":42,"title":" ","state":11,"rank":1
        }),
    );
    assert_eq!(invalid["code"], "InvalidText");
    assert_eq!(payload(&path), before);
}

#[test]
fn local_fixture_keeps_asset_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("board.sqlite3");
    let archive = two_project_archive();
    assert_eq!(archive.payload.projects.len(), 2);
    restore(&path, &archive);
    let mut client = Client::start(&path);
    let revision = client.ok("search", json!({"actor":1}))["revision"]
        .as_u64()
        .unwrap();
    client.ok(
        "create",
        json!({
            "actor":1,"operation":950,"expected_revision":revision,
            "project":10,"item":43,"title":"Keep assets","state":11,"rank":4
        }),
    );
    let stored = payload(&path);
    assert_eq!(stored.assets, archive.payload.assets);
    assert_eq!(stored.relations, archive.payload.relations);
    assert_eq!(
        stored.assets[0].sha256,
        sha256_hex(b"synthetic-asset-bytes")
    );
    assert_eq!(
        stored.assets[0].bytes,
        encode_base64(b"synthetic-asset-bytes")
    );
}
