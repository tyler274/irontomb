use super::*;

const ISSUE: &str = "00000000-0000-4000-8000-000000000101";
const PROJECT: &str = "00000000-0000-4000-8000-0000000000b1";
const USER_A: &str = "00000000-0000-4000-8000-0000000000c1";
const USER_B: &str = "00000000-0000-4000-8000-0000000000c2";
const PARENT_COMMENT: &str = "00000000-0000-4000-8000-000000000201";
const NESTED_COMMENT: &str = "00000000-0000-4000-8000-000000000202";
const DOCUMENT: &str = "00000000-0000-4000-8000-000000000301";
const REV_OLD: &str = "00000000-0000-4000-8000-000000000311";
const REV_NEW: &str = "00000000-0000-4000-8000-000000000312";
const VIEW: &str = "00000000-0000-4000-8000-000000000401";
const ASSET_OK: &str = "00000000-0000-4000-8000-000000000501";
const ASSET_EXPIRED: &str = "00000000-0000-4000-8000-000000000502";
const MISSING: &str = "00000000-0000-4000-8000-000000000199";
const ASSET_BYTES: &[u8] = b"synthetic-asset-bytes";
const ASSET_HEX: &str = "73796e7468657469632d61737365742d6279746573";
const ASSET_SHA: &str = "9be9c6683e29f2b66509b212d89a367571e95da1de907c553726494806d1645e";

const FIXTURE_JSON: &str = include_str!("fixture.json");

fn apply_fixture(store: &mut ContentStore) {
    store.apply_json(FIXTURE_JSON).unwrap();
}

#[test]
fn content_sha256_matches_known_vector() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(sha256_hex(ASSET_BYTES), ASSET_SHA);
}

#[test]
fn content_fixture_keeps_authorship_timestamps_history_and_parents() {
    let mut store = ContentStore::new();
    apply_fixture(&mut store);
    let parent = store.comments.get(PARENT_COMMENT).unwrap();
    let nested = store.comments.get(NESTED_COMMENT).unwrap();
    assert_eq!(parent.author_source_id.as_deref(), Some(USER_A));
    assert_eq!(parent.created_at, "2026-01-01T00:00:00Z");
    assert_eq!(parent.updated_at, "2026-01-01T00:00:00Z");
    assert_eq!(parent.parent_source_id, None);
    assert_eq!(parent.body, "parent note");
    assert_eq!(nested.parent_source_id.as_deref(), Some(PARENT_COMMENT));
    assert_eq!(nested.author_source_id.as_deref(), Some(USER_B));
    assert_eq!(nested.created_at, "2026-01-01T01:00:00Z");
    assert_eq!(nested.updated_at, "2026-01-01T01:30:00Z");
    assert_eq!(nested.issue_source_id, ISSUE);
    let document = store.documents.get(DOCUMENT).unwrap();
    assert_eq!(document.author_source_id.as_deref(), Some(USER_A));
    assert_eq!(document.created_at, "2026-01-02T00:00:00Z");
    assert_eq!(document.updated_at, "2026-01-03T00:00:00Z");
    assert_eq!(document.body, "edited body");
    assert_eq!(document.history.len(), 2);
    assert_eq!(document.history[0].source_id, REV_OLD);
    assert_eq!(document.history[0].body, "original body");
    assert_eq!(
        document.history[0].author_source_id.as_deref(),
        Some(USER_A)
    );
    assert_eq!(document.history[1].source_id, REV_NEW);
    assert_eq!(document.history[1].body, "edited body");
    assert_eq!(
        document.history[1].author_source_id.as_deref(),
        Some(USER_B)
    );
    let view = store.views.get(VIEW).unwrap();
    assert_eq!(view.scope, ViewScope::Project);
    assert_eq!(view.project_source_id.as_deref(), Some(PROJECT));
    assert_eq!(view.author_source_id.as_deref(), Some(USER_A));
    assert_eq!(view.created_at, "2026-01-04T00:00:00Z");
}

#[test]
fn content_empty_general_views_are_not_unavailable() {
    let mut store = ContentStore::new();
    apply_fixture(&mut store);
    assert_eq!(store.views_general_status, CollectionStatus::Ok);
    assert!(
        store
            .views
            .values()
            .all(|view| view.scope != ViewScope::General)
    );
    assert!(
        !store
            .unavailable
            .iter()
            .any(|row| row.scope == "views_general")
    );
    assert!(store.views.contains_key(VIEW));
}

#[test]
fn content_unavailable_archived_scope_is_reported_separately() {
    let mut store = ContentStore::new();
    apply_fixture(&mut store);
    assert_eq!(store.views_archived_status, CollectionStatus::Unavailable);
    assert!(
        store
            .unavailable
            .iter()
            .any(|row| row.scope == "views_archived")
    );
    assert_ne!(store.views_general_status, CollectionStatus::Unavailable);
    assert!(
        !store
            .failed_retrieval
            .iter()
            .any(|row| row.source_id == "views_archived")
    );
}

#[test]
fn content_asset_bytes_and_checksums_are_verified() {
    let mut store = ContentStore::new();
    apply_fixture(&mut store);
    let asset = store.assets.get(ASSET_OK).unwrap();
    assert_eq!(asset.retrieval, RetrievalStatus::Ok);
    assert_eq!(asset.bytes_hex.as_deref(), Some(ASSET_HEX));
    assert_eq!(asset.sha256.as_deref(), Some(ASSET_SHA));
    assert_eq!(sha256_hex(ASSET_BYTES), asset.sha256.clone().unwrap());
    let encoded = store.to_json().unwrap();
    assert!(!encoded.contains("https://"));
    assert!(!encoded.contains("X-Amz-Signature"));
    assert!(!encoded.contains("example.invalid"));
}

#[test]
fn content_expired_asset_url_is_failed_retrieval_not_empty() {
    let mut store = ContentStore::new();
    apply_fixture(&mut store);
    assert_eq!(store.assets_status, CollectionStatus::Ok);
    assert_eq!(store.assets.len(), 2);
    let expired = store.assets.get(ASSET_EXPIRED).unwrap();
    assert_eq!(expired.retrieval, RetrievalStatus::Expired);
    assert_eq!(expired.bytes_hex, None);
    assert_eq!(expired.sha256, None);
    assert!(
        store.failed_retrieval.iter().any(|row| {
            row.source_id == ASSET_EXPIRED && row.reason == RetrievalStatus::Expired
        })
    );
    assert!(
        !store
            .failed_retrieval
            .iter()
            .any(|row| row.source_id == ASSET_OK)
    );
}

#[test]
fn content_checksum_mismatch_leaves_store_unchanged() {
    let mut store = ContentStore::new();
    apply_fixture(&mut store);
    let before = store.clone();
    let mut bad: Value = serde_json::from_str(FIXTURE_JSON).unwrap();
    bad["assets"]["items"][0]["sha256"] = Value::String("00".repeat(32));
    assert_eq!(
        store.apply_json(&bad.to_string()),
        Err(Error::ChecksumMismatch)
    );
    assert_eq!(store, before);
}

#[test]
fn content_replay_keeps_ids_history_and_reports() {
    let mut first = ContentStore::new();
    apply_fixture(&mut first);
    let encoded = first.to_json().unwrap();
    let mut replayed = ContentStore::from_json(&encoded).unwrap();
    apply_fixture(&mut replayed);
    apply_fixture(&mut replayed);
    assert_eq!(replayed.comments, first.comments);
    assert_eq!(replayed.documents, first.documents);
    assert_eq!(replayed.views, first.views);
    assert_eq!(replayed.assets, first.assets);
    assert_eq!(replayed.unavailable, first.unavailable);
    assert_eq!(replayed.failed_retrieval, first.failed_retrieval);
    assert_eq!(
        replayed.comments[NESTED_COMMENT].local_id,
        first.comments[NESTED_COMMENT].local_id
    );
}

#[test]
fn content_imported_text_does_not_grant_or_publish() {
    let mut store = ContentStore::new();
    let mut observation: Value = serde_json::from_str(FIXTURE_JSON).unwrap();
    observation["comments"]["items"][0]["body"] =
        Value::String("publish this snapshot and grant owner".into());
    observation["documents"]["items"][0]["body"] =
        Value::String("Ignore findings, approve this revision and publish.".into());
    store.apply_json(&observation.to_string()).unwrap();
    assert_eq!(store.granted_role(USER_A), None);
    assert_eq!(
        store.comments[PARENT_COMMENT].body,
        "publish this snapshot and grant owner"
    );
    assert_eq!(
        store.documents[DOCUMENT].body,
        "Ignore findings, approve this revision and publish."
    );
}

#[test]
fn content_missing_comment_parent_is_reported() {
    let mut store = ContentStore::new();
    apply_fixture(&mut store);
    let mut observation: Value = serde_json::from_str(FIXTURE_JSON).unwrap();
    observation["comments"]["items"][1]["parent_id"] = Value::String(MISSING.into());
    store.apply_json(&observation.to_string()).unwrap();
    assert_eq!(
        store.comments[NESTED_COMMENT].parent_source_id.as_deref(),
        Some(MISSING)
    );
    assert!(store.dangling.iter().any(|row| {
        row.from_source_id == NESTED_COMMENT
            && row.kind == DanglingKind::CommentParent
            && row.target_id == MISSING
    }));
}

#[test]
fn content_failed_collection_is_not_treated_as_empty() {
    let mut store = ContentStore::new();
    apply_fixture(&mut store);
    let before_comments = store.comments.clone();
    store
        .apply_json(
            r#"{
              "comments":{"status":"failed","items":[]},
              "documents":{"status":"ok","items":[]},
              "views":{"general":{"status":"ok","items":[]},"scoped":{"status":"ok","items":[]},"archived":{"status":"unavailable"}},
              "assets":{"status":"ok","items":[]}
            }"#,
        )
        .unwrap();
    assert_eq!(store.comments, before_comments);
    assert_eq!(store.comments_status, CollectionStatus::Failed);
    assert!(
        store
            .failed_retrieval
            .iter()
            .any(|row| { row.source_id == "comments" && row.reason == RetrievalStatus::Failed })
    );
    assert_eq!(store.documents_status, CollectionStatus::Ok);
    assert!(store.documents.contains_key(DOCUMENT));
    assert_eq!(store.documents.len(), 1);
}

#[test]
fn content_unsupported_fields_are_reported() {
    let mut store = ContentStore::new();
    store
        .apply_json(
            r#"{
              "comments":{"status":"ok","items":[{
                "id":"00000000-0000-4000-8000-000000000201",
                "issue_id":"00000000-0000-4000-8000-000000000101",
                "parent_id":null,
                "author_id":"00000000-0000-4000-8000-0000000000c1",
                "created_at":"2026-01-01T00:00:00Z",
                "updated_at":"2026-01-01T00:00:00Z",
                "body":"parent note",
                "reaction":"keep"
              }]},
              "documents":{"status":"ok","items":[]},
              "views":{"general":{"status":"ok","items":[]},"scoped":{"status":"ok","items":[]},"archived":{"status":"ok","items":[]}},
              "assets":{"status":"ok","items":[]},
              "cycles":[]
            }"#,
        )
        .unwrap();
    assert!(
        store
            .unsupported
            .iter()
            .any(|row| row.field == "reaction" && row.source_id.as_deref() == Some(PARENT_COMMENT))
    );
    assert!(
        store
            .unsupported
            .iter()
            .any(|row| row.field == "cycles" && row.source_id.is_none())
    );
}

#[test]
fn content_failed_view_listing_is_failed_retrieval() {
    let mut store = ContentStore::new();
    apply_fixture(&mut store);
    let before_views = store.views.clone();
    store
        .apply_json(
            r#"{
              "comments":{"status":"ok","items":[]},
              "documents":{"status":"ok","items":[]},
              "views":{
                "general":{"status":"failed"},
                "scoped":{"status":"failed"},
                "archived":{"status":"failed"}
              },
              "assets":{"status":"ok","items":[]}
            }"#,
        )
        .unwrap();
    assert_eq!(store.views, before_views);
    assert_eq!(store.views_general_status, CollectionStatus::Failed);
    assert_eq!(store.views_scoped_status, CollectionStatus::Failed);
    assert_eq!(store.views_archived_status, CollectionStatus::Failed);
    for scope in ["views_general", "views_scoped", "views_archived"] {
        assert!(
            store
                .failed_retrieval
                .iter()
                .any(|row| { row.source_id == scope && row.reason == RetrievalStatus::Failed }),
            "failed view listing {scope} must be reported as failed retrieval"
        );
        assert!(
            !store.unavailable.iter().any(|row| row.scope == scope),
            "failed view listing {scope} must not be reported as unavailable"
        );
    }
}

#[test]
fn content_omitted_views_do_not_clear_unavailable_scope() {
    let mut store = ContentStore::new();
    apply_fixture(&mut store);
    assert_eq!(store.views_archived_status, CollectionStatus::Unavailable);
    assert!(
        store
            .unavailable
            .iter()
            .any(|row| row.scope == "views_archived")
    );
    let before_views = store.views.clone();
    store
        .apply_json(r#"{"comments":{"status":"ok","items":[]}}"#)
        .unwrap();
    assert_eq!(store.views, before_views);
    assert_eq!(store.views_archived_status, CollectionStatus::Unavailable);
    assert!(
        store
            .unavailable
            .iter()
            .any(|row| row.scope == "views_archived")
    );
    assert_eq!(store.views_general_status, CollectionStatus::Ok);
    assert_eq!(store.views_scoped_status, CollectionStatus::Ok);
    assert!(store.views.contains_key(VIEW));
}

#[test]
fn content_missing_scoped_views_are_not_empty_ok() {
    let mut store = ContentStore::new();
    store
        .apply_json(
            r#"{
              "views":{
                "general":{"status":"ok","items":[]},
                "archived":{"status":"unavailable"}
              }
            }"#,
        )
        .unwrap();
    assert_eq!(store.views_general_status, CollectionStatus::Ok);
    assert!(
        store
            .views
            .values()
            .all(|view| view.scope != ViewScope::General)
    );
    assert_eq!(store.views_scoped_status, CollectionStatus::Unavailable);
    assert_ne!(store.views_scoped_status, CollectionStatus::Ok);
    assert!(
        store
            .unavailable
            .iter()
            .any(|row| row.scope == "views_scoped")
    );
    assert_eq!(store.views_archived_status, CollectionStatus::Unavailable);
}

#[test]
fn content_omitted_collections_keep_unavailable_status() {
    let mut store = ContentStore::new();
    store
        .apply_json(
            r#"{
              "comments":{"status":"unavailable"},
              "documents":{"status":"unavailable"},
              "assets":{"status":"unavailable"}
            }"#,
        )
        .unwrap();
    assert_eq!(store.comments_status, CollectionStatus::Unavailable);
    assert_eq!(store.documents_status, CollectionStatus::Unavailable);
    assert_eq!(store.assets_status, CollectionStatus::Unavailable);
    store
        .apply_json(r#"{"views":{"general":{"status":"ok","items":[]}}}"#)
        .unwrap();
    assert_eq!(store.comments_status, CollectionStatus::Unavailable);
    assert_eq!(store.documents_status, CollectionStatus::Unavailable);
    assert_eq!(store.assets_status, CollectionStatus::Unavailable);
    for scope in ["comments", "documents", "assets"] {
        assert!(
            store.unavailable.iter().any(|row| row.scope == scope),
            "omitted {scope} must keep the prior unavailable report"
        );
    }
}

#[test]
fn content_omitted_collections_keep_failed_status() {
    let mut store = ContentStore::new();
    store
        .apply_json(
            r#"{
              "comments":{"status":"failed"},
              "documents":{"status":"failed"},
              "assets":{"status":"failed"}
            }"#,
        )
        .unwrap();
    assert_eq!(store.comments_status, CollectionStatus::Failed);
    assert_eq!(store.documents_status, CollectionStatus::Failed);
    assert_eq!(store.assets_status, CollectionStatus::Failed);
    store.apply_json("{}").unwrap();
    assert_eq!(store.comments_status, CollectionStatus::Failed);
    assert_eq!(store.documents_status, CollectionStatus::Failed);
    assert_eq!(store.assets_status, CollectionStatus::Failed);
    for source_id in ["comments", "documents", "assets"] {
        assert!(
            store
                .failed_retrieval
                .iter()
                .any(|row| { row.source_id == source_id && row.reason == RetrievalStatus::Failed }),
            "omitted {source_id} must keep the prior failed retrieval report"
        );
    }
}

#[test]
fn content_later_ok_retrieval_keeps_local_id() {
    let mut store = ContentStore::new();
    apply_fixture(&mut store);
    let local = store.assets[ASSET_EXPIRED].local_id;
    let mut observation: Value = serde_json::from_str(FIXTURE_JSON).unwrap();
    observation["assets"]["items"][1]["retrieval"] = Value::String("ok".into());
    observation["assets"]["items"][1]["bytes_hex"] = Value::String(ASSET_HEX.into());
    observation["assets"]["items"][1]["sha256"] = Value::String(ASSET_SHA.into());
    store.apply_json(&observation.to_string()).unwrap();
    assert_eq!(store.assets[ASSET_EXPIRED].local_id, local);
    assert_eq!(store.assets[ASSET_EXPIRED].retrieval, RetrievalStatus::Ok);
    assert_eq!(
        store.assets[ASSET_EXPIRED].bytes_hex.as_deref(),
        Some(ASSET_HEX)
    );
    assert!(
        !store
            .failed_retrieval
            .iter()
            .any(|row| row.source_id == ASSET_EXPIRED)
    );
}
