//! Role changes and the permission audit log. Core applies the membership rule.
use crate::Error;
use crate::Service;
use irontomb_core::operations::{Id, Role};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AuditAction {
    Invite { email: String, role: Role },
    Redeem { user: Id, role: Role },
    SetMember { user: Id, role: Option<Role> },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuditEvent {
    pub at: u64,
    pub workspace: Id,
    pub actor: Id,
    pub action: AuditAction,
}

impl Service {
    pub fn set_member(
        &mut self,
        token: &str,
        workspace: Id,
        user: Id,
        role: Option<Role>,
    ) -> Result<u64, Error> {
        let actor = self.authenticate(token, workspace)?;
        let committed = self.apply_member(actor, workspace, user, role)?;
        if role.is_none() {
            self.drop_sessions(workspace, user);
        }
        self.record(workspace, actor, AuditAction::SetMember { user, role });
        Ok(committed)
    }

    pub fn role(&self, token: &str, workspace: Id) -> Result<Role, Error> {
        let actor = self.authenticate(token, workspace)?;
        self.workspace(workspace)
            .ok_or(Error::NotFound)?
            .role(workspace, actor)
            .map_err(Error::Core)
    }

    pub(crate) fn record(&mut self, workspace: Id, actor: Id, action: AuditAction) {
        self.audit.push(AuditEvent {
            at: self.now,
            workspace,
            actor,
            action,
        });
    }
}
