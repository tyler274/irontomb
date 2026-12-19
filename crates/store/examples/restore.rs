use irontomb_backup::Archive;
use irontomb_store::{Store, restore_to_path};

fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let (Some(source), Some(destination), None) = (args.next(), args.next(), args.next()) else {
        return Err("usage: restore BACKUP NEW_DATABASE".into());
    };
    if std::path::Path::new(&destination).exists() {
        return Err("destination already exists".into());
    }
    let raw = std::fs::read(&source).map_err(|e| e.to_string())?;
    let archive = Archive::from_slice(&raw).map_err(|_| "invalid backup")?;
    restore_to_path(&raw, &destination)?;
    let board = Store::open(&destination)?.load()?;
    if board != archive.to_board()? {
        return Err("reopened database differs from backup".into());
    }
    println!("Restored and reopened {} issues", board.issues.len());
    Ok(())
}
