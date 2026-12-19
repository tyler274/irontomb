//! Durable source-UUID map for users, teams and projects.
//!
//! Display names are labels only. They never merge principals, resolve owners
//! or grant I11 workspace roles. Import records identity; it does not call
//! `SetMember` or otherwise authorize anyone.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrincipalStatus {
    Active,
    Deactivated,
    Inaccessible,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnresolvedReason {
    Deactivated,
    Inaccessible,
    Missing,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceUser {
    pub id: String,
    pub name: String,
    pub active: bool,
    pub accessible: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceTeam {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceProject {
    pub id: String,
    pub name: String,
    pub team_ids: Vec<String>,
    pub owner_id: Option<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub users: Vec<SourceUser>,
    pub teams: Vec<SourceTeam>,
    pub projects: Vec<SourceProject>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappedUser {
    pub source_id: String,
    pub local_id: u64,
    pub display_name: String,
    pub status: PrincipalStatus,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappedTeam {
    pub source_id: String,
    pub local_id: u64,
    pub display_name: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappedProject {
    pub source_id: String,
    pub local_id: u64,
    pub display_name: String,
    pub team_source_ids: BTreeSet<String>,
    pub owner_source_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnresolvedPrincipal {
    pub source_id: String,
    pub display_name: Option<String>,
    pub reason: UnresolvedReason,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdentityMap {
    pub version: u8,
    next_local_id: u64,
    pub users: BTreeMap<String, MappedUser>,
    pub teams: BTreeMap<String, MappedTeam>,
    pub projects: BTreeMap<String, MappedProject>,
    pub unresolved: Vec<UnresolvedPrincipal>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidId,
    Conflict,
    UnsupportedVersion,
}

impl Default for IdentityMap {
    fn default() -> Self {
        Self::new()
    }
}

impl IdentityMap {
    pub fn new() -> Self {
        Self {
            version: 1,
            next_local_id: 1,
            users: BTreeMap::new(),
            teams: BTreeMap::new(),
            projects: BTreeMap::new(),
            unresolved: Vec::new(),
        }
    }

    pub fn from_json(text: &str) -> Result<Self, Error> {
        let mut map: Self = serde_json::from_str(text).map_err(|_| Error::Conflict)?;
        if map.version != 1 {
            return Err(Error::UnsupportedVersion);
        }
        map.validate_ids()?;
        map.rebuild_unresolved();
        Ok(map)
    }

    pub fn to_json(&self) -> Result<String, Error> {
        serde_json::to_string(self).map_err(|_| Error::Conflict)
    }

    /// Merge an observation. Existing source IDs keep their local IDs. Project
    /// team links are unioned; deletion is never inferred. Failure leaves `self`
    /// unchanged.
    pub fn apply(&mut self, observation: &Observation) -> Result<(), Error> {
        let parsed = ParsedObservation::parse(observation)?;
        let mut next = self.clone();
        next.merge(parsed)?;
        next.rebuild_unresolved();
        *self = next;
        Ok(())
    }

    /// Import never grants Owner, Editor or Viewer. Callers must not treat a
    /// mapped local ID as workspace membership.
    pub fn granted_role(&self, source_user_id: &str) -> Option<&'static str> {
        let _ = (self, source_user_id);
        None
    }

    pub fn users_named(&self, display_name: &str) -> Vec<&MappedUser> {
        self.users
            .values()
            .filter(|user| user.display_name == display_name)
            .collect()
    }

    pub fn teams_named(&self, display_name: &str) -> Vec<&MappedTeam> {
        self.teams
            .values()
            .filter(|team| team.display_name == display_name)
            .collect()
    }

    fn merge(&mut self, parsed: ParsedObservation) -> Result<(), Error> {
        for user in parsed.users {
            if let Some(existing) = self.users.get(&user.source_id) {
                let mut updated = existing.clone();
                updated.display_name = user.display_name;
                updated.status = stricter(existing.status, user.status);
                self.users.insert(user.source_id, updated);
            } else {
                let local_id = self.allocate()?;
                self.users.insert(
                    user.source_id.clone(),
                    MappedUser {
                        source_id: user.source_id,
                        local_id,
                        display_name: user.display_name,
                        status: user.status,
                    },
                );
            }
        }
        for team in parsed.teams {
            if let Some(existing) = self.teams.get(&team.source_id) {
                let mut updated = existing.clone();
                updated.display_name = team.display_name;
                self.teams.insert(team.source_id, updated);
            } else {
                let local_id = self.allocate()?;
                self.teams.insert(
                    team.source_id.clone(),
                    MappedTeam {
                        source_id: team.source_id,
                        local_id,
                        display_name: team.display_name,
                    },
                );
            }
        }
        for project in parsed.projects {
            if let Some(existing) = self.projects.get(&project.source_id) {
                let mut updated = existing.clone();
                updated.display_name = project.display_name;
                updated.team_source_ids.extend(project.team_source_ids);
                if project.owner_source_id.is_some() {
                    updated.owner_source_id = project.owner_source_id;
                }
                self.projects.insert(project.source_id, updated);
            } else {
                let local_id = self.allocate()?;
                self.projects.insert(
                    project.source_id.clone(),
                    MappedProject {
                        source_id: project.source_id,
                        local_id,
                        display_name: project.display_name,
                        team_source_ids: project.team_source_ids,
                        owner_source_id: project.owner_source_id,
                    },
                );
            }
        }
        Ok(())
    }

    fn allocate(&mut self) -> Result<u64, Error> {
        let id = self.next_local_id;
        self.next_local_id = id.checked_add(1).ok_or(Error::Conflict)?;
        Ok(id)
    }

    fn rebuild_unresolved(&mut self) {
        let mut unresolved = BTreeMap::new();
        for user in self.users.values() {
            let reason = match user.status {
                PrincipalStatus::Active => continue,
                PrincipalStatus::Deactivated => UnresolvedReason::Deactivated,
                PrincipalStatus::Inaccessible => UnresolvedReason::Inaccessible,
            };
            unresolved.insert(
                user.source_id.clone(),
                UnresolvedPrincipal {
                    source_id: user.source_id.clone(),
                    display_name: Some(user.display_name.clone()),
                    reason,
                },
            );
        }
        for project in self.projects.values() {
            let Some(owner) = &project.owner_source_id else {
                continue;
            };
            if !self.users.contains_key(owner) {
                unresolved
                    .entry(owner.clone())
                    .or_insert(UnresolvedPrincipal {
                        source_id: owner.clone(),
                        display_name: None,
                        reason: UnresolvedReason::Missing,
                    });
            }
        }
        self.unresolved = unresolved.into_values().collect();
    }

    fn validate_ids(&self) -> Result<(), Error> {
        let mut seen = BTreeSet::new();
        for (id, user) in &self.users {
            if canonical_id(id)? != *id
                || user.source_id != *id
                || user.local_id == 0
                || !seen.insert(user.local_id)
            {
                return Err(Error::Conflict);
            }
        }
        for (id, team) in &self.teams {
            if canonical_id(id)? != *id
                || team.source_id != *id
                || team.local_id == 0
                || !seen.insert(team.local_id)
            {
                return Err(Error::Conflict);
            }
        }
        for (id, project) in &self.projects {
            if canonical_id(id)? != *id
                || project.source_id != *id
                || project.local_id == 0
                || !seen.insert(project.local_id)
            {
                return Err(Error::Conflict);
            }
            for team in &project.team_source_ids {
                canonical_id(team)?;
            }
            if let Some(owner) = &project.owner_source_id {
                canonical_id(owner)?;
            }
        }
        if seen.iter().next_back().copied().unwrap_or(0) >= self.next_local_id {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}

fn stricter(left: PrincipalStatus, right: PrincipalStatus) -> PrincipalStatus {
    use PrincipalStatus::*;
    match (left, right) {
        (Inaccessible, _) | (_, Inaccessible) => Inaccessible,
        (Deactivated, _) | (_, Deactivated) => Deactivated,
        (Active, Active) => Active,
    }
}

fn canonical_id(value: &str) -> Result<String, Error> {
    Uuid::parse_str(value)
        .map(|id| id.to_string())
        .map_err(|_| Error::InvalidId)
}

fn status_of(user: &SourceUser) -> PrincipalStatus {
    if !user.accessible {
        PrincipalStatus::Inaccessible
    } else if !user.active {
        PrincipalStatus::Deactivated
    } else {
        PrincipalStatus::Active
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ParsedUser {
    source_id: String,
    display_name: String,
    status: PrincipalStatus,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ParsedTeam {
    source_id: String,
    display_name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ParsedProject {
    source_id: String,
    display_name: String,
    team_source_ids: BTreeSet<String>,
    owner_source_id: Option<String>,
}

struct ParsedObservation {
    users: Vec<ParsedUser>,
    teams: Vec<ParsedTeam>,
    projects: Vec<ParsedProject>,
}

impl ParsedObservation {
    fn parse(observation: &Observation) -> Result<Self, Error> {
        let mut users = BTreeMap::new();
        for user in &observation.users {
            let source_id = canonical_id(&user.id)?;
            let parsed = ParsedUser {
                source_id: source_id.clone(),
                display_name: user.name.clone(),
                status: status_of(user),
            };
            match users.get(&source_id) {
                Some(existing) if existing != &parsed => return Err(Error::Conflict),
                Some(_) => {}
                None => {
                    users.insert(source_id, parsed);
                }
            }
        }
        let mut teams = BTreeMap::new();
        for team in &observation.teams {
            let source_id = canonical_id(&team.id)?;
            let parsed = ParsedTeam {
                source_id: source_id.clone(),
                display_name: team.name.clone(),
            };
            match teams.get(&source_id) {
                Some(existing) if existing != &parsed => return Err(Error::Conflict),
                Some(_) => {}
                None => {
                    teams.insert(source_id, parsed);
                }
            }
        }
        let mut projects = BTreeMap::new();
        for project in &observation.projects {
            let source_id = canonical_id(&project.id)?;
            let mut team_source_ids = BTreeSet::new();
            for team_id in &project.team_ids {
                team_source_ids.insert(canonical_id(team_id)?);
            }
            let owner_source_id = match &project.owner_id {
                Some(owner) => Some(canonical_id(owner)?),
                None => None,
            };
            let parsed = ParsedProject {
                source_id: source_id.clone(),
                display_name: project.name.clone(),
                team_source_ids,
                owner_source_id,
            };
            match projects.get(&source_id) {
                Some(existing) if existing != &parsed => return Err(Error::Conflict),
                Some(_) => {}
                None => {
                    projects.insert(source_id, parsed);
                }
            }
        }
        Ok(Self {
            users: users.into_values().collect(),
            teams: teams.into_values().collect(),
            projects: projects.into_values().collect(),
        })
    }
}

#[cfg(test)]
#[path = "../../../../tests/linear/identity/map.rs"]
mod tests;
