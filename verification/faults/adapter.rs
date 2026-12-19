//! Disposable SQLite adapter for campaign fault injection. Never uses IRONTOMB_DB.
#![forbid(unsafe_code)]
use irontomb_core::Board;
use irontomb_store::Store;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

fn usage() -> ! {
    eprintln!("usage: adapter DB_PATH [--corrupt]");
    std::process::exit(2);
}

fn absolute(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    }
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                let _ = out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn resolve_path(path: &Path) -> PathBuf {
    resolve_path_inner(path, 0)
}

fn resolve_path_inner(path: &Path, depth: u8) -> PathBuf {
    let abs = absolute(path);
    if depth > 40 {
        return lexical_normalize(&abs);
    }
    if let Ok(canon) = fs::canonicalize(&abs) {
        return canon;
    }
    if let Ok(meta) = fs::symlink_metadata(&abs)
        && meta.file_type().is_symlink()
        && let Ok(target) = fs::read_link(&abs)
    {
        let joined = if target.is_absolute() {
            target
        } else {
            abs.parent().unwrap_or(Path::new(".")).join(target)
        };
        return resolve_path_inner(&joined, depth + 1);
    }
    let mut missing = Vec::<OsString>::new();
    let mut cursor = abs.clone();
    loop {
        if let Ok(canon) = fs::canonicalize(&cursor) {
            let mut resolved = canon;
            for name in missing.iter().rev() {
                resolved.push(name);
            }
            return resolved;
        }
        match (cursor.parent(), cursor.file_name()) {
            (Some(parent), Some(name))
                if !parent.as_os_str().is_empty() || cursor.is_absolute() =>
            {
                missing.push(name.to_os_string());
                cursor = parent.to_path_buf();
            }
            _ => break,
        }
    }
    lexical_normalize(&abs)
}

fn same_identity(left: &Path, right: &Path) -> bool {
    let resolved_left = resolve_path(left);
    let resolved_right = resolve_path(right);
    if resolved_left == resolved_right {
        return true;
    }
    let left_meta = fs::metadata(&resolved_left).or_else(|_| fs::metadata(left));
    let right_meta = fs::metadata(&resolved_right).or_else(|_| fs::metadata(right));
    match (left_meta, right_meta) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

fn default_live_suffix(path: &Path) -> bool {
    path.ends_with("irontomb/board.sqlite3")
        || resolve_path(path).ends_with("irontomb/board.sqlite3")
}

fn live_workspace(path: &Path) -> bool {
    if default_live_suffix(path) {
        return true;
    }
    env::var_os("IRONTOMB_DB").is_some_and(|live| {
        let live = PathBuf::from(live);
        !live.as_os_str().is_empty() && same_identity(path, &live)
    })
}

fn restore_write(path: &Path) {
    let Some(dir) = path.parent() else {
        return;
    };
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o755));
}

fn disk_full(db: &mut Store, path: &Path, corrupt: bool) -> Result<(), String> {
    // Store::open recreates its parent, so the fault is a nested directory that
    // stays in place and is not writable. Do not reopen the database.
    let dir = path.parent().ok_or("database path has no parent")?;
    let before = db.load()?.to_json()?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o555)).map_err(|e| e.to_string())?;
    let result = db.update(|board| board.create("disk-full").map(|_| ()));
    restore_write(path);
    match result {
        Ok(()) if !corrupt => Err("disk-full commit succeeded".into()),
        Ok(()) => {
            // Deliberately corrupt: persist the failed write after the fault lifts.
            db.update(|board| board.create("disk-full").map(|_| ()))?;
            Err("corrupt adapter persisted a disk-full write".into())
        }
        Err(_) => {
            let after = db.load()?.to_json()?;
            if after != before {
                return Err("disk-full commit mutated the board".into());
            }
            if corrupt {
                db.update(|board| board.create("disk-full").map(|_| ()))?;
                return Err("corrupt adapter persisted a disk-full write".into());
            }
            Ok(())
        }
    }
}

fn apply(db: &mut Store, path: &Path, line: &str, corrupt: bool) -> Result<String, String> {
    let mut fields = line.splitn(3, ' ');
    let op = fields.next().ok_or("empty command")?;
    match op {
        "create" => {
            let title = fields.next().ok_or("missing title")?;
            db.update(|board| board.create(title).map(|_| ()))?;
        }
        "comment" => {
            let id = fields
                .next()
                .ok_or("missing id")?
                .parse::<u64>()
                .map_err(|_| "bad id")?;
            let body = fields.next().ok_or("missing body")?;
            db.update(|board| board.comment(id, body))?;
        }
        "import" => {
            let json = fields.next().ok_or("missing backup")?;
            let before = db.load()?.to_json()?;
            match Board::from_json(json) {
                Ok(board) => {
                    db.save(&board.to_json()?, &before)?;
                }
                Err(_) => {
                    if db.load()?.to_json()? != before {
                        return Err("malformed import mutated the board".into());
                    }
                    return Ok("rejected".into());
                }
            }
        }
        "disk-full" => {
            disk_full(db, path, corrupt)?;
        }
        "load" => {}
        _ => return Err(format!("unknown command {op}")),
    }
    db.load()?.to_json()
}

fn main() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let path = PathBuf::from(args.next().unwrap_or_else(|| usage()));
    let corrupt = args.next().as_deref() == Some("--corrupt");
    if args.next().is_some() {
        usage();
    }
    if live_workspace(&path) {
        return Err("refusing to open a live workspace".into());
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut db = Store::open(&path)?;
    for line in io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.is_empty() {
            continue;
        }
        match apply(&mut db, &path, &line, corrupt) {
            Ok(json) => println!("{json}"),
            Err(error) => {
                restore_write(&path);
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
    }
    Ok(())
}
