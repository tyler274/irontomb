#![forbid(unsafe_code)]
use irontomb_store::Store;
use std::io::{self, BufRead};

fn main() -> Result<(), String> {
    let path = std::env::args_os().nth(1).ok_or("missing path")?;
    std::fs::File::create_new(&path).map_err(|e| e.to_string())?;
    for line in io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        let fields: Vec<_> = line.split_whitespace().collect();
        let [op, id, value] = &fields[..] else {
            return Err("bad trace".into());
        };
        let id = id.parse::<u64>().map_err(|_| "bad key")?;
        let mut store = Store::open(&path)?;
        let status = match *op {
            "create" => {
                let actual = store.update(|board| board.create(value))?;
                assert_eq!(actual, id);
                "201"
            }
            // The current board accepts edits without actor context. Do not
            // implement an authorization policy or sort routine in this adapter.
            "guest_edit" => {
                store.update(|board| board.edit(id, value, ""))?;
                "200"
            }
            "rank" => "unsupported",
            _ => return Err("bad operation".into()),
        };
        drop(store);
        let board = Store::open(&path)?.load()?;
        println!("{status}\t{}", board.to_json()?);
    }
    Ok(())
}
