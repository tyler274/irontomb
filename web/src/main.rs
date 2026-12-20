use irontomb_backup::{Archive, apply_board};
use irontomb_core::operations::{Action, Command, Id, Workspace};
use irontomb_core::{Board, Issue, Status};
use irontomb_ui::board::{
    BoardView, Column, KanbanView, Key, ListView, MemoryAdapter, Session, ViewKind, reload_offline,
};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::Value;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_namespace = irontomb)]
    async fn load() -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_namespace = irontomb)]
    async fn save(json: &str, expected: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = irontomb)]
    fn backup(json: &str);
    #[wasm_bindgen(catch, js_namespace = irontomb)]
    async fn restore() -> Result<JsValue, JsValue>;
}

fn main() {
    leptos::mount::mount_to_body(App);
}

fn id(value: u64) -> Id {
    Id::new(value).expect("nonzero id")
}

fn message(error: JsValue) -> String {
    error.as_string().unwrap_or_else(|| format!("{error:?}"))
}

fn forbidden(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.iter().any(|(key, child)| {
            matches!(
                key.to_ascii_lowercase().as_str(),
                "token" | "api_key" | "secret" | "password" | "authorization"
            ) || forbidden(child)
        }),
        Value::Array(items) => items.iter().any(forbidden),
        _ => false,
    }
}

fn connector(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            let keys: Vec<_> = map.keys().map(String::as_str).collect();
            (keys.contains(&"entities") && keys.contains(&"ids"))
                || (keys.contains(&"pages") && keys.contains(&"sha256"))
                || (keys.contains(&"kind") && keys.contains(&"page") && keys.contains(&"owner"))
                || map.values().any(connector)
        }
        Value::Array(items) => items.iter().any(connector),
        _ => false,
    }
}

fn reject_artifact(text: &str) -> Result<Value, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if forbidden(&value) {
        return Err("Credential-bearing artifact rejected.".into());
    }
    if connector(&value) {
        return Err("Connector snapshot rejected.".into());
    }
    Ok(value)
}

fn columns() -> Vec<Column> {
    vec![
        Column {
            id: id(1),
            label: "To do".into(),
        },
        Column {
            id: id(2),
            label: "In progress".into(),
        },
        Column {
            id: id(3),
            label: "Done".into(),
        },
    ]
}

fn state_for(status: Status) -> Id {
    match status {
        Status::Todo => id(1),
        Status::InProgress => id(2),
        Status::Done => id(3),
    }
}

fn empty_session() -> Result<Session<MemoryAdapter>, String> {
    let owner = id(1);
    let project = id(1);
    let mut workspace = Workspace::new(id(1), owner);
    workspace
        .apply(
            owner,
            Command {
                workspace: id(1),
                operation: id(1),
                expected_revision: 0,
                action: Action::CreateProject {
                    project,
                    states: columns().into_iter().map(|column| column.id).collect(),
                },
            },
        )
        .map_err(|error| format!("{error:?}"))?;
    Session::open(
        MemoryAdapter::new(id(1), workspace),
        id(1),
        owner,
        owner,
        owner,
        project,
        columns(),
    )
}

fn session_from_board(board: &Board) -> Result<Session<MemoryAdapter>, String> {
    let owner = id(1);
    let project = id(1);
    let mut workspace = Workspace::new(id(1), owner);
    let mut operation = 1u64;
    let mut apply = |action: Action| -> Result<(), String> {
        workspace
            .apply(
                owner,
                Command {
                    workspace: id(1),
                    operation: id(operation),
                    expected_revision: workspace.revision(),
                    action,
                },
            )
            .map_err(|error| format!("{error:?}"))?;
        operation += 1;
        Ok(())
    };
    apply(Action::CreateProject {
        project,
        states: columns().into_iter().map(|column| column.id).collect(),
    })?;
    for issue in &board.issues {
        apply(Action::Create {
            project,
            item: id(issue.id),
            title: issue.title.clone(),
            state: state_for(issue.status),
            rank: issue.id as i64,
        })?;
        if !issue.description.is_empty() {
            apply(Action::Edit {
                project,
                item: id(issue.id),
                title: issue.title.clone(),
                description: issue.description.clone(),
            })?;
        }
        for body in &issue.comments {
            apply(Action::Comment {
                project,
                item: id(issue.id),
                body: body.clone(),
            })?;
        }
    }
    Session::open(
        MemoryAdapter::new(id(1), workspace),
        id(1),
        owner,
        owner,
        owner,
        project,
        columns(),
    )
}

fn board_from_session(
    session: &Session<MemoryAdapter>,
    archive: &Archive,
) -> Result<Board, String> {
    let mut board = Board::default();
    for card in &session.view().cards {
        let comments = archive
            .payload
            .items
            .iter()
            .find(|item| item.id == card.id)
            .map(|item| {
                item.comments
                    .iter()
                    .map(|comment| comment.body.clone())
                    .collect()
            })
            .unwrap_or_default();
        board.issues.push(Issue {
            id: card.id.get(),
            title: card.title.clone(),
            description: card.description.clone(),
            status: match card.state.get() {
                1 => Status::Todo,
                2 => Status::InProgress,
                _ => Status::Done,
            },
            comments,
        });
    }
    board.to_json()?;
    Ok(board)
}

fn archive_from_text(text: &str) -> Result<Archive, String> {
    reject_artifact(text)?;
    if let Ok(archive) = Archive::from_json(text) {
        return Ok(archive);
    }
    let session = reload_offline(text)?;
    Archive::from_board(&board_from_session(
        &session,
        &Archive::from_board(&Board::default())?,
    )?)
}

fn merge_archive(session: &Session<MemoryAdapter>, archive: &Archive) -> Result<Archive, String> {
    let board = board_from_session(session, archive)?;
    let mut next = archive.clone();
    apply_board(&mut next.payload, &board)?;
    Archive::from_payload(next.payload)
}

fn persist_archive(session: &Session<MemoryAdapter>, archive: &Archive) -> Result<String, String> {
    merge_archive(session, archive)?.to_json()
}

fn open_stored(raw: &str) -> Result<(Session<MemoryAdapter>, Archive), String> {
    if raw.is_empty() {
        let archive = Archive::from_board(&Board::default())?;
        Ok((empty_session()?, archive))
    } else {
        let archive = archive_from_text(raw)?;
        Ok((session_from_board(&archive.to_board()?)?, archive))
    }
}

fn nested_issue() -> Option<u64> {
    let path = web_sys::window()?.location().pathname().ok()?;
    let marker = "/issues/IT-";
    let rest = path.split(marker).nth(1)?;
    rest.split('/').next()?.parse().ok()
}

struct OpenBoard {
    session: Session<MemoryAdapter>,
    archive: Archive,
}

#[component]
fn App() -> impl IntoView {
    let board = RwSignal::new(None::<OpenBoard>);
    let saved = RwSignal::new(String::new());
    let error = RwSignal::new(String::new());
    let kind = RwSignal::new(ViewKind::Kanban);
    let editing = RwSignal::new(None::<(Id, String, String)>);
    let focus = nested_issue();

    spawn_local(async move {
        match load().await.map_err(message).and_then(|value| {
            let raw = value.as_string().ok_or("Unexpected storage response")?;
            Ok(raw)
        }) {
            Ok(raw) => match open_stored(&raw) {
                Ok((session, archive)) => {
                    if raw.is_empty() {
                        match persist_archive(&session, &archive) {
                            Ok(json) => match save(&json, "").await {
                                Ok(_) => saved.set(json),
                                Err(err) => error.set(format!("Not saved. {}", message(err))),
                            },
                            Err(err) => error.set(err),
                        }
                    } else {
                        saved.set(raw);
                    }
                    board.set(Some(OpenBoard { session, archive }));
                }
                Err(err) => error.set(format!("Could not open this board. {err}")),
            },
            Err(err) => error.set(format!("Could not open this board. {err}")),
        }
    });

    let persist = move || {
        let json = board.with_untracked(|current| {
            current
                .as_ref()
                .ok_or_else(|| "Board is not open.".to_string())
                .and_then(|opened| persist_archive(&opened.session, &opened.archive))
        });
        let json = match json {
            Ok(json) => json,
            Err(err) => {
                error.set(err);
                return;
            }
        };
        board.update(|current| {
            if let Some(opened) = current
                && let Ok(archive) = Archive::from_json(&json)
            {
                opened.archive = archive;
            }
        });
        let expected = saved.get_untracked();
        spawn_local(async move {
            match save(&json, &expected).await {
                Ok(_) => saved.set(json),
                Err(err) => error.set(format!("Not saved. {}", message(err))),
            }
        });
    };

    let view = Memo::new(move |_| {
        board.with(|current| {
            current
                .as_ref()
                .map(|opened| opened.session.view().clone())
                .unwrap_or(BoardView {
                    columns: columns(),
                    cards: Vec::new(),
                })
        })
    });
    let comments = Memo::new(move |_| {
        let Some(issue) = focus else {
            return Vec::new();
        };
        board.with(|current| {
            current
                .as_ref()
                .and_then(|opened| {
                    opened
                        .archive
                        .payload
                        .items
                        .iter()
                        .find(|item| item.id.get() == issue)
                })
                .map(|item| {
                    item.comments
                        .iter()
                        .map(|comment| comment.body.clone())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        })
    });
    let board_error = Memo::new(move |_| {
        let current = error.get();
        if !current.is_empty() {
            Some(current)
        } else {
            board.with(|opened| {
                opened
                    .as_ref()
                    .and_then(|item| item.session.error().map(str::to_string))
            })
        }
    });
    let on_key = Callback::new(move |key: Key| {
        board.update(|current| {
            if let Some(opened) = current {
                let _ = opened.session.key(key);
            }
        });
        persist();
    });
    let on_edit = Callback::new(move |(item, title, description): (Id, String, String)| {
        editing.set(Some((item, title, description)));
    });
    let on_create = Callback::new(move |(state, title): (Id, String)| {
        let mut failure = None;
        board.update(|current| {
            if let Some(opened) = current
                && let Err(err) = opened.session.create(&title, state)
            {
                failure = Some(err);
            }
        });
        if let Some(err) = failure {
            error.set(err);
        } else {
            persist();
        }
    });
    let save_edit = move |event: SubmitEvent| {
        event.prevent_default();
        if let Some((item, title, description)) = editing.get() {
            let mut failure = None;
            board.update(|current| {
                if let Some(opened) = current
                    && let Err(err) = opened.session.edit(item, &title, &description)
                {
                    failure = Some(err);
                }
            });
            if let Some(err) = failure {
                error.set(err);
            } else {
                persist();
            }
            editing.set(None);
        }
    };

    view! {
        <header>
            <strong>"Irontomb"</strong>
            <button type="button" on:click=move |_| {
                board.with_untracked(|current| {
                    if let Some(opened) = current {
                        match persist_archive(&opened.session, &opened.archive) {
                            Ok(json) => backup(&json),
                            Err(err) => error.set(err),
                        }
                    }
                });
            }>"Back up"</button>
            <button type="button" on:click=move |_| {
                spawn_local(async move {
                    let raw = match restore().await {
                        Ok(file) => match file.as_string() {
                            Some(text) => text,
                            None => return,
                        },
                        Err(err) => return error.set(message(err)),
                    };
                    match open_stored(&raw) {
                        Ok((session, archive)) => {
                            board.set(Some(OpenBoard { session, archive }));
                            persist();
                        }
                        Err(err) => error.set(format!("Invalid backup. {err}")),
                    }
                });
            }>"Restore"</button>
        </header>
        <main>
            <p>{move || focus.map(|issue| format!("IT-{issue}")).unwrap_or_default()}</p>
            <ul>
                {move || comments.get().into_iter().map(|body| view! { <li>{body}</li> }).collect_view()}
            </ul>
            <nav aria-label="Work items">
                {move || {
                    view.get()
                        .cards
                        .into_iter()
                        .map(|card| {
                            let id = card.id.get();
                            view! { <a href=format!("issues/IT-{id}")>{format!("IT-{id}")}</a> }
                        })
                        .collect_view()
                }}
            </nav>
            <button type="button" on:click=move |_| kind.set(ViewKind::List)>"List"</button>
            <button type="button" on:click=move |_| kind.set(ViewKind::Kanban)>"Board"</button>
            <Show when=move || editing.get().is_some()>
                <form on:submit=save_edit>
                    <input
                        aria-label="Title"
                        prop:value=move || editing.get().map(|(_, title, _)| title).unwrap_or_default()
                        on:input=move |event| {
                            editing.update(|current| {
                                if let Some((_, title, _)) = current {
                                    *title = event_target_value(&event);
                                }
                            });
                        }
                    />
                    <input
                        aria-label="Description"
                        prop:value=move || editing.get().map(|(_, _, description)| description).unwrap_or_default()
                        on:input=move |event| {
                            editing.update(|current| {
                                if let Some((_, _, description)) = current {
                                    *description = event_target_value(&event);
                                }
                            });
                        }
                    />
                    <button type="submit">"Save"</button>
                </form>
            </Show>
            <Show
                when=move || kind.get() == ViewKind::List
                fallback=move || view! {
                    <KanbanView
                        view=view.get()
                        error=board_error.get()
                        on_key=on_key
                        on_edit=on_edit
                        on_create=on_create
                    />
                }
            >
                <ListView
                    view=view.get()
                    error=board_error.get()
                    on_key=on_key
                    on_edit=on_edit
                    on_create=on_create
                />
            </Show>
        </main>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_legacy_board_and_desktop_archive() {
        let mut source = Board::default();
        let issue = source.create("Alpha").unwrap();
        source.comment(issue, "note").unwrap();
        let legacy = source.to_json().unwrap();
        let (from_legacy, archive) = open_stored(&legacy).unwrap();
        assert_eq!(from_legacy.view().cards[0].title, "Alpha");
        let exported = persist_archive(&from_legacy, &archive).unwrap();
        let round_trip = Archive::from_json(&exported).unwrap().to_board().unwrap();
        assert_eq!(round_trip.issues[0].comments, vec!["note".to_string()]);

        let desktop = Archive::from_board(&source).unwrap().to_json().unwrap();
        let (from_archive, restored) = open_stored(&desktop).unwrap();
        let exported = persist_archive(&from_archive, &restored).unwrap();
        let round_trip = Archive::from_json(&exported).unwrap().to_board().unwrap();
        assert_eq!(round_trip.issues[0].title, "Alpha");
        assert_eq!(round_trip.issues[0].comments, vec!["note".to_string()]);
    }

    #[test]
    fn rejects_credentials_and_connector_snapshots() {
        let secret = r#"{"version":1,"issues":[],"token":"synthetic"}"#;
        match open_stored(secret) {
            Err(err) => assert!(err.contains("Credential")),
            Ok(_) => panic!("expected credential rejection"),
        }
        let snapshot = r#"{"entities":[],"ids":[]}"#;
        match open_stored(snapshot) {
            Err(err) => assert!(err.contains("Connector")),
            Ok(_) => panic!("expected connector snapshot rejection"),
        }
    }

    #[test]
    fn offline_reload_keeps_created_items() {
        let (mut session, archive) = open_stored("").unwrap();
        session.create("Offline card", id(1)).unwrap();
        let stored = persist_archive(&session, &archive).unwrap();
        let (reopened, restored) = open_stored(&stored).unwrap();
        assert_eq!(reopened.view().cards[0].title, "Offline card");
        let exported = persist_archive(&reopened, &restored).unwrap();
        assert_eq!(
            Archive::from_json(&exported)
                .unwrap()
                .to_board()
                .unwrap()
                .issues[0]
                .title,
            "Offline card"
        );
    }
}
