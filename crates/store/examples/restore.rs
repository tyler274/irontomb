use irontomb_core::Board;
use irontomb_store::Store;

fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let (Some(source), Some(destination), None) = (args.next(), args.next(), args.next()) else {
        return Err("usage: restore BACKUP NEW_DATABASE".into());
    };
    let raw = std::fs::read_to_string(source).map_err(|e| e.to_string())?;
    let board = Board::from_json(&raw).map_err(|_| "invalid backup")?;
    let mut options = std::fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .create_new(true)
        .write(true)
        .open(&destination)
        .map_err(|e| e.to_string())?;
    let mut db = Store::open(&destination)?;
    db.save(&raw, &Board::default().to_json()?)?;
    drop(db);
    if Store::open(destination)?.load()? != board {
        return Err("reopened database differs from backup".into());
    }
    println!("Restored and reopened {} issues", board.issues.len());
    Ok(())
}
