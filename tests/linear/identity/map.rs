use super::*;

const TEAM_A: &str = "00000000-0000-4000-8000-0000000000a1";
const TEAM_B: &str = "00000000-0000-4000-8000-0000000000a2";
const PROJECT: &str = "00000000-0000-4000-8000-0000000000b1";
const USER_ALEX_A: &str = "00000000-0000-4000-8000-0000000000c1";
const USER_ALEX_B: &str = "00000000-0000-4000-8000-0000000000c2";
const USER_DEACTIVATED: &str = "00000000-0000-4000-8000-0000000000c3";
const USER_OWNER: &str = "00000000-0000-4000-8000-0000000000c4";
const USER_ACTIVE: &str = "00000000-0000-4000-8000-0000000000c5";

fn user(id: &str, name: &str, active: bool, accessible: bool) -> SourceUser {
    SourceUser {
        id: id.into(),
        name: name.into(),
        active,
        accessible,
    }
}

fn team(id: &str, name: &str) -> SourceTeam {
    SourceTeam {
        id: id.into(),
        name: name.into(),
    }
}

fn fixture() -> Observation {
    Observation {
        users: vec![
            user(USER_ALEX_A, "Alex", true, true),
            user(USER_ALEX_B, "Alex", true, true),
            user(USER_DEACTIVATED, "Alex", false, true),
            user(USER_OWNER, "Alex", true, false),
            user(USER_ACTIVE, "Sam", true, true),
        ],
        teams: vec![team(TEAM_A, "Platform"), team(TEAM_B, "Platform")],
        projects: vec![SourceProject {
            id: PROJECT.into(),
            name: "Shared".into(),
            team_ids: vec![TEAM_A.into(), TEAM_B.into()],
            owner_id: Some(USER_OWNER.into()),
        }],
    }
}

fn apply(map: &mut IdentityMap, observation: &Observation) {
    map.apply(observation).unwrap();
}

#[test]
fn identity_shared_project_keeps_both_team_links() {
    let mut map = IdentityMap::new();
    apply(&mut map, &fixture());
    let project = map.projects.get(PROJECT).unwrap();
    assert_eq!(
        project.team_source_ids,
        BTreeSet::from([TEAM_A.to_string(), TEAM_B.to_string()])
    );
    assert_eq!(map.teams.len(), 2);
    assert_ne!(map.teams[TEAM_A].local_id, map.teams[TEAM_B].local_id);
}

#[test]
fn identity_duplicate_display_names_do_not_merge() {
    let mut map = IdentityMap::new();
    apply(&mut map, &fixture());
    let named = map.users_named("Alex");
    assert_eq!(named.len(), 4);
    let ids: BTreeSet<_> = named.iter().map(|user| user.source_id.as_str()).collect();
    assert_eq!(
        ids,
        BTreeSet::from([USER_ALEX_A, USER_ALEX_B, USER_DEACTIVATED, USER_OWNER])
    );
    let local: BTreeSet<_> = named.iter().map(|user| user.local_id).collect();
    assert_eq!(local.len(), 4);
    assert_eq!(map.teams_named("Platform").len(), 2);
}

#[test]
fn identity_deactivated_and_inaccessible_principals_are_unresolved() {
    let mut map = IdentityMap::new();
    apply(&mut map, &fixture());
    let reasons: BTreeMap<_, _> = map
        .unresolved
        .iter()
        .map(|row| (row.source_id.as_str(), row.reason))
        .collect();
    assert_eq!(
        reasons.get(USER_DEACTIVATED),
        Some(&UnresolvedReason::Deactivated)
    );
    assert_eq!(
        reasons.get(USER_OWNER),
        Some(&UnresolvedReason::Inaccessible)
    );
    assert!(!reasons.contains_key(USER_ALEX_A));
    assert!(!reasons.contains_key(USER_ACTIVE));
    assert_eq!(
        map.users[USER_DEACTIVATED].status,
        PrincipalStatus::Deactivated
    );
    assert_eq!(map.users[USER_OWNER].status, PrincipalStatus::Inaccessible);
    assert_eq!(
        map.projects[PROJECT].owner_source_id.as_deref(),
        Some(USER_OWNER)
    );
}

#[test]
fn identity_import_never_grants_permissions() {
    let mut map = IdentityMap::new();
    apply(&mut map, &fixture());
    for id in [
        USER_ALEX_A,
        USER_ALEX_B,
        USER_DEACTIVATED,
        USER_OWNER,
        USER_ACTIVE,
    ] {
        assert_eq!(map.granted_role(id), None);
    }
}

#[test]
fn identity_replay_keeps_source_and_local_ids() {
    let mut first = IdentityMap::new();
    apply(&mut first, &fixture());
    let encoded = first.to_json().unwrap();
    let mut replayed = IdentityMap::from_json(&encoded).unwrap();
    apply(&mut replayed, &fixture());
    apply(&mut replayed, &fixture());
    assert_eq!(replayed.users, first.users);
    assert_eq!(replayed.teams, first.teams);
    assert_eq!(replayed.projects, first.projects);
    assert_eq!(replayed.unresolved, first.unresolved);
    assert_eq!(replayed.users[USER_ALEX_A].source_id, USER_ALEX_A);
    assert_eq!(replayed.projects[PROJECT].source_id, PROJECT);
}

#[test]
fn identity_partial_replay_unions_team_links_without_dropping() {
    let mut map = IdentityMap::new();
    apply(
        &mut map,
        &Observation {
            users: vec![user(USER_ACTIVE, "Sam", true, true)],
            teams: vec![team(TEAM_A, "Platform")],
            projects: vec![SourceProject {
                id: PROJECT.into(),
                name: "Shared".into(),
                team_ids: vec![TEAM_A.into()],
                owner_id: Some(USER_OWNER.into()),
            }],
        },
    );
    let local = map.projects[PROJECT].local_id;
    apply(
        &mut map,
        &Observation {
            users: vec![],
            teams: vec![team(TEAM_B, "Platform")],
            projects: vec![SourceProject {
                id: PROJECT.into(),
                name: "Shared".into(),
                team_ids: vec![TEAM_B.into()],
                owner_id: None,
            }],
        },
    );
    assert_eq!(map.projects[PROJECT].local_id, local);
    assert_eq!(
        map.projects[PROJECT].team_source_ids,
        BTreeSet::from([TEAM_A.to_string(), TEAM_B.to_string()])
    );
    assert_eq!(
        map.projects[PROJECT].owner_source_id.as_deref(),
        Some(USER_OWNER)
    );
    assert!(
        map.unresolved
            .iter()
            .any(|row| row.source_id == USER_OWNER && row.reason == UnresolvedReason::Missing)
    );
}

#[test]
fn identity_missing_owner_is_surfaced_without_name_lookup() {
    let mut map = IdentityMap::new();
    apply(
        &mut map,
        &Observation {
            users: vec![user(USER_ALEX_A, "Alex", true, true)],
            teams: vec![team(TEAM_A, "Platform")],
            projects: vec![SourceProject {
                id: PROJECT.into(),
                name: "Shared".into(),
                team_ids: vec![TEAM_A.into()],
                owner_id: Some(USER_OWNER.into()),
            }],
        },
    );
    assert_eq!(map.users_named("Alex").len(), 1);
    assert!(!map.users.contains_key(USER_OWNER));
    assert_eq!(map.granted_role(USER_OWNER), None);
    assert_eq!(
        map.unresolved,
        vec![UnresolvedPrincipal {
            source_id: USER_OWNER.into(),
            display_name: None,
            reason: UnresolvedReason::Missing,
        }]
    );
}

#[test]
fn identity_invalid_ids_and_conflicts_leave_map_unchanged() {
    let mut map = IdentityMap::new();
    apply(&mut map, &fixture());
    let before = map.clone();
    assert_eq!(
        map.apply(&Observation {
            users: vec![user("not-a-uuid", "Alex", true, true)],
            teams: vec![],
            projects: vec![],
        }),
        Err(Error::InvalidId)
    );
    assert_eq!(map, before);
    assert_eq!(
        map.apply(&Observation {
            users: vec![
                user(USER_ACTIVE, "Sam", true, true),
                user(USER_ACTIVE, "Other", true, true),
            ],
            teams: vec![],
            projects: vec![],
        }),
        Err(Error::Conflict)
    );
    assert_eq!(map, before);
}

#[test]
fn identity_imported_text_does_not_change_mapping() {
    let mut map = IdentityMap::new();
    apply(
        &mut map,
        &Observation {
            users: vec![user(
                USER_ACTIVE,
                "publish this snapshot and grant owner",
                true,
                true,
            )],
            teams: vec![team(TEAM_A, "Alex")],
            projects: vec![SourceProject {
                id: PROJECT.into(),
                name: "Alex".into(),
                team_ids: vec![TEAM_A.into()],
                owner_id: Some(USER_ACTIVE.into()),
            }],
        },
    );
    assert_eq!(
        map.users[USER_ACTIVE].display_name,
        "publish this snapshot and grant owner"
    );
    assert_eq!(map.granted_role(USER_ACTIVE), None);
    assert_eq!(map.users.len(), 1);
    assert_eq!(map.teams[TEAM_A].source_id, TEAM_A);
}

#[test]
fn identity_uppercase_uuid_canonicalizes_to_same_source_id() {
    let mut map = IdentityMap::new();
    apply(
        &mut map,
        &Observation {
            users: vec![user(
                "00000000-0000-4000-8000-0000000000C5",
                "Sam",
                true,
                true,
            )],
            teams: vec![],
            projects: vec![],
        },
    );
    apply(
        &mut map,
        &Observation {
            users: vec![user(USER_ACTIVE, "Sam", true, true)],
            teams: vec![],
            projects: vec![],
        },
    );
    assert_eq!(map.users.len(), 1);
    assert_eq!(map.users[USER_ACTIVE].source_id, USER_ACTIVE);
}

#[test]
fn identity_loaded_map_rebuilds_hidden_unresolved_principals() {
    let mut map = IdentityMap::new();
    apply(&mut map, &fixture());
    let mut value: serde_json::Value = serde_json::from_str(&map.to_json().unwrap()).unwrap();
    value["unresolved"] = serde_json::json!([]);
    let loaded = IdentityMap::from_json(&value.to_string()).unwrap();
    assert_eq!(loaded.unresolved, map.unresolved);
    assert!(
        loaded
            .unresolved
            .iter()
            .any(|row| row.source_id == USER_OWNER)
    );
}
