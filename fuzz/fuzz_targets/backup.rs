#![no_main]
use irontomb_core::Board;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    if let Ok(board) = Board::from_json(text) {
        let json = board.to_json().unwrap();
        assert_eq!(Board::from_json(&json).unwrap(), board);
    }
});
