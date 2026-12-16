#![cfg(not(target_arch = "wasm32"))]
use irontomb_core::{Board, Status};
use proptest::prelude::*;

#[test]
fn rejects_corrupt_or_newer_snapshots() {
    let mut board = Board::default();
    let id = board.create("release").unwrap();
    board.comment(id, "reviewed").unwrap();
    let json = board.to_json().unwrap();
    for broken in [
        json.replace("\"version\":1", "\"version\":2"),
        json.replace("\"id\":1", "\"id\":0"),
        json.replace("release", " "),
        json.replace("reviewed", ""),
        json.replace("todo", "unknown"),
    ] {
        assert!(Board::from_json(&broken).is_err());
    }
    board.issues.push(board.issues[0].clone());
    assert!(board.to_json().is_err());
}

#[test]
fn edits_are_atomic_and_exhaustion_does_not_reuse_an_id() {
    let mut board = Board::default();
    board.create("first").unwrap();
    board.issues[0].id = u64::MAX;
    let before = board.clone();
    assert!(board.create("overflow").is_err());
    assert!(board.edit(u64::MAX, " ", "replace").is_err());
    assert!(board.comment(u64::MAX, "\t").is_err());
    assert!(board.move_to(1, Status::Done).is_err());
    assert_eq!(board, before);
}

proptest! {
    #[test]
    fn replay_after_interrupted_writes(ops in prop::collection::vec((0u8..6, 1u64..12, any::<bool>()), 1..80)) {
        let mut snapshot = Board::default().to_json().unwrap();
        let mut model = Vec::<(String, Status, Vec<String>)>::new();
        for (op, id, crash) in ops {
            let mut candidate = Board::from_json(&snapshot).unwrap();
            let result = match op {
                0 => candidate.create("task").map(|_| ()),
                1 => candidate.edit(id,"changed", ""),
                2 => candidate.comment(id,"note"),
                _ => candidate.move_to(id, Status::ALL[op as usize-3]),
            };
            let expected = op == 0 || id as usize <= model.len();
            prop_assert_eq!(result.is_ok(), expected);
            if !crash && expected {
                snapshot = candidate.to_json().unwrap();
                if op == 0 { model.push(("task".into(),Status::Todo,vec![])); }
                else {
                    let row = &mut model[id as usize-1];
                    match op {
                        1 => row.0 = "changed".into(),
                        2 => row.2.push("note".into()),
                        3 => row.1 = Status::Todo,
                        4 => row.1 = Status::InProgress,
                        _ => row.1 = Status::Done,
                    }
                }
            }
            let restored = Board::from_json(&snapshot).unwrap();
            prop_assert_eq!(restored.issues.len(), model.len());
            for (i,issue) in restored.issues.iter().enumerate() {
                prop_assert_eq!(issue.id, i as u64 + 1);
                prop_assert_eq!((&issue.title, issue.status, &issue.comments), (&model[i].0,model[i].1,&model[i].2));
            }
        }
    }
}
