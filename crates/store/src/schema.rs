use irontomb_backup::{
    Archive, Asset, Comment, Item, Member, Payload, Project, Receipt, Relation, RelationKind,
    SCHEMA, payload_from_board,
};
use irontomb_core::Board;
use irontomb_core::operations::{Command, Id, Role};
use rusqlite::{Connection, OptionalExtension, Transaction};

fn db_error(error: rusqlite::Error) -> String {
    format!("Irontomb database: {error}")
}

fn id(value: i64) -> Result<Id, String> {
    let value = u64::try_from(value).map_err(|_| "Identifier must be positive")?;
    Id::new(value).ok_or_else(|| "Identifier must be positive".into())
}

fn sql_id(value: Id) -> i64 {
    value.get() as i64
}

pub fn user_version(connection: &Connection) -> Result<u32, String> {
    connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(db_error)
}

fn table_exists(connection: &Connection, name: &str) -> Result<bool, String> {
    let found: Option<String> = connection
        .query_row(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [name],
            |row| row.get(0),
        )
        .optional()
        .map_err(db_error)?;
    Ok(found.is_some())
}

pub fn migrate(connection: &mut Connection) -> Result<(), String> {
    connection
        .execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;",
        )
        .map_err(db_error)?;
    let version = user_version(connection)?;
    if version > SCHEMA {
        return Err(format!("Unsupported store schema {version}"));
    }
    if version == SCHEMA {
        ensure_stored_order(connection)?;
        crate::pr_store::ensure_pr_tables(connection)?;
        return crate::migration_store::ensure_migration_tables(connection);
    }
    let tx = connection.transaction().map_err(db_error)?;
    if version == 0 && !table_exists(&tx, "board")? {
        create_schema(&tx)?;
        crate::pr_store::ensure_pr_tables(&tx)?;
        crate::migration_store::ensure_migration_tables(&tx)?;
        write_payload(&tx, &empty_payload()?)?;
    } else if version <= 1 {
        let board = if table_exists(&tx, "board")? {
            read_legacy_board(&tx)?
        } else {
            Board::default()
        };
        tx.execute_batch("DROP TABLE IF EXISTS board;")
            .map_err(db_error)?;
        create_schema(&tx)?;
        crate::pr_store::ensure_pr_tables(&tx)?;
        crate::migration_store::ensure_migration_tables(&tx)?;
        write_payload(&tx, &payload_from_board(&board)?)?;
    }
    tx.pragma_update(None, "user_version", SCHEMA)
        .map_err(db_error)?;
    tx.commit().map_err(db_error)?;
    Ok(())
}

fn column_exists(connection: &Connection, table: &str, column: &str) -> Result<bool, String> {
    let mut stmt = connection
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(db_error)?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(db_error)?;
    for row in rows {
        if row.map_err(db_error)? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

fn ensure_stored_order(connection: &mut Connection) -> Result<(), String> {
    if column_exists(connection, "members", "position")? {
        return Ok(());
    }
    let tx = connection.transaction().map_err(db_error)?;
    tx.execute_batch(
        "ALTER TABLE members ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE projects ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE states ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE items ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE relations ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE assets ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE receipts ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
         UPDATE members SET position = (
            SELECT COUNT(*) FROM members AS other WHERE other.user_id < members.user_id
         );
         UPDATE projects SET position = (
            SELECT COUNT(*) FROM projects AS other WHERE other.id < projects.id
         );
         UPDATE states SET position = (
            SELECT COUNT(*) FROM states AS other
            WHERE other.project_id = states.project_id AND other.id < states.id
         );
         UPDATE items SET position = (
            SELECT COUNT(*) FROM items AS other WHERE other.id < items.id
         );
         UPDATE relations SET position = (
            SELECT COUNT(*) FROM relations AS other WHERE other.id < relations.id
         );
         UPDATE assets SET position = (
            SELECT COUNT(*) FROM assets AS other WHERE other.id < assets.id
         );
         UPDATE receipts SET position = (
            SELECT COUNT(*) FROM receipts AS other WHERE other.operation < receipts.operation
         );",
    )
    .map_err(db_error)?;
    tx.commit().map_err(db_error)?;
    Ok(())
}

fn empty_payload() -> Result<Payload, String> {
    payload_from_board(&Board::default())
}

fn create_schema(tx: &Transaction<'_>) -> Result<(), String> {
    tx.execute_batch(
        "CREATE TABLE workspace (
            id INTEGER PRIMARY KEY CHECK(id = 1),
            workspace_id INTEGER NOT NULL,
            revision INTEGER NOT NULL
         );
         CREATE TABLE members (
            user_id INTEGER PRIMARY KEY,
            role TEXT NOT NULL,
            position INTEGER NOT NULL
         );
         CREATE TABLE projects (
            id INTEGER PRIMARY KEY,
            position INTEGER NOT NULL
         );
         CREATE TABLE states (
            id INTEGER PRIMARY KEY,
            project_id INTEGER NOT NULL REFERENCES projects(id),
            position INTEGER NOT NULL
         );
         CREATE TABLE items (
            id INTEGER PRIMARY KEY,
            project_id INTEGER NOT NULL REFERENCES projects(id),
            author INTEGER NOT NULL,
            title TEXT NOT NULL,
            description TEXT NOT NULL,
            state_id INTEGER NOT NULL,
            rank INTEGER NOT NULL,
            position INTEGER NOT NULL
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
            to_id INTEGER NOT NULL,
            position INTEGER NOT NULL
         );
         CREATE TABLE assets (
            id INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            media_type TEXT NOT NULL,
            sha256 TEXT NOT NULL,
            bytes TEXT NOT NULL,
            position INTEGER NOT NULL
         );
         CREATE TABLE receipts (
            operation INTEGER PRIMARY KEY,
            actor INTEGER NOT NULL,
            revision INTEGER NOT NULL,
            command TEXT NOT NULL,
            position INTEGER NOT NULL
         );",
    )
    .map_err(db_error)
}

fn read_legacy_board(connection: &Connection) -> Result<Board, String> {
    let json: String = connection
        .query_row("SELECT json FROM board WHERE id = 1", [], |row| row.get(0))
        .map_err(db_error)?;
    Board::from_json(&json)
}

pub fn read_payload(connection: &Connection) -> Result<Payload, String> {
    if user_version(connection)? != SCHEMA {
        return Err("Store schema is not current".into());
    }
    let (workspace, revision): (i64, i64) = connection
        .query_row(
            "SELECT workspace_id, revision FROM workspace WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(db_error)?;
    let mut members = Vec::new();
    {
        let mut stmt = connection
            .prepare("SELECT user_id, role FROM members ORDER BY position")
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(db_error)?;
        for row in rows {
            let (user, role) = row.map_err(db_error)?;
            members.push(Member {
                user: id(user)?,
                role: parse_role(&role)?,
            });
        }
    }
    let mut projects = Vec::new();
    {
        let mut stmt = connection
            .prepare("SELECT id FROM projects ORDER BY position")
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], |row| row.get::<_, i64>(0))
            .map_err(db_error)?;
        for row in rows {
            let project_id = id(row.map_err(db_error)?)?;
            let mut states = Vec::new();
            let mut state_stmt = connection
                .prepare("SELECT id FROM states WHERE project_id = ?1 ORDER BY position")
                .map_err(db_error)?;
            let state_rows = state_stmt
                .query_map([sql_id(project_id)], |row| row.get::<_, i64>(0))
                .map_err(db_error)?;
            for state in state_rows {
                states.push(id(state.map_err(db_error)?)?);
            }
            projects.push(Project {
                id: project_id,
                states,
            });
        }
    }
    let mut items = Vec::new();
    {
        let mut stmt = connection
            .prepare(
                "SELECT id, project_id, author, title, description, state_id, rank
                 FROM items ORDER BY position",
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, i64>(6)?,
                ))
            })
            .map_err(db_error)?;
        for row in rows {
            let (item_id, project_id, author, title, description, state_id, rank) =
                row.map_err(db_error)?;
            let item_id = id(item_id)?;
            let mut comments = Vec::new();
            let mut comment_stmt = connection
                .prepare("SELECT author, body FROM comments WHERE item_id = ?1 ORDER BY position")
                .map_err(db_error)?;
            let comment_rows = comment_stmt
                .query_map([sql_id(item_id)], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(db_error)?;
            for comment in comment_rows {
                let (author, body) = comment.map_err(db_error)?;
                comments.push(Comment {
                    author: id(author)?,
                    body,
                });
            }
            items.push(Item {
                id: item_id,
                project: id(project_id)?,
                author: id(author)?,
                title,
                description,
                state: id(state_id)?,
                rank,
                comments,
            });
        }
    }
    let mut relations = Vec::new();
    {
        let mut stmt = connection
            .prepare("SELECT id, kind, from_id, to_id FROM relations ORDER BY position")
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })
            .map_err(db_error)?;
        for row in rows {
            let (rel_id, kind, from_id, to_id) = row.map_err(db_error)?;
            relations.push(Relation {
                id: id(rel_id)?,
                kind: parse_kind(&kind)?,
                from: id(from_id)?,
                to: id(to_id)?,
            });
        }
    }
    let mut assets = Vec::new();
    {
        let mut stmt = connection
            .prepare("SELECT id, name, media_type, sha256, bytes FROM assets ORDER BY position")
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })
            .map_err(db_error)?;
        for row in rows {
            let (asset_id, name, media_type, sha256, bytes) = row.map_err(db_error)?;
            assets.push(Asset {
                id: id(asset_id)?,
                name,
                media_type,
                sha256,
                bytes,
            });
        }
    }
    let mut receipts = Vec::new();
    {
        let mut stmt = connection
            .prepare("SELECT operation, actor, revision, command FROM receipts ORDER BY position")
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })
            .map_err(db_error)?;
        for row in rows {
            let (operation, actor, revision, command) = row.map_err(db_error)?;
            receipts.push(Receipt {
                operation: id(operation)?,
                actor: id(actor)?,
                revision: revision as u64,
                command: serde_json::from_str::<Command>(&command)
                    .map_err(|e| format!("Damaged receipt: {e}"))?,
            });
        }
    }
    let payload = Payload {
        workspace: id(workspace)?,
        revision: revision as u64,
        members,
        projects,
        items,
        relations,
        assets,
        receipts,
    };
    payload.validate()?;
    Ok(payload)
}

pub fn write_payload(tx: &Transaction<'_>, payload: &Payload) -> Result<(), String> {
    payload.validate()?;
    tx.execute_batch(
        "DELETE FROM comments;
         DELETE FROM items;
         DELETE FROM states;
         DELETE FROM projects;
         DELETE FROM members;
         DELETE FROM relations;
         DELETE FROM assets;
         DELETE FROM receipts;
         DELETE FROM workspace;",
    )
    .map_err(db_error)?;
    tx.execute(
        "INSERT INTO workspace (id, workspace_id, revision) VALUES (1, ?1, ?2)",
        rusqlite::params![sql_id(payload.workspace), payload.revision as i64],
    )
    .map_err(db_error)?;
    for (position, member) in payload.members.iter().enumerate() {
        tx.execute(
            "INSERT INTO members (user_id, role, position) VALUES (?1, ?2, ?3)",
            rusqlite::params![sql_id(member.user), role_name(member.role), position as i64],
        )
        .map_err(db_error)?;
    }
    for (position, project) in payload.projects.iter().enumerate() {
        tx.execute(
            "INSERT INTO projects (id, position) VALUES (?1, ?2)",
            rusqlite::params![sql_id(project.id), position as i64],
        )
        .map_err(db_error)?;
        for (state_position, state) in project.states.iter().enumerate() {
            tx.execute(
                "INSERT INTO states (id, project_id, position) VALUES (?1, ?2, ?3)",
                rusqlite::params![sql_id(*state), sql_id(project.id), state_position as i64],
            )
            .map_err(db_error)?;
        }
    }
    for (position, item) in payload.items.iter().enumerate() {
        tx.execute(
            "INSERT INTO items (id, project_id, author, title, description, state_id, rank, position)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            rusqlite::params![
                sql_id(item.id),
                sql_id(item.project),
                sql_id(item.author),
                item.title,
                item.description,
                sql_id(item.state),
                item.rank,
                position as i64
            ],
        )
        .map_err(db_error)?;
        for (position, comment) in item.comments.iter().enumerate() {
            tx.execute(
                "INSERT INTO comments (item_id, position, author, body) VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![
                    sql_id(item.id),
                    position as i64,
                    sql_id(comment.author),
                    comment.body
                ],
            )
            .map_err(db_error)?;
        }
    }
    for (position, relation) in payload.relations.iter().enumerate() {
        tx.execute(
            "INSERT INTO relations (id, kind, from_id, to_id, position) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![
                sql_id(relation.id),
                kind_name(relation.kind),
                sql_id(relation.from),
                sql_id(relation.to),
                position as i64
            ],
        )
        .map_err(db_error)?;
    }
    for (position, asset) in payload.assets.iter().enumerate() {
        tx.execute(
            "INSERT INTO assets (id, name, media_type, sha256, bytes, position)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![
                sql_id(asset.id),
                asset.name,
                asset.media_type,
                asset.sha256,
                asset.bytes,
                position as i64
            ],
        )
        .map_err(db_error)?;
    }
    for (position, receipt) in payload.receipts.iter().enumerate() {
        tx.execute(
            "INSERT INTO receipts (operation, actor, revision, command, position)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![
                sql_id(receipt.operation),
                sql_id(receipt.actor),
                receipt.revision as i64,
                serde_json::to_string(&receipt.command).map_err(|e| e.to_string())?,
                position as i64
            ],
        )
        .map_err(db_error)?;
    }
    Ok(())
}

pub fn export_archive(connection: &Connection) -> Result<Archive, String> {
    Archive::from_payload(read_payload(connection)?)
}

fn parse_role(role: &str) -> Result<Role, String> {
    match role {
        "owner" => Ok(Role::Owner),
        "editor" => Ok(Role::Editor),
        "viewer" => Ok(Role::Viewer),
        _ => Err("Unknown member role".into()),
    }
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Owner => "owner",
        Role::Editor => "editor",
        Role::Viewer => "viewer",
    }
}

fn parse_kind(kind: &str) -> Result<RelationKind, String> {
    match kind {
        "blocks" => Ok(RelationKind::Blocks),
        "blocked_by" => Ok(RelationKind::BlockedBy),
        "related" => Ok(RelationKind::Related),
        "duplicate" => Ok(RelationKind::Duplicate),
        _ => Err("Unknown relation kind".into()),
    }
}

fn kind_name(kind: RelationKind) -> &'static str {
    match kind {
        RelationKind::Blocks => "blocks",
        RelationKind::BlockedBy => "blocked_by",
        RelationKind::Related => "related",
        RelationKind::Duplicate => "duplicate",
    }
}
