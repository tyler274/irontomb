//! Shared CSR list and kanban views over one ordered board snapshot.
//! Advanced layouts and native chrome stay outside this module.

mod adapter;
mod fixture;
mod model;
mod session;
mod view;

pub use adapter::{Adapter, MemoryAdapter};
pub use fixture::{BoardFixture, id as fixture_id, synthetic_fixture};
pub use model::{BoardView, Card, Column, Key, ViewKind, project};
pub use session::{Session, open_fixture, reload_offline};
pub use view::{BoardApp, KanbanView, ListView};
