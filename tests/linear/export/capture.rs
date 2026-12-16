use super::*;
use std::os::unix::fs::{MetadataExt, symlink};

const A: &str = "00000000-0000-4000-8000-000000000001";
const B: &str = "00000000-0000-4000-8000-000000000002";

fn page(query: &Value, nodes: Value, next: Option<&str>) -> Result<Response> {
    let text = query["query"].as_str().unwrap();
    assert!(text.starts_with("query Snapshot") && text.contains("includeArchived: true"));
    let (kind, _) = CONNECTIONS
        .iter()
        .find(|(kind, _)| text.contains(&format!("{kind}(first:")))
        .unwrap();
    Ok(Response {
        status: 200,
        delay: 0,
        body: json!({"data":{"viewer":{"id":A,"organization":{"id":B}},(*kind):{"nodes":nodes,"pageInfo":{"hasNextPage":next.is_some(),"endCursor":next}}}}),
    })
}
fn status(code: u16) -> Result<Response> {
    Ok(Response {
        status: code,
        delay: 7,
        body: json!({"message":"synthetic secret"}),
    })
}
#[test]
fn synthetic_https_headers_and_redirects() {
    assert!(
        Command::new("python3")
            .args([
                "-I",
                "-S",
                concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../tests/linear/export/transport.py"
                )
            ])
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .status()
            .unwrap()
            .success()
    );
}

fn no_wait(_: Duration) {
    panic!("unexpected retry")
}

#[test]
fn resume_after_429_interruption_and_revocation() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("snapshot");
    let file = root.join("snapshot.json");
    let mut calls = 0;
    let mut waits = vec![];
    let first = capture(
        &root,
        |query| {
            calls += 1;
            match calls {
                1 => status(429),
                2 => {
                    assert!(query["variables"]["after"].is_null());
                    page(query, json!([{"id":A}]), Some("next"))
                }
                _ => {
                    assert_eq!(query["variables"]["after"], "next");
                    Err(Failure::RetryLater)
                }
            }
        },
        |d| waits.push(d.as_secs()),
    );
    assert_eq!(first.err(), Some(Failure::RetryLater));
    assert_eq!(waits, [7, 1, 2, 4]);
    assert_eq!(root.metadata().unwrap().mode() & 0o777, 0o700);
    assert_eq!(file.metadata().unwrap().mode() & 0o777, 0o600);
    let before = fs::read(&file).unwrap();
    assert!(!String::from_utf8_lossy(&before).contains("synthetic secret"));
    assert_eq!(load(&file).unwrap().finished_connections, 0);
    for code in [401, 403] {
        let result = capture(
            &root,
            |q| {
                assert_eq!(q["variables"]["after"], "next");
                status(code)
            },
            no_wait,
        );
        assert_eq!(result.err(), Some(Failure::Access));
        assert_eq!(fs::read(&file).unwrap(), before);
    }
    let mut pages = 0;
    let state = capture(
        &root,
        |q| {
            pages += 1;
            if pages == 1 {
                assert_eq!(q["variables"]["after"], "next");
                page(
                    q,
                    json!([{"id":A},{"id":B,"archivedAt":"2026-01-01"}]),
                    None,
                )
            } else {
                assert!(q["variables"]["after"].is_null());
                page(q, json!([]), None)
            }
        },
        no_wait,
    )
    .unwrap();
    assert_eq!(pages, 4);
    assert_eq!(state.entities["teams"].len(), 2);
    assert_eq!(state.entities["teams"][B]["archivedAt"], "2026-01-01");
    let replay = capture(
        &root,
        |_| panic!("completed replay requested data"),
        no_wait,
    )
    .unwrap();
    assert_eq!(digest(&state).unwrap(), digest(&replay).unwrap());
    let mut data: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    data["snapshot"]["finished_connections"] = json!(2);
    fs::write(file, serde_json::to_vec(&data).unwrap()).unwrap();
    assert_eq!(
        capture(&root, |_| panic!(), no_wait).err(),
        Some(Failure::Integrity)
    );
}

#[test]
fn reject_partial_pages_repeated_cursors_and_changed_identity() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("run");
    let file = root.join("snapshot.json");
    let result = capture(&root, |q| page(q, json!([]), Some("same")), no_wait);
    assert_eq!(result.err(), Some(Failure::Incomplete));
    let before = fs::read(&file).unwrap();
    for case in 0..5 {
        let result = capture(
            &root,
            |q| {
                let mut reply = page(q, json!([{"id":A}]), None)?;
                match case {
                    0 => reply.body["errors"] = json!([{"message":"synthetic secret"}]),
                    1 => reply.body["data"]["teams"]["nodes"][0]["id"] = json!("invalid"),
                    2 => reply.body["data"]["teams"]["pageInfo"]["hasNextPage"] = json!(true),
                    3 => reply.body["data"]["teams"]["nodes"] = Value::Null,
                    _ => reply.body["data"]["viewer"]["id"] = json!(B),
                }
                Ok(reply)
            },
            no_wait,
        );
        assert_eq!(
            result.err(),
            Some(if case == 4 {
                Failure::Access
            } else {
                Failure::Incomplete
            })
        );
        assert_eq!(fs::read(&file).unwrap(), before);
    }
}

#[test]
fn refuse_git_symlinks_concurrent_writers_and_public_directories() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("run");
    let dir = private_dir(&root).unwrap();
    assert!(private_dir(&root).is_err());
    drop(dir);
    symlink(&root, temp.path().join("link")).unwrap();
    assert!(private_dir(&temp.path().join("link")).is_err());
    symlink(temp.path().join("missing"), root.join("snapshot.json")).unwrap();
    assert_eq!(
        capture(&root, |_| panic!(), no_wait).err(),
        Some(Failure::Storage)
    );
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(private_dir(&root).is_err());
    fs::write(temp.path().join(".git"), b"worktree marker").unwrap();
    assert!(private_dir(&temp.path().join("new")).is_err());
    assert!(!temp.path().join("new").exists());
}

#[test]
fn refuse_excessive_delay_and_retry_graphql_throttle() {
    let mut attempts = 0;
    let mut waits = vec![];
    let result = fetch(
        &Value::Null,
        &mut |_| {
            attempts += 1;
            Ok(Response {
                status: 200,
                delay: if attempts == 1 { 0 } else { 61 },
                body: json!({"errors":[{"extensions":{"code":"RATELIMITED"}}]}),
            })
        },
        &mut |d| waits.push(d.as_secs()),
    );
    assert_eq!(result.err(), Some(Failure::RetryLater));
    assert_eq!(waits, [1]);
}
