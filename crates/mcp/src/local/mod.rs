//! Local stdio MCP over the I11 workspace command layer and I13 store.

mod hydrate;
mod protocol;
mod tools;

pub use protocol::{Session, serve_stdio};
pub use tools::{call, tools};

use irontomb_backup::Archive;
use irontomb_core::operations::Id;
use irontomb_store::Store;

pub fn open_store() -> Result<Store, String> {
    Store::configured()
}

pub fn load_archive(store: &Store) -> Result<Archive, String> {
    Archive::from_slice(&store.export_archive()?)
}

pub fn save_archive(store: &mut Store, archive: &Archive) -> Result<(), String> {
    store.restore_archive(&archive.to_vec()?)
}

pub fn parse_id(value: u64) -> Result<Id, String> {
    Id::new(value).ok_or_else(|| "Identifier must be positive".into())
}
