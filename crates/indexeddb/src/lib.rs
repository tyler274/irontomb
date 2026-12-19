//! Browser IndexedDB persistence for I11 workspaces.
//! Stores are versioned; failed upgrades and quota errors leave the prior snapshot readable.
//! This crate does not open the filesystem or perform remote sync.

#![forbid(unsafe_code)]

mod error;
mod memory;
mod record;

#[cfg(target_arch = "wasm32")]
mod db;

pub use error::StoreError;
pub use memory::MemoryStore;
pub use record::{
    ItemSnapshot, LogEntry, PREVIOUS_SCHEMA, SCHEMA_VERSION, WorkspaceRecord, decode, encode,
    migrate_v1, ordered_items, replay,
};

#[cfg(target_arch = "wasm32")]
pub use db::{
    commit, create, current_schema, delete_database, inject_quota_failure, inject_upgrade_failure,
    items, load, migrate_legacy, open, read_legacy, seed_legacy_without_upgrade,
    seed_previous_schema,
};
