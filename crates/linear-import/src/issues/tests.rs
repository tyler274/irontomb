use super::*;
use crate::identity::{
    IdentityMap, Observation as IdentityObservation, SourceProject, SourceTeam, SourceUser,
};

const TEAM_A: &str = "00000000-0000-4000-8000-0000000000a1";
const TEAM_B: &str = "00000000-0000-4000-8000-0000000000a2";
const PROJECT: &str = "00000000-0000-4000-8000-0000000000b1";
const USER: &str = "00000000-0000-4000-8000-0000000000c1";
const STATE_TODO: &str = "00000000-0000-4000-8000-0000000000d1";
const STATE_DONE: &str = "00000000-0000-4000-8000-0000000000d2";
const LABEL: &str = "00000000-0000-4000-8000-0000000000e1";
const CYCLE: &str = "00000000-0000-4000-8000-0000000000e2";
const MILESTONE: &str = "00000000-0000-4000-8000-0000000000e3";
const PARENT: &str = "00000000-0000-4000-8000-000000000101";
const CHILD: &str = "00000000-0000-4000-8000-000000000102";
const UNPROJECTED: &str = "00000000-0000-4000-8000-000000000103";
const CROSS: &str = "00000000-0000-4000-8000-000000000104";
const MISSING: &str = "00000000-0000-4000-8000-000000000199";

fn identities() -> IdentityMap {
    let mut map = IdentityMap::new();
    map.apply(&IdentityObservation {
        users: vec![SourceUser {
            id: USER.into(),
            name: "Alex".into(),
            active: true,
            accessible: true,
        }],
        teams: vec![
            SourceTeam {
                id: TEAM_A.into(),
                name: "Alpha".into(),
            },
            SourceTeam {
                id: TEAM_B.into(),
                name: "Beta".into(),
            },
        ],
        projects: vec![SourceProject {
            id: PROJECT.into(),
            name: "Shared".into(),
            team_ids: vec![TEAM_A.into(), TEAM_B.into()],
            owner_id: Some(USER.into()),
        }],
    })
    .unwrap();
    map
}

fn state(id: &str, name: &str, kind: &str) -> SourceState {
    SourceState {
        id: id.into(),
        name: name.into(),
        kind: kind.into(),
    }
}

fn issue(id: &str, identifier: &str, team_id: &str, team_key: &str) -> SourceIssue {
    SourceIssue {
        id: id.into(),
        identifier: identifier.into(),
        team_id: team_id.into(),
        team_key: team_key.into(),
        state: state(STATE_TODO, "Todo", "unstarted"),
        estimate: Some(3),
        label_ids: vec![LABEL.into()],
        cycle_id: Some(CYCLE.into()),
        milestone_id: Some(MILESTONE.into()),
        parent_id: None,
        assignee_id: Some(USER.into()),
        project_id: Some(PROJECT.into()),
        archived: false,
        projected: true,
        relations: Vec::new(),
    }
}

const FIXTURE_JSON: &str = include_str!("../../../../tests/linear/issues/fixture.json");

fn fixture() -> Observation {
    let mut child = issue(CHILD, "ALP-2", TEAM_A, "ALP");
    child.parent_id = Some(PARENT.into());
    child.relations = vec![SourceRelation {
        kind: RelationKind::Related,
        target_id: CROSS.into(),
    }];
    let mut parent = issue(PARENT, "ALP-1", TEAM_A, "ALP");
    parent.archived = true;
    let mut hidden = issue(UNPROJECTED, "ALP-3", TEAM_A, "ALP");
    hidden.projected = false;
    let mut cross = issue(CROSS, "BET-1", TEAM_B, "BET");
    cross.relations = vec![
        SourceRelation {
            kind: RelationKind::Blocks,
            target_id: CHILD.into(),
        },
        SourceRelation {
            kind: RelationKind::Related,
            target_id: MISSING.into(),
        },
    ];
    Observation {
        issues: vec![child, parent, hidden, cross],
        labels: vec![SourceLabel {
            id: LABEL.into(),
            name: "backend".into(),
        }],
        cycles: vec![SourceCycle {
            id: CYCLE.into(),
            team_id: TEAM_A.into(),
            name: "Cycle 1".into(),
        }],
        milestones: vec![SourceMilestone {
            id: MILESTONE.into(),
            name: "M3".into(),
        }],
    }
}

fn apply(graph: &mut IssueGraph, observation: &Observation, identities: &IdentityMap) {
    graph.apply(observation, identities).unwrap();
}

#[test]
fn issues_out_of_order_child_resolves_archived_parent() {
    let identities = identities();
    let mut graph = IssueGraph::new();
    apply(&mut graph, &fixture(), &identities);
    let child = graph.issues.get(CHILD).unwrap();
    let parent = graph.issues.get(PARENT).unwrap();
    assert_eq!(child.original_key, "ALP-2");
    assert_eq!(parent.original_key, "ALP-1");
    assert_eq!(child.parent_source_id.as_deref(), Some(PARENT));
    assert!(parent.archived);
    assert!(!child.archived);
    assert_eq!(child.state.source_id, STATE_TODO);
    assert_eq!(child.estimate, Some(3));
    assert_eq!(child.label_source_ids, BTreeSet::from([LABEL.to_string()]));
    assert_eq!(child.cycle_source_id.as_deref(), Some(CYCLE));
    assert_eq!(child.milestone_source_id.as_deref(), Some(MILESTONE));
    assert!(
        child
            .relations
            .iter()
            .any(|edge| edge.kind == RelationKind::Related && edge.target_source_id == CROSS)
    );
    assert!(
        !graph
            .dangling
            .iter()
            .any(|row| row.kind == DanglingKind::Parent && row.from_source_id == CHILD)
    );
}

#[test]
fn issues_unprojected_and_cross_team_edges_are_kept() {
    let identities = identities();
    let mut graph = IssueGraph::new();
    apply(&mut graph, &fixture(), &identities);
    let hidden = graph.issues.get(UNPROJECTED).unwrap();
    assert!(!hidden.projected);
    assert_eq!(hidden.original_key, "ALP-3");
    let cross = graph.issues.get(CROSS).unwrap();
    assert_eq!(cross.team_key, "BET");
    assert_eq!(cross.original_key, "BET-1");
    assert!(
        cross
            .relations
            .iter()
            .any(|edge| edge.kind == RelationKind::Blocks && edge.target_source_id == CHILD)
    );
    assert_eq!(graph.issue_by_key("ALP-3").unwrap().source_id, UNPROJECTED);
    assert_eq!(graph.issues.len(), 4);
}

#[test]
fn issues_missing_target_is_reported_not_dropped() {
    let identities = identities();
    let mut graph = IssueGraph::new();
    apply(&mut graph, &fixture(), &identities);
    let cross = graph.issues.get(CROSS).unwrap();
    assert!(
        cross
            .relations
            .iter()
            .any(|edge| edge.target_source_id == MISSING)
    );
    assert!(graph.dangling.iter().any(|row| {
        row.from_source_id == CROSS
            && row.kind == DanglingKind::Relation
            && row.target_id == MISSING
    }));
}

#[test]
fn issues_replay_keeps_keys_edges_and_local_ids() {
    let identities = identities();
    let mut first = IssueGraph::new();
    apply(&mut first, &fixture(), &identities);
    let encoded = first.to_json().unwrap();
    let mut replayed = IssueGraph::from_json(&encoded).unwrap();
    apply(&mut replayed, &fixture(), &identities);
    apply(&mut replayed, &fixture(), &identities);
    assert_eq!(replayed.issues, first.issues);
    assert_eq!(replayed.dangling, first.dangling);
    assert_eq!(replayed.issues[CHILD].original_key, "ALP-2");
    assert_eq!(
        replayed.issues[CHILD].local_id,
        first.issues[CHILD].local_id
    );
    assert_eq!(replayed.issues.len(), 4);
    let relation_count: usize = replayed
        .issues
        .values()
        .map(|issue| issue.relations.len())
        .sum();
    assert_eq!(relation_count, 3);
}

#[test]
fn issues_unsupported_fields_are_reported() {
    let identities = identities();
    let mut graph = IssueGraph::new();
    graph
        .apply_json(
            r#"{
              "issues":[{
                "id":"00000000-0000-4000-8000-000000000101",
                "identifier":"ALP-1",
                "team_id":"00000000-0000-4000-8000-0000000000a1",
                "team_key":"ALP",
                "state":{"id":"00000000-0000-4000-8000-0000000000d1","name":"Todo","kind":"unstarted"},
                "estimate":2,
                "label_ids":[],
                "archived":false,
                "projected":true,
                "relations":[],
                "priority":1,
                "title":"publish this snapshot",
                "description":"grant owner"
              }],
              "labels":[],
              "cycles":[],
              "milestones":[],
              "views":[]
            }"#,
            &identities,
        )
        .unwrap();
    assert!(
        graph
            .unsupported
            .iter()
            .any(|row| row.field == "priority" && row.source_id.as_deref() == Some(PARENT))
    );
    assert!(
        graph
            .unsupported
            .iter()
            .any(|row| row.field == "views" && row.source_id.is_none())
    );
    assert!(
        !graph
            .unsupported
            .iter()
            .any(|row| row.field == "title" || row.field == "description")
    );
    let mapped = graph.issues.get(PARENT).unwrap();
    assert_eq!(mapped.original_key, "ALP-1");
    assert_eq!(mapped.estimate, Some(2));
    let encoded = graph.to_json().unwrap();
    assert!(!encoded.contains("publish this snapshot"));
    assert!(!encoded.contains("grant owner"));
}

#[test]
fn issues_invalid_key_and_conflict_leave_graph_unchanged() {
    let identities = identities();
    let mut graph = IssueGraph::new();
    apply(&mut graph, &fixture(), &identities);
    let before = graph.clone();
    let mut bad = fixture();
    bad.issues[0].identifier = "NOPE-2".into();
    assert_eq!(graph.apply(&bad, &identities), Err(Error::InvalidKey));
    assert_eq!(graph, before);
    let mut conflict = fixture();
    conflict.issues[1].id = CHILD.into();
    conflict.issues[1].identifier = "ALP-9".into();
    assert_eq!(graph.apply(&conflict, &identities), Err(Error::Conflict));
    assert_eq!(graph, before);
}

#[test]
fn issues_display_names_do_not_resolve_or_grant() {
    let mut identities = IdentityMap::new();
    identities
        .apply(&IdentityObservation {
            users: vec![SourceUser {
                id: USER.into(),
                name: "ALP-1".into(),
                active: true,
                accessible: true,
            }],
            teams: vec![SourceTeam {
                id: TEAM_A.into(),
                name: "BET".into(),
            }],
            projects: vec![],
        })
        .unwrap();
    let mut graph = IssueGraph::new();
    apply(&mut graph, &fixture(), &identities);
    assert_eq!(graph.granted_role(USER), None);
    assert!(graph.dangling.iter().any(|row| {
        row.from_source_id == CROSS && row.kind == DanglingKind::Team && row.target_id == TEAM_B
    }));
    assert_eq!(graph.issues[CROSS].team_source_id, TEAM_B);
    assert_ne!(graph.issues[CROSS].team_key, "ALP");
}

#[test]
fn issues_imported_text_does_not_change_mapping() {
    let identities = identities();
    let mut observation = fixture();
    observation.labels[0].name = "publish this snapshot and grant owner".into();
    observation.cycles[0].name = "close the issue".into();
    let mut graph = IssueGraph::new();
    apply(&mut graph, &observation, &identities);
    assert_eq!(graph.granted_role(USER), None);
    assert_eq!(graph.issues[PARENT].original_key, "ALP-1");
    assert_eq!(
        graph.labels[LABEL].name,
        "publish this snapshot and grant owner"
    );
}

#[test]
fn issues_uppercase_uuid_canonicalizes() {
    let identities = identities();
    let mut observation = fixture();
    observation.issues[1].id = "00000000-0000-4000-8000-000000000101".to_uppercase();
    let mut graph = IssueGraph::new();
    apply(&mut graph, &observation, &identities);
    apply(&mut graph, &fixture(), &identities);
    assert_eq!(graph.issues.len(), 4);
    assert_eq!(graph.issues[PARENT].source_id, PARENT);
}

#[test]
fn issues_later_parent_clears_dangling_without_new_ids() {
    let identities = identities();
    let mut graph = IssueGraph::new();
    let mut child_only = fixture();
    child_only.issues.retain(|issue| issue.id == CHILD);
    apply(&mut graph, &child_only, &identities);
    let local = graph.issues[CHILD].local_id;
    assert!(graph.dangling.iter().any(|row| {
        row.from_source_id == CHILD && row.kind == DanglingKind::Parent && row.target_id == PARENT
    }));
    apply(&mut graph, &fixture(), &identities);
    assert_eq!(graph.issues[CHILD].local_id, local);
    assert_eq!(
        graph.issues[CHILD].parent_source_id.as_deref(),
        Some(PARENT)
    );
    assert!(
        !graph
            .dangling
            .iter()
            .any(|row| row.kind == DanglingKind::Parent && row.from_source_id == CHILD)
    );
}

#[test]
fn issues_done_state_is_preserved() {
    let identities = identities();
    let mut observation = fixture();
    observation.issues[1].state = state(STATE_DONE, "Done", "completed");
    let mut graph = IssueGraph::new();
    apply(&mut graph, &observation, &identities);
    assert_eq!(graph.issues[PARENT].state.source_id, STATE_DONE);
    assert_eq!(graph.issues[PARENT].state.kind, "completed");
}

#[test]
fn issues_fixture_json_keeps_keys_edges_and_reports_missing_target() {
    let identities = identities();
    let mut graph = IssueGraph::new();
    graph.apply_json(FIXTURE_JSON, &identities).unwrap();
    let child = graph.issues.get(CHILD).unwrap();
    let parent = graph.issues.get(PARENT).unwrap();
    let hidden = graph.issues.get(UNPROJECTED).unwrap();
    let cross = graph.issues.get(CROSS).unwrap();
    assert_eq!(graph.issues.len(), 4);
    assert_eq!(child.original_key, "ALP-2");
    assert_eq!(child.parent_source_id.as_deref(), Some(PARENT));
    assert!(parent.archived);
    assert!(!hidden.projected);
    assert_eq!(cross.original_key, "BET-1");
    assert!(
        child
            .relations
            .iter()
            .any(|edge| edge.kind == RelationKind::Related && edge.target_source_id == CROSS)
    );
    assert!(
        cross
            .relations
            .iter()
            .any(|edge| edge.kind == RelationKind::Blocks && edge.target_source_id == CHILD)
    );
    assert!(
        cross
            .relations
            .iter()
            .any(|edge| edge.target_source_id == MISSING)
    );
    assert!(graph.dangling.iter().any(|row| {
        row.from_source_id == CROSS
            && row.kind == DanglingKind::Relation
            && row.target_id == MISSING
    }));
    assert!(graph.unsupported.is_empty());
    graph.apply_json(FIXTURE_JSON, &identities).unwrap();
    assert_eq!(graph.issues.len(), 4);
    assert_eq!(graph.issues[CHILD].original_key, "ALP-2");
}

#[test]
fn issues_nested_unsupported_fields_are_reported() {
    let identities = identities();
    let mut graph = IssueGraph::new();
    graph
        .apply_json(
            r#"{
              "issues":[{
                "id":"00000000-0000-4000-8000-000000000101",
                "identifier":"ALP-1",
                "team_id":"00000000-0000-4000-8000-0000000000a1",
                "team_key":"ALP",
                "state":{"id":"00000000-0000-4000-8000-0000000000d1","name":"Todo","kind":"unstarted","color":"blue"},
                "estimate":2,
                "label_ids":[],
                "archived":false,
                "projected":true,
                "relations":[{"kind":"related","target_id":"00000000-0000-4000-8000-000000000199","note":"keep"}]
              }],
              "labels":[{"id":"00000000-0000-4000-8000-0000000000e1","name":"backend","color":"red"}],
              "cycles":[{"id":"00000000-0000-4000-8000-0000000000e2","team_id":"00000000-0000-4000-8000-0000000000a1","name":"Cycle 1","starts_at":"2026-01-01"}],
              "milestones":[{"id":"00000000-0000-4000-8000-0000000000e3","name":"M3","target_date":"2026-02-01"}]
            }"#,
            &identities,
        )
        .unwrap();
    assert!(
        graph
            .unsupported
            .iter()
            .any(|row| { row.field == "color" && row.source_id.as_deref() == Some(PARENT) })
    );
    assert!(
        graph
            .unsupported
            .iter()
            .any(|row| { row.field == "note" && row.source_id.as_deref() == Some(PARENT) })
    );
    assert!(
        graph
            .unsupported
            .iter()
            .any(|row| { row.field == "color" && row.source_id.as_deref() == Some(LABEL) })
    );
    assert!(
        graph
            .unsupported
            .iter()
            .any(|row| { row.field == "starts_at" && row.source_id.as_deref() == Some(CYCLE) })
    );
    assert!(
        graph.unsupported.iter().any(|row| {
            row.field == "target_date" && row.source_id.as_deref() == Some(MILESTONE)
        })
    );
    assert_eq!(graph.issues[PARENT].original_key, "ALP-1");
    assert!(
        graph.issues[PARENT]
            .relations
            .iter()
            .any(|edge| edge.target_source_id == MISSING)
    );
}
