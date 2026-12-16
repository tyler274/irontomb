use super::*;
use std::os::unix::fs::{MetadataExt, symlink};

const A: &str = "00000000-0000-4000-8000-000000000001";
const B: &str = "00000000-0000-4000-8000-000000000002";

fn row(kind: &str) -> Value {
    let date = "2026-01-01T00:00:00Z";
    match kind {
        "teams" => json!({"id":A,"key":"SYN","name":"Test","archivedAt":null}),
        "projects" => {
            json!({"id":A,"name":"Test","description":"","url":"https://example.invalid/p",
            "archivedAt":null,"teams":{"nodes":[{"id":B}],"pageInfo":{"hasNextPage":false}}})
        }
        "issues" => json!({"id":A,"identifier":"SYN-1","title":"Test","description":null,
            "url":"https://example.invalid/i","priority":2.0,"createdAt":date,"updatedAt":date,
            "archivedAt":null,"state":{"id":B,"name":"New","type":"backlog"},"team":{"id":B},
            "project":null,"assignee":null,"parent":null,"cycle":null,
            "labels":{"nodes":[{"id":B,"name":"test"}],"pageInfo":{"hasNextPage":false}}}),
        "comments" => json!({"id":A,"body":"Test","createdAt":date,"updatedAt":date,
            "archivedAt":null,"user":null,"issue":null}),
        _ => panic!("unknown kind"),
    }
}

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
                    page(query, json!([row("teams")]), Some("next"))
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
                let mut archived = row("teams");
                archived["id"] = json!(B);
                archived["archivedAt"] = json!("2026-01-01T00:00:00Z");
                page(q, json!([row("teams"), archived]), None)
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
    assert_eq!(
        state.entities["teams"][B]["archivedAt"],
        "2026-01-01T00:00:00Z"
    );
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
                let mut reply = page(q, json!([row("teams")]), None)?;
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
fn writer_releases_lock_while_inherited_descriptor_is_open() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("run");
    let (_, writer) = private_dir(&root).unwrap();
    // Like fork before exec, try_clone retains the same open file description.
    let inherited = writer.0.try_clone().unwrap();
    assert_eq!(private_dir(&root).err(), Some(Failure::Storage));
    drop(writer);
    let next = private_dir(&root).unwrap();
    drop(inherited);
    assert_eq!(private_dir(&root).err(), Some(Failure::Storage));
    drop(next);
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
fn reject_final_symlink_even_with_trailing_separators() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    fs::create_dir(&repo).unwrap();
    let target = repo.join("private");
    drop(private_dir(&target).unwrap());
    let link = temp.path().join("link");
    symlink(&target, &link).unwrap();
    for in_git in [true, false] {
        if in_git {
            fs::create_dir(repo.join(".git")).unwrap();
        } else {
            fs::remove_dir(repo.join(".git")).unwrap();
        }
        for suffix in ["/", "///", "/./", ""] {
            let path = format!("{}{suffix}", link.display());
            let result = capture(Path::new(&path), |q| page(q, json!([]), None), no_wait);
            assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
            assert_eq!(result.err(), Some(Failure::Storage));
        }
    }
}

#[test]
fn incomplete_nested_pages_do_not_advance() {
    for (kind, field) in [("projects", "teams"), ("issues", "labels")] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("run");
        let file = root.join("snapshot.json");
        let valid = row(kind);
        let result = capture(
            &root,
            |q| {
                if q["query"]
                    .as_str()
                    .unwrap()
                    .contains(&format!("{kind}(first:"))
                {
                    if q["variables"]["after"].is_null() {
                        return page(q, json!([valid]), Some("saved"));
                    }
                    return status(403);
                }
                page(q, json!([]), None)
            },
            no_wait,
        );
        assert_eq!(result.err(), Some(Failure::Access));
        let before = fs::read(&file).unwrap();
        for case in 0..8 {
            let mut bad = valid.clone();
            match case {
                0 => bad[field]["nodes"] = Value::Null,
                1 => {
                    bad.as_object_mut().unwrap().remove(field);
                }
                2 => bad[field]["nodes"] = json!([null]),
                3 => bad[field]["nodes"][0]["id"] = json!("invalid"),
                4 => bad[field]["pageInfo"] = Value::Null,
                5 => bad[field]["pageInfo"]["hasNextPage"] = json!(true),
                6 => bad[field]["nodes"] = json!({}),
                _ if kind == "issues" => bad[field]["nodes"] = json!([{"id":B}]),
                _ => continue,
            }
            let result = capture(
                &root,
                |q| {
                    assert_eq!(q["variables"]["after"], "saved");
                    page(q, json!([bad]), None)
                },
                no_wait,
            );
            assert_eq!(result.err(), Some(Failure::Incomplete));
            assert_eq!(fs::read(&file).unwrap(), before);
        }
    }
}

#[test]
fn selected_fields_must_be_present_and_typed() {
    for (kind, _) in CONNECTIONS {
        let valid = row(kind);
        assert_eq!(validate_row(kind, &valid).unwrap(), A);
        assert_eq!(
            validate_row(kind, &json!({"id":A})),
            Err(Failure::Incomplete)
        );
        for field in valid.as_object().unwrap().keys() {
            let mut bad = valid.clone();
            bad.as_object_mut().unwrap().remove(field);
            assert_eq!(
                validate_row(kind, &bad),
                Err(Failure::Incomplete),
                "missing {kind}.{field}"
            );
            bad[field] = json!(true);
            assert_eq!(
                validate_row(kind, &bad),
                Err(Failure::Incomplete),
                "boolean {kind}.{field}"
            );
            if !valid[field].is_null() {
                bad[field] = Value::Null;
                assert_eq!(
                    validate_row(kind, &bad),
                    Err(Failure::Incomplete),
                    "null {kind}.{field}"
                );
            }
        }
    }
    for (kind, fields) in [
        (
            "issues",
            &["state", "team", "assignee", "cycle", "parent", "project"][..],
        ),
        ("comments", &["issue", "user"][..]),
    ] {
        for field in fields {
            let mut item = row(kind);
            item[*field] = json!({"id":B,"name":"New","type":"backlog"});
            assert_eq!(validate_row(kind, &item).unwrap(), A);
            item[*field]["id"] = json!("bad");
            assert_eq!(validate_row(kind, &item), Err(Failure::Incomplete));
        }
    }
    for field in ["name", "type"] {
        let mut item = row("issues");
        item["state"].as_object_mut().unwrap().remove(field);
        assert_eq!(validate_row("issues", &item), Err(Failure::Incomplete));
        item["state"][field] = json!(1);
        assert_eq!(validate_row("issues", &item), Err(Failure::Incomplete));
    }
}

#[test]
fn id_only_comment_preserves_checkpoint_and_nullable_rows_replay() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("run");
    let file = root.join("snapshot.json");
    let mut kinds = CONNECTIONS.into_iter();
    let result = capture(
        &root,
        |q| {
            let (kind, _) = kinds.next().unwrap();
            if kind == "comments" {
                return status(403);
            }
            page(q, json!([row(kind)]), None)
        },
        no_wait,
    );
    assert_eq!(result.err(), Some(Failure::Access));
    let before = fs::read(&file).unwrap();
    let bad = capture(
        &root,
        |q| page(q, json!([row("comments"), {"id":B}]), None),
        no_wait,
    );
    assert_eq!(bad.err(), Some(Failure::Incomplete));
    assert_eq!(fs::read(&file).unwrap(), before);
    let complete = capture(&root, |q| page(q, json!([row("comments")]), None), no_wait).unwrap();
    let replay = capture(&root, |_| panic!(), no_wait).unwrap();
    assert_eq!(digest(&complete).unwrap(), digest(&replay).unwrap());
}

#[test]
fn reject_checksummed_malformed_selections_on_replay() {
    for (kind, field) in [
        ("comments", "body"),
        ("teams", "name"),
        ("projects", "description"),
        ("issues", "team"),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("run");
        let file = root.join("snapshot.json");
        let mut snapshot = capture(&root, |q| page(q, json!([]), None), no_wait).unwrap();
        let mut item = row(kind);
        item.as_object_mut().unwrap().remove(field);
        snapshot
            .entities
            .get_mut(kind)
            .unwrap()
            .insert(A.into(), item);
        let bytes = serde_json::to_vec(&Artifact {
            version: 1,
            sha256: digest(&snapshot).unwrap(),
            snapshot,
        })
        .unwrap();
        fs::write(&file, &bytes).unwrap();
        assert_eq!(
            capture(&root, |_| panic!(), no_wait).err(),
            Some(Failure::Integrity)
        );
        assert_eq!(fs::read(file).unwrap(), bytes);
    }
}

#[test]
fn reject_checksummed_incomplete_nested_rows_on_replay() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("run");
    let file = root.join("snapshot.json");
    let mut snapshot = capture(&root, |q| page(q, json!([]), None), no_wait).unwrap();
    let mut project = row("projects");
    project.as_object_mut().unwrap().remove("teams");
    snapshot
        .entities
        .get_mut("projects")
        .unwrap()
        .insert(A.into(), project);
    let bytes = serde_json::to_vec(&Artifact {
        version: 1,
        sha256: digest(&snapshot).unwrap(),
        snapshot,
    })
    .unwrap();
    fs::write(&file, &bytes).unwrap();
    assert_eq!(
        capture(&root, |_| panic!(), no_wait).err(),
        Some(Failure::Integrity)
    );
    assert_eq!(fs::read(file).unwrap(), bytes);
}

fn reject_progress_change(root: &Path, change: impl FnOnce(&mut Snapshot)) {
    let path = root.join("snapshot.json");
    let original = fs::read(&path).unwrap();
    let mut artifact: Artifact = serde_json::from_slice(&original).unwrap();
    change(&mut artifact.snapshot);
    artifact.sha256 = digest(&artifact.snapshot).unwrap();
    let bytes = serde_json::to_vec(&artifact).unwrap();
    fs::write(&path, &bytes).unwrap();
    let result = capture(root, |_| panic!("invalid progress requested data"), no_wait);
    assert_eq!(result.err(), Some(Failure::Integrity));
    assert_eq!(fs::read(&path).unwrap(), bytes);
    fs::write(path, original).unwrap();
}

#[test]
fn reject_completion_with_outstanding_comments_cursor() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("run");
    let result = capture(
        &root,
        |q| {
            if !q["variables"]["after"].is_null() {
                return status(403);
            }
            let comments = q["query"].as_str().unwrap().contains("comments(first:");
            page(q, json!([]), comments.then_some("saved"))
        },
        no_wait,
    );
    assert_eq!(result.err(), Some(Failure::Access));
    let partial = load(&root.join("snapshot.json")).unwrap();
    assert_eq!(partial.finished_connections, 3);
    assert_eq!(partial.cursor.as_deref(), Some("saved"));
    assert!(partial.seen.contains("saved"));
    reject_progress_change(&root, |s| s.finished_connections = 4);
    reject_progress_change(&root, |s| s.seen.clear());
    reject_progress_change(&root, |s| s.cursor = Some("unknown".into()));
    reject_progress_change(&root, |s| {
        s.seen.insert(String::new());
    });
    reject_progress_change(&root, |s| {
        s.cursor = Some(String::new());
        s.seen.insert(String::new());
    });
    reject_progress_change(&root, |s| {
        s.entities.remove("comments");
    });
    reject_progress_change(&root, |s| {
        s.entities.remove("teams");
    });
    reject_progress_change(&root, |s| {
        s.cursor = None;
        s.seen.clear();
    });
    let interrupted = capture(
        &root,
        |q| {
            if q["variables"]["after"] == "saved" {
                return page(q, json!([]), Some("another"));
            }
            status(403)
        },
        no_wait,
    );
    assert_eq!(interrupted.err(), Some(Failure::Access));
    assert_eq!(load(&root.join("snapshot.json")).unwrap().seen.len(), 2);
    let complete = capture(
        &root,
        |q| {
            assert_eq!(q["variables"]["after"], "another");
            page(q, json!([]), None)
        },
        no_wait,
    )
    .unwrap();
    assert_eq!(complete.finished_connections, 4);
    assert!(complete.seen.is_empty() && complete.cursor.is_none());
}

#[test]
fn reject_missing_completed_collection_before_reporting() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("run");
    let empty = load(&root.join("snapshot.json")).unwrap();
    assert_eq!(empty.finished_connections, 0);
    assert!(empty.entities.is_empty());
    let complete = capture(&root, |q| page(q, json!([]), None), no_wait).unwrap();
    assert_eq!(complete.entities.len(), 4);
    assert!(complete.entities.values().all(BTreeMap::is_empty));
    reject_progress_change(&root, |s| {
        s.entities.remove("comments");
    });
    reject_progress_change(&root, |s| {
        s.entities.insert("unknown".into(), BTreeMap::new());
    });
    reject_progress_change(&root, |s| s.finished_connections = usize::MAX);
    reject_progress_change(&root, |s| {
        s.seen.insert("stale".into());
    });
    reject_progress_change(&root, |s| s.viewer = None);
    reject_progress_change(&root, |s| s.organization = Some("invalid".into()));
    reject_progress_change(&root, |s| *s = Snapshot::default());
    let replay = capture(&root, |_| panic!(), no_wait).unwrap();
    assert_eq!(digest(&complete).unwrap(), digest(&replay).unwrap());
}

#[test]
fn reject_future_or_substituted_collection_at_boundary() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("run");
    let result = capture(
        &root,
        |q| {
            if q["query"].as_str().unwrap().contains("teams(first:") {
                page(q, json!([]), None)
            } else {
                status(403)
            }
        },
        no_wait,
    );
    assert_eq!(result.err(), Some(Failure::Access));
    reject_progress_change(&root, |s| {
        s.entities.insert("issues".into(), BTreeMap::new());
    });
    reject_progress_change(&root, |s| {
        s.entities.remove("teams");
        s.entities.insert("projects".into(), BTreeMap::new());
    });
    reject_progress_change(&root, |s| {
        s.seen.insert("stale".into());
    });
    capture(&root, |q| page(q, json!([]), None), no_wait).unwrap();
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
