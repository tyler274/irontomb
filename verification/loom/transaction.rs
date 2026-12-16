use irontomb_core::Board;
use loom::sync::{Arc, Mutex, MutexGuard};
use std::sync::atomic::{AtomicUsize, Ordering};

// Compile the store's private orchestration directly, without exporting a
// verification API. The negative build changes only guard lifetime.
mod transaction {
    include!(env!("TRANSACTION_SOURCE"));
}

struct Connection(Arc<Mutex<Board>>);

impl transaction::Backend for Connection {
    type Guard<'a> = MutexGuard<'a, Board>;

    fn begin_immediate(&mut self) -> Result<Self::Guard<'_>, String> {
        Ok(self.0.lock().unwrap())
    }
}

impl transaction::Writer for MutexGuard<'_, Board> {
    fn read(&self) -> Result<Board, String> {
        Ok((*self).clone())
    }

    fn commit(mut self, board: Board) -> Result<(), String> {
        *self = board;
        Ok(())
    }
}

fn main() {
    static WINS: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
    let mut builder = loom::model::Builder::new();
    builder.max_threads = 3;
    builder.max_branches = 128;
    builder.preemption_bound = Some(2);
    builder.check(|| {
        let db = Arc::new(Mutex::new(Board::default()));
        let workers = [0, 1].map(|id| {
            let mut connection = Connection(db.clone());
            loom::thread::spawn(move || {
                let mut next = Board::default();
                next.create(["left", "right"][id]).unwrap();
                let result = transaction::update(&mut connection, |board| {
                    loom::thread::yield_now();
                    transaction::replace(board, &Board::default(), next.clone())
                });
                match result {
                    Ok(()) => Some((id, next)),
                    Err(e) => {
                        assert_eq!(e, "Board changed elsewhere. Reload before saving.");
                        None
                    }
                }
            })
        });
        let winners: Vec<_> = workers
            .into_iter()
            .filter_map(|w| w.join().unwrap())
            .collect();
        assert!(!winners.is_empty(), "neither writer committed");
        assert!(winners.len() == 1, "two commits from one snapshot");
        let (id, expected) = &winners[0];
        assert_eq!(&*db.lock().unwrap(), expected);
        WINS[*id].fetch_add(1, Ordering::Relaxed);
    });
    let counts = WINS.each_ref().map(|n| n.load(Ordering::Relaxed));
    println!("transaction schedules: {} {}", counts[0], counts[1]);
}
