use irontomb_core::operations::{Action, Action::*, Command, Error, Id, Role, Workspace};

pub fn id(value: u64) -> Id {
    Id::new(value).unwrap()
}

pub fn command(number: u64, action: Action) -> Command {
    Command {
        workspace: id(1),
        operation: id(number),
        expected_revision: number - 1,
        action,
    }
}

fn create(item: u64) -> Action {
    Create {
        project: id(10),
        item: id(item),
        title: "card".into(),
        state: id(11),
        rank: 7,
    }
}

pub fn setup() -> Workspace {
    let mut ws = Workspace::new(id(1), id(1));
    let actions = [
        SetMember {
            user: id(2),
            role: Some(Role::Viewer),
        },
        CreateProject {
            project: id(10),
            states: vec![id(11), id(12)],
        },
        CreateProject {
            project: id(20),
            states: vec![id(21)],
        },
        create(50),
        create(40),
    ];
    for (number, action) in (1..).zip(actions) {
        assert_eq!(ws.apply(id(1), command(number, action)), Ok(number));
    }
    ws
}

fn rows(ws: &Workspace) -> Vec<(u64, u64, i64)> {
    ws.items(id(1), id(2), id(10))
        .unwrap()
        .iter()
        .map(|item| (item.id.get(), item.state.get(), item.rank))
        .collect()
}

pub fn run() {
    let mut ws = setup();
    assert_eq!(rows(&ws), [(40, 11, 7), (50, 11, 7)]);
    let movement = |state| Move {
        project: id(10),
        item: id(50),
        state: id(state),
        rank: -1,
    };
    let change = command(6, movement(12));
    let before = ws.clone();
    assert_eq!(ws.apply(id(2), change.clone()), Err(Error::Forbidden));
    assert_eq!(
        ws.apply(id(1), command(6, movement(21))),
        Err(Error::InvalidState)
    );
    let mut foreign = change.clone();
    foreign.workspace = id(9);
    assert_eq!(ws.apply(id(1), foreign), Err(Error::WrongWorkspace));
    assert_eq!(ws, before);
    assert_eq!(ws.apply(id(1), change.clone()), Ok(6));
    let moved = ws.clone();
    assert_eq!(ws.apply(id(1), change.clone()), Ok(6));
    assert_eq!(
        ws.apply(id(1), command(6, movement(11))),
        Err(Error::OperationConflict)
    );
    let mut stale = change.clone();
    stale.operation = id(7);
    assert_eq!(ws.apply(id(1), stale), Err(Error::Stale { current: 6 }));
    assert_eq!(ws, moved);
    assert_eq!(rows(&ws), [(50, 12, -1), (40, 11, 7)]);
    assert!(ws.items(id(1), id(1), id(20)).unwrap().is_empty());
    let delete = Delete {
        project: id(10),
        item: id(50),
    };
    assert_eq!(ws.apply(id(1), command(7, delete.clone())), Ok(7));
    let deleted = ws.clone();
    assert_eq!(ws.apply(id(1), command(7, delete.clone())), Ok(7));
    assert_eq!(ws.apply(id(1), change), Ok(6));
    assert_eq!(ws.apply(id(1), command(4, create(50))), Ok(4));
    assert_eq!(ws.apply(id(1), command(8, delete)), Err(Error::Deleted));
    assert_eq!(
        ws.apply(id(1), command(8, movement(11))),
        Err(Error::Deleted)
    );
    assert_eq!(
        ws.apply(id(1), command(8, create(50))),
        Err(Error::DuplicateId)
    );
    assert_eq!(ws, deleted);
    assert_eq!(rows(&ws), [(40, 11, 7)]);
}
