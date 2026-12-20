use irontomb_core::operations::Id;
use irontomb_desktop_ipc::{
    MAIN_WINDOW, MoveItemRequest, Session, parse_import_backup, parse_move_item,
    parse_restore_backup,
};
use irontomb_indexeddb::{decode, ordered_items, replay};
use std::fs;
use tempfile::TempDir;

const FIXTURE: &str = include_str!("../../browser/storage/previous_schema_v1.json");

fn id(value: u64) -> Id {
    Id::new(value).unwrap()
}

fn open_session() -> (TempDir, Session) {
    let dir = TempDir::new().unwrap();
    let session = Session::open(dir.path().join("board.sqlite3")).unwrap();
    (dir, session)
}

fn items(session: &Session) -> Vec<(u64, u64, i64, String, String, Vec<String>)> {
    let encoded = session.export_indexeddb(MAIN_WINDOW).unwrap();
    let record = decode(&encoded).unwrap();
    let workspace = replay(&record).unwrap();
    ordered_items(&workspace, id(1), id(1), id(10))
        .unwrap()
        .into_iter()
        .map(|item| {
            (
                item.id.get(),
                item.state.get(),
                item.rank,
                item.title,
                item.description,
                item.comments.into_iter().map(|(_, body)| body).collect(),
            )
        })
        .collect()
}

fn owner_move(item: u64, state: u64, rank: i64) -> MoveItemRequest {
    MoveItemRequest {
        actor: 1,
        project: 10,
        item,
        state,
        rank,
    }
}

#[test]
fn import_move_restart_and_export_match_indexeddb() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("board.sqlite3");
    let mut session = Session::open(&db).unwrap();
    session.import_browser_backup(MAIN_WINDOW, FIXTURE).unwrap();
    assert_eq!(
        items(&session),
        [
            (
                40,
                11,
                7,
                "earlier".into(),
                "kept".into(),
                vec!["note".into()]
            ),
            (50, 11, 7, "later".into(), "".into(), vec![])
        ]
    );
    session
        .move_item(MAIN_WINDOW, &owner_move(40, 12, 7))
        .unwrap();
    drop(session);

    let restarted = Session::open(&db).unwrap();
    assert_eq!(
        items(&restarted),
        [
            (
                40,
                12,
                7,
                "earlier".into(),
                "kept".into(),
                vec!["note".into()]
            ),
            (50, 11, 7, "later".into(), "".into(), vec![])
        ]
    );
}

#[test]
fn unauthorized_window_does_not_alter_the_database() {
    let (_dir, mut session) = open_session();
    session.import_browser_backup(MAIN_WINDOW, FIXTURE).unwrap();
    let before = session.snapshot().unwrap();
    let error = session
        .move_item("unauthorized", &owner_move(40, 12, 7))
        .unwrap_err();
    assert!(error.contains("Unauthorized window"));
    assert_eq!(session.snapshot().unwrap(), before);
    assert!(session.export_indexeddb("sidecar").is_err());
    assert_eq!(session.snapshot().unwrap(), before);
}

#[test]
fn viewer_move_does_not_alter_the_database() {
    let (_dir, mut session) = open_session();
    session.import_browser_backup(MAIN_WINDOW, FIXTURE).unwrap();
    let before = session.snapshot().unwrap();
    let error = session
        .move_item(
            MAIN_WINDOW,
            &MoveItemRequest {
                actor: 2,
                project: 10,
                item: 40,
                state: 12,
                rank: 7,
            },
        )
        .unwrap_err();
    assert!(error.contains("Forbidden"));
    assert_eq!(session.snapshot().unwrap(), before);
}

#[test]
fn invalid_ipc_payload_does_not_alter_the_database() {
    let (_dir, mut session) = open_session();
    session.import_browser_backup(MAIN_WINDOW, FIXTURE).unwrap();
    let before = session.snapshot().unwrap();
    assert_eq!(parse_move_item("{").unwrap_err(), "Invalid IPC payload");
    assert_eq!(
        parse_move_item(r#"{"project":10,"item":40}"#).unwrap_err(),
        "Invalid IPC payload"
    );
    assert_eq!(
        parse_import_backup(r#"{"backup":"{}","extra":true}"#).unwrap_err(),
        "Invalid IPC payload"
    );
    assert_eq!(
        parse_restore_backup(r#"{"path":"/tmp"}"#).unwrap_err(),
        "Invalid IPC payload"
    );
    assert_eq!(session.snapshot().unwrap(), before);
}

#[test]
fn restore_path_outside_selected_destination_does_not_alter_the_database() {
    let (dir, mut session) = open_session();
    session.import_browser_backup(MAIN_WINDOW, FIXTURE).unwrap();
    let before = session.snapshot().unwrap();
    let allowed = dir.path().join("restore");
    fs::create_dir(&allowed).unwrap();
    session
        .select_restore_destination(MAIN_WINDOW, allowed.to_str().unwrap())
        .unwrap();
    let archive = String::from_utf8(before.clone()).unwrap();
    let outside = dir.path().join("outside.sqlite3");
    let traversal = allowed.join("..").join("escaped.sqlite3");
    let outside_dir = dir.path().join("outside-dir");
    fs::create_dir(&outside_dir).unwrap();
    let link = allowed.join("link");
    std::os::unix::fs::symlink(&outside_dir, &link).unwrap();
    let escaped = link.join("escaped.sqlite3");
    assert!(
        session
            .restore_backup(MAIN_WINDOW, outside.to_str().unwrap(), &archive)
            .is_err()
    );
    assert!(
        session
            .restore_backup(MAIN_WINDOW, traversal.to_str().unwrap(), &archive)
            .is_err()
    );
    assert!(
        session
            .restore_backup(MAIN_WINDOW, escaped.to_str().unwrap(), &archive)
            .is_err()
    );
    assert_eq!(session.snapshot().unwrap(), before);
    assert!(!outside.exists());
    assert!(!dir.path().join("escaped.sqlite3").exists());
    assert!(!outside_dir.join("escaped.sqlite3").exists());

    let inside = allowed.join("restored.sqlite3");
    session
        .restore_backup(MAIN_WINDOW, inside.to_str().unwrap(), &archive)
        .unwrap();
    assert!(inside.exists());
    let nested = allowed.join("nested").join("restored.sqlite3");
    session
        .restore_backup(MAIN_WINDOW, nested.to_str().unwrap(), &archive)
        .unwrap();
    assert!(nested.exists());
    assert_eq!(session.snapshot().unwrap(), before);
}
