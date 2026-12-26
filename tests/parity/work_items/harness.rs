use std::env;
use std::fs;

fn main() {
    let path = env::args().nth(1).expect("fixture path");
    let json = fs::read_to_string(path).expect("read fixture");
    print!(
        "{}",
        irontomb_ui::work_items::replay_trace(&json).expect("replay")
    );
}
