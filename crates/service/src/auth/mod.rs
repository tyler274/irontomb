//! Sessions and invitations. Tokens leave this module once; only hashes stay.
use crate::{Error, Service};
use irontomb_core::operations::{Action, Command, Id, Role, Workspace};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug)]
pub(crate) struct User {
    pub email: String,
    pub secret_hash: [u8; 32],
}

#[derive(Clone, Debug)]
pub(crate) struct Session {
    pub user: Id,
    pub workspace: Id,
    pub expires_at: u64,
    pub revoked: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Invite {
    pub workspace: Id,
    pub email: String,
    pub role: Role,
    pub expires_at: u64,
    pub redeemed: bool,
}

pub(crate) fn normalize_email(email: &str) -> Result<String, Error> {
    let email = email.trim().to_ascii_lowercase();
    if email.is_empty()
        || email.bytes().any(|b| b <= 0x20 || b == 0x7f)
        || !email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty() && !domain.is_empty() && !domain.contains('@')
        })
    {
        Err(Error::Invalid)
    } else {
        Ok(email)
    }
}

pub(crate) fn hash_secret(secret: &str) -> [u8; 32] {
    Sha256::digest(secret.as_bytes()).into()
}

pub(crate) fn hash_token(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

fn mint_token() -> Result<String, Error> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| Error::Invalid)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn secrets_equal(left: &[u8; 32], right: &[u8; 32]) -> bool {
    left.iter()
        .zip(right)
        .fold(0u8, |diff, (a, b)| diff | (a ^ b))
        == 0
}

impl Service {
    pub fn register(&mut self, user: Id, email: &str, secret: &str) -> Result<(), Error> {
        let email = normalize_email(email)?;
        if secret.is_empty() || self.users.contains_key(&user) || self.emails.contains_key(&email) {
            return Err(Error::Invalid);
        }
        self.emails.insert(email.clone(), user);
        self.users.insert(
            user,
            User {
                email,
                secret_hash: hash_secret(secret),
            },
        );
        Ok(())
    }

    pub fn create_workspace(&mut self, workspace: Id, owner: Id) -> Result<(), Error> {
        if !self.users.contains_key(&owner) || self.workspaces.contains_key(&workspace) {
            return Err(Error::Invalid);
        }
        self.workspaces
            .insert(workspace, Workspace::new(workspace, owner));
        self.owners.insert(workspace, owner);
        Ok(())
    }

    pub fn login(
        &mut self,
        email: &str,
        secret: &str,
        workspace: Id,
        ttl: u64,
    ) -> Result<String, Error> {
        let email = normalize_email(email)?;
        let user = *self.emails.get(&email).ok_or(Error::Forbidden)?;
        let record = self.users.get(&user).ok_or(Error::Forbidden)?;
        if !secrets_equal(&record.secret_hash, &hash_secret(secret)) {
            return Err(Error::Forbidden);
        }
        let board = self.workspaces.get(&workspace).ok_or(Error::NotFound)?;
        board.role(workspace, user).map_err(Error::Core)?;
        self.issue_session(user, workspace, ttl)
    }

    pub fn issue_session(&mut self, user: Id, workspace: Id, ttl: u64) -> Result<String, Error> {
        if ttl == 0 {
            return Err(Error::Invalid);
        }
        let board = self.workspaces.get(&workspace).ok_or(Error::NotFound)?;
        board.role(workspace, user).map_err(Error::Core)?;
        let token = mint_token()?;
        let expires_at = self.now.checked_add(ttl).ok_or(Error::Invalid)?;
        self.sessions.insert(
            hash_token(&token),
            Session {
                user,
                workspace,
                expires_at,
                revoked: false,
            },
        );
        Ok(token)
    }

    pub fn authenticate(&self, token: &str, workspace: Id) -> Result<Id, Error> {
        let session = self
            .sessions
            .get(&hash_token(token))
            .ok_or(Error::Forbidden)?;
        if session.revoked {
            return Err(Error::Revoked);
        }
        if session.expires_at <= self.now {
            return Err(Error::Expired);
        }
        if session.workspace != workspace {
            return Err(Error::WrongWorkspace);
        }
        let board = self.workspaces.get(&workspace).ok_or(Error::NotFound)?;
        board
            .role(workspace, session.user)
            .map_err(|error| match error {
                irontomb_core::operations::Error::Forbidden => Error::Revoked,
                other => Error::Core(other),
            })?;
        Ok(session.user)
    }

    pub fn revoke_session(&mut self, token: &str) -> Result<(), Error> {
        let session = self
            .sessions
            .get_mut(&hash_token(token))
            .ok_or(Error::Forbidden)?;
        session.revoked = true;
        Ok(())
    }

    pub fn invite(
        &mut self,
        token: &str,
        workspace: Id,
        email: &str,
        role: Role,
        ttl: u64,
    ) -> Result<String, Error> {
        let actor = self.authenticate(token, workspace)?;
        // Enforce admin authorization before inspecting membership or pending
        // invites so non-admin callers cannot probe email existence.
        self.authorize_admin(actor, workspace)?;
        if role == Role::Owner || ttl == 0 {
            return Err(Error::Forbidden);
        }
        let email = normalize_email(email)?;
        if self
            .emails
            .get(&email)
            .is_some_and(|user| self.workspaces[&workspace].role(workspace, *user).is_ok())
        {
            return Err(Error::Invalid);
        }
        if self.invites.values().any(|invite| {
            invite.workspace == workspace && invite.email == email && !invite.redeemed
        }) {
            return Err(Error::Invalid);
        }
        let invite_token = mint_token()?;
        let expires_at = self.now.checked_add(ttl).ok_or(Error::Invalid)?;
        self.invites.insert(
            hash_token(&invite_token),
            Invite {
                workspace,
                email: email.clone(),
                role,
                expires_at,
                redeemed: false,
            },
        );
        self.record(
            workspace,
            actor,
            crate::admin::AuditAction::Invite { email, role },
        );
        Ok(invite_token)
    }

    pub fn redeem(&mut self, invite_token: &str, user: Id, workspace: Id) -> Result<(), Error> {
        let key = hash_token(invite_token);
        let invite = self.invites.get(&key).ok_or(Error::Forbidden)?.clone();
        if invite.workspace != workspace {
            return Err(Error::WrongWorkspace);
        }
        if invite.redeemed {
            return Err(Error::Reused);
        }
        if invite.expires_at <= self.now {
            return Err(Error::Expired);
        }
        let account = self.users.get(&user).ok_or(Error::NotFound)?;
        if account.email != invite.email {
            return Err(Error::Forbidden);
        }
        let owner = *self.owners.get(&workspace).ok_or(Error::NotFound)?;
        self.apply_member(owner, workspace, user, Some(invite.role))?;
        self.invites.get_mut(&key).expect("invite remains").redeemed = true;
        self.record(
            workspace,
            user,
            crate::admin::AuditAction::Redeem {
                user,
                role: invite.role,
            },
        );
        Ok(())
    }

    pub(crate) fn drop_sessions(&mut self, workspace: Id, user: Id) {
        for session in self.sessions.values_mut() {
            if session.workspace == workspace && session.user == user {
                session.revoked = true;
            }
        }
    }

    fn authorize_admin(&self, actor: Id, workspace: Id) -> Result<(), Error> {
        let board = self.workspaces.get(&workspace).ok_or(Error::NotFound)?;
        let owner = *self.owners.get(&workspace).ok_or(Error::NotFound)?;
        let probe_user = if owner.get() == 1 {
            Id::new(2).expect("nonzero")
        } else {
            Id::new(1).expect("nonzero")
        };
        let operation = Id::new(self.next_operation).ok_or(Error::Invalid)?;
        let mut probe = board.clone();
        probe
            .apply(
                actor,
                Command {
                    workspace,
                    operation,
                    expected_revision: board.revision(),
                    action: Action::SetMember {
                        user: probe_user,
                        role: Some(Role::Viewer),
                    },
                },
            )
            .map_err(|error| match error {
                irontomb_core::operations::Error::Forbidden => Error::Forbidden,
                other => Error::Core(other),
            })?;
        Ok(())
    }

    pub(crate) fn apply_member(
        &mut self,
        actor: Id,
        workspace: Id,
        user: Id,
        role: Option<Role>,
    ) -> Result<u64, Error> {
        let revision = self
            .workspaces
            .get(&workspace)
            .ok_or(Error::NotFound)?
            .revision();
        let operation = Id::new(self.next_operation).ok_or(Error::Invalid)?;
        let command = Command {
            workspace,
            operation,
            expected_revision: revision,
            action: Action::SetMember { user, role },
        };
        let committed = self
            .workspaces
            .get_mut(&workspace)
            .ok_or(Error::NotFound)?
            .apply(actor, command)
            .map_err(Error::Core)?;
        self.next_operation = self.next_operation.checked_add(1).ok_or(Error::Invalid)?;
        Ok(committed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invite_denies_viewer_before_membership_or_invite_probe() {
        let mut svc = Service::new(100);
        let owner = Id::new(1).unwrap();
        let viewer = Id::new(2).unwrap();
        let ws = Id::new(10).unwrap();

        svc.register(owner, "owner@example.org", "secret-owner")
            .unwrap();
        svc.register(viewer, "viewer@example.org", "secret-viewer")
            .unwrap();
        svc.create_workspace(ws, owner).unwrap();
        let owner_tok = svc
            .login("owner@example.org", "secret-owner", ws, 60)
            .unwrap();
        svc.set_member(&owner_tok, ws, viewer, Some(Role::Viewer))
            .unwrap();
        let viewer_tok = svc
            .login("viewer@example.org", "secret-viewer", ws, 60)
            .unwrap();

        // Viewer probing existing member email must receive Forbidden, not Invalid.
        assert_eq!(
            svc.invite(&viewer_tok, ws, "owner@example.org", Role::Editor, 60),
            Err(Error::Forbidden)
        );
        // Viewer probing brand-new email must also receive Forbidden.
        assert_eq!(
            svc.invite(&viewer_tok, ws, "unknown@example.org", Role::Editor, 60),
            Err(Error::Forbidden)
        );
        // Malformed emails rejected cleanly.
        assert_eq!(normalize_email("@"), Err(Error::Invalid));
        assert_eq!(normalize_email("a@b\nheader"), Err(Error::Invalid));
        assert_eq!(normalize_email("a@b@c"), Err(Error::Invalid));
        assert_eq!(normalize_email("a@example.org"), Ok("a@example.org".into()));
    }
}
