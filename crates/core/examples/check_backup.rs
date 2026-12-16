use irontomb_core::Board;

fn main() -> Result<(), String> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("usage: check_backup FILE")?;
    let json = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let board = Board::from_json(&json).map_err(|_| "invalid backup")?;
    if Board::from_json(&board.to_json()?)? != board {
        return Err("round trip changed the board".into());
    }
    println!("Round trip preserved {} issues", board.issues.len());
    Ok(())
}
