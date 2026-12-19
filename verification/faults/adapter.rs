//! Disposable SQLite adapter for campaign fault injection. Never uses IRONTOMB_DB.
#![forbid(unsafe_code)]
use irontomb_core::Board;
use irontomb_store::Store;
use std::env;
use std::fs;
use std::io::{self, BufRead};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

fn usage() -> ! {
    eprintln!("usage: adapter DB_PATH [--corrupt]");
    std::process::exit(2);
}

fn live_workspace(path: &Path) -> bool {
    if env::var_os("IRONTOMB_DB").is_some_and(|live| PathBuf::from(live) == path) {
        return true;
    }
    path.ends_with("irontomb/board.sqlite3")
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
