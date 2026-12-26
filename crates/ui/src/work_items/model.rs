use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attachment {
    pub id: u64,
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub digest: String,
    pub uri: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityKind {
    Created,
    Edited,
    Moved,
    Commented,
    Attached,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Activity {
    pub sequence: u64,
    pub actor: u64,
    pub kind: ActivityKind,
    pub detail: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub item: Option<u64>,
    pub title: String,
    pub description: String,
    pub base_revision: u64,
    pub interrupted: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemRecord {
    pub id: u64,
    pub title: String,
    pub description: String,
    pub state: u64,
    pub rank: i64,
    pub revision: u64,
    pub restricted: bool,
    pub comments: Vec<String>,
    pub attachments: Vec<Attachment>,
    pub activity: Vec<Activity>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Detail {
    pub item: ItemRecord,
    pub draft: Option<Draft>,
    pub conflict: Option<Conflict>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Conflict {
    pub item: u64,
    pub base_revision: u64,
    pub current_revision: u64,
    pub local_title: String,
    pub local_description: String,
    pub remote_title: String,
    pub remote_description: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BulkOutcome {
    pub applied: Vec<u64>,
    pub denied: Vec<(u64, String)>,
}
