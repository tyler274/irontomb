use irontomb_ui::board::{
    BoardFixture, Key, ViewKind, open_fixture, project, reload_offline, synthetic_fixture,
};

const FIXTURE: &str = include_str!("../../../tests/browser/board/fixture.json");

fn fixture() -> BoardFixture {
    serde_json::from_str(FIXTURE).unwrap()
}

fn layout(
    session: &irontomb_ui::board::Session<irontomb_ui::board::MemoryAdapter>,
    kind: ViewKind,
) -> Vec<(u64, Vec<(u64, String)>)> {
    project(session.view(), kind)
        .into_iter()
        .map(|(column, cards)| {
            (
                column.id.get(),
                cards
                    .into_iter()
                    .map(|card| (card.id.get(), card.title))
                    .collect(),
            )
        })
        .collect()
}

fn both_views(session: &irontomb_ui::board::Session<irontomb_ui::board::MemoryAdapter>) {
    assert_eq!(
        layout(session, ViewKind::List),
        layout(session, ViewKind::Kanban)
    );
}

#[test]
fn board_fixture_matches_synthetic_defaults() {
    assert_eq!(fixture(), synthetic_fixture());
}

#[test]
fn board_views_share_issue_and_order_after_edit_move_and_offline_reload() {
    let mut session = open_fixture(&fixture()).unwrap();
    let initial = vec![
        (11, vec![(40, "alpha".into()), (50, "beta".into())]),
        (12, vec![]),
        (13, vec![]),
    ];
    assert_eq!(layout(&session, ViewKind::List), initial);
    both_views(&session);

    session
        .edit(irontomb_ui::board::fixture_id(40), "alpha-edited", "kept")
        .unwrap();
    session
        .create("gamma", irontomb_ui::board::fixture_id(12))
        .unwrap();
    session
        .move_to(
            irontomb_ui::board::fixture_id(40),
            irontomb_ui::board::fixture_id(12),
        )
        .unwrap();
    let moved = vec![
        (11, vec![(50, "beta".into())]),
        (12, vec![(40, "alpha-edited".into()), (51, "gamma".into())]),
        (13, vec![]),
    ];
    both_views(&session);
    assert_eq!(layout(&session, ViewKind::List), moved);
    assert_eq!(layout(&session, ViewKind::Kanban), moved);

    let saved = session.persist().unwrap();
    let restored = reload_offline(&saved).unwrap();
    both_views(&restored);
    assert_eq!(layout(&restored, ViewKind::List), moved);
    assert_eq!(
        restored
            .view()
            .card(irontomb_ui::board::fixture_id(40))
            .unwrap()
            .description,
        "kept"
    );
}

#[test]
fn board_denied_create_and_edit_restore_visible_state() {
    let mut session = open_fixture(&fixture()).unwrap();
    let before = layout(&session, ViewKind::List);
    session
        .set_actor(irontomb_ui::board::fixture_id(2))
        .unwrap();
    let denied_create = session.create("viewer-card", irontomb_ui::board::fixture_id(11));
    assert_eq!(denied_create.unwrap_err(), "You cannot change this board.");
    assert_eq!(session.error(), Some("You cannot change this board."));
    assert_eq!(layout(&session, ViewKind::List), before);
    both_views(&session);

    let denied_edit = session.edit(irontomb_ui::board::fixture_id(40), "viewer-edit", "nope");
    assert_eq!(denied_edit.unwrap_err(), "You cannot change this board.");
    assert_eq!(session.error(), Some("You cannot change this board."));
    assert_eq!(layout(&session, ViewKind::List), before);
    both_views(&session);
}

#[test]
fn board_denied_and_failed_moves_restore_visible_state() {
    let mut session = open_fixture(&fixture()).unwrap();
    let before = layout(&session, ViewKind::List);

    session
        .set_actor(irontomb_ui::board::fixture_id(2))
        .unwrap();
    let denied = session.move_to(
        irontomb_ui::board::fixture_id(40),
        irontomb_ui::board::fixture_id(12),
    );
    assert_eq!(denied.unwrap_err(), "You cannot change this board.");
    assert_eq!(session.error(), Some("You cannot change this board."));
    assert_eq!(layout(&session, ViewKind::List), before);
    both_views(&session);

    session
        .set_actor(irontomb_ui::board::fixture_id(1))
        .unwrap();
    let failed = session.move_to(
        irontomb_ui::board::fixture_id(50),
        irontomb_ui::board::fixture_id(13),
    );
    assert_eq!(failed.unwrap_err(), "Move rejected.");
    assert_eq!(session.error(), Some("Move rejected."));
    assert_eq!(layout(&session, ViewKind::List), before);
    both_views(&session);
}

#[test]
fn board_keyboard_moves_change_column() {
    let mut session = open_fixture(&fixture()).unwrap();
    session.key(Key::ArrowRight).unwrap();
    assert_eq!(
        session
            .view()
            .card(irontomb_ui::board::fixture_id(40))
            .unwrap()
            .state
            .get(),
        12
    );
    both_views(&session);
}
