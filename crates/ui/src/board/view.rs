use super::model::{BoardView, Card, Key, ViewKind, project};
use super::session::Session;
use irontomb_core::operations::Id;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;

fn key_from(event: &leptos::ev::KeyboardEvent) -> Option<Key> {
    match event.key().as_str() {
        "ArrowUp" => Some(Key::ArrowUp),
        "ArrowDown" => Some(Key::ArrowDown),
        "ArrowLeft" => Some(Key::ArrowLeft),
        "ArrowRight" => Some(Key::ArrowRight),
        _ => None,
    }
}

fn card_body(card: Card, on_edit: Callback<(Id, String, String)>) -> impl IntoView {
    let id = card.id;
    let title = card.title.clone();
    let description = card.description.clone();
    let edit_title = title.clone();
    let edit_description = description.clone();
    view! {
        <span>{title}</span>
        <span class="description">{description}</span>
        <button
            type="button"
            on:click=move |_| on_edit.run((id, edit_title.clone(), edit_description.clone()))
        >
            "Edit"
        </button>
    }
}

#[component]
pub fn ListView(
    view: BoardView,
    error: Option<String>,
    on_key: Callback<Key>,
    on_edit: Callback<(Id, String, String)>,
    on_create: Callback<(Id, String)>,
) -> impl IntoView {
    let groups = project(&view, ViewKind::List);
    view! {
        <section class="board-list" aria-label="Work item list" tabindex="0"
            on:keydown=move |event| {
                if let Some(key) = key_from(&event) {
                    event.prevent_default();
                    on_key.run(key);
                }
            }>
            {groups.into_iter().map(|(column, cards)| {
                let state = column.id;
                let create_title = RwSignal::new(String::new());
                view! {
                    <section>
                        <h2>{column.label.clone()}</h2>
                        <ol>
                            {cards.into_iter().map(|card| {
                                let id = card.id.get().to_string();
                                view! {
                                    <li data-id=id>
                                        {card_body(card, on_edit)}
                                    </li>
                                }
                            }).collect_view()}
                        </ol>
                        <form on:submit=move |event: SubmitEvent| {
                            event.prevent_default();
                            on_create.run((state, create_title.get()));
                            create_title.set(String::new());
                        }>
                            <input
                                aria-label="New work item"
                                prop:value=move || create_title.get()
                                on:input=move |event| create_title.set(event_target_value(&event))
                            />
                            <button type="submit">"Create"</button>
                        </form>
                    </section>
                }
            }).collect_view()}
            <p role="alert">{error.clone().unwrap_or_default()}</p>
        </section>
    }
}

#[component]
pub fn KanbanView(
    view: BoardView,
    error: Option<String>,
    on_key: Callback<Key>,
    on_edit: Callback<(Id, String, String)>,
    on_create: Callback<(Id, String)>,
) -> impl IntoView {
    let groups = project(&view, ViewKind::Kanban);
    view! {
        <section class="board-kanban" aria-label="Work item board" tabindex="0"
            on:keydown=move |event| {
                if let Some(key) = key_from(&event) {
                    event.prevent_default();
                    on_key.run(key);
                }
            }>
            <div class="columns">
                {groups.into_iter().map(|(column, cards)| {
                    let state = column.id;
                    let create_title = RwSignal::new(String::new());
                    view! {
                        <section data-state=column.id.get().to_string()>
                            <h2>{column.label.clone()}</h2>
                            {cards.into_iter().map(|card| {
                                let id = card.id.get().to_string();
                                view! {
                                    <article data-id=id>
                                        {card_body(card, on_edit)}
                                    </article>
                                }
                            }).collect_view()}
                            <form on:submit=move |event: SubmitEvent| {
                                event.prevent_default();
                                on_create.run((state, create_title.get()));
                                create_title.set(String::new());
                            }>
                                <input
                                    aria-label="New work item"
                                    prop:value=move || create_title.get()
                                    on:input=move |event| create_title.set(event_target_value(&event))
                                />
                                <button type="submit">"Create"</button>
                            </form>
                        </section>
                    }
                }).collect_view()}
            </div>
            <p role="alert">{error.clone().unwrap_or_default()}</p>
        </section>
    }
}

#[component]
pub fn BoardApp<A>(session: Session<A>) -> impl IntoView
where
    A: super::adapter::Adapter + Send + Sync + 'static,
{
    let session = RwSignal::new(session);
    let kind = RwSignal::new(ViewKind::Kanban);
    let editing = RwSignal::new(None::<(Id, String, String)>);
    let view = Memo::new(move |_| session.with(|session| session.view().clone()));
    let error = Memo::new(move |_| session.with(|session| session.error().map(str::to_string)));
    let on_key = Callback::new(move |key: Key| {
        session.update(|session| {
            let _ = session.key(key);
        });
    });
    let on_edit = Callback::new(move |(id, title, description): (Id, String, String)| {
        editing.set(Some((id, title, description)));
    });
    let on_create = Callback::new(move |(state, title): (Id, String)| {
        session.update(|session| {
            let _ = session.create(&title, state);
        });
    });
    let save_edit = move |event: SubmitEvent| {
        event.prevent_default();
        if let Some((id, title, description)) = editing.get() {
            session.update(|session| {
                let _ = session.edit(id, &title, &description);
            });
            editing.set(None);
        }
    };
    view! {
        <div>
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
                        error=error.get()
                        on_key=on_key
                        on_edit=on_edit
                        on_create=on_create
                    />
                }
            >
                <ListView
                    view=view.get()
                    error=error.get()
                    on_key=on_key
                    on_edit=on_edit
                    on_create=on_create
                />
            </Show>
        </div>
    }
}
