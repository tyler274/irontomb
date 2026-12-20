//! Optional collaboration service. Local workspaces do not construct this type
//! and do not open a listener.
#![forbid(unsafe_code)]

pub mod admin;
pub mod auth;

use admin::AuditEvent;
use auth::{Invite, Session, User};
use irontomb_core::operations::{Id, Workspace};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Expired,
    Reused,
    Revoked,
    WrongWorkspace,
    Forbidden,
    NotFound,
    Invalid,
    Core(irontomb_core::operations::Error),
}

pub struct Service {
    now: u64,
    next_operation: u64,
    users: BTreeMap<Id, User>,
    emails: BTreeMap<String, Id>,
    workspaces: BTreeMap<Id, Workspace>,
    owners: BTreeMap<Id, Id>,
    sessions: BTreeMap<[u8; 32], Session>,
    invites: BTreeMap<[u8; 32], Invite>,
    audit: Vec<AuditEvent>,
}

impl Service {
    pub fn new(now: u64) -> Self {
        Self {
            now,
            next_operation: 1,
            users: BTreeMap::new(),
            emails: BTreeMap::new(),
            workspaces: BTreeMap::new(),
            owners: BTreeMap::new(),
            sessions: BTreeMap::new(),
            invites: BTreeMap::new(),
            audit: Vec::new(),
        }
    }

    pub fn set_now(&mut self, now: u64) {
        self.now = now;
    }

    pub fn audit(&self) -> &[AuditEvent] {
        &self.audit
    }

    pub fn workspace(&self, id: Id) -> Option<&Workspace> {
        self.workspaces.get(&id)
    }
}
