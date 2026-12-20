//! Local desktop IPC. Window labels, I11 actors and restore paths are checked
//! before SQLite.

#![forbid(unsafe_code)]

mod convert;
pub mod native;

use convert::{archive_from_browser_backup, record_from_payload, workspace_from_payload};
use irontomb_backup::Archive;
use irontomb_core::operations::{Action, Command, Id};
use irontomb_indexeddb::encode;
use irontomb_store::{Store, restore_to_path};
use native::NativeShell;
use serde::Deserialize;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

pub const MAIN_WINDOW: &str = "main";

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveBoardRequest {
    pub json: String,
    pub expected: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveItemRequest {
    pub actor: u64,
    pub project: u64,
    pub item: u64,
    pub state: u64,
    pub rank: i64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportBackupRequest {
    pub backup: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestorePathRequest {
    pub path: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestoreBackupRequest {
    pub path: String,
    pub archive: String,
}

pub struct Session {
    store: Store,
    restore_dir: Option<PathBuf>,
}

pub fn authorize(window: &str) -> Result<(), String> {
    if window == MAIN_WINDOW {
        Ok(())
    } else {
        Err(format!("Unauthorized window: {window}"))
    }
}

pub fn parse_save_board(payload: &str) -> Result<SaveBoardRequest, String> {
    serde_json::from_str(payload).map_err(|_| "Invalid IPC payload".into())
}

pub fn parse_move_item(payload: &str) -> Result<MoveItemRequest, String> {
    serde_json::from_str(payload).map_err(|_| "Invalid IPC payload".into())
}

pub fn parse_import_backup(payload: &str) -> Result<ImportBackupRequest, String> {
    serde_json::from_str(payload).map_err(|_| "Invalid IPC payload".into())
}

pub fn parse_restore_path(payload: &str) -> Result<RestorePathRequest, String> {
    serde_json::from_str(payload).map_err(|_| "Invalid IPC payload".into())
}

pub fn parse_restore_backup(payload: &str) -> Result<RestoreBackupRequest, String> {
    serde_json::from_str(payload).map_err(|_| "Invalid IPC payload".into())
}

fn parse_id(value: u64) -> Result<Id, String> {
    Id::new(value).ok_or_else(|| "Identifier must be positive".into())
}

fn has_parent_dir(path: &Path) -> bool {
    path.components()
        .any(|component| matches!(component, Component::ParentDir))
}

fn resolve_existing_prefix(path: &Path) -> Result<PathBuf, String> {
    let mut existing = path.to_path_buf();
    let mut missing: Vec<OsString> = Vec::new();
    while !existing.exists() {
        let name = existing
            .file_name()
            .ok_or("Restore path is outside the selected destination")?
            .to_os_string();
        missing.push(name);
        existing = existing
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .ok_or("Restore path is outside the selected destination")?
            .to_path_buf();
    }
    let mut canonical = existing
        .canonicalize()
        .map_err(|_| "Restore path is outside the selected destination")?;
    for name in missing.into_iter().rev() {
        canonical.push(name);
    }
    Ok(canonical)
}

fn contained_destination(allowed: &Path, destination: &Path) -> Result<PathBuf, String> {
    if destination.as_os_str().is_empty() || has_parent_dir(destination) {
        return Err("Restore path is outside the selected destination".into());
    }
    let allowed = allowed
        .canonicalize()
        .map_err(|_| "Selected restore destination is unavailable")?;
    let candidate = if destination.is_absolute() {
        destination.to_path_buf()
    } else {
        allowed.join(destination)
    };
    let resolved = resolve_existing_prefix(&candidate)?;
    if !resolved.starts_with(&allowed) {
        return Err("Restore path is outside the selected destination".into());
    }
    Ok(resolved)
}

fn next_operation(payload: &irontomb_backup::Payload) -> Result<Id, String> {
    let next = payload
        .receipts
        .iter()
        .map(|receipt| receipt.operation.get())
        .max()
        .unwrap_or(u64::from(u32::MAX))
        .checked_add(1)
        .ok_or("Operation identifiers exhausted")?;
    parse_id(next)
}

impl Session {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        Ok(Self {
            store: Store::open(path)?,
            restore_dir: None,
        })
    }

    pub fn snapshot(&self) -> Result<Vec<u8>, String> {
        self.store.export_archive()
    }

    pub fn load_board(&self, window: &str) -> Result<String, String> {
        authorize(window)?;
        self.store.load()?.to_json()
    }

    pub fn save_board(&mut self, window: &str, request: &SaveBoardRequest) -> Result<(), String> {
        authorize(window)?;
        self.store.save(&request.json, &request.expected)
    }

    pub fn import_browser_backup(&mut self, window: &str, backup: &str) -> Result<(), String> {
        authorize(window)?;
        let archive = archive_from_browser_backup(backup)?;
        self.store.restore_archive(&archive.to_vec()?)
    }

    pub fn move_item(&mut self, window: &str, request: &MoveItemRequest) -> Result<(), String> {
        authorize(window)?;
        let actor = parse_id(request.actor)?;
        let project = parse_id(request.project)?;
        let item = parse_id(request.item)?;
        let state = parse_id(request.state)?;
        let mut archive = Archive::from_slice(&self.store.export_archive()?)?;
        let mut workspace = workspace_from_payload(&archive.payload)?;
        let command = Command {
            workspace: archive.payload.workspace,
            operation: next_operation(&archive.payload)?,
            expected_revision: workspace.revision(),
            action: Action::Move {
                project,
                item,
                state,
                rank: request.rank,
            },
        };
        let revision = workspace
            .apply(actor, command.clone())
            .map_err(|error| format!("{error:?}"))?;
        let moved = workspace
            .items(archive.payload.workspace, actor, project)
            .map_err(|error| format!("{error:?}"))?
            .into_iter()
            .find(|candidate| candidate.id == item)
            .ok_or("Item is missing")?;
        let stored = archive
            .payload
            .items
            .iter_mut()
            .find(|candidate| candidate.id == item && candidate.project == project)
            .ok_or("Item is missing")?;
        stored.state = moved.state;
        stored.rank = moved.rank;
        archive.payload.revision = archive
            .payload
            .revision
            .checked_add(1)
            .ok_or("Revision exhausted")?;
        archive.payload.receipts.push(irontomb_backup::Receipt {
            operation: command.operation,
            actor,
            revision,
            command,
        });
        let next = Archive::from_payload(archive.payload)?;
        self.store.restore_archive(&next.to_vec()?)
    }

    pub fn export_indexeddb(&self, window: &str) -> Result<String, String> {
        authorize(window)?;
        let archive = Archive::from_slice(&self.store.export_archive()?)?;
        let record = record_from_payload(&archive.payload)?;
        encode(&record).map_err(|error| format!("{error:?}"))
    }

    pub fn select_restore_destination(&mut self, window: &str, path: &str) -> Result<(), String> {
        authorize(window)?;
        let path = PathBuf::from(path);
        if has_parent_dir(&path) {
            return Err("Restore path is outside the selected destination".into());
        }
        let canonical = path
            .canonicalize()
            .map_err(|_| "Selected restore destination is unavailable")?;
        if !canonical.is_dir() {
            return Err("Selected restore destination must be a directory".into());
        }
        self.restore_dir = Some(canonical);
        Ok(())
    }

    pub fn restore_backup(
        &mut self,
        window: &str,
        destination: &str,
        archive: &str,
    ) -> Result<(), String> {
        authorize(window)?;
        let allowed = self
            .restore_dir
            .as_ref()
            .ok_or("No restore destination is selected")?;
        let destination = contained_destination(allowed, Path::new(destination))?;
        restore_to_path(archive.as_bytes(), destination)
    }
}

#[tauri::command]
fn load_board(
    window: tauri::Window,
    session: tauri::State<'_, std::sync::Mutex<Session>>,
) -> Result<String, String> {
    session
        .lock()
        .map_err(|error| error.to_string())?
        .load_board(window.label())
}

#[tauri::command]
fn save_board(
    window: tauri::Window,
    session: tauri::State<'_, std::sync::Mutex<Session>>,
    request: SaveBoardRequest,
) -> Result<(), String> {
    session
        .lock()
        .map_err(|error| error.to_string())?
        .save_board(window.label(), &request)
}

#[tauri::command]
fn move_item(
    window: tauri::Window,
    session: tauri::State<'_, std::sync::Mutex<Session>>,
    request: MoveItemRequest,
) -> Result<(), String> {
    session
        .lock()
        .map_err(|error| error.to_string())?
        .move_item(window.label(), &request)
}

#[tauri::command]
fn import_browser_backup(
    window: tauri::Window,
    session: tauri::State<'_, std::sync::Mutex<Session>>,
    request: ImportBackupRequest,
) -> Result<(), String> {
    session
        .lock()
        .map_err(|error| error.to_string())?
        .import_browser_backup(window.label(), &request.backup)
}

#[tauri::command]
fn export_indexeddb(
    window: tauri::Window,
    session: tauri::State<'_, std::sync::Mutex<Session>>,
) -> Result<String, String> {
    session
        .lock()
        .map_err(|error| error.to_string())?
        .export_indexeddb(window.label())
}

#[tauri::command]
fn select_restore_destination(
    window: tauri::Window,
    session: tauri::State<'_, std::sync::Mutex<Session>>,
    request: RestorePathRequest,
) -> Result<(), String> {
    session
        .lock()
        .map_err(|error| error.to_string())?
        .select_restore_destination(window.label(), &request.path)
}

#[tauri::command]
fn restore_backup(
    window: tauri::Window,
    session: tauri::State<'_, std::sync::Mutex<Session>>,
    request: RestoreBackupRequest,
) -> Result<(), String> {
    session
        .lock()
        .map_err(|error| error.to_string())?
        .restore_backup(window.label(), &request.path, &request.archive)
}

pub fn run() -> Result<(), String> {
    tauri::Builder::default()
        .manage(std::sync::Mutex::new(Session {
            store: Store::configured()?,
            restore_dir: None,
        }))
        .manage(std::sync::Mutex::new(NativeShell::default()))
        .invoke_handler(tauri::generate_handler![
            load_board,
            save_board,
            move_item,
            import_browser_backup,
            export_indexeddb,
            select_restore_destination,
            restore_backup
        ])
        .setup(|app| native::attach(app).map_err(Into::into))
        .run(tauri::generate_context!())
        .map_err(|error| error.to_string())
}
