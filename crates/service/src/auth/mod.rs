//! Sessions and invitations. Tokens leave this module once; only hashes stay.
use crate::{Error, Service};
use irontomb_core::operations::{Action, Command, Id, Role, Workspace};
use sha2::{Digest, Sha256};

/// Default PBKDF2-HMAC-SHA256 iteration count for salted secret stretching.
pub(crate) const SECRET_KDF_ROUNDS: u32 = 4_096;

/// Domain separation prefix for session and invite token SHA-256 keys.
const TOKEN_HASH_DOMAIN: &[u8] = b"irontomb-token-v1:";

/// Fixed non-secret salt used on unknown-email login attempts to equalize KDF work.
const DUMMY_LOGIN_SALT: [u8; 32] = [0xA5; 32];

/// Salted, iterated secret verifier record stored per user account.
#[derive(Clone, Debug)]
pub(crate) struct SecretRecord {
    pub salt: [u8; 32],
    pub rounds: u32,
    pub digest: [u8; 32],
}

#[derive(Clone, Debug)]
pub(crate) struct User {
    pub email: String,
    pub secret: SecretRecord,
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

/// Pure-Rust RFC 2104 HMAC-SHA-256 using the workspace `sha2` crate.
pub(crate) fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    const BLOCK_LEN: usize = 64;
    let mut padded_key = [0u8; BLOCK_LEN];
    if key.len() > BLOCK_LEN {
        let hashed: [u8; 32] = Sha256::digest(key).into();
        padded_key[..32].copy_from_slice(&hashed);
    } else {
        padded_key[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36u8; BLOCK_LEN];
    let mut opad = [0x5cu8; BLOCK_LEN];
    for i in 0..BLOCK_LEN {
        ipad[i] ^= padded_key[i];
        opad[i] ^= padded_key[i];
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(msg);
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    outer.finalize().into()
}

/// Pure-Rust RFC 8018 PBKDF2-HMAC-SHA256 (32-byte derived key, block index 1).
pub(crate) fn hash_secret_with_salt(salt: &[u8; 32], secret: &str, rounds: u32) -> [u8; 32] {
    let iters = rounds.max(1);
    let key = secret.as_bytes();
    let mut salt_block = [0u8; 36];
    salt_block[..32].copy_from_slice(salt);
    salt_block[32..36].copy_from_slice(&1u32.to_be_bytes());

    let mut u = hmac_sha256(key, &salt_block);
    let mut out = u;
    for _ in 1..iters {
        u = hmac_sha256(key, &u);
        for (dst, src) in out.iter_mut().zip(u.iter()) {
            *dst ^= *src;
        }
    }
    out
}

/// Mints a fresh per-user CSPRNG salt and PBKDF2-HMAC-SHA256 verifier record.
pub(crate) fn mint_secret_record(secret: &str) -> Result<SecretRecord, Error> {
    if secret.is_empty() {
        return Err(Error::Invalid);
    }
    let mut salt = [0u8; 32];
    getrandom::fill(&mut salt).map_err(|_| Error::Invalid)?;
    let digest = hash_secret_with_salt(&salt, secret, SECRET_KDF_ROUNDS);
    Ok(SecretRecord {
        salt,
        rounds: SECRET_KDF_ROUNDS,
        digest,
    })
}

/// Verifies `secret` against `record` in constant time, failing closed on `rounds == 0`.
pub(crate) fn verify_secret(record: &SecretRecord, secret: &str) -> bool {
    if record.rounds == 0 || secret.is_empty() {
        return false;
    }
    let candidate = hash_secret_with_salt(&record.salt, secret, record.rounds);
    secrets_equal(&record.digest, &candidate)
}

pub(crate) fn hash_token(token: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(TOKEN_HASH_DOMAIN);
    hasher.update(token.as_bytes());
    hasher.finalize().into()
}

fn mint_token() -> Result<String, Error> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| Error::Invalid)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Constant-time 32-byte digest comparison using `black_box` to inhibit short-circuiting.
pub(crate) fn secrets_equal(left: &[u8; 32], right: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for i in 0..32 {
        diff |= core::hint::black_box(left[i] ^ right[i]);
    }
    core::hint::black_box(diff) == 0
}

impl Service {
    pub fn register(&mut self, user: Id, email: &str, secret: &str) -> Result<(), Error> {
        let email = normalize_email(email)?;
        if secret.is_empty() || self.users.contains_key(&user) || self.emails.contains_key(&email) {
            return Err(Error::Invalid);
        }
        let secret_record = mint_secret_record(secret)?;
        self.emails.insert(email.clone(), user);
        self.users.insert(
            user,
            User {
                email,
                secret: secret_record,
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
        if secret.is_empty() {
            return Err(Error::Forbidden);
        }
        let Some(&user) = self.emails.get(&email) else {
            // Equalize KDF work on unknown emails to reduce user-enumeration timing signals.
            let _ = core::hint::black_box(hash_secret_with_salt(
                &DUMMY_LOGIN_SALT,
                secret,
                SECRET_KDF_ROUNDS,
            ));
            return Err(Error::Forbidden);
        };
        let record = self.users.get(&user).ok_or(Error::Forbidden)?;
        if !verify_secret(&record.secret, secret) {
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

    fn hex_digest(bytes: &[u8; 32]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn pbkdf2_hmac_sha256_matches_known_answer_vectors() {
        let mut salt = [0u8; 32];
        for (i, byte) in salt.iter_mut().enumerate() {
            *byte = i as u8;
        }
        let short_dk = hash_secret_with_salt(&salt, "synthetic-secret-kat", 4);
        assert_eq!(
            hex_digest(&short_dk),
            "d79c41257377f20f5c67c006892fc11ba816a7dab2418473a46f68f210fd925e"
        );
        // Key longer than the 64-byte HMAC block size exercises the SHA-256 pre-hash branch.
        let long_secret = "a".repeat(100);
        let long_dk = hash_secret_with_salt(&salt, &long_secret, 2);
        assert_eq!(
            hex_digest(&long_dk),
            "9826354eb0803f3649a96100c3d85052f9c17ace911b05759f8608053c43869f"
        );
    }

    #[test]
    fn identical_secrets_produce_distinct_salts_and_digests() {
        let first = mint_secret_record("shared-synthetic-secret").unwrap();
        let second = mint_secret_record("shared-synthetic-secret").unwrap();
        assert_eq!(first.rounds, SECRET_KDF_ROUNDS);
        assert_eq!(second.rounds, SECRET_KDF_ROUNDS);
        assert_ne!(first.salt, second.salt);
        assert_ne!(first.digest, second.digest);
        assert!(verify_secret(&first, "shared-synthetic-secret"));
        assert!(verify_secret(&second, "shared-synthetic-secret"));
    }

    #[test]
    fn verify_secret_fails_closed_on_wrong_secret_salt_rounds_zero_or_empty() {
        assert_eq!(mint_secret_record("").unwrap_err(), Error::Invalid);
        let rec = mint_secret_record("correct-secret").unwrap();
        assert!(verify_secret(&rec, "correct-secret"));
        assert!(!verify_secret(&rec, "wrong-secret"));
        assert!(!verify_secret(&rec, ""));

        let mut tampered_salt = rec.clone();
        tampered_salt.salt[0] ^= 0x01;
        assert!(!verify_secret(&tampered_salt, "correct-secret"));

        let mut zero_rounds = rec.clone();
        zero_rounds.rounds = 0;
        assert!(!verify_secret(&zero_rounds, "correct-secret"));

        let mut tampered_digest = rec;
        tampered_digest.digest[31] ^= 0x80;
        assert!(!verify_secret(&tampered_digest, "correct-secret"));
    }

    #[test]
    fn secrets_equal_rejects_every_single_bit_flip_across_all_32_bytes() {
        let base = [0x5Au8; 32];
        assert!(secrets_equal(&base, &base));
        for byte_idx in 0..32 {
            for bit in 0..8 {
                let mut mutated = base;
                mutated[byte_idx] ^= 1u8 << bit;
                assert!(!secrets_equal(&base, &mutated));
            }
        }
    }

    #[test]
    fn token_hash_is_domain_separated_from_raw_sha256() {
        let raw_digest: [u8; 32] = Sha256::digest(b"tok-example").into();
        assert_ne!(hash_token("tok-example"), raw_digest);
    }

    #[test]
    fn login_rejects_unknown_email_wrong_secret_and_empty_secret_and_accepts_valid() {
        let mut svc = Service::new(100);
        let owner = Id::new(1).unwrap();
        let ws = Id::new(10).unwrap();
        svc.register(owner, "alice@example.org", "alice-secret")
            .unwrap();
        svc.create_workspace(ws, owner).unwrap();

        assert_eq!(
            svc.login("missing@example.org", "alice-secret", ws, 60),
            Err(Error::Forbidden)
        );
        assert_eq!(
            svc.login("alice@example.org", "wrong-secret", ws, 60),
            Err(Error::Forbidden)
        );
        assert_eq!(
            svc.login("alice@example.org", "", ws, 60),
            Err(Error::Forbidden)
        );
        assert_eq!(
            svc.login("missing@example.org", "", ws, 60),
            Err(Error::Forbidden)
        );
        let tok = svc
            .login("alice@example.org", "alice-secret", ws, 60)
            .unwrap();
        assert_eq!(svc.authenticate(&tok, ws), Ok(owner));
    }
}
