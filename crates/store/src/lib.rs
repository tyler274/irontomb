pub mod migration_store;
pub mod pr_store;
mod schema;
pub mod shadow_store;
mod transaction;

use irontomb_backup::{Archive, apply_board};
use irontomb_core::Board;
use rusqlite::{Connection, TransactionBehavior};
use schema::{export_archive, migrate, read_payload, write_payload};
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::Duration,
};
use transaction::replace;

pub struct Store {
    db: Connection,
}

fn db_error(error: rusqlite::Error) -> String {
    format!("Irontomb database: {error}")
}

fn io_error(path: &Path, error: std::io::Error) -> String {
    format!("{}: {error}", path.display())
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
        if path != Path::new(":memory:")
            && let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty())
        {
            fs::create_dir_all(dir).map_err(|e| io_error(dir, e))?;
        }
        let mut db = Connection::open(path).map_err(db_error)?;
        db.busy_timeout(Duration::from_secs(5)).map_err(db_error)?;
        migrate(&mut db)?;
        Ok(Self { db })
    }

    pub fn load(&self) -> Result<Board, String> {
        Self::read(&self.db)
    }

    fn read(connection: &Connection) -> Result<Board, String> {
        read_payload(connection)?.to_board()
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
        transaction::update(self, change)
    }

    pub fn export_archive(&self) -> Result<Vec<u8>, String> {
        export_archive(&self.db)?.to_vec()
    }

    pub fn restore_archive(&mut self, bytes: &[u8]) -> Result<(), String> {
        let archive = Archive::from_slice(bytes)?;
        self.replace_payload(&archive.payload)?;
        let exported = Archive::from_slice(&self.export_archive()?)?;
        if exported.payload != archive.payload || exported.checksum != archive.checksum {
            return Err("reopened database differs from backup".into());
        }
        Ok(())
    }

    fn replace_payload(&mut self, payload: &irontomb_backup::Payload) -> Result<(), String> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        write_payload(&tx, payload)?;
        if read_payload(&tx)? != *payload {
            return Err("reopened database differs from backup".into());
        }
        tx.commit().map_err(db_error)
    }
}

/// Restore a validated archive into `destination`.
///
/// The archive is fully checked before any destination bytes change. The next
/// database is written beside the destination and swapped in only after it
/// reopens as a complete snapshot. A crash leaves either the previous file or
/// the complete new file.
pub fn restore_to_path(archive: &[u8], destination: impl AsRef<Path>) -> Result<(), String> {
    let parsed = Archive::from_slice(archive)?;
    let destination = destination.as_ref();
    if let Some(dir) = destination
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
    {
        fs::create_dir_all(dir).map_err(|e| io_error(dir, e))?;
    }
    let staging = staging_path(destination);
    let _ = fs::remove_file(&staging);
    {
        let mut staged = Store::open(&staging)?;
        staged.replace_payload(&parsed.payload)?;
        staged
            .db
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .map_err(db_error)?;
        drop(staged);
        let reopened = Store::open(&staging)?;
        if Archive::from_slice(&reopened.export_archive()?)?.payload != parsed.payload {
            let _ = fs::remove_file(&staging);
            return Err("reopened database differs from backup".into());
        }
        reopened
            .db
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .map_err(db_error)?;
    }
    if destination.exists() {
        let existing = Connection::open(destination).map_err(db_error)?;
        existing
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .map_err(db_error)?;
        drop(existing);
        let _ = fs::remove_file(sidecar(destination, "-wal"));
        let _ = fs::remove_file(sidecar(destination, "-shm"));
    }
    fs::rename(&staging, destination).map_err(|e| io_error(destination, e))?;
    let _ = fs::remove_file(sidecar(&staging, "-wal"));
    let _ = fs::remove_file(sidecar(&staging, "-shm"));
    Ok(())
}

fn staging_path(destination: &Path) -> PathBuf {
    let mut staging = destination.as_os_str().to_os_string();
    staging.push(".restore-staging");
    PathBuf::from(staging)
}

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

impl transaction::Backend for Store {
    type Guard<'a> = rusqlite::Transaction<'a>;

    fn begin_immediate(&mut self) -> Result<Self::Guard<'_>, String> {
        self.db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)
    }
}

impl transaction::Writer for rusqlite::Transaction<'_> {
    fn read(&self) -> Result<Board, String> {
        Store::read(self)
    }

    fn commit(self, board: Board) -> Result<(), String> {
        let mut payload = read_payload(&self)?;
        apply_board(&mut payload, &board)?;
        write_payload(&self, &payload)?;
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
    use irontomb_backup::fixture_linked_workspace;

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

    #[test]
    fn portable_archive_round_trips_ids_relations_and_checksums() -> Result<(), String> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.sqlite");
        let archive = fixture_linked_workspace()?;
        restore_to_path(&archive.to_vec()?, &path)?;
        let store = Store::open(&path)?;
        let exported = Archive::from_slice(&store.export_archive()?)?;
        assert_eq!(exported.payload, archive.payload);
        assert_eq!(exported.checksum, archive.checksum);
        assert_eq!(
            store
                .load()?
                .issues
                .iter()
                .map(|issue| issue.id)
                .collect::<Vec<_>>(),
            [40, 50]
        );
        Ok(())
    }

    #[test]
    fn previous_schema_migrates_and_keeps_issue_ids() -> Result<(), String> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.sqlite");
        {
            let db = Connection::open(&path).map_err(db_error)?;
            db.execute_batch(
                "CREATE TABLE board (id INTEGER PRIMARY KEY CHECK(id = 1), json TEXT NOT NULL)",
            )
            .map_err(db_error)?;
            let mut board = Board::default();
            board.create("Legacy")?;
            db.execute("INSERT INTO board VALUES (1, ?1)", [board.to_json()?])
                .map_err(db_error)?;
        }
        let store = Store::open(&path)?;
        let board = store.load()?;
        assert_eq!(board.issues[0].id, 1);
        assert_eq!(board.issues[0].title, "Legacy");
        let archive = Archive::from_slice(&store.export_archive()?)?;
        assert_eq!(archive.payload.items[0].id.get(), 1);
        Ok(())
    }

    #[test]
    fn previous_store_schema_opens_and_keeps_id_order() -> Result<(), String> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("schema2.sqlite");
        {
            let db = Connection::open(&path).map_err(db_error)?;
            db.execute_batch(
                "PRAGMA user_version = 2;
                 CREATE TABLE workspace (
                    id INTEGER PRIMARY KEY CHECK(id = 1),
                    workspace_id INTEGER NOT NULL,
                    revision INTEGER NOT NULL
                 );
                 CREATE TABLE members (
                    user_id INTEGER PRIMARY KEY,
                    role TEXT NOT NULL
                 );
                 CREATE TABLE projects (
                    id INTEGER PRIMARY KEY
                 );
                 CREATE TABLE states (
                    id INTEGER PRIMARY KEY,
                    project_id INTEGER NOT NULL REFERENCES projects(id)
                 );
                 CREATE TABLE items (
                    id INTEGER PRIMARY KEY,
                    project_id INTEGER NOT NULL REFERENCES projects(id),
                    author INTEGER NOT NULL,
                    title TEXT NOT NULL,
                    description TEXT NOT NULL,
                    state_id INTEGER NOT NULL,
                    rank INTEGER NOT NULL
                 );
                 CREATE TABLE comments (
                    item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
                    position INTEGER NOT NULL,
                    author INTEGER NOT NULL,
                    body TEXT NOT NULL,
                    PRIMARY KEY (item_id, position)
                 );
                 CREATE TABLE relations (
                    id INTEGER PRIMARY KEY,
                    kind TEXT NOT NULL,
                    from_id INTEGER NOT NULL,
                    to_id INTEGER NOT NULL
                 );
                 CREATE TABLE assets (
                    id INTEGER PRIMARY KEY,
                    name TEXT NOT NULL,
                    media_type TEXT NOT NULL,
                    sha256 TEXT NOT NULL,
                    bytes TEXT NOT NULL
                 );
                 CREATE TABLE receipts (
                    operation INTEGER PRIMARY KEY,
                    actor INTEGER NOT NULL,
                    revision INTEGER NOT NULL,
                    command TEXT NOT NULL
                 );
                 INSERT INTO workspace VALUES (1, 7, 0);
                 INSERT INTO members VALUES (1, 'owner');
                 INSERT INTO projects VALUES (10);
                 INSERT INTO states VALUES (11, 10);
                 INSERT INTO items VALUES (50, 10, 1, 'Beta', '', 11, 1);
                 INSERT INTO items VALUES (40, 10, 1, 'Alpha', '', 11, 1);",
            )
            .map_err(db_error)?;
        }
        let store = Store::open(&path)?;
        let archive = Archive::from_slice(&store.export_archive()?)?;
        assert_eq!(
            archive
                .payload
                .items
                .iter()
                .map(|item| item.id.get())
                .collect::<Vec<_>>(),
            [40, 50]
        );
        Ok(())
    }

    #[test]
    fn rejected_archives_do_not_replace_existing_state() -> Result<(), String> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("live.sqlite");
        let mut store = Store::open(&path)?;
        store.update(|board| board.create("keep me"))?;
        let before = store.load()?.to_json()?;
        drop(store);

        let archive = fixture_linked_workspace()?.to_json()?;
        let truncated = &archive.as_bytes()[..archive.len() / 3];
        assert!(restore_to_path(truncated, &path).is_err());
        let unsupported = archive.replace("\"version\":2", "\"version\":9");
        assert!(restore_to_path(unsupported.as_bytes(), &path).is_err());
        let mut damaged = fixture_linked_workspace()?;
        damaged.checksum = "00".repeat(32);
        assert!(restore_to_path(&serde_json::to_vec(&damaged).unwrap(), &path).is_err());

        let store = Store::open(&path)?;
        assert_eq!(store.load()?.to_json()?, before);
        let mut store = Store::open(&path)?;
        assert!(store.restore_archive(truncated).is_err());
        assert!(store.restore_archive(unsupported.as_bytes()).is_err());
        assert!(
            store
                .restore_archive(&serde_json::to_vec(&damaged).unwrap())
                .is_err()
        );
        assert_eq!(store.load()?.to_json()?, before);
        Ok(())
    }

    #[test]
    fn restore_preserves_reversed_item_and_member_order() -> Result<(), String> {
        let mut archive = fixture_linked_workspace()?;
        archive.payload.items.reverse();
        archive.payload.members.reverse();
        archive.checksum = archive.payload.checksum()?;
        let bytes = archive.to_vec()?;
        let parsed = Archive::from_slice(&bytes)?;
        assert_eq!(
            parsed
                .payload
                .items
                .iter()
                .map(|item| item.id.get())
                .collect::<Vec<_>>(),
            [50, 40]
        );
        assert_eq!(
            parsed
                .payload
                .members
                .iter()
                .map(|member| member.user.get())
                .collect::<Vec<_>>(),
            [2, 1]
        );

        let mut store = Store::open(":memory:")?;
        store.restore_archive(&bytes)?;
        let exported = Archive::from_slice(&store.export_archive()?)?;
        assert_eq!(exported.checksum, parsed.checksum);
        assert_eq!(exported.payload, parsed.payload);
        assert_eq!(
            exported
                .payload
                .items
                .iter()
                .map(|item| item.id.get())
                .collect::<Vec<_>>(),
            [50, 40]
        );
        assert_eq!(
            exported
                .payload
                .members
                .iter()
                .map(|member| member.user.get())
                .collect::<Vec<_>>(),
            [2, 1]
        );

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reversed.sqlite");
        restore_to_path(&bytes, &path)?;
        let restored = Archive::from_slice(&Store::open(&path)?.export_archive()?)?;
        assert_eq!(restored.checksum, parsed.checksum);
        assert_eq!(restored.payload, parsed.payload);
        Ok(())
    }

    #[test]
    fn crash_during_restore_leaves_old_or_complete_new_state() -> Result<(), String> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crash.sqlite");
        let mut store = Store::open(&path)?;
        store.update(|board| board.create("original"))?;
        let before = store.load()?.to_json()?;
        drop(store);

        let archive = fixture_linked_workspace()?;
        let staging = staging_path(&path);
        {
            let mut staged = Store::open(&staging)?;
            staged.replace_payload(&archive.payload)?;
        }
        // Simulate a crash after the new snapshot is complete but before rename.
        assert_eq!(Store::open(&path)?.load()?.to_json()?, before);
        restore_to_path(&archive.to_vec()?, &path)?;
        let restored = Store::open(&path)?;
        assert_eq!(
            Archive::from_slice(&restored.export_archive()?)?.payload,
            archive.payload
        );

        // A truncated staging file must not be treated as the live database.
        fs::write(&staging, b"not a database").unwrap();
        assert_eq!(
            Archive::from_slice(&Store::open(&path)?.export_archive()?)?.payload,
            archive.payload
        );
        Ok(())
    }
}
