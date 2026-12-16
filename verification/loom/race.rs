use irontomb_core::Board;
use irontomb_store::Store;
use loom::sync::{Arc, Condvar, Mutex};
use std::sync::atomic::{AtomicUsize, Ordering};

fn race(drop_wakeup: bool) -> usize {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("board.db");
    let initial = Board::default().to_json().unwrap();
    let queue = Arc::new((Mutex::new(None), Condvar::new()));
    let writers = ["first", "second"].map(|title| {
        let mut store = Store::open(&path).unwrap();
        let queue = Arc::clone(&queue);
        let expected = initial.clone();
        loom::thread::spawn(move || {
            let mut next = Board::default();
            next.create(title).unwrap();
            let json = next.to_json().unwrap();
            match store.save(&json, &expected) {
                Ok(()) => {
                    // A duplicate delivery must not erase a subsequent retry.
                    loom::thread::yield_now();
                    assert_eq!(store.save(&json, &expected).unwrap_err(), STALE);
                    Some(title)
                }
                Err(error) => {
                    assert_eq!(error, STALE);
                    let (pending, wake) = &*queue;
                    assert!(pending.lock().unwrap().replace(title).is_none());
                    if !drop_wakeup {
                        wake.notify_one();
                    }
                    None
                }
            }
        })
    });
    let (pending, wake) = &*queue;
    let mut slot = pending.lock().unwrap();
    while slot.is_none() {
        slot = wake.wait(slot).unwrap();
    }
    let retry = slot.take().unwrap();
    drop(slot);
    Store::open(&path)
        .unwrap()
        .update(|board| board.create(retry))
        .unwrap();
    let winners: Vec<_> = writers
        .into_iter()
        .filter_map(|w| w.join().unwrap())
        .collect();
    assert_eq!(winners.len(), 1);
    assert_ne!(winners[0], retry);
    let mut expected = Board::default();
    expected.create(winners[0]).unwrap();
    expected.create(retry).unwrap();
    assert_eq!(Store::open(path).unwrap().load().unwrap(), expected);
    usize::from(winners[0] == "second")
}

const STALE: &str = "Board changed elsewhere. Reload before saving.";

// Loom cannot preempt SQLite internals. Also run the production lock path
// with ordinary OS threads entering save from the same barrier.
fn native_race() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("native.db");
    let start = std::sync::Barrier::new(2);
    let initial = Board::default().to_json().unwrap();
    let mut stores = ["first", "second"].map(|title| (Store::open(&path).unwrap(), title));
    std::thread::scope(|scope| {
        let jobs = stores.each_mut().map(|(store, title)| {
            let mut next = Board::default();
            next.create(title).unwrap();
            let json = next.to_json().unwrap();
            let (start, initial) = (&start, &initial);
            scope.spawn(move || {
                start.wait();
                match store.save(&json, initial) {
                    Ok(()) => Some(next),
                    Err(error) => {
                        assert_eq!(error, STALE);
                        None
                    }
                }
            })
        });
        let winners: Vec<_> = jobs
            .into_iter()
            .filter_map(|job| job.join().unwrap())
            .collect();
        assert_eq!(winners.len(), 1);
        assert_eq!(Store::open(path).unwrap().load().unwrap(), winners[0]);
    });
}

fn main() {
    let drop_wakeup = std::env::args().nth(1).as_deref() == Some("--lost-wakeup");
    if !drop_wakeup {
        native_race();
    }
    // Outside Loom's state: coverage counters only, never control scheduling.
    static WINS: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
    let mut builder = loom::model::Builder::new();
    builder.preemption_bound = Some(2);
    builder.max_threads = 3;
    builder.max_branches = 128;
    builder.check(move || {
        WINS[race(drop_wakeup)].fetch_add(1, Ordering::Relaxed);
    });
    let counts = WINS.each_ref().map(|n| n.load(Ordering::Relaxed));
    assert!(counts.iter().all(|n| *n > 0));
    println!("winner schedules: {} {}", counts[0], counts[1]);
}
