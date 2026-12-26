use irontomb_ui::work_items::{
    ActivityKind, WorkItemFixture, fixture_id, open_fixture, reload_offline, synthetic_fixture,
};

const FIXTURE: &str = include_str!("../../../tests/parity/work_items/fixture.json");

fn fixture() -> WorkItemFixture {
    serde_json::from_str(FIXTURE).unwrap()
}

#[test]
fn work_items_fixture_matches_synthetic_defaults() {
    assert_eq!(fixture(), synthetic_fixture());
}

#[test]
fn work_items_recover_interrupted_draft_after_restart() {
    let fixture = fixture();
    let mut session = open_fixture(&fixture).unwrap();
    session
        .save_draft(
            Some(fixture_id(fixture.interrupted_draft.item)),
            &fixture.interrupted_draft.title,
            &fixture.interrupted_draft.description,
            true,
        )
        .unwrap();
    let saved = session.persist().unwrap();
    let restored = reload_offline(&saved).unwrap();
    let draft = restored
        .recover_draft(Some(fixture_id(fixture.interrupted_draft.item)))
        .expect("draft survives restart");
    assert!(draft.interrupted);
    assert_eq!(draft.title, fixture.interrupted_draft.title);
    assert_eq!(draft.description, fixture.interrupted_draft.description);
    assert_eq!(
        restored
            .item(fixture_id(fixture.interrupted_draft.item))
            .unwrap()
            .title,
        "alpha"
    );
}

#[test]
fn work_items_preserve_attachment_references_and_ignore_duplicates() {
    let fixture = fixture();
    let mut session = open_fixture(&fixture).unwrap();
    let item = fixture_id(40);
    let first = session.attach(item, fixture.attachment.clone()).unwrap();
    let duplicate = session.attach(item, fixture.attachment.clone()).unwrap();
    assert_eq!(first, fixture.attachment);
    assert_eq!(duplicate, first);
    assert_eq!(session.item(item).unwrap().attachments, vec![first.clone()]);

    session.edit(item, "alpha", "kept-with-file", 1).unwrap();
    assert_eq!(session.item(item).unwrap().attachments, vec![first.clone()]);

    let restored = reload_offline(&session.persist().unwrap()).unwrap();
    assert_eq!(restored.item(item).unwrap().attachments, vec![first]);
}

#[test]
fn work_items_show_accurate_per_item_activity() {
    let fixture = fixture();
    let mut session = open_fixture(&fixture).unwrap();
    let alpha = fixture_id(40);
    let beta = fixture_id(50);
    session.edit(alpha, "alpha-edited", "kept", 1).unwrap();
    session.comment(alpha, "note").unwrap();
    session.attach(alpha, fixture.attachment.clone()).unwrap();
    session.move_to(alpha, fixture_id(12)).unwrap();

    let alpha_activity = session.activity(alpha).unwrap();
    let kinds: Vec<_> = alpha_activity.iter().map(|event| event.kind).collect();
    assert_eq!(
        kinds,
        vec![
            ActivityKind::Created,
            ActivityKind::Edited,
            ActivityKind::Commented,
            ActivityKind::Attached,
            ActivityKind::Moved,
        ]
    );
    assert!(
        alpha_activity
            .windows(2)
            .all(|pair| pair[0].sequence < pair[1].sequence)
    );
    assert_eq!(
        session
            .activity(beta)
            .unwrap()
            .iter()
            .map(|event| event.kind)
            .collect::<Vec<_>>(),
        vec![ActivityKind::Created]
    );
}

#[test]
fn work_items_denied_bulk_entries_remain_unchanged() {
    let fixture = fixture();
    let mut session = open_fixture(&fixture).unwrap();
    session.set_actor(fixture_id(fixture.editor)).unwrap();
    session.select(&[fixture_id(40), fixture_id(50)]);
    let before_beta = session.item(fixture_id(50)).unwrap().clone();
    let outcome = session.bulk_move(fixture_id(12)).unwrap();
    assert_eq!(outcome.applied, vec![40]);
    assert_eq!(outcome.denied.len(), 1);
    assert_eq!(outcome.denied[0].0, 50);
    assert_eq!(session.item(fixture_id(40)).unwrap().state, 12);
    assert_eq!(session.item(fixture_id(50)).unwrap().clone(), before_beta);
}

#[test]
fn work_items_expose_conflicts_instead_of_overwriting() {
    let fixture = fixture();
    let mut session = open_fixture(&fixture).unwrap();
    let item = fixture_id(fixture.concurrent_edit.item);
    session
        .save_draft(
            Some(item),
            &fixture.concurrent_edit.local_title,
            &fixture.concurrent_edit.local_description,
            true,
        )
        .unwrap();
    session
        .peer_edit(
            fixture_id(fixture.owner),
            item,
            &fixture.concurrent_edit.remote_title,
            &fixture.concurrent_edit.remote_description,
        )
        .unwrap();
    let error = session.commit_draft(item).unwrap_err();
    assert!(error.contains("conflict"));
    let conflict = session.conflict().expect("conflict is exposed");
    assert_eq!(conflict.local_title, fixture.concurrent_edit.local_title);
    assert_eq!(conflict.remote_title, fixture.concurrent_edit.remote_title);
    assert_eq!(
        session.item(item).unwrap().title,
        fixture.concurrent_edit.remote_title
    );
    assert_eq!(
        session.item(item).unwrap().description,
        fixture.concurrent_edit.remote_description
    );
    let live = session.item(item).unwrap().revision;
    let error = session
        .edit(
            item,
            &fixture.concurrent_edit.local_title,
            &fixture.concurrent_edit.local_description,
            live,
        )
        .unwrap_err();
    assert!(error.contains("conflict"));
    assert_eq!(
        session.item(item).unwrap().title,
        fixture.concurrent_edit.remote_title
    );
}

#[test]
fn work_items_ui_save_exposes_conflict_instead_of_restamping() {
    let fixture = fixture();
    let mut session = open_fixture(&fixture).unwrap();
    let item = fixture_id(fixture.concurrent_edit.item);
    session
        .save_draft(
            Some(item),
            &fixture.concurrent_edit.local_title,
            &fixture.concurrent_edit.local_description,
            true,
        )
        .unwrap();
    session
        .peer_edit(
            fixture_id(fixture.owner),
            item,
            &fixture.concurrent_edit.remote_title,
            &fixture.concurrent_edit.remote_description,
        )
        .unwrap();
    // UI Save: on_save writes the form with interrupted=false, then commits.
    session
        .save_draft(
            Some(item),
            &fixture.concurrent_edit.local_title,
            &fixture.concurrent_edit.local_description,
            false,
        )
        .unwrap();
    let error = session.commit_draft(item).unwrap_err();
    assert!(error.contains("conflict"));
    let conflict = session.conflict().expect("conflict is exposed");
    assert_eq!(conflict.local_title, fixture.concurrent_edit.local_title);
    assert_eq!(conflict.remote_title, fixture.concurrent_edit.remote_title);
    assert_eq!(
        session.item(item).unwrap().title,
        fixture.concurrent_edit.remote_title
    );
    assert_eq!(
        session.item(item).unwrap().description,
        fixture.concurrent_edit.remote_description
    );
    let draft = session
        .recover_draft(Some(item))
        .expect("local draft remains after conflict");
    assert_eq!(draft.title, fixture.concurrent_edit.local_title);
    assert_ne!(draft.base_revision, session.item(item).unwrap().revision);
}

#[test]
fn work_items_ui_save_commits_when_revision_is_unchanged() {
    let fixture = fixture();
    let mut session = open_fixture(&fixture).unwrap();
    let item = fixture_id(40);
    session
        .save_draft(Some(item), "alpha-local", "from-draft", true)
        .unwrap();
    session
        .save_draft(Some(item), "alpha-local", "from-draft", false)
        .unwrap();
    session.commit_draft(item).unwrap();
    assert_eq!(session.item(item).unwrap().title, "alpha-local");
    assert!(session.conflict().is_none());
    assert!(session.recover_draft(Some(item)).is_none());
}

#[test]
fn work_items_viewer_bulk_edit_changes_nothing() {
    let fixture = fixture();
    let mut session = open_fixture(&fixture).unwrap();
    session.set_actor(fixture_id(fixture.viewer)).unwrap();
    session.select(&[fixture_id(40), fixture_id(50)]);
    let before = session.items().to_vec();
    let outcome = session.bulk_edit("viewer-edit").unwrap();
    assert!(outcome.applied.is_empty());
    assert_eq!(outcome.denied.len(), 2);
    assert_eq!(session.items(), before.as_slice());
}
