#![forbid(unsafe_code)]

use irontomb_core::operations::{Action::*, Command, Error, Role};

#[path = "../trace_fixture.rs"]
mod trace;
use trace::{command, id, setup};

#[test]
fn shared_runtime_trace() {
    trace::run();
}

#[test]
fn membership_rechecked_even_on_retry() {
    let mut ws = setup();
    let member = |role| SetMember { user: id(2), role };
    let grant = command(6, member(Some(Role::Editor)));
    assert_eq!(ws.apply(id(1), grant.clone()), Ok(6));
    let comment = command(
        7,
        Comment {
            project: id(10),
            item: id(40),
            body: " note ".into(),
        },
    );
    let before = ws.clone();
    assert_eq!(ws.apply(id(2), grant), Err(Error::Forbidden));
    assert_eq!(ws, before);
    assert_eq!(ws.apply(id(2), comment.clone()), Ok(7));
    let after = ws.clone();
    assert_eq!(ws.apply(id(2), comment.clone()), Ok(7));
    assert_eq!(
        ws.apply(id(1), comment.clone()),
        Err(Error::OperationConflict)
    );
    assert_eq!(ws, after);
    let items = ws.items(id(1), id(2), id(10)).unwrap();
    assert_eq!(items[0].comments.len(), 1);
    assert_eq!(items[0].comments[0].author, id(2));
    assert_eq!(items[0].comments[0].body, "note");
    assert_eq!(ws.apply(id(1), command(8, member(None))), Ok(8));
    let revoked = ws.clone();
    assert_eq!(ws.apply(id(2), comment), Err(Error::Forbidden));
    assert_eq!(ws.items(id(1), id(2), id(10)), Err(Error::Forbidden));
    assert_eq!(ws, revoked);
}

#[test]
fn rejected_operations_do_not_consume_ids_or_change_state() {
    let mut ws = setup();
    let before = ws.clone();
    let edit = |project, title: &str| Edit {
        project: id(project),
        item: id(40),
        title: title.into(),
        description: "new".into(),
    };
    for (action, error) in [
        (edit(20, "wrong project"), Error::NotFound),
        (edit(10, "  "), Error::InvalidText),
        (
            SetMember {
                user: id(1),
                role: None,
            },
            Error::Forbidden,
        ),
        (
            SetMember {
                user: id(2),
                role: Some(Role::Owner),
            },
            Error::Forbidden,
        ),
        (
            CreateProject {
                project: id(30),
                states: vec![id(11)],
            },
            Error::InvalidState,
        ),
        (
            CreateProject {
                project: id(30),
                states: vec![id(31), id(31)],
            },
            Error::InvalidState,
        ),
        (
            CreateProject {
                project: id(30),
                states: vec![],
            },
            Error::InvalidState,
        ),
        (
            Create {
                project: id(20),
                item: id(60),
                title: "invalid".into(),
                state: id(11),
                rank: 0,
            },
            Error::InvalidState,
        ),
    ] {
        assert_eq!(ws.apply(id(1), command(6, action)), Err(error));
        assert_eq!(ws, before);
    }
    let mut foreign = command(6, edit(10, "wrong workspace"));
    foreign.workspace = id(2);
    assert_eq!(ws.apply(id(1), foreign), Err(Error::WrongWorkspace));
    assert_eq!(ws.items(id(2), id(1), id(10)), Err(Error::WrongWorkspace));
    assert_eq!(ws, before);
    assert_eq!(ws.apply(id(1), command(6, edit(10, " updated "))), Ok(6));
    let item = ws.items(id(1), id(2), id(10)).unwrap()[0];
    assert_eq!((&*item.title, &*item.description), ("updated", "new"));
}

#[test]
fn wire_rejects_zero_ids_and_forged_actor() {
    let action = Delete {
        project: id(10),
        item: id(40),
    };
    let mut value = serde_json::to_value(command(6, action)).unwrap();
    value["actor"] = 1.into();
    assert!(serde_json::from_value::<Command>(value.clone()).is_err());
    value.as_object_mut().unwrap().remove("actor");
    value["operation"] = 0.into();
    assert!(serde_json::from_value::<Command>(value).is_err());
}
