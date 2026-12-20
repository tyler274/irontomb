//! Recover comments, documents, scoped views, history and assets.
//!
//! General custom-view listings do not cover project-scoped or archived views.
//! Unavailable scopes and failed retrieval are reported separately from valid
//! empty collections. Narrative text is retained as inert data. Signed URLs are
//! not stored. Asset bytes are kept only when the checksum matches.

mod sha256;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub use sha256::sha256_hex;

const COMMENT_FIELDS: &[&str] = &[
    "id",
    "issue_id",
    "parent_id",
    "author_id",
    "created_at",
    "updated_at",
    "body",
];
const DOCUMENT_FIELDS: &[&str] = &[
    "id",
    "project_id",
    "author_id",
    "created_at",
    "updated_at",
    "title",
    "body",
    "history",
];
const REVISION_FIELDS: &[&str] = &["id", "author_id", "created_at", "title", "body"];
const VIEW_FIELDS: &[&str] = &[
    "id",
    "name",
    "scope",
    "project_id",
    "archived",
    "author_id",
    "created_at",
    "updated_at",
];
const ASSET_FIELDS: &[&str] = &[
    "id",
    "issue_id",
    "name",
    "media_type",
    "retrieval",
    "url",
    "bytes_hex",
    "sha256",
];
const COLLECTION_FIELDS: &[&str] = &["status", "items", "project_id"];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollectionStatus {
    Ok,
    Unavailable,
    Failed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewScope {
    General,
    Project,
    Archived,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetrievalStatus {
    Ok,
    Expired,
    Failed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceComment {
    pub id: String,
    pub issue_id: String,
    pub parent_id: Option<String>,
    pub author_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub body: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceRevision {
    pub id: String,
    pub author_id: Option<String>,
    pub created_at: String,
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceDocument {
    pub id: String,
    pub project_id: Option<String>,
    pub author_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub title: String,
    pub body: String,
    pub history: Vec<SourceRevision>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceView {
    pub id: String,
    pub name: String,
    pub scope: ViewScope,
    pub project_id: Option<String>,
    pub archived: bool,
    pub author_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceAsset {
    pub id: String,
    pub issue_id: Option<String>,
    pub name: String,
    pub media_type: String,
    pub retrieval: RetrievalStatus,
    pub bytes_hex: Option<String>,
    pub sha256: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Collection<T> {
    pub status: CollectionStatus,
    pub items: Vec<T>,
}

impl<T> Default for Collection<T> {
    fn default() -> Self {
        Self {
            status: CollectionStatus::Ok,
            items: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub comments: Collection<SourceComment>,
    pub documents: Collection<SourceDocument>,
    pub views_general: Collection<SourceView>,
    pub views_scoped: Collection<SourceView>,
    pub views_archived: Collection<SourceView>,
    pub assets: Collection<SourceAsset>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappedComment {
    pub source_id: String,
    pub local_id: u64,
    pub issue_source_id: String,
    pub parent_source_id: Option<String>,
    pub author_source_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub body: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappedRevision {
    pub source_id: String,
    pub author_source_id: Option<String>,
    pub created_at: String,
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappedDocument {
    pub source_id: String,
    pub local_id: u64,
    pub project_source_id: Option<String>,
    pub author_source_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub title: String,
    pub body: String,
    pub history: Vec<MappedRevision>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappedView {
    pub source_id: String,
    pub local_id: u64,
    pub name: String,
    pub scope: ViewScope,
    pub project_source_id: Option<String>,
    pub archived: bool,
    pub author_source_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappedAsset {
    pub source_id: String,
    pub local_id: u64,
    pub issue_source_id: Option<String>,
    pub name: String,
    pub media_type: String,
    pub retrieval: RetrievalStatus,
    pub sha256: Option<String>,
    pub bytes_hex: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DanglingKind {
    CommentParent,
    CommentIssue,
    DocumentProject,
    ViewProject,
    AssetIssue,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DanglingRef {
    pub from_source_id: String,
    pub kind: DanglingKind,
    pub target_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnsupportedField {
    pub source_id: Option<String>,
    pub field: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnavailableScope {
    pub scope: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FailedRetrieval {
    pub source_id: String,
    pub reason: RetrievalStatus,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContentStore {
    pub version: u8,
    next_local_id: u64,
    pub comments: BTreeMap<String, MappedComment>,
    pub documents: BTreeMap<String, MappedDocument>,
    pub views: BTreeMap<String, MappedView>,
    pub assets: BTreeMap<String, MappedAsset>,
    pub comments_status: CollectionStatus,
    pub documents_status: CollectionStatus,
    pub views_general_status: CollectionStatus,
    pub views_scoped_status: CollectionStatus,
    pub views_archived_status: CollectionStatus,
    pub assets_status: CollectionStatus,
    pub dangling: Vec<DanglingRef>,
    pub unsupported: Vec<UnsupportedField>,
    pub unavailable: Vec<UnavailableScope>,
    pub failed_retrieval: Vec<FailedRetrieval>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidId,
    Conflict,
    UnsupportedVersion,
    InvalidJson,
    ChecksumMismatch,
    InvalidBytes,
}

impl Default for ContentStore {
    fn default() -> Self {
        Self::new()
    }
}

impl ContentStore {
    pub fn new() -> Self {
        Self {
            version: 1,
            next_local_id: 1,
            comments: BTreeMap::new(),
            documents: BTreeMap::new(),
            views: BTreeMap::new(),
            assets: BTreeMap::new(),
            comments_status: CollectionStatus::Ok,
            documents_status: CollectionStatus::Ok,
            views_general_status: CollectionStatus::Unavailable,
            views_scoped_status: CollectionStatus::Unavailable,
            views_archived_status: CollectionStatus::Unavailable,
            assets_status: CollectionStatus::Ok,
            dangling: Vec::new(),
            unsupported: Vec::new(),
            unavailable: Vec::new(),
            failed_retrieval: Vec::new(),
        }
    }

    pub fn from_json(text: &str) -> Result<Self, Error> {
        let mut store: Self = serde_json::from_str(text).map_err(|_| Error::Conflict)?;
        if store.version != 1 {
            return Err(Error::UnsupportedVersion);
        }
        store.validate_ids()?;
        store.rebuild_reports();
        Ok(store)
    }

    pub fn to_json(&self) -> Result<String, Error> {
        serde_json::to_string(self).map_err(|_| Error::Conflict)
    }

    /// Merge a content observation. Existing source IDs keep local IDs.
    /// Failure leaves `self` unchanged. Unavailable scopes and failed
    /// retrieval are recorded; they are not treated as empty collections.
    pub fn apply(&mut self, observation: &Observation) -> Result<(), Error> {
        let parsed = ParsedObservation::parse(observation, Vec::new(), CollectionPresence::all())?;
        self.commit(parsed)
    }

    pub fn apply_json(&mut self, text: &str) -> Result<(), Error> {
        let (observation, unsupported, presence) = parse_observation_json(text)?;
        let parsed = ParsedObservation::parse(&observation, unsupported, presence)?;
        self.commit(parsed)
    }

    pub fn granted_role(&self, source_user_id: &str) -> Option<&'static str> {
        let _ = (self, source_user_id);
        None
    }

    fn commit(&mut self, parsed: ParsedObservation) -> Result<(), Error> {
        let mut next = self.clone();
        if parsed.comments_present {
            next.merge_comments(&parsed)?;
            next.comments_status = parsed.comments_status;
        }
        if parsed.documents_present {
            next.merge_documents(&parsed)?;
            next.documents_status = parsed.documents_status;
        }
        next.merge_views(&parsed)?;
        if parsed.assets_present {
            next.merge_assets(&parsed)?;
            next.assets_status = parsed.assets_status;
        }
        if parsed.views_general_present {
            next.views_general_status = parsed.views_general_status;
        }
        if parsed.views_scoped_present {
            next.views_scoped_status = parsed.views_scoped_status;
        }
        if parsed.views_archived_present {
            next.views_archived_status = parsed.views_archived_status;
        }
        next.unsupported.extend(parsed.unsupported);
        next.unsupported.sort();
        next.unsupported.dedup();
        next.rebuild_reports();
        *self = next;
        Ok(())
    }

    fn merge_comments(&mut self, parsed: &ParsedObservation) -> Result<(), Error> {
        if parsed.comments_status != CollectionStatus::Ok {
            return Ok(());
        }
        for comment in &parsed.comments {
            if let Some(existing) = self.comments.get(&comment.source_id) {
                if existing.issue_source_id != comment.issue_source_id {
                    return Err(Error::Conflict);
                }
                let mut updated = existing.clone();
                updated.parent_source_id = comment.parent_source_id.clone();
                updated.author_source_id = comment.author_source_id.clone();
                updated.created_at = comment.created_at.clone();
                updated.updated_at = comment.updated_at.clone();
                updated.body = comment.body.clone();
                self.comments.insert(comment.source_id.clone(), updated);
            } else {
                let local_id = self.allocate()?;
                self.comments.insert(
                    comment.source_id.clone(),
                    MappedComment {
                        source_id: comment.source_id.clone(),
                        local_id,
                        issue_source_id: comment.issue_source_id.clone(),
                        parent_source_id: comment.parent_source_id.clone(),
                        author_source_id: comment.author_source_id.clone(),
                        created_at: comment.created_at.clone(),
                        updated_at: comment.updated_at.clone(),
                        body: comment.body.clone(),
                    },
                );
            }
        }
        Ok(())
    }

    fn merge_documents(&mut self, parsed: &ParsedObservation) -> Result<(), Error> {
        if parsed.documents_status != CollectionStatus::Ok {
            return Ok(());
        }
        for document in &parsed.documents {
            if let Some(existing) = self.documents.get(&document.source_id) {
                let mut updated = existing.clone();
                updated.project_source_id = document.project_source_id.clone();
                updated.author_source_id = document.author_source_id.clone();
                updated.created_at = document.created_at.clone();
                updated.updated_at = document.updated_at.clone();
                updated.title = document.title.clone();
                updated.body = document.body.clone();
                updated.history = merge_history(&existing.history, &document.history);
                self.documents.insert(document.source_id.clone(), updated);
            } else {
                let local_id = self.allocate()?;
                self.documents.insert(
                    document.source_id.clone(),
                    MappedDocument {
                        source_id: document.source_id.clone(),
                        local_id,
                        project_source_id: document.project_source_id.clone(),
                        author_source_id: document.author_source_id.clone(),
                        created_at: document.created_at.clone(),
                        updated_at: document.updated_at.clone(),
                        title: document.title.clone(),
                        body: document.body.clone(),
                        history: document.history.clone(),
                    },
                );
            }
        }
        Ok(())
    }

    fn merge_views(&mut self, parsed: &ParsedObservation) -> Result<(), Error> {
        for view in parsed
            .views_general
            .iter()
            .chain(parsed.views_scoped.iter())
            .chain(parsed.views_archived.iter())
        {
            if let Some(existing) = self.views.get(&view.source_id) {
                if existing.scope != view.scope {
                    return Err(Error::Conflict);
                }
                let mut updated = existing.clone();
                updated.name = view.name.clone();
                updated.project_source_id = view.project_source_id.clone();
                updated.archived = view.archived;
                updated.author_source_id = view.author_source_id.clone();
                updated.created_at = view.created_at.clone();
                updated.updated_at = view.updated_at.clone();
                self.views.insert(view.source_id.clone(), updated);
            } else {
                let local_id = self.allocate()?;
                self.views.insert(
                    view.source_id.clone(),
                    MappedView {
                        source_id: view.source_id.clone(),
                        local_id,
                        name: view.name.clone(),
                        scope: view.scope,
                        project_source_id: view.project_source_id.clone(),
                        archived: view.archived,
                        author_source_id: view.author_source_id.clone(),
                        created_at: view.created_at.clone(),
                        updated_at: view.updated_at.clone(),
                    },
                );
            }
        }
        Ok(())
    }

    fn merge_assets(&mut self, parsed: &ParsedObservation) -> Result<(), Error> {
        if parsed.assets_status != CollectionStatus::Ok {
            return Ok(());
        }
        for asset in &parsed.assets {
            if let Some(existing) = self.assets.get(&asset.source_id) {
                let mut updated = existing.clone();
                updated.issue_source_id = asset.issue_source_id.clone();
                updated.name = asset.name.clone();
                updated.media_type = asset.media_type.clone();
                if asset.retrieval == RetrievalStatus::Ok {
                    updated.retrieval = RetrievalStatus::Ok;
                    updated.sha256 = asset.sha256.clone();
                    updated.bytes_hex = asset.bytes_hex.clone();
                } else if existing.retrieval != RetrievalStatus::Ok {
                    updated.retrieval = asset.retrieval;
                    updated.sha256 = None;
                    updated.bytes_hex = None;
                }
                self.assets.insert(asset.source_id.clone(), updated);
            } else {
                let local_id = self.allocate()?;
                self.assets.insert(
                    asset.source_id.clone(),
                    MappedAsset {
                        source_id: asset.source_id.clone(),
                        local_id,
                        issue_source_id: asset.issue_source_id.clone(),
                        name: asset.name.clone(),
                        media_type: asset.media_type.clone(),
                        retrieval: asset.retrieval,
                        sha256: asset.sha256.clone(),
                        bytes_hex: asset.bytes_hex.clone(),
                    },
                );
            }
        }
        Ok(())
    }

    fn rebuild_reports(&mut self) {
        let mut dangling = BTreeSet::new();
        for comment in self.comments.values() {
            if let Some(parent) = &comment.parent_source_id
                && !self.comments.contains_key(parent)
            {
                dangling.insert(DanglingRef {
                    from_source_id: comment.source_id.clone(),
                    kind: DanglingKind::CommentParent,
                    target_id: parent.clone(),
                });
            }
        }
        self.dangling = dangling.into_iter().collect();

        let mut unavailable = BTreeSet::new();
        if self.comments_status == CollectionStatus::Unavailable {
            unavailable.insert(UnavailableScope {
                scope: "comments".into(),
            });
        }
        if self.documents_status == CollectionStatus::Unavailable {
            unavailable.insert(UnavailableScope {
                scope: "documents".into(),
            });
        }
        if self.views_general_status == CollectionStatus::Unavailable {
            unavailable.insert(UnavailableScope {
                scope: "views_general".into(),
            });
        }
        if self.views_scoped_status == CollectionStatus::Unavailable {
            unavailable.insert(UnavailableScope {
                scope: "views_scoped".into(),
            });
        }
        if self.views_archived_status == CollectionStatus::Unavailable {
            unavailable.insert(UnavailableScope {
                scope: "views_archived".into(),
            });
        }
        if self.assets_status == CollectionStatus::Unavailable {
            unavailable.insert(UnavailableScope {
                scope: "assets".into(),
            });
        }
        self.unavailable = unavailable.into_iter().collect();

        let mut failed = BTreeSet::new();
        if self.comments_status == CollectionStatus::Failed {
            failed.insert(FailedRetrieval {
                source_id: "comments".into(),
                reason: RetrievalStatus::Failed,
            });
        }
        if self.documents_status == CollectionStatus::Failed {
            failed.insert(FailedRetrieval {
                source_id: "documents".into(),
                reason: RetrievalStatus::Failed,
            });
        }
        if self.views_general_status == CollectionStatus::Failed {
            failed.insert(FailedRetrieval {
                source_id: "views_general".into(),
                reason: RetrievalStatus::Failed,
            });
        }
        if self.views_scoped_status == CollectionStatus::Failed {
            failed.insert(FailedRetrieval {
                source_id: "views_scoped".into(),
                reason: RetrievalStatus::Failed,
            });
        }
        if self.views_archived_status == CollectionStatus::Failed {
            failed.insert(FailedRetrieval {
                source_id: "views_archived".into(),
                reason: RetrievalStatus::Failed,
            });
        }
        if self.assets_status == CollectionStatus::Failed {
            failed.insert(FailedRetrieval {
                source_id: "assets".into(),
                reason: RetrievalStatus::Failed,
            });
        }
        for asset in self.assets.values() {
            if asset.retrieval != RetrievalStatus::Ok {
                failed.insert(FailedRetrieval {
                    source_id: asset.source_id.clone(),
                    reason: asset.retrieval,
                });
            }
        }
        self.failed_retrieval = failed.into_iter().collect();
    }

    fn allocate(&mut self) -> Result<u64, Error> {
        let id = self.next_local_id;
        self.next_local_id = id.checked_add(1).ok_or(Error::Conflict)?;
        Ok(id)
    }

    fn validate_ids(&self) -> Result<(), Error> {
        let mut seen = BTreeSet::new();
        for (id, comment) in &self.comments {
            if canonical_id(id)? != *id
                || comment.source_id != *id
                || comment.local_id == 0
                || !seen.insert(comment.local_id)
            {
                return Err(Error::Conflict);
            }
            canonical_id(&comment.issue_source_id)?;
            if let Some(parent) = &comment.parent_source_id {
                canonical_id(parent)?;
            }
            if let Some(author) = &comment.author_source_id {
                canonical_id(author)?;
            }
        }
        for (id, document) in &self.documents {
            if canonical_id(id)? != *id
                || document.source_id != *id
                || document.local_id == 0
                || !seen.insert(document.local_id)
            {
                return Err(Error::Conflict);
            }
            if let Some(project) = &document.project_source_id {
                canonical_id(project)?;
            }
            if let Some(author) = &document.author_source_id {
                canonical_id(author)?;
            }
            for revision in &document.history {
                canonical_id(&revision.source_id)?;
                if let Some(author) = &revision.author_source_id {
                    canonical_id(author)?;
                }
            }
        }
        for (id, view) in &self.views {
            if canonical_id(id)? != *id
                || view.source_id != *id
                || view.local_id == 0
                || !seen.insert(view.local_id)
            {
                return Err(Error::Conflict);
            }
            if let Some(project) = &view.project_source_id {
                canonical_id(project)?;
            }
            if let Some(author) = &view.author_source_id {
                canonical_id(author)?;
            }
        }
        for (id, asset) in &self.assets {
            if canonical_id(id)? != *id
                || asset.source_id != *id
                || asset.local_id == 0
                || !seen.insert(asset.local_id)
            {
                return Err(Error::Conflict);
            }
            if let Some(issue) = &asset.issue_source_id {
                canonical_id(issue)?;
            }
            if asset.retrieval == RetrievalStatus::Ok {
                let bytes = decode_hex(asset.bytes_hex.as_deref().ok_or(Error::Conflict)?)?;
                let digest = asset.sha256.as_deref().ok_or(Error::Conflict)?;
                if sha256_hex(&bytes) != digest {
                    return Err(Error::ChecksumMismatch);
                }
            }
        }
        if seen.iter().next_back().copied().unwrap_or(0) >= self.next_local_id {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}

fn merge_history(existing: &[MappedRevision], incoming: &[MappedRevision]) -> Vec<MappedRevision> {
    let mut by_id = BTreeMap::new();
    for revision in existing.iter().chain(incoming.iter()) {
        by_id.insert(revision.source_id.clone(), revision.clone());
    }
    let mut history: Vec<_> = by_id.into_values().collect();
    history.sort_by(|left, right| {
        left.created_at
            .cmp(&right.created_at)
            .then(left.source_id.cmp(&right.source_id))
    });
    history
}

fn canonical_id(value: &str) -> Result<String, Error> {
    Uuid::parse_str(value)
        .map(|id| id.to_string())
        .map_err(|_| Error::InvalidId)
}

fn optional_canonical(value: &Option<String>) -> Result<Option<String>, Error> {
    match value {
        Some(id) => Ok(Some(canonical_id(id)?)),
        None => Ok(None),
    }
}

fn decode_hex(text: &str) -> Result<Vec<u8>, Error> {
    if !text.len().is_multiple_of(2) {
        return Err(Error::InvalidBytes);
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let bytes = text.as_bytes();
    for pair in bytes.as_chunks::<2>().0 {
        let high = hex_value(pair[0])?;
        let low = hex_value(pair[1])?;
        out.push((high << 4) | low);
    }
    Ok(out)
}

fn hex_value(byte: u8) -> Result<u8, Error> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(Error::InvalidBytes),
    }
}

fn parse_observation_json(
    text: &str,
) -> Result<(Observation, Vec<UnsupportedField>, CollectionPresence), Error> {
    let value: Value = serde_json::from_str(text).map_err(|_| Error::InvalidJson)?;
    let object = value.as_object().ok_or(Error::InvalidJson)?;
    let mut unsupported = Vec::new();
    for key in object.keys() {
        if !matches!(key.as_str(), "comments" | "documents" | "views" | "assets") {
            unsupported.push(UnsupportedField {
                source_id: None,
                field: key.clone(),
            });
        }
    }
    let comments = parse_comment_collection(object.get("comments"), &mut unsupported)?;
    let documents = parse_document_collection(object.get("documents"), &mut unsupported)?;
    let ((views_general, views_scoped, views_archived), views) =
        parse_views(object.get("views"), &mut unsupported)?;
    let assets = parse_asset_collection(object.get("assets"), &mut unsupported)?;
    Ok((
        Observation {
            comments,
            documents,
            views_general,
            views_scoped,
            views_archived,
            assets,
        },
        unsupported,
        CollectionPresence {
            comments: object.contains_key("comments"),
            documents: object.contains_key("documents"),
            views_general: views.general,
            views_scoped: views.scoped,
            views_archived: views.archived,
            assets: object.contains_key("assets"),
        },
    ))
}

fn parse_status(object: &Map<String, Value>) -> Result<CollectionStatus, Error> {
    match object.get("status") {
        None => Ok(CollectionStatus::Ok),
        Some(Value::String(value)) => match value.as_str() {
            "ok" => Ok(CollectionStatus::Ok),
            "unavailable" => Ok(CollectionStatus::Unavailable),
            "failed" => Ok(CollectionStatus::Failed),
            _ => Err(Error::InvalidJson),
        },
        Some(_) => Err(Error::InvalidJson),
    }
}

fn parse_comment_collection(
    value: Option<&Value>,
    unsupported: &mut Vec<UnsupportedField>,
) -> Result<Collection<SourceComment>, Error> {
    let Some(value) = value else {
        return Ok(Collection::default());
    };
    let object = value.as_object().ok_or(Error::InvalidJson)?;
    report_unknown(object, COLLECTION_FIELDS, None, unsupported);
    let status = parse_status(object)?;
    let mut items = Vec::new();
    if status == CollectionStatus::Ok {
        for row in array_items(object.get("items"))? {
            items.push(parse_comment(row, unsupported)?);
        }
    }
    Ok(Collection { status, items })
}

fn parse_document_collection(
    value: Option<&Value>,
    unsupported: &mut Vec<UnsupportedField>,
) -> Result<Collection<SourceDocument>, Error> {
    let Some(value) = value else {
        return Ok(Collection::default());
    };
    let object = value.as_object().ok_or(Error::InvalidJson)?;
    report_unknown(object, COLLECTION_FIELDS, None, unsupported);
    let status = parse_status(object)?;
    let mut items = Vec::new();
    if status == CollectionStatus::Ok {
        for row in array_items(object.get("items"))? {
            items.push(parse_document(row, unsupported)?);
        }
    }
    Ok(Collection { status, items })
}

fn parse_asset_collection(
    value: Option<&Value>,
    unsupported: &mut Vec<UnsupportedField>,
) -> Result<Collection<SourceAsset>, Error> {
    let Some(value) = value else {
        return Ok(Collection::default());
    };
    let object = value.as_object().ok_or(Error::InvalidJson)?;
    report_unknown(object, COLLECTION_FIELDS, None, unsupported);
    let status = parse_status(object)?;
    let mut items = Vec::new();
    if status == CollectionStatus::Ok {
        for row in array_items(object.get("items"))? {
            items.push(parse_asset(row, unsupported)?);
        }
    }
    Ok(Collection { status, items })
}

type ViewCollections = (
    Collection<SourceView>,
    Collection<SourceView>,
    Collection<SourceView>,
);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ViewPresence {
    general: bool,
    scoped: bool,
    archived: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct CollectionPresence {
    comments: bool,
    documents: bool,
    views_general: bool,
    views_scoped: bool,
    views_archived: bool,
    assets: bool,
}

impl CollectionPresence {
    fn all() -> Self {
        Self {
            comments: true,
            documents: true,
            views_general: true,
            views_scoped: true,
            views_archived: true,
            assets: true,
        }
    }
}

fn parse_views(
    value: Option<&Value>,
    unsupported: &mut Vec<UnsupportedField>,
) -> Result<(ViewCollections, ViewPresence), Error> {
    let Some(value) = value else {
        return Ok((
            (
                Collection::default(),
                Collection::default(),
                Collection::default(),
            ),
            ViewPresence {
                general: false,
                scoped: false,
                archived: false,
            },
        ));
    };
    let object = value.as_object().ok_or(Error::InvalidJson)?;
    for key in object.keys() {
        if !matches!(key.as_str(), "general" | "scoped" | "archived") {
            unsupported.push(UnsupportedField {
                source_id: None,
                field: format!("views.{key}"),
            });
        }
    }
    Ok((
        (
            parse_view_collection(object.get("general"), ViewScope::General, unsupported)?,
            parse_view_collection(object.get("scoped"), ViewScope::Project, unsupported)?,
            parse_view_collection(object.get("archived"), ViewScope::Archived, unsupported)?,
        ),
        ViewPresence {
            general: object.contains_key("general"),
            scoped: object.contains_key("scoped"),
            archived: object.contains_key("archived"),
        },
    ))
}

fn parse_view_collection(
    value: Option<&Value>,
    default_scope: ViewScope,
    unsupported: &mut Vec<UnsupportedField>,
) -> Result<Collection<SourceView>, Error> {
    let Some(value) = value else {
        return Ok(Collection {
            status: CollectionStatus::Unavailable,
            items: Vec::new(),
        });
    };
    let object = value.as_object().ok_or(Error::InvalidJson)?;
    report_unknown(object, COLLECTION_FIELDS, None, unsupported);
    let status = parse_status(object)?;
    let mut items = Vec::new();
    if status == CollectionStatus::Ok {
        for row in array_items(object.get("items"))? {
            items.push(parse_view(row, default_scope, unsupported)?);
        }
    }
    Ok(Collection { status, items })
}

fn parse_comment(
    value: &Value,
    unsupported: &mut Vec<UnsupportedField>,
) -> Result<SourceComment, Error> {
    let object = value.as_object().ok_or(Error::InvalidJson)?;
    let source_id = optional_string(object, "id")?;
    report_unknown(object, COMMENT_FIELDS, source_id.as_deref(), unsupported);
    Ok(SourceComment {
        id: required_string(object, "id")?,
        issue_id: required_string(object, "issue_id")?,
        parent_id: optional_string(object, "parent_id")?,
        author_id: optional_string(object, "author_id")?,
        created_at: required_string(object, "created_at")?,
        updated_at: required_string(object, "updated_at")?,
        body: required_string(object, "body")?,
    })
}

fn parse_document(
    value: &Value,
    unsupported: &mut Vec<UnsupportedField>,
) -> Result<SourceDocument, Error> {
    let object = value.as_object().ok_or(Error::InvalidJson)?;
    let source_id = optional_string(object, "id")?;
    report_unknown(object, DOCUMENT_FIELDS, source_id.as_deref(), unsupported);
    let mut history = Vec::new();
    for row in array_items(object.get("history"))? {
        history.push(parse_revision(row, source_id.as_deref(), unsupported)?);
    }
    Ok(SourceDocument {
        id: required_string(object, "id")?,
        project_id: optional_string(object, "project_id")?,
        author_id: optional_string(object, "author_id")?,
        created_at: required_string(object, "created_at")?,
        updated_at: required_string(object, "updated_at")?,
        title: required_string(object, "title")?,
        body: required_string(object, "body")?,
        history,
    })
}

fn parse_revision(
    value: &Value,
    document_id: Option<&str>,
    unsupported: &mut Vec<UnsupportedField>,
) -> Result<SourceRevision, Error> {
    let object = value.as_object().ok_or(Error::InvalidJson)?;
    report_unknown(object, REVISION_FIELDS, document_id, unsupported);
    Ok(SourceRevision {
        id: required_string(object, "id")?,
        author_id: optional_string(object, "author_id")?,
        created_at: required_string(object, "created_at")?,
        title: required_string(object, "title")?,
        body: required_string(object, "body")?,
    })
}

fn parse_view(
    value: &Value,
    default_scope: ViewScope,
    unsupported: &mut Vec<UnsupportedField>,
) -> Result<SourceView, Error> {
    let object = value.as_object().ok_or(Error::InvalidJson)?;
    let source_id = optional_string(object, "id")?;
    report_unknown(object, VIEW_FIELDS, source_id.as_deref(), unsupported);
    let scope = match optional_string(object, "scope")? {
        Some(value) => match value.as_str() {
            "general" => ViewScope::General,
            "project" => ViewScope::Project,
            "archived" => ViewScope::Archived,
            _ => return Err(Error::InvalidJson),
        },
        None => default_scope,
    };
    Ok(SourceView {
        id: required_string(object, "id")?,
        name: required_string(object, "name")?,
        scope,
        project_id: optional_string(object, "project_id")?,
        archived: optional_bool(object, "archived")?.unwrap_or(scope == ViewScope::Archived),
        author_id: optional_string(object, "author_id")?,
        created_at: required_string(object, "created_at")?,
        updated_at: required_string(object, "updated_at")?,
    })
}

fn parse_asset(
    value: &Value,
    unsupported: &mut Vec<UnsupportedField>,
) -> Result<SourceAsset, Error> {
    let object = value.as_object().ok_or(Error::InvalidJson)?;
    let source_id = optional_string(object, "id")?;
    report_unknown(object, ASSET_FIELDS, source_id.as_deref(), unsupported);
    let retrieval = match required_string(object, "retrieval")?.as_str() {
        "ok" => RetrievalStatus::Ok,
        "expired" => RetrievalStatus::Expired,
        "failed" => RetrievalStatus::Failed,
        _ => return Err(Error::InvalidJson),
    };
    Ok(SourceAsset {
        id: required_string(object, "id")?,
        issue_id: optional_string(object, "issue_id")?,
        name: required_string(object, "name")?,
        media_type: required_string(object, "media_type")?,
        retrieval,
        bytes_hex: optional_string(object, "bytes_hex")?,
        sha256: optional_string(object, "sha256")?,
    })
}

fn array_items(value: Option<&Value>) -> Result<&[Value], Error> {
    match value {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(rows)) => Ok(rows),
        Some(_) => Err(Error::InvalidJson),
    }
}

fn report_unknown(
    object: &Map<String, Value>,
    allowed: &[&str],
    source_id: Option<&str>,
    unsupported: &mut Vec<UnsupportedField>,
) {
    for key in object.keys() {
        if allowed.contains(&key.as_str()) {
            continue;
        }
        unsupported.push(UnsupportedField {
            source_id: source_id.map(str::to_string),
            field: key.clone(),
        });
    }
}

fn required_string(object: &Map<String, Value>, key: &str) -> Result<String, Error> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or(Error::InvalidJson)
}

fn optional_string(object: &Map<String, Value>, key: &str) -> Result<Option<String>, Error> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(Error::InvalidJson),
    }
}

fn optional_bool(object: &Map<String, Value>, key: &str) -> Result<Option<bool>, Error> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(Error::InvalidJson),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ParsedComment {
    source_id: String,
    issue_source_id: String,
    parent_source_id: Option<String>,
    author_source_id: Option<String>,
    created_at: String,
    updated_at: String,
    body: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ParsedDocument {
    source_id: String,
    project_source_id: Option<String>,
    author_source_id: Option<String>,
    created_at: String,
    updated_at: String,
    title: String,
    body: String,
    history: Vec<MappedRevision>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ParsedView {
    source_id: String,
    name: String,
    scope: ViewScope,
    project_source_id: Option<String>,
    archived: bool,
    author_source_id: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ParsedAsset {
    source_id: String,
    issue_source_id: Option<String>,
    name: String,
    media_type: String,
    retrieval: RetrievalStatus,
    sha256: Option<String>,
    bytes_hex: Option<String>,
}

struct ParsedObservation {
    comments: Vec<ParsedComment>,
    documents: Vec<ParsedDocument>,
    views_general: Vec<ParsedView>,
    views_scoped: Vec<ParsedView>,
    views_archived: Vec<ParsedView>,
    assets: Vec<ParsedAsset>,
    comments_status: CollectionStatus,
    documents_status: CollectionStatus,
    views_general_status: CollectionStatus,
    views_scoped_status: CollectionStatus,
    views_archived_status: CollectionStatus,
    assets_status: CollectionStatus,
    comments_present: bool,
    documents_present: bool,
    views_general_present: bool,
    views_scoped_present: bool,
    views_archived_present: bool,
    assets_present: bool,
    unsupported: Vec<UnsupportedField>,
}

impl ParsedObservation {
    fn parse(
        observation: &Observation,
        unsupported: Vec<UnsupportedField>,
        presence: CollectionPresence,
    ) -> Result<Self, Error> {
        Ok(Self {
            comments: parse_comment_rows(&observation.comments)?,
            documents: parse_document_rows(&observation.documents)?,
            views_general: parse_view_rows(
                &observation.views_general,
                observation.views_general.status,
            )?,
            views_scoped: parse_view_rows(
                &observation.views_scoped,
                observation.views_scoped.status,
            )?,
            views_archived: parse_view_rows(
                &observation.views_archived,
                observation.views_archived.status,
            )?,
            assets: parse_asset_rows(&observation.assets)?,
            comments_status: observation.comments.status,
            documents_status: observation.documents.status,
            views_general_status: observation.views_general.status,
            views_scoped_status: observation.views_scoped.status,
            views_archived_status: observation.views_archived.status,
            assets_status: observation.assets.status,
            comments_present: presence.comments,
            documents_present: presence.documents,
            views_general_present: presence.views_general,
            views_scoped_present: presence.views_scoped,
            views_archived_present: presence.views_archived,
            assets_present: presence.assets,
            unsupported,
        })
    }
}

fn parse_comment_rows(collection: &Collection<SourceComment>) -> Result<Vec<ParsedComment>, Error> {
    if collection.status != CollectionStatus::Ok {
        return Ok(Vec::new());
    }
    let mut rows = BTreeMap::new();
    for comment in &collection.items {
        let parsed = ParsedComment {
            source_id: canonical_id(&comment.id)?,
            issue_source_id: canonical_id(&comment.issue_id)?,
            parent_source_id: optional_canonical(&comment.parent_id)?,
            author_source_id: optional_canonical(&comment.author_id)?,
            created_at: comment.created_at.clone(),
            updated_at: comment.updated_at.clone(),
            body: comment.body.clone(),
        };
        match rows.get(&parsed.source_id) {
            Some(existing) if existing != &parsed => return Err(Error::Conflict),
            Some(_) => {}
            None => {
                rows.insert(parsed.source_id.clone(), parsed);
            }
        }
    }
    Ok(rows.into_values().collect())
}

fn parse_document_rows(
    collection: &Collection<SourceDocument>,
) -> Result<Vec<ParsedDocument>, Error> {
    if collection.status != CollectionStatus::Ok {
        return Ok(Vec::new());
    }
    let mut rows = BTreeMap::new();
    for document in &collection.items {
        let mut history = Vec::new();
        for revision in &document.history {
            history.push(MappedRevision {
                source_id: canonical_id(&revision.id)?,
                author_source_id: optional_canonical(&revision.author_id)?,
                created_at: revision.created_at.clone(),
                title: revision.title.clone(),
                body: revision.body.clone(),
            });
        }
        history.sort_by(|left, right| {
            left.created_at
                .cmp(&right.created_at)
                .then(left.source_id.cmp(&right.source_id))
        });
        let parsed = ParsedDocument {
            source_id: canonical_id(&document.id)?,
            project_source_id: optional_canonical(&document.project_id)?,
            author_source_id: optional_canonical(&document.author_id)?,
            created_at: document.created_at.clone(),
            updated_at: document.updated_at.clone(),
            title: document.title.clone(),
            body: document.body.clone(),
            history,
        };
        match rows.get(&parsed.source_id) {
            Some(existing) if existing != &parsed => return Err(Error::Conflict),
            Some(_) => {}
            None => {
                rows.insert(parsed.source_id.clone(), parsed);
            }
        }
    }
    Ok(rows.into_values().collect())
}

fn parse_view_rows(
    collection: &Collection<SourceView>,
    status: CollectionStatus,
) -> Result<Vec<ParsedView>, Error> {
    if status != CollectionStatus::Ok {
        return Ok(Vec::new());
    }
    let mut rows = BTreeMap::new();
    for view in &collection.items {
        let parsed = ParsedView {
            source_id: canonical_id(&view.id)?,
            name: view.name.clone(),
            scope: view.scope,
            project_source_id: optional_canonical(&view.project_id)?,
            archived: view.archived,
            author_source_id: optional_canonical(&view.author_id)?,
            created_at: view.created_at.clone(),
            updated_at: view.updated_at.clone(),
        };
        match rows.get(&parsed.source_id) {
            Some(existing) if existing != &parsed => return Err(Error::Conflict),
            Some(_) => {}
            None => {
                rows.insert(parsed.source_id.clone(), parsed);
            }
        }
    }
    Ok(rows.into_values().collect())
}

fn parse_asset_rows(collection: &Collection<SourceAsset>) -> Result<Vec<ParsedAsset>, Error> {
    if collection.status != CollectionStatus::Ok {
        return Ok(Vec::new());
    }
    let mut rows = BTreeMap::new();
    for asset in &collection.items {
        let parsed = match asset.retrieval {
            RetrievalStatus::Ok => {
                let bytes_hex = asset.bytes_hex.as_deref().ok_or(Error::InvalidBytes)?;
                let bytes = decode_hex(bytes_hex)?;
                let digest = sha256_hex(&bytes);
                if let Some(expected) = &asset.sha256
                    && expected != &digest
                {
                    return Err(Error::ChecksumMismatch);
                }
                ParsedAsset {
                    source_id: canonical_id(&asset.id)?,
                    issue_source_id: optional_canonical(&asset.issue_id)?,
                    name: asset.name.clone(),
                    media_type: asset.media_type.clone(),
                    retrieval: RetrievalStatus::Ok,
                    sha256: Some(digest),
                    bytes_hex: Some(hex_encode(&bytes)),
                }
            }
            RetrievalStatus::Expired | RetrievalStatus::Failed => ParsedAsset {
                source_id: canonical_id(&asset.id)?,
                issue_source_id: optional_canonical(&asset.issue_id)?,
                name: asset.name.clone(),
                media_type: asset.media_type.clone(),
                retrieval: asset.retrieval,
                sha256: None,
                bytes_hex: None,
            },
        };
        match rows.get(&parsed.source_id) {
            Some(existing) if existing != &parsed => return Err(Error::Conflict),
            Some(_) => {}
            None => {
                rows.insert(parsed.source_id.clone(), parsed);
            }
        }
    }
    Ok(rows.into_values().collect())
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(hex_digit(*byte >> 4));
        out.push(hex_digit(*byte & 0x0f));
    }
    out
}

fn hex_digit(value: u8) -> char {
    match value {
        0..=9 => (b'0' + value) as char,
        _ => (b'a' + (value - 10)) as char,
    }
}

#[cfg(test)]
#[path = "../../../../tests/linear/content/recover.rs"]
mod tests;
