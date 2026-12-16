mod transaction;

use irontomb_core::Board;
use rusqlite::{Connection, TransactionBehavior};
use std::{env, fs, path::Path, time::Duration};
use transaction::replace;

pub struct Store(Connection);

fn db_error(error: rusqlite::Error) -> String {
    format!("Irontomb database: {error}")
}

impl Store {
    pub fn configured() -> Result<Self, String> {
        if let Some(path) = env::var_os("IRONTOMB_DB") {
            if path.is_empty() {
                return Err("IRONTOMB_DB must name a database file".into());
            }
            return Self::open(path);
        }
        let data = dirs::data_local_dir().ok_or("Cannot locate data directory; set IRONTOMB_DB")?;
        Self::open(data.join("irontomb/board.sqlite3"))
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let db = Connection::open(path).map_err(db_error)?;
        db.busy_timeout(Duration::from_secs(5)).map_err(db_error)?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS board (id INTEGER PRIMARY KEY CHECK(id = 1), json TEXT NOT NULL)")
            .map_err(db_error)?;
        db.execute(
            "INSERT INTO board VALUES (1, ?1) ON CONFLICT(id) DO NOTHING",
            [Board::default().to_json()?],
        )
        .map_err(db_error)?;
        Ok(Self(db))
    }

    pub fn load(&self) -> Result<Board, String> {
        Self::read(&self.0)
    }

    fn read(connection: &Connection) -> Result<Board, String> {
        let json: String = connection
            .query_row("SELECT json FROM board WHERE id = 1", [], |row| row.get(0))
            .map_err(db_error)?;
        Board::from_json(&json)
    }

    pub fn save(&mut self, json: &str, expected: &str) -> Result<(), String> {
        let expected = Board::from_json(expected)?;
        let next = Board::from_json(json)?;
        self.update(|current| replace(current, &expected, next))
    }

    // Acquire the SQLite writer lock before reading, including across processes.
    pub fn update<T>(
        &mut self,
        change: impl FnOnce(&mut Board) -> Result<T, String>,
    ) -> Result<T, String> {
        transaction::update(&mut self.0, change)
    }
}

impl transaction::Backend for Connection {
    type Guard<'a> = rusqlite::Transaction<'a>;

    fn begin_immediate(&mut self) -> Result<Self::Guard<'_>, String> {
        self.transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)
    }
}

impl transaction::Writer for rusqlite::Transaction<'_> {
    fn read(&self) -> Result<Board, String> {
        Store::read(self)
    }

    fn commit(self, board: Board) -> Result<(), String> {
        self.execute(
            "UPDATE board SET json = ?1 WHERE id = 1",
            [board.to_json()?],
        )
        .map_err(db_error)?;
        self.commit().map_err(db_error)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn loom_two_writers_cannot_both_replace_one_snapshot() {
        use loom::sync::{Arc, Mutex};
        loom::model(|| {
            // The mutex models BEGIN IMMEDIATE, not SQLite's lock implementation.
            let shared = Arc::new(Mutex::new(Board::default()));
            let writers = ["first", "second"].map(|title| {
                let shared = Arc::clone(&shared);
                loom::thread::spawn(move || {
                    let mut next = Board::default();
                    next.create(title).unwrap();
                    replace(&mut shared.lock().unwrap(), &Board::default(), next)
                        .ok()
                        .map(|_| title)
                })
            });
            let winners: Vec<_> = writers
                .into_iter()
                .filter_map(|w| w.join().unwrap())
                .collect();
            assert_eq!(winners.len(), 1);
            assert_eq!(shared.lock().unwrap().issues[0].title, winners[0]);
        });
    }

    use super::*;

    #[test]
    fn stale_desktop_cannot_overwrite_another_connection() -> Result<(), String> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/board.db");
        let mut desktop = Store::open(&path)?;
        let mut mcp = Store::open(&path)?;
        let mut local = desktop.load()?;
        let initial = local.to_json()?;
        let id = local.create("Desktop issue")?;
        let saved = local.to_json()?;
        desktop.save(&saved, &initial)?;
        mcp.update(|board| board.comment(id, "MCP comment"))?;
        assert!(desktop.save(&initial, &saved).is_err());
        drop(desktop);
        drop(mcp);
        let board = Store::open(path)?.load()?;
        assert_eq!(
            board.issues.iter().find(|i| i.id == id).unwrap().comments,
            ["MCP comment"]
        );
        Ok(())
    }

    #[test]
    fn failed_changes_leave_database_intact() -> Result<(), String> {
        let mut db = Store::open(":memory:")?;
        let before = db.load()?.to_json()?;
        assert!(db.save("{}not json", &before).is_err());
        let change: Result<(), String> = db.update(|board| {
            board.create("not committed")?;
            Err("abort".into())
        });
        assert!(change.is_err());
        assert_eq!(db.load()?.to_json()?, before);
        Ok(())
    }
}
