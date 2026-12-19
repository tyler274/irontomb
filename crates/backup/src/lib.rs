//! Portable, versioned workspace archives. No filesystem or SQLite access.

#![forbid(unsafe_code)]

use irontomb_core::operations::{Command, Id, Role};
use irontomb_core::{Board, Issue, Status};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub const FORMAT: &str = "irontomb.backup";
pub const VERSION: u32 = 2;
pub const SCHEMA: u32 = 2;
pub const PREVIOUS_BOARD_VERSION: u32 = 1;
pub const PREVIOUS_STORE_SCHEMA: u32 = 1;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Archive {
    pub format: String,
    pub version: u32,
    pub schema: u32,
    pub checksum: String,
    pub payload: Payload,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Payload {
    pub workspace: Id,
    pub revision: u64,
    pub members: Vec<Member>,
    pub projects: Vec<Project>,
    pub items: Vec<Item>,
    pub relations: Vec<Relation>,
    pub assets: Vec<Asset>,
    pub receipts: Vec<Receipt>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Member {
    pub user: Id,
    #[serde(
        serialize_with = "serialize_role",
        deserialize_with = "deserialize_role"
    )]
    pub role: Role,
}

fn serialize_role<S: serde::Serializer>(role: &Role, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(match role {
        Role::Owner => "owner",
        Role::Editor => "editor",
        Role::Viewer => "viewer",
    })
}

fn deserialize_role<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Role, D::Error> {
    match String::deserialize(deserializer)?.as_str() {
        "owner" => Ok(Role::Owner),
        "editor" => Ok(Role::Editor),
        "viewer" => Ok(Role::Viewer),
        other => Err(serde::de::Error::custom(format!(
            "Unknown member role {other}"
        ))),
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub id: Id,
    pub states: Vec<Id>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: Id,
    pub project: Id,
    pub author: Id,
    pub title: String,
    pub description: String,
    pub state: Id,
    pub rank: i64,
    pub comments: Vec<Comment>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comment {
    pub author: Id,
    pub body: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationKind {
    Blocks,
    BlockedBy,
    Related,
    Duplicate,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Relation {
    pub id: Id,
    pub kind: RelationKind,
    pub from: Id,
    pub to: Id,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    pub id: Id,
    pub name: String,
    pub media_type: String,
    pub sha256: String,
    pub bytes: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub operation: Id,
    pub actor: Id,
    pub revision: u64,
    pub command: Command,
}

#[derive(Deserialize)]
struct VersionProbe {
    version: Option<u32>,
    format: Option<String>,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i];
        let b1 = if i + 1 < bytes.len() { bytes[i + 1] } else { 0 };
        let b2 = if i + 2 < bytes.len() { bytes[i + 2] } else { 0 };
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if i + 1 < bytes.len() {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < bytes.len() {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

pub fn decode_base64(text: &str) -> Result<Vec<u8>, String> {
    fn value(byte: u8) -> Result<u8, String> {
        match byte {
            b'A'..=b'Z' => Ok(byte - b'A'),
            b'a'..=b'z' => Ok(byte - b'a' + 26),
            b'0'..=b'9' => Ok(byte - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err("Asset bytes are not valid Base64".into()),
        }
    }
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return Err("Asset bytes are not valid Base64".into());
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.as_chunks::<4>().0 {
        let pad = chunk.iter().rev().take_while(|b| **b == b'=').count();
        if pad > 2 || chunk[..4 - pad].contains(&b'=') {
            return Err("Asset bytes are not valid Base64".into());
        }
        let n0 = value(chunk[0])?;
        let n1 = value(chunk[1])?;
        let n2 = if pad == 2 { 0 } else { value(chunk[2])? };
        let n3 = if pad >= 1 { 0 } else { value(chunk[3])? };
        out.push((n0 << 2) | (n1 >> 4));
        if pad < 2 {
            out.push((n1 << 4) | (n2 >> 2));
        }
        if pad < 1 {
            out.push((n2 << 6) | n3);
        }
    }
    if encode_base64(&out) != text {
        return Err("Asset bytes are not canonical Base64".into());
    }
    Ok(out)
}

fn nonempty(text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        Err("Text cannot be blank".into())
    } else {
        Ok(())
    }
}

fn canonical_payload(payload: &Payload) -> Result<Vec<u8>, String> {
    serde_json::to_vec(payload).map_err(|e| e.to_string())
}

impl Payload {
    pub fn checksum(&self) -> Result<String, String> {
        Ok(sha256_hex(&canonical_payload(self)?))
    }

    pub fn validate(&self) -> Result<(), String> {
        let mut users = BTreeSet::new();
        let mut owners = 0usize;
        for member in &self.members {
            if !users.insert(member.user) {
                return Err("Member identifiers must be unique".into());
            }
            if member.role == Role::Owner {
                owners += 1;
            }
        }
        if owners != 1 {
            return Err("Workspace must have exactly one owner".into());
        }

        let mut projects = BTreeMap::new();
        let mut states = BTreeSet::new();
        for project in &self.projects {
            if projects.insert(project.id, project).is_some() {
                return Err("Project identifiers must be unique".into());
            }
            if project.states.is_empty() {
                return Err("Project must declare at least one state".into());
            }
            let mut local = BTreeSet::new();
            for state in &project.states {
                if !local.insert(*state) || !states.insert(*state) {
                    return Err("State identifiers must be unique".into());
                }
            }
        }

        let mut items = BTreeSet::new();
        for item in &self.items {
            if !items.insert(item.id) {
                return Err("Item identifiers must be unique".into());
            }
            nonempty(&item.title)?;
            let project = projects
                .get(&item.project)
                .ok_or("Item project is missing")?;
            if !project.states.contains(&item.state) {
                return Err("Item state is not in its project".into());
            }
            if !users.contains(&item.author) {
                return Err("Item author is not a member".into());
            }
            for comment in &item.comments {
                nonempty(&comment.body)?;
                if !users.contains(&comment.author) {
                    return Err("Comment author is not a member".into());
                }
            }
        }

        let mut relations = BTreeSet::new();
        for relation in &self.relations {
            if !relations.insert(relation.id) {
                return Err("Relation identifiers must be unique".into());
            }
            if relation.from == relation.to {
                return Err("Relation cannot link an item to itself".into());
            }
            if !items.contains(&relation.from) || !items.contains(&relation.to) {
                return Err("Relation endpoint is missing".into());
            }
        }

        let mut assets = BTreeSet::new();
        for asset in &self.assets {
            if !assets.insert(asset.id) {
                return Err("Asset identifiers must be unique".into());
            }
            nonempty(&asset.name)?;
            nonempty(&asset.media_type)?;
            let bytes = decode_base64(&asset.bytes)?;
            if asset.sha256 != sha256_hex(&bytes) {
                return Err("Asset checksum mismatch".into());
            }
        }

        let mut operations = BTreeSet::new();
        for receipt in &self.receipts {
            if !operations.insert(receipt.operation) {
                return Err("Operation identifiers must be unique".into());
            }
            if receipt.command.operation != receipt.operation
                || receipt.command.workspace != self.workspace
            {
                return Err("Receipt does not match its command".into());
            }
            if receipt.revision == 0 || receipt.revision > self.revision {
                return Err("Receipt revision is outside the workspace history".into());
            }
        }
        Ok(())
    }

    pub fn to_board(&self) -> Result<Board, String> {
        self.validate()?;
        let mut board = Board::default();
        let mut items = self.items.clone();
        items.sort_by_key(|item| item.id);
        for item in items {
            let id = item.id.get();
            if id == 0 {
                return Err("Issue identifiers must be positive and unique".into());
            }
            board.issues.push(Issue {
                id,
                title: item.title,
                description: item.description,
                status: status_for_state(item.state),
                comments: item
                    .comments
                    .into_iter()
                    .map(|comment| comment.body)
                    .collect(),
            });
        }
        board.to_json()?;
        Ok(board)
    }
}

fn status_for_state(state: Id) -> Status {
    match state.get() % 3 {
        1 => Status::Todo,
        2 => Status::InProgress,
        _ => Status::Done,
    }
}

fn state_for_status(status: Status, states: &[Id]) -> Id {
    let index = match status {
        Status::Todo => 0,
        Status::InProgress => 1,
        Status::Done => 2,
    };
    states
        .get(index)
        .copied()
        .or_else(|| states.first().copied())
        .unwrap_or_else(|| Id::new(1).unwrap())
}

impl Archive {
    pub fn from_payload(payload: Payload) -> Result<Self, String> {
        payload.validate()?;
        Ok(Self {
            format: FORMAT.into(),
            version: VERSION,
            schema: SCHEMA,
            checksum: payload.checksum()?,
            payload,
        })
    }

    pub fn to_vec(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        serde_json::to_vec(self).map_err(|e| e.to_string())
    }

    pub fn to_json(&self) -> Result<String, String> {
        String::from_utf8(self.to_vec()?).map_err(|e| e.to_string())
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err("Unsupported backup format".into());
        }
        if self.version != VERSION {
            return Err(format!("Unsupported backup version {}", self.version));
        }
        if self.schema != SCHEMA && self.schema != PREVIOUS_STORE_SCHEMA {
            return Err(format!("Unsupported store schema {}", self.schema));
        }
        self.payload.validate()?;
        if self.checksum != self.payload.checksum()? {
            return Err("Archive checksum mismatch".into());
        }
        Ok(())
    }

    pub fn from_slice(bytes: &[u8]) -> Result<Self, String> {
        if bytes.is_empty() {
            return Err("Archive is empty".into());
        }
        let text = std::str::from_utf8(bytes).map_err(|_| "Archive is not UTF-8")?;
        Self::from_json(text)
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        let probe: VersionProbe =
            serde_json::from_str(text).map_err(|_| "Archive is truncated or not JSON")?;
        match (probe.format.as_deref(), probe.version) {
            (Some(FORMAT), Some(VERSION)) => {
                let archive: Archive =
                    serde_json::from_str(text).map_err(|e| format!("Damaged archive: {e}"))?;
                archive.validate()?;
                Ok(archive)
            }
            (Some(_), _) => Err("Unsupported backup format".into()),
            (_, Some(PREVIOUS_BOARD_VERSION)) => Self::from_previous_board(text),
            (_, Some(version)) => Err(format!("Unsupported backup version {version}")),
            _ => Err("Unsupported backup version".into()),
        }
    }

    pub fn from_previous_board(text: &str) -> Result<Self, String> {
        let board = Board::from_json(text)?;
        Self::from_payload(payload_from_board(&board)?)
    }

    pub fn from_board(board: &Board) -> Result<Self, String> {
        Self::from_payload(payload_from_board(board)?)
    }

    pub fn to_board(&self) -> Result<Board, String> {
        self.validate()?;
        self.payload.to_board()
    }
}

pub fn payload_from_board(board: &Board) -> Result<Payload, String> {
    let json = board.to_json()?;
    let board = Board::from_json(&json)?;
    let owner = Id::new(1).unwrap();
    let project = Id::new(1).unwrap();
    let states = vec![
        Id::new(1).unwrap(),
        Id::new(2).unwrap(),
        Id::new(3).unwrap(),
    ];
    let items = board
        .issues
        .iter()
        .map(|issue| {
            Ok(Item {
                id: Id::new(issue.id).ok_or("Issue identifiers must be positive and unique")?,
                project,
                author: owner,
                title: issue.title.clone(),
                description: issue.description.clone(),
                state: state_for_status(issue.status, &states),
                rank: issue.id as i64,
                comments: issue
                    .comments
                    .iter()
                    .map(|body| Comment {
                        author: owner,
                        body: body.clone(),
                    })
                    .collect(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let payload = Payload {
        workspace: owner,
        revision: 0,
        members: vec![Member {
            user: owner,
            role: Role::Owner,
        }],
        projects: vec![Project {
            id: project,
            states,
        }],
        items,
        relations: Vec::new(),
        assets: Vec::new(),
        receipts: Vec::new(),
    };
    payload.validate()?;
    Ok(payload)
}

pub fn apply_board(payload: &mut Payload, board: &Board) -> Result<(), String> {
    let next = payload_from_board(board)?;
    let previous_items: BTreeMap<_, _> = payload
        .items
        .iter()
        .cloned()
        .map(|item| (item.id, item))
        .collect();
    payload.items = next
        .items
        .into_iter()
        .map(|mut item| {
            if let Some(previous) = previous_items.get(&item.id) {
                item.project = previous.project;
                item.author = previous.author;
                item.rank = previous.rank;
                if previous
                    .comments
                    .iter()
                    .map(|comment| comment.body.as_str())
                    .eq(item.comments.iter().map(|comment| comment.body.as_str()))
                {
                    item.comments = previous.comments.clone();
                }
                if status_for_state(previous.state) == status_for_state(item.state) {
                    item.state = previous.state;
                } else if let Some(project) = payload.projects.iter().find(|p| p.id == item.project)
                {
                    item.state = state_for_status(status_for_state(item.state), &project.states);
                }
            } else if let Some(project) = payload.projects.first() {
                item.project = project.id;
                item.state = state_for_status(status_for_state(item.state), &project.states);
            }
            item
        })
        .collect();
    let live: BTreeSet<_> = payload.items.iter().map(|item| item.id).collect();
    payload
        .relations
        .retain(|relation| live.contains(&relation.from) && live.contains(&relation.to));
    payload.validate()
}

pub fn fixture_linked_workspace() -> Result<Archive, String> {
    let owner = Id::new(1).unwrap();
    let editor = Id::new(2).unwrap();
    let project = Id::new(10).unwrap();
    let todo = Id::new(11).unwrap();
    let doing = Id::new(12).unwrap();
    let first = Id::new(40).unwrap();
    let second = Id::new(50).unwrap();
    let asset_bytes = b"synthetic-asset-bytes";
    Archive::from_payload(Payload {
        workspace: owner,
        revision: 3,
        members: vec![
            Member {
                user: owner,
                role: Role::Owner,
            },
            Member {
                user: editor,
                role: Role::Editor,
            },
        ],
        projects: vec![Project {
            id: project,
            states: vec![todo, doing],
        }],
        items: vec![
            Item {
                id: first,
                project,
                author: owner,
                title: "Alpha".into(),
                description: "linked source".into(),
                state: todo,
                rank: 7,
                comments: vec![Comment {
                    author: editor,
                    body: "note".into(),
                }],
            },
            Item {
                id: second,
                project,
                author: owner,
                title: "Beta".into(),
                description: "linked target".into(),
                state: doing,
                rank: 7,
                comments: Vec::new(),
            },
        ],
        relations: vec![Relation {
            id: Id::new(70).unwrap(),
            kind: RelationKind::Blocks,
            from: first,
            to: second,
        }],
        assets: vec![Asset {
            id: Id::new(80).unwrap(),
            name: "diagram.bin".into(),
            media_type: "application/octet-stream".into(),
            sha256: sha256_hex(asset_bytes),
            bytes: encode_base64(asset_bytes),
        }],
        receipts: Vec::new(),
    })
}
