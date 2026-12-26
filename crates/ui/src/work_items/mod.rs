//! Work-item details, local drafts, attachment references, activity and bulk edits.
//! Remote upload jobs stay outside this module.

mod fixture;
mod model;
mod session;
mod view;

pub use fixture::{WorkItemFixture, id as fixture_id, synthetic_fixture};
pub use model::{
    Activity, ActivityKind, Attachment, BulkOutcome, Conflict, Detail, Draft, ItemRecord,
};
pub use session::{Session, open_fixture, reload_offline, replay_trace};
pub use view::{BulkBar, DetailPanel, WorkItemApp};
