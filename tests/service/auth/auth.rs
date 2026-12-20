//! Synthetic auth fixture: expired invite, reused token, demoted administrator,
//! and two isolated workspaces. No network listener.
use irontomb_core::Board;
use irontomb_core::operations::{Id, Role, Workspace};
use irontomb_service::admin::AuditAction;
use irontomb_service::{Error, Service};

fn id(value: u64) -> Id {
    Id::new(value).unwrap()
}

fn service() -> Service {
    let mut service = Service::new(1_000);
    service
        .register(id(1), "owner-a@example.test", "owner-a-secret")
        .unwrap();
    service
        .register(id(2), "editor-a@example.test", "editor-a-secret")
        .unwrap();
    service
        .register(id(3), "owner-b@example.test", "owner-b-secret")
        .unwrap();
    service
        .register(id(4), "guest-a@example.test", "guest-a-secret")
        .unwrap();
    service.create_workspace(id(10), id(1)).unwrap();
    service.create_workspace(id(20), id(3)).unwrap();
    service
}

#[test]
fn auth_local_startup_needs_no_service() {
    let mut board = Board::default();
    let item = board.create("local card").unwrap();
    assert_eq!(item, 1);
    let workspace = Workspace::new(id(10), id(1));
    assert_eq!(workspace.role(id(10), id(1)), Ok(Role::Owner));
}

#[test]
fn auth_expired_invite_is_rejected_and_unused() {
    let mut service = service();
    let owner = service
        .login("owner-a@example.test", "owner-a-secret", id(10), 50)
        .unwrap();
    let invite = service
        .invite(&owner, id(10), "guest-a@example.test", Role::Viewer, 5)
        .unwrap();
    service.set_now(1_005);
    assert_eq!(service.redeem(&invite, id(4), id(10)), Err(Error::Expired));
    assert_eq!(
        service.workspace(id(10)).unwrap().role(id(10), id(4)),
        Err(irontomb_core::operations::Error::Forbidden)
    );
}

#[test]
fn auth_invite_redeems_once() {
    let mut service = service();
    let owner = service
        .login("owner-a@example.test", "owner-a-secret", id(10), 50)
        .unwrap();
    let invite = service
        .invite(&owner, id(10), "guest-a@example.test", Role::Editor, 20)
        .unwrap();
    service.redeem(&invite, id(4), id(10)).unwrap();
    assert_eq!(
        service.workspace(id(10)).unwrap().role(id(10), id(4)),
        Ok(Role::Editor)
    );
    assert_eq!(service.redeem(&invite, id(4), id(10)), Err(Error::Reused));
    assert!(service.audit().iter().any(|event| {
        event.workspace == id(10)
            && event.action
                == AuditAction::Redeem {
                    user: id(4),
                    role: Role::Editor,
                }
    }));
}

#[test]
fn auth_demoted_administrator_loses_admin_actions() {
    let mut service = service();
    let owner = service
        .login("owner-a@example.test", "owner-a-secret", id(10), 50)
        .unwrap();
    let invite = service
        .invite(&owner, id(10), "editor-a@example.test", Role::Editor, 20)
        .unwrap();
    service.redeem(&invite, id(2), id(10)).unwrap();
    let editor = service
        .login("editor-a@example.test", "editor-a-secret", id(10), 50)
        .unwrap();
    assert_eq!(
        service.invite(&editor, id(10), "guest-a@example.test", Role::Viewer, 10),
        Err(Error::Forbidden)
    );
    service
        .set_member(&owner, id(10), id(2), Some(Role::Viewer))
        .unwrap();
    assert_eq!(service.role(&editor, id(10)), Ok(Role::Viewer));
    assert_eq!(
        service.set_member(&editor, id(10), id(4), Some(Role::Viewer)),
        Err(Error::Core(irontomb_core::operations::Error::Forbidden))
    );
    assert_eq!(
        service.invite(&editor, id(10), "guest-a@example.test", Role::Viewer, 10),
        Err(Error::Forbidden)
    );
    assert!(service.audit().iter().any(|event| {
        event.action
            == AuditAction::SetMember {
                user: id(2),
                role: Some(Role::Viewer),
            }
    }));
}

#[test]
fn auth_workspaces_stay_isolated() {
    let mut service = service();
    let owner_a = service
        .login("owner-a@example.test", "owner-a-secret", id(10), 50)
        .unwrap();
    let owner_b = service
        .login("owner-b@example.test", "owner-b-secret", id(20), 50)
        .unwrap();
    assert_eq!(
        service.authenticate(&owner_a, id(20)),
        Err(Error::WrongWorkspace)
    );
    assert_eq!(
        service.set_member(&owner_a, id(20), id(2), Some(Role::Editor)),
        Err(Error::WrongWorkspace)
    );
    let invite = service
        .invite(&owner_a, id(10), "guest-a@example.test", Role::Viewer, 20)
        .unwrap();
    assert_eq!(
        service.redeem(&invite, id(4), id(20)),
        Err(Error::WrongWorkspace)
    );
    assert_eq!(service.authenticate(&owner_b, id(20)), Ok(id(3)));
    assert_eq!(
        service.workspace(id(20)).unwrap().role(id(20), id(4)),
        Err(irontomb_core::operations::Error::Forbidden)
    );
}

#[test]
fn auth_expired_session_and_revoked_access_fail_immediately() {
    let mut service = service();
    let owner = service
        .login("owner-a@example.test", "owner-a-secret", id(10), 10)
        .unwrap();
    let invite = service
        .invite(&owner, id(10), "guest-a@example.test", Role::Editor, 20)
        .unwrap();
    service.redeem(&invite, id(4), id(10)).unwrap();
    let guest = service
        .login("guest-a@example.test", "guest-a-secret", id(10), 40)
        .unwrap();
    service.set_member(&owner, id(10), id(4), None).unwrap();
    assert_eq!(service.authenticate(&guest, id(10)), Err(Error::Revoked));
    service.set_now(1_010);
    assert_eq!(service.authenticate(&owner, id(10)), Err(Error::Expired));
}
