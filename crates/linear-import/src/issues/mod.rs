//! Two-pass Linear issue graph import.
//!
//! Original team keys and source UUIDs are preserved. Narrative fields are
//! excluded. Dangling references and unsupported fields are reported, never
//! dropped in silence. Replay is idempotent. Display names never resolve
//! identity or grant access.

use crate::identity::IdentityMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

const NARRATIVE_FIELDS: &[&str] = &[
    "title",
    "description",
    "url",
    "comments",
    "attachments",
    "documents",
    "body",
];

const ISSUE_FIELDS: &[&str] = &[
    "id",
    "identifier",
    "team_id",
    "team_key",
    "state",
    "estimate",
    "label_ids",
    "cycle_id",
    "milestone_id",
    "parent_id",
    "assignee_id",
    "project_id",
    "archived",
    "projected",
    "relations",
];

const STATE_FIELDS: &[&str] = &["id", "name", "kind"];
const RELATION_FIELDS: &[&str] = &["kind", "target_id"];
const LABEL_FIELDS: &[&str] = &["id", "name"];
const CYCLE_FIELDS: &[&str] = &["id", "team_id", "name"];
const MILESTONE_FIELDS: &[&str] = &["id", "name"];

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceState {
    pub id: String,
    pub name: String,
    pub kind: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceLabel {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceCycle {
    pub id: String,
    pub team_id: String,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceMilestone {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationKind {
    Blocks,
    BlockedBy,
    Related,
    Duplicate,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceRelation {
    pub kind: RelationKind,
    pub target_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceIssue {
    pub id: String,
    pub identifier: String,
    pub team_id: String,
    pub team_key: String,
    pub state: SourceState,
    pub estimate: Option<i64>,
    pub label_ids: Vec<String>,
    pub cycle_id: Option<String>,
    pub milestone_id: Option<String>,
    pub parent_id: Option<String>,
    pub assignee_id: Option<String>,
    pub project_id: Option<String>,
    pub archived: bool,
    pub projected: bool,
    pub relations: Vec<SourceRelation>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub issues: Vec<SourceIssue>,
    pub labels: Vec<SourceLabel>,
    pub cycles: Vec<SourceCycle>,
    pub milestones: Vec<SourceMilestone>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappedState {
    pub source_id: String,
    pub name: String,
    pub kind: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappedLabel {
    pub source_id: String,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappedCycle {
    pub source_id: String,
    pub team_source_id: String,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappedMilestone {
    pub source_id: String,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappedRelation {
    pub kind: RelationKind,
    pub target_source_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappedIssue {
    pub source_id: String,
    pub local_id: u64,
    pub original_key: String,
    pub team_source_id: String,
    pub team_key: String,
    pub state: MappedState,
    pub estimate: Option<i64>,
    pub label_source_ids: BTreeSet<String>,
    pub cycle_source_id: Option<String>,
    pub milestone_source_id: Option<String>,
    pub parent_source_id: Option<String>,
    pub assignee_source_id: Option<String>,
    pub project_source_id: Option<String>,
    pub archived: bool,
    pub projected: bool,
    pub relations: BTreeSet<MappedRelation>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DanglingKind {
    Parent,
    Relation,
    Cycle,
    Milestone,
    Label,
    Team,
    Assignee,
    Project,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DanglingRef {
    pub from_source_id: String,
    pub kind: DanglingKind,
    pub target_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnsupportedField {
    pub source_id: Option<String>,
    pub field: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IssueGraph {
    pub version: u8,
    next_local_id: u64,
    pub issues: BTreeMap<String, MappedIssue>,
    pub labels: BTreeMap<String, MappedLabel>,
    pub cycles: BTreeMap<String, MappedCycle>,
    pub milestones: BTreeMap<String, MappedMilestone>,
    pub dangling: Vec<DanglingRef>,
    pub unsupported: Vec<UnsupportedField>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidId,
    InvalidKey,
    Conflict,
    UnsupportedVersion,
    InvalidJson,
}

impl Default for IssueGraph {
    fn default() -> Self {
        Self::new()
    }
}

impl IssueGraph {
    pub fn new() -> Self {
        Self {
            version: 1,
            next_local_id: 1,
            issues: BTreeMap::new(),
            labels: BTreeMap::new(),
            cycles: BTreeMap::new(),
            milestones: BTreeMap::new(),
            dangling: Vec::new(),
            unsupported: Vec::new(),
        }
    }

    pub fn from_json(text: &str) -> Result<Self, Error> {
        let mut graph: Self = serde_json::from_str(text).map_err(|_| Error::Conflict)?;
        if graph.version != 1 {
            return Err(Error::UnsupportedVersion);
        }
        graph.validate_ids()?;
        graph.rebuild_internal_dangling();
        Ok(graph)
    }

    pub fn to_json(&self) -> Result<String, Error> {
        serde_json::to_string(self).map_err(|_| Error::Conflict)
    }

    /// Pass 1 records every issue, label, cycle and milestone. Pass 2 keeps
    /// original parent and relation UUIDs and reports missing targets.
    /// Existing source IDs keep local IDs and original keys. Failure leaves
    /// `self` unchanged.
    pub fn apply(
        &mut self,
        observation: &Observation,
        identities: &IdentityMap,
    ) -> Result<(), Error> {
        let parsed = ParsedObservation::parse(observation, Vec::new())?;
        self.commit(parsed, identities)
    }

    /// Parse a synthetic JSON observation. Unknown fields are recorded, not
    /// discarded. Narrative fields are excluded from the mapped graph.
    pub fn apply_json(&mut self, text: &str, identities: &IdentityMap) -> Result<(), Error> {
        let (observation, unsupported) = parse_observation_json(text)?;
        let parsed = ParsedObservation::parse(&observation, unsupported)?;
        self.commit(parsed, identities)
    }

    pub fn issue_by_key(&self, original_key: &str) -> Option<&MappedIssue> {
        self.issues
            .values()
            .find(|issue| issue.original_key == original_key)
    }

    pub fn granted_role(&self, source_user_id: &str) -> Option<&'static str> {
        let _ = (self, source_user_id);
        None
    }

    fn commit(&mut self, parsed: ParsedObservation, identities: &IdentityMap) -> Result<(), Error> {
        let mut next = self.clone();
        next.merge_catalog(&parsed)?;
        next.merge_issues_pass1(&parsed)?;
        next.rebuild_reports(identities);
        next.unsupported.extend(parsed.unsupported);
        next.unsupported.sort();
        next.unsupported.dedup();
        *self = next;
        Ok(())
    }

    fn merge_catalog(&mut self, parsed: &ParsedObservation) -> Result<(), Error> {
        for label in &parsed.labels {
            self.labels.insert(
                label.source_id.clone(),
                MappedLabel {
                    source_id: label.source_id.clone(),
                    name: label.name.clone(),
                },
            );
        }
        for cycle in &parsed.cycles {
            if let Some(existing) = self.cycles.get(&cycle.source_id)
                && existing.team_source_id != cycle.team_source_id
            {
                return Err(Error::Conflict);
            }
            self.cycles.insert(
                cycle.source_id.clone(),
                MappedCycle {
                    source_id: cycle.source_id.clone(),
                    team_source_id: cycle.team_source_id.clone(),
                    name: cycle.name.clone(),
                },
            );
        }
        for milestone in &parsed.milestones {
            self.milestones.insert(
                milestone.source_id.clone(),
                MappedMilestone {
                    source_id: milestone.source_id.clone(),
                    name: milestone.name.clone(),
                },
            );
        }
        Ok(())
    }

    fn merge_issues_pass1(&mut self, parsed: &ParsedObservation) -> Result<(), Error> {
        for issue in &parsed.issues {
            if let Some(existing) = self.issues.get(&issue.source_id) {
                if existing.original_key != issue.original_key
                    || existing.team_source_id != issue.team_source_id
                    || existing.team_key != issue.team_key
                {
                    return Err(Error::Conflict);
                }
                let mut updated = existing.clone();
                updated.state = issue.state.clone();
                updated.estimate = issue.estimate;
                updated.label_source_ids = issue.label_source_ids.clone();
                updated.cycle_source_id = issue.cycle_source_id.clone();
                updated.milestone_source_id = issue.milestone_source_id.clone();
                updated.parent_source_id = issue.parent_source_id.clone();
                updated.assignee_source_id = issue.assignee_source_id.clone();
                updated.project_source_id = issue.project_source_id.clone();
                updated.archived = issue.archived;
                updated.projected = issue.projected;
                updated.relations = issue.relations.clone();
                self.issues.insert(issue.source_id.clone(), updated);
            } else {
                if self
                    .issues
                    .values()
                    .any(|existing| existing.original_key == issue.original_key)
                {
                    return Err(Error::Conflict);
                }
                let local_id = self.allocate()?;
                self.issues.insert(
                    issue.source_id.clone(),
                    MappedIssue {
                        source_id: issue.source_id.clone(),
                        local_id,
                        original_key: issue.original_key.clone(),
                        team_source_id: issue.team_source_id.clone(),
                        team_key: issue.team_key.clone(),
                        state: issue.state.clone(),
                        estimate: issue.estimate,
                        label_source_ids: issue.label_source_ids.clone(),
                        cycle_source_id: issue.cycle_source_id.clone(),
                        milestone_source_id: issue.milestone_source_id.clone(),
                        parent_source_id: issue.parent_source_id.clone(),
                        assignee_source_id: issue.assignee_source_id.clone(),
                        project_source_id: issue.project_source_id.clone(),
                        archived: issue.archived,
                        projected: issue.projected,
                        relations: issue.relations.clone(),
                    },
                );
            }
        }
        Ok(())
    }

    fn rebuild_reports(&mut self, identities: &IdentityMap) {
        let mut dangling = BTreeSet::new();
        for issue in self.issues.values() {
            collect_dangling(self, identities, issue, &mut dangling);
        }
        self.dangling = dangling.into_iter().collect();
    }

    fn rebuild_internal_dangling(&mut self) {
        let mut dangling: BTreeSet<_> = self
            .dangling
            .iter()
            .filter(|row| {
                matches!(
                    row.kind,
                    DanglingKind::Team | DanglingKind::Assignee | DanglingKind::Project
                )
            })
            .cloned()
            .collect();
        for issue in self.issues.values() {
            collect_internal_dangling(self, issue, &mut dangling);
        }
        self.dangling = dangling.into_iter().collect();
    }

    fn allocate(&mut self) -> Result<u64, Error> {
        let id = self.next_local_id;
        self.next_local_id = id.checked_add(1).ok_or(Error::Conflict)?;
        Ok(id)
    }

    fn validate_ids(&self) -> Result<(), Error> {
        let mut seen = BTreeSet::new();
        let mut keys = BTreeSet::new();
        for (id, issue) in &self.issues {
            if canonical_id(id)? != *id
                || issue.source_id != *id
                || issue.local_id == 0
                || !seen.insert(issue.local_id)
                || !keys.insert(issue.original_key.clone())
            {
                return Err(Error::Conflict);
            }
            parse_original_key(&issue.original_key, &issue.team_key)?;
            canonical_id(&issue.team_source_id)?;
            canonical_id(&issue.state.source_id)?;
            for label in &issue.label_source_ids {
                canonical_id(label)?;
            }
            for id in [
                &issue.cycle_source_id,
                &issue.milestone_source_id,
                &issue.parent_source_id,
                &issue.assignee_source_id,
                &issue.project_source_id,
            ]
            .into_iter()
            .flatten()
            {
                canonical_id(id)?;
            }
            for relation in &issue.relations {
                canonical_id(&relation.target_source_id)?;
            }
        }
        for (id, label) in &self.labels {
            if canonical_id(id)? != *id || label.source_id != *id {
                return Err(Error::Conflict);
            }
        }
        for (id, cycle) in &self.cycles {
            if canonical_id(id)? != *id || cycle.source_id != *id {
                return Err(Error::Conflict);
            }
            canonical_id(&cycle.team_source_id)?;
        }
        for (id, milestone) in &self.milestones {
            if canonical_id(id)? != *id || milestone.source_id != *id {
                return Err(Error::Conflict);
            }
        }
        if seen.iter().next_back().copied().unwrap_or(0) >= self.next_local_id {
            return Err(Error::Conflict);
        }
        Ok(())
    }
}

fn collect_dangling(
    graph: &IssueGraph,
    identities: &IdentityMap,
    issue: &MappedIssue,
    dangling: &mut BTreeSet<DanglingRef>,
) {
    collect_internal_dangling(graph, issue, dangling);
    if !identities.teams.contains_key(&issue.team_source_id) {
        dangling.insert(DanglingRef {
            from_source_id: issue.source_id.clone(),
            kind: DanglingKind::Team,
            target_id: issue.team_source_id.clone(),
        });
    }
    if let Some(assignee) = &issue.assignee_source_id
        && !identities.users.contains_key(assignee)
    {
        dangling.insert(DanglingRef {
            from_source_id: issue.source_id.clone(),
            kind: DanglingKind::Assignee,
            target_id: assignee.clone(),
        });
    }
    if let Some(project) = &issue.project_source_id
        && !identities.projects.contains_key(project)
    {
        dangling.insert(DanglingRef {
            from_source_id: issue.source_id.clone(),
            kind: DanglingKind::Project,
            target_id: project.clone(),
        });
    }
}

fn collect_internal_dangling(
    graph: &IssueGraph,
    issue: &MappedIssue,
    dangling: &mut BTreeSet<DanglingRef>,
) {
    if let Some(parent) = &issue.parent_source_id
        && !graph.issues.contains_key(parent)
    {
        dangling.insert(DanglingRef {
            from_source_id: issue.source_id.clone(),
            kind: DanglingKind::Parent,
            target_id: parent.clone(),
        });
    }
    if let Some(cycle) = &issue.cycle_source_id
        && !graph.cycles.contains_key(cycle)
    {
        dangling.insert(DanglingRef {
            from_source_id: issue.source_id.clone(),
            kind: DanglingKind::Cycle,
            target_id: cycle.clone(),
        });
    }
    if let Some(milestone) = &issue.milestone_source_id
        && !graph.milestones.contains_key(milestone)
    {
        dangling.insert(DanglingRef {
            from_source_id: issue.source_id.clone(),
            kind: DanglingKind::Milestone,
            target_id: milestone.clone(),
        });
    }
    for label in &issue.label_source_ids {
        if !graph.labels.contains_key(label) {
            dangling.insert(DanglingRef {
                from_source_id: issue.source_id.clone(),
                kind: DanglingKind::Label,
                target_id: label.clone(),
            });
        }
    }
    for relation in &issue.relations {
        if !graph.issues.contains_key(&relation.target_source_id) {
            dangling.insert(DanglingRef {
                from_source_id: issue.source_id.clone(),
                kind: DanglingKind::Relation,
                target_id: relation.target_source_id.clone(),
            });
        }
    }
}

fn canonical_id(value: &str) -> Result<String, Error> {
    Uuid::parse_str(value)
        .map(|id| id.to_string())
        .map_err(|_| Error::InvalidId)
}

fn parse_original_key(identifier: &str, team_key: &str) -> Result<String, Error> {
    let (prefix, number) = identifier.split_once('-').ok_or(Error::InvalidKey)?;
    if prefix != team_key || prefix.is_empty() || number.is_empty() {
        return Err(Error::InvalidKey);
    }
    if !number.chars().all(|ch| ch.is_ascii_digit()) || number.starts_with('0') {
        return Err(Error::InvalidKey);
    }
    if !prefix
        .chars()
        .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit())
    {
        return Err(Error::InvalidKey);
    }
    Ok(identifier.to_string())
}

fn parse_observation_json(text: &str) -> Result<(Observation, Vec<UnsupportedField>), Error> {
    let value: Value = serde_json::from_str(text).map_err(|_| Error::InvalidJson)?;
    let object = value.as_object().ok_or(Error::InvalidJson)?;
    let mut unsupported = Vec::new();
    for key in object.keys() {
        if !matches!(key.as_str(), "issues" | "labels" | "cycles" | "milestones") {
            unsupported.push(UnsupportedField {
                source_id: None,
                field: key.clone(),
            });
        }
    }
    let issues = parse_issue_array(object.get("issues"), &mut unsupported)?;
    let labels = parse_named_array(object.get("labels"), LABEL_FIELDS, &mut unsupported)?;
    let cycles = parse_cycle_array(object.get("cycles"), &mut unsupported)?;
    let milestones =
        parse_named_array(object.get("milestones"), MILESTONE_FIELDS, &mut unsupported)?;
    Ok((
        Observation {
            issues,
            labels: labels
                .into_iter()
                .map(|(id, name)| SourceLabel { id, name })
                .collect(),
            cycles,
            milestones: milestones
                .into_iter()
                .map(|(id, name)| SourceMilestone { id, name })
                .collect(),
        },
        unsupported,
    ))
}

fn parse_issue_array(
    value: Option<&Value>,
    unsupported: &mut Vec<UnsupportedField>,
) -> Result<Vec<SourceIssue>, Error> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let rows = value.as_array().ok_or(Error::InvalidJson)?;
    let mut issues = Vec::new();
    for row in rows {
        issues.push(parse_issue(row, unsupported)?);
    }
    Ok(issues)
}

fn parse_issue(
    value: &Value,
    unsupported: &mut Vec<UnsupportedField>,
) -> Result<SourceIssue, Error> {
    let object = value.as_object().ok_or(Error::InvalidJson)?;
    let source_id = optional_string(object, "id")?;
    for key in object.keys() {
        if ISSUE_FIELDS.contains(&key.as_str()) || NARRATIVE_FIELDS.contains(&key.as_str()) {
            continue;
        }
        unsupported.push(UnsupportedField {
            source_id: source_id.clone(),
            field: key.clone(),
        });
    }
    Ok(SourceIssue {
        id: required_string(object, "id")?,
        identifier: required_string(object, "identifier")?,
        team_id: required_string(object, "team_id")?,
        team_key: required_string(object, "team_key")?,
        state: parse_state(
            object.get("state").ok_or(Error::InvalidJson)?,
            source_id.as_deref(),
            unsupported,
        )?,
        estimate: optional_i64(object, "estimate")?,
        label_ids: string_array(object, "label_ids")?,
        cycle_id: optional_string(object, "cycle_id")?,
        milestone_id: optional_string(object, "milestone_id")?,
        parent_id: optional_string(object, "parent_id")?,
        assignee_id: optional_string(object, "assignee_id")?,
        project_id: optional_string(object, "project_id")?,
        archived: optional_bool(object, "archived")?.unwrap_or(false),
        projected: optional_bool(object, "projected")?.unwrap_or(true),
        relations: parse_relations(object.get("relations"), source_id.as_deref(), unsupported)?,
    })
}

fn parse_state(
    value: &Value,
    source_id: Option<&str>,
    unsupported: &mut Vec<UnsupportedField>,
) -> Result<SourceState, Error> {
    let object = value.as_object().ok_or(Error::InvalidJson)?;
    report_unknown(object, STATE_FIELDS, source_id, unsupported);
    Ok(SourceState {
        id: required_string(object, "id")?,
        name: required_string(object, "name")?,
        kind: required_string(object, "kind")?,
    })
}

fn parse_relations(
    value: Option<&Value>,
    source_id: Option<&str>,
    unsupported: &mut Vec<UnsupportedField>,
) -> Result<Vec<SourceRelation>, Error> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let rows = value.as_array().ok_or(Error::InvalidJson)?;
    let mut relations = Vec::new();
    for row in rows {
        let object = row.as_object().ok_or(Error::InvalidJson)?;
        report_unknown(object, RELATION_FIELDS, source_id, unsupported);
        let kind = match required_string(object, "kind")?.as_str() {
            "blocks" => RelationKind::Blocks,
            "blocked_by" => RelationKind::BlockedBy,
            "related" => RelationKind::Related,
            "duplicate" => RelationKind::Duplicate,
            _ => return Err(Error::InvalidJson),
        };
        relations.push(SourceRelation {
            kind,
            target_id: required_string(object, "target_id")?,
        });
    }
    Ok(relations)
}

fn parse_named_array(
    value: Option<&Value>,
    allowed: &[&str],
    unsupported: &mut Vec<UnsupportedField>,
) -> Result<Vec<(String, String)>, Error> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let rows = value.as_array().ok_or(Error::InvalidJson)?;
    let mut out = Vec::new();
    for row in rows {
        let object = row.as_object().ok_or(Error::InvalidJson)?;
        let source_id = optional_string(object, "id")?;
        report_unknown(object, allowed, source_id.as_deref(), unsupported);
        out.push((
            required_string(object, "id")?,
            required_string(object, "name")?,
        ));
    }
    Ok(out)
}

fn parse_cycle_array(
    value: Option<&Value>,
    unsupported: &mut Vec<UnsupportedField>,
) -> Result<Vec<SourceCycle>, Error> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let rows = value.as_array().ok_or(Error::InvalidJson)?;
    let mut out = Vec::new();
    for row in rows {
        let object = row.as_object().ok_or(Error::InvalidJson)?;
        let source_id = optional_string(object, "id")?;
        report_unknown(object, CYCLE_FIELDS, source_id.as_deref(), unsupported);
        out.push(SourceCycle {
            id: required_string(object, "id")?,
            team_id: required_string(object, "team_id")?,
            name: required_string(object, "name")?,
        });
    }
    Ok(out)
}

fn report_unknown(
    object: &Map<String, Value>,
    allowed: &[&str],
    source_id: Option<&str>,
    unsupported: &mut Vec<UnsupportedField>,
) {
    for key in object.keys() {
        if allowed.contains(&key.as_str()) {
            continue;
        }
        unsupported.push(UnsupportedField {
            source_id: source_id.map(str::to_string),
            field: key.clone(),
        });
    }
}

fn required_string(object: &Map<String, Value>, key: &str) -> Result<String, Error> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or(Error::InvalidJson)
}

fn optional_string(object: &Map<String, Value>, key: &str) -> Result<Option<String>, Error> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(Error::InvalidJson),
    }
}

fn optional_i64(object: &Map<String, Value>, key: &str) -> Result<Option<i64>, Error> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(value)) => value.as_i64().ok_or(Error::InvalidJson).map(Some),
        Some(_) => Err(Error::InvalidJson),
    }
}

fn optional_bool(object: &Map<String, Value>, key: &str) -> Result<Option<bool>, Error> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(Error::InvalidJson),
    }
}

fn string_array(object: &Map<String, Value>, key: &str) -> Result<Vec<String>, Error> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(rows)) => rows
            .iter()
            .map(|row| row.as_str().map(str::to_string).ok_or(Error::InvalidJson))
            .collect(),
        Some(_) => Err(Error::InvalidJson),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ParsedIssue {
    source_id: String,
    original_key: String,
    team_source_id: String,
    team_key: String,
    state: MappedState,
    estimate: Option<i64>,
    label_source_ids: BTreeSet<String>,
    cycle_source_id: Option<String>,
    milestone_source_id: Option<String>,
    parent_source_id: Option<String>,
    assignee_source_id: Option<String>,
    project_source_id: Option<String>,
    archived: bool,
    projected: bool,
    relations: BTreeSet<MappedRelation>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ParsedLabel {
    source_id: String,
    name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ParsedCycle {
    source_id: String,
    team_source_id: String,
    name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ParsedMilestone {
    source_id: String,
    name: String,
}

struct ParsedObservation {
    issues: Vec<ParsedIssue>,
    labels: Vec<ParsedLabel>,
    cycles: Vec<ParsedCycle>,
    milestones: Vec<ParsedMilestone>,
    unsupported: Vec<UnsupportedField>,
}

impl ParsedObservation {
    fn parse(observation: &Observation, unsupported: Vec<UnsupportedField>) -> Result<Self, Error> {
        let mut labels = BTreeMap::new();
        for label in &observation.labels {
            let source_id = canonical_id(&label.id)?;
            let parsed = ParsedLabel {
                source_id: source_id.clone(),
                name: label.name.clone(),
            };
            match labels.get(&source_id) {
                Some(existing) if existing != &parsed => return Err(Error::Conflict),
                Some(_) => {}
                None => {
                    labels.insert(source_id, parsed);
                }
            }
        }
        let mut cycles = BTreeMap::new();
        for cycle in &observation.cycles {
            let source_id = canonical_id(&cycle.id)?;
            let parsed = ParsedCycle {
                source_id: source_id.clone(),
                team_source_id: canonical_id(&cycle.team_id)?,
                name: cycle.name.clone(),
            };
            match cycles.get(&source_id) {
                Some(existing) if existing != &parsed => return Err(Error::Conflict),
                Some(_) => {}
                None => {
                    cycles.insert(source_id, parsed);
                }
            }
        }
        let mut milestones = BTreeMap::new();
        for milestone in &observation.milestones {
            let source_id = canonical_id(&milestone.id)?;
            let parsed = ParsedMilestone {
                source_id: source_id.clone(),
                name: milestone.name.clone(),
            };
            match milestones.get(&source_id) {
                Some(existing) if existing != &parsed => return Err(Error::Conflict),
                Some(_) => {}
                None => {
                    milestones.insert(source_id, parsed);
                }
            }
        }
        let mut issues = BTreeMap::new();
        let mut keys = BTreeMap::new();
        for issue in &observation.issues {
            let parsed = parse_issue_row(issue)?;
            match issues.get(&parsed.source_id) {
                Some(existing) if existing != &parsed => return Err(Error::Conflict),
                Some(_) => {}
                None => {
                    if let Some(existing_id) = keys.get(&parsed.original_key)
                        && existing_id != &parsed.source_id
                    {
                        return Err(Error::Conflict);
                    }
                    keys.insert(parsed.original_key.clone(), parsed.source_id.clone());
                    issues.insert(parsed.source_id.clone(), parsed);
                }
            }
        }
        Ok(Self {
            issues: issues.into_values().collect(),
            labels: labels.into_values().collect(),
            cycles: cycles.into_values().collect(),
            milestones: milestones.into_values().collect(),
            unsupported,
        })
    }
}

fn parse_issue_row(issue: &SourceIssue) -> Result<ParsedIssue, Error> {
    let source_id = canonical_id(&issue.id)?;
    let team_source_id = canonical_id(&issue.team_id)?;
    let original_key = parse_original_key(&issue.identifier, &issue.team_key)?;
    let mut label_source_ids = BTreeSet::new();
    for label in &issue.label_ids {
        label_source_ids.insert(canonical_id(label)?);
    }
    let mut relations = BTreeSet::new();
    for relation in &issue.relations {
        relations.insert(MappedRelation {
            kind: relation.kind,
            target_source_id: canonical_id(&relation.target_id)?,
        });
    }
    Ok(ParsedIssue {
        source_id,
        original_key,
        team_source_id,
        team_key: issue.team_key.clone(),
        state: MappedState {
            source_id: canonical_id(&issue.state.id)?,
            name: issue.state.name.clone(),
            kind: issue.state.kind.clone(),
        },
        estimate: issue.estimate,
        label_source_ids,
        cycle_source_id: optional_canonical(&issue.cycle_id)?,
        milestone_source_id: optional_canonical(&issue.milestone_id)?,
        parent_source_id: optional_canonical(&issue.parent_id)?,
        assignee_source_id: optional_canonical(&issue.assignee_id)?,
        project_source_id: optional_canonical(&issue.project_id)?,
        archived: issue.archived,
        projected: issue.projected,
        relations,
    })
}

fn optional_canonical(value: &Option<String>) -> Result<Option<String>, Error> {
    match value {
        Some(id) => Ok(Some(canonical_id(id)?)),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests;
