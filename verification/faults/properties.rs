//! Seeded interrupted-write property. Replay the same seed; do not persist boards.
use irontomb_core::{Board, Status};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed, TestRunner};
use std::env;

fn cases() -> u32 {
    env::var("IRONTOMB_CASES")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|n| *n > 0)
        .unwrap_or(32)
}

fn seed() -> u64 {
    env::args()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .filter(|n| *n > 0)
        .expect("usage: properties SEED")
}

fn replay(ops: &[(u8, u64, bool)]) -> Result<(), TestCaseError> {
    let mut snapshot = Board::default().to_json().unwrap();
    let mut model = Vec::<(String, Status, Vec<String>)>::new();
    for &(op, id, crash) in ops {
        let mut candidate = Board::from_json(&snapshot).unwrap();
        let result = match op {
            0 => candidate.create("task").map(|_| ()),
            1 => candidate.edit(id, "changed", ""),
            2 => candidate.comment(id, "note"),
            _ => candidate.move_to(id, Status::ALL[op as usize - 3]),
        };
        let expected = op == 0 || (id as usize) <= model.len();
        prop_assert_eq!(result.is_ok(), expected);
        if !crash && expected {
            snapshot = candidate.to_json().unwrap();
            if op == 0 {
                model.push(("task".into(), Status::Todo, vec![]));
            } else {
                let row = &mut model[id as usize - 1];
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
        for (i, issue) in restored.issues.iter().enumerate() {
            prop_assert_eq!(issue.id, i as u64 + 1);
            prop_assert_eq!(
                (&issue.title, issue.status, &issue.comments),
                (&model[i].0, model[i].1, &model[i].2)
            );
        }
    }
    Ok(())
}

fn main() {
    let seed = seed();
    let cases = cases();
    let mut runner = TestRunner::new(Config {
        cases,
        rng_seed: RngSeed::Fixed(seed),
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = prop::collection::vec((0u8..6, 1u64..12, any::<bool>()), 1..80);
    match runner.run(&strategy, |ops| replay(&ops)) {
        Ok(()) => {
            println!("properties seed={seed} cases={cases} pass={cases}");
        }
        Err(error) => {
            eprintln!("properties seed={seed} failed: {error}");
            std::process::exit(1);
        }
    }
}
