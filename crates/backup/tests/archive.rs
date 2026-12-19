use irontomb_backup::{
    Archive, PREVIOUS_BOARD_VERSION, VERSION, decode_base64, fixture_linked_workspace, sha256_hex,
};
use irontomb_core::Board;

fn linked() -> Archive {
    fixture_linked_workspace().unwrap()
}

#[test]
fn round_trip_preserves_ids_relations_and_checksums() {
    let archive = linked();
    let bytes = archive.to_vec().unwrap();
    let restored = Archive::from_slice(&bytes).unwrap();
    assert_eq!(restored, archive);
    assert_eq!(restored.payload.items[0].id.get(), 40);
    assert_eq!(restored.payload.items[1].id.get(), 50);
    assert_eq!(restored.payload.relations[0].from.get(), 40);
    assert_eq!(restored.payload.relations[0].to.get(), 50);
    assert_eq!(
        restored.payload.assets[0].sha256,
        sha256_hex(&decode_base64(&restored.payload.assets[0].bytes).unwrap())
    );
    assert_eq!(restored.checksum, restored.payload.checksum().unwrap());
    let json = restored.to_json().unwrap();
    assert!(json.contains("\"role\":\"owner\""));
    assert!(json.contains("\"role\":\"editor\""));
    let again = Archive::from_json(&json).unwrap();
    assert_eq!(again.payload, archive.payload);
}

#[test]
fn previous_board_schema_imports_without_changing_issue_ids() {
    let mut board = Board::default();
    let first = board.create("Alpha").unwrap();
    let second = board.create("Beta").unwrap();
    board.comment(first, "note").unwrap();
    let json = board.to_json().unwrap();
    assert!(json.contains(&format!("\"version\":{PREVIOUS_BOARD_VERSION}")));
    let archive = Archive::from_json(&json).unwrap();
    assert_eq!(archive.version, VERSION);
    let ids: Vec<_> = archive
        .payload
        .items
        .iter()
        .map(|item| item.id.get())
        .collect();
    assert_eq!(ids, [first, second]);
    assert_eq!(archive.to_board().unwrap(), board);
}

#[test]
fn rejects_unsupported_versions_before_accepting_payload() {
    let archive = linked();
    let json = archive.to_json().unwrap();
    for broken in [
        json.replace("\"version\":2", "\"version\":0"),
        json.replace("\"version\":2", "\"version\":3"),
        json.replace("\"version\":2", "\"version\":99"),
        "{\"version\":1}".into(),
        "{\"format\":\"irontomb.backup\",\"version\":2}".into(),
    ] {
        assert!(Archive::from_json(&broken).is_err(), "{broken}");
    }
}

#[test]
fn rejects_truncated_or_damaged_payloads() {
    let archive = linked();
    let json = archive.to_json().unwrap();
    let truncated = &json[..json.len() / 2];
    assert!(Archive::from_json(truncated).is_err());
    assert!(Archive::from_slice(&json.as_bytes()[..8]).is_err());

    let mut damaged = archive.clone();
    damaged.checksum.replace_range(..1, "0");
    if damaged.checksum == archive.checksum {
        damaged.checksum.replace_range(..1, "1");
    }
    assert!(Archive::from_json(&serde_json::to_string(&damaged).unwrap()).is_err());

    let mut bad_asset = archive.clone();
    bad_asset.payload.assets[0].sha256 = "00".repeat(32);
    bad_asset.checksum = bad_asset.payload.checksum().unwrap();
    assert!(bad_asset.validate().is_err());

    let mut dangling = archive.clone();
    dangling.payload.relations[0].to = irontomb_core::operations::Id::new(99).unwrap();
    dangling.checksum = dangling.payload.checksum().unwrap();
    assert!(dangling.validate().is_err());
}

#[test]
fn unknown_fields_are_rejected() {
    let mut value = serde_json::to_value(linked()).unwrap();
    value["extra"] = serde_json::json!(true);
    assert!(Archive::from_json(&value.to_string()).is_err());
}
