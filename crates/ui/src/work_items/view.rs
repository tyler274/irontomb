use super::model::{Activity, Attachment, Conflict, Detail, Draft};
use super::session::Session;
use irontomb_core::operations::Id;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;

#[component]
pub fn DetailPanel(
    detail: Detail,
    error: Option<String>,
    on_draft: Callback<(String, String)>,
    on_save: Callback<(String, String)>,
    on_attach: Callback<Attachment>,
) -> impl IntoView {
    let title = RwSignal::new(
        detail
            .draft
            .as_ref()
            .map(|draft| draft.title.clone())
            .unwrap_or_else(|| detail.item.title.clone()),
    );
    let description = RwSignal::new(
        detail
            .draft
            .as_ref()
            .map(|draft| draft.description.clone())
            .unwrap_or_else(|| detail.item.description.clone()),
    );
    let recovered = detail.draft.clone();
    let recovered_notice = recovered.clone();
    let conflict = detail.conflict.clone();
    let conflict_alert = conflict.clone();
    let attachments = detail.item.attachments.clone();
    let activity = detail.item.activity.clone();
    view! {
        <section class="work-item-detail" aria-label="Work item detail">
            <Show when=move || recovered.is_some()>
                <p role="status">{draft_notice(recovered_notice.clone())}</p>
            </Show>
            <Show when=move || conflict.is_some()>
                <p role="alert">{conflict_notice(conflict_alert.clone())}</p>
            </Show>
            <form on:submit=move |event: SubmitEvent| {
                event.prevent_default();
                on_save.run((title.get(), description.get()));
            }>
                <input
                    aria-label="Title"
                    prop:value=move || title.get()
                    on:input=move |event| {
                        title.set(event_target_value(&event));
                        on_draft.run((title.get(), description.get()));
                    }
                />
                <textarea
                    aria-label="Description"
                    prop:value=move || description.get()
                    on:input=move |event| {
                        description.set(event_target_value(&event));
                        on_draft.run((title.get(), description.get()));
                    }
                />
                <button type="submit">"Save"</button>
            </form>
            <ul aria-label="Attachments">
                {attachments.into_iter().map(|attachment| {
                    view! { <li data-digest=attachment.digest.clone()>{attachment.name.clone()}</li> }
                }).collect_view()}
            </ul>
            <button type="button" on:click={
                let attachment = detail.item.attachments.first().cloned();
                move |_| {
                    if let Some(attachment) = attachment.clone() {
                        on_attach.run(attachment);
                    }
                }
            }>"Keep attachment"</button>
            <ol aria-label="Activity">
                {activity.into_iter().map(activity_row).collect_view()}
            </ol>
            <p role="alert">{error.clone().unwrap_or_default()}</p>
        </section>
    }
}

#[component]
pub fn BulkBar(
    selected: Vec<u64>,
    error: Option<String>,
    on_move: Callback<Id>,
    target: Id,
) -> impl IntoView {
    view! {
        <section class="work-item-bulk" aria-label="Bulk actions">
            <p>{format!("{} selected", selected.len())}</p>
            <button type="button" on:click=move |_| on_move.run(target)>"Move selected"</button>
            <p role="alert">{error.clone().unwrap_or_default()}</p>
        </section>
    }
}

#[component]
pub fn WorkItemApp(session: Session) -> impl IntoView {
    let session = RwSignal::new(session);
    let detail = Memo::new(move |_| session.with(|session| session.detail()));
    let error = Memo::new(move |_| session.with(|session| session.error().map(str::to_string)));
    let selected = Memo::new(move |_| {
        session.with(|session| {
            session
                .selected()
                .iter()
                .map(|id| id.get())
                .collect::<Vec<_>>()
        })
    });
    let on_draft = Callback::new(move |(title, description): (String, String)| {
        session.update(|session| {
            let item = session.detail().map(|detail| {
                irontomb_core::operations::Id::new(detail.item.id).expect("item ids are nonzero")
            });
            let _ = session.save_draft(item, &title, &description, true);
        });
    });
    let on_save = Callback::new(move |(title, description): (String, String)| {
        session.update(|session| {
            if let Some(detail) = session.detail() {
                let item = irontomb_core::operations::Id::new(detail.item.id)
                    .expect("item ids are nonzero");
                let _ = session.save_draft(Some(item), &title, &description, false);
                let _ = session.commit_draft(item);
            }
        });
    });
    let on_attach = Callback::new(move |attachment: Attachment| {
        session.update(|session| {
            if let Some(detail) = session.detail() {
                let item = irontomb_core::operations::Id::new(detail.item.id)
                    .expect("item ids are nonzero");
                let _ = session.attach(item, attachment);
            }
        });
    });
    let on_move = Callback::new(move |state: Id| {
        session.update(|session| {
            let _ = session.bulk_move(state);
        });
    });
    view! {
        <div>
            <Show when=move || detail.get().is_some()>
                <DetailPanel
                    detail=detail.get().expect("detail")
                    error=error.get()
                    on_draft=on_draft
                    on_save=on_save
                    on_attach=on_attach
                />
            </Show>
            <BulkBar
                selected=selected.get()
                error=error.get()
                on_move=on_move
                target=irontomb_core::operations::Id::new(12).expect("column id")
            />
        </div>
    }
}

fn draft_notice(draft: Option<Draft>) -> String {
    match draft {
        Some(draft) if draft.interrupted => "Recovered an interrupted draft.".into(),
        Some(_) => "Recovered a saved draft.".into(),
        None => String::new(),
    }
}

fn conflict_notice(conflict: Option<Conflict>) -> String {
    match conflict {
        Some(conflict) => format!(
            "Conflict on item {}: local {:?} vs remote {:?}.",
            conflict.item, conflict.local_title, conflict.remote_title
        ),
        None => String::new(),
    }
}

fn activity_row(event: Activity) -> impl IntoView {
    view! {
        <li data-sequence=event.sequence.to_string()>
            {format!("{:?} {}", event.kind, event.detail)}
        </li>
    }
}
