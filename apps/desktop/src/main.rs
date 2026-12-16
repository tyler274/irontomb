#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use irontomb_store::Store;
use std::sync::Mutex;
use tauri::State;

#[tauri::command]
fn load_board(store: State<'_, Mutex<Store>>) -> Result<String, String> {
    store.lock().map_err(|e| e.to_string())?.load()?.to_json()
}

#[tauri::command]
fn save_board(
    store: State<'_, Mutex<Store>>,
    json: String,
    expected: String,
) -> Result<(), String> {
    store
        .lock()
        .map_err(|e| e.to_string())?
        .save(&json, &expected)
}

fn main() -> Result<(), String> {
    tauri::Builder::default()
        .manage(Mutex::new(Store::configured()?))
        .invoke_handler(tauri::generate_handler![load_board, save_board])
        .run(tauri::generate_context!())
        .map_err(|error| error.to_string())
}
