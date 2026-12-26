use irontomb_core::pr::{
    CiCheckRun, CiStatus, DiffHunk, DiffLine, DiffLineKind, InlineReviewComment, PrState,
    PullRequest, ReviewVerdict, UntrustedText, build_continuation_prompt, build_side_by_side_rows,
    evaluate_merge_gate,
};
use irontomb_core::{Board, Status};
use leptos::{prelude::*, task::spawn_local};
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
    #[wasm_bindgen(js_namespace = irontomb, js_name = confirmRestore)]
    fn confirm_restore() -> bool;
    #[wasm_bindgen(js_namespace = irontomb)]
    fn editor(open: bool);
}

fn main() {
    leptos::mount::mount_to_body(App);
}

#[derive(Clone, Copy)]
struct Workspace {
    board: RwSignal<Board>,
    saved: RwSignal<Option<String>>,
    busy: RwSignal<bool>,
    error: RwSignal<String>,
    active: RwSignal<Option<u64>>,
    title: RwSignal<String>,
    description: RwSignal<String>,
    comment: RwSignal<String>,
    status: RwSignal<Status>,
}

fn message(error: JsValue) -> String {
    error.as_string().unwrap_or_else(|| format!("{error:?}"))
}

impl Workspace {
    fn disabled(self) -> bool {
        self.busy.get() || self.saved.with(Option::is_none)
    }

    fn open(self, id: Option<u64>, status: Status) {
        if self.disabled() {
            return;
        }
        self.active.set(id);
        self.status.set(status);
        self.comment.set(String::new());
        self.error.set(String::new());
        self.board.with_untracked(|board| {
            let issue = board.issues.iter().find(|i| Some(i.id) == id);
            self.title
                .set(issue.map(|i| i.title.clone()).unwrap_or_default());
            self.description
                .set(issue.map(|i| i.description.clone()).unwrap_or_default());
        });
        editor(true);
    }

    fn commit(self, close: bool, change: impl FnOnce(&mut Board) -> Result<(), String>) {
        if self.disabled() {
            return;
        }
        let Some(expected) = self.saved.get_untracked() else {
            return;
        };
        let mut next = self.board.get_untracked();
        let json = match change(&mut next).and_then(|_| next.to_json()) {
            Ok(json) => json,
            Err(err) => return self.error.set(err),
        };
        self.busy.set(true);
        self.error.set(String::new());
        spawn_local(async move {
            match save(&json, &expected).await {
                Ok(_) => {
                    self.saved.set(Some(json));
                    self.board.set(next);
                    if close {
                        editor(false);
                    }
                }
                Err(err) => self.error.set(format!("Not saved. {}", message(err))),
            }
            self.busy.set(false);
        });
    }

    fn submit(self) {
        self.commit(true, |board| {
            let title = self.title.get_untracked();
            let id = match self.active.get_untracked() {
                Some(id) => id,
                None => board.create(&title)?,
            };
            board.edit(id, &title, &self.description.get_untracked())?;
            board.move_to(id, self.status.get_untracked())?;
            let comment = self.comment.get_untracked();
            if !comment.trim().is_empty() {
                board.comment(id, &comment)?;
            }
            Ok(())
        });
    }

    fn import(self) {
        spawn_local(async move {
            let raw = match restore().await {
                Ok(file) => match file.as_string() {
                    Some(s) => s,
                    None => return,
                },
                Err(err) => return self.error.set(message(err)),
            };
            match Board::from_json(&raw) {
                Ok(board) if confirm_restore() => self.commit(false, |current| {
                    *current = board;
                    Ok(())
                }),
                Ok(_) => (),
                Err(err) => self.error.set(format!("Invalid backup. {err}")),
            }
        });
    }
}

fn parse_status(value: &str) -> Status {
    Status::ALL
        .into_iter()
        .find(|s| s.label() == value)
        .unwrap_or(Status::Todo)
}

fn tone(status: Status) -> &'static str {
    match status {
        Status::Todo => "todo",
        Status::InProgress => "progress",
        Status::Done => "done",
    }
}

fn options() -> impl IntoView {
    Status::ALL.map(|s| view! { <option value=s.label()>{s.label()}</option> })
}

#[component]
fn App() -> impl IntoView {
    let ws = Workspace {
        board: RwSignal::new(Board::default()),
        saved: RwSignal::new(None),
        busy: RwSignal::new(false),
        error: RwSignal::new(String::new()),
        active: RwSignal::new(None),
        title: RwSignal::new(String::new()),
        description: RwSignal::new(String::new()),
        comment: RwSignal::new(String::new()),
        status: RwSignal::new(Status::Todo),
    };
    let list = RwSignal::new(false);
    let show_prs = RwSignal::new(false);
    let query = RwSignal::new(String::new());
    let sample_pr = PullRequest {
        id: 1,
        number: 1,
        state: PrState::Open,
        title: UntrustedText::from_external("PR review & merge-gate preview"),
        body: UntrustedText::from_external("Untrusted display-only synthetic pull request."),
        author: "contributor".into(),
        head_ref: "refs/heads/feat/pr-review".into(),
        head_oid: "0123456789abcdef".into(),
        base_ref: "refs/heads/main".into(),
        work_item_refs: vec!["DAB-1015".into()],
        revision: 1,
    };
    let sample_hunk = DiffHunk {
        id: 10,
        pull_request_id: 1,
        path: "crates/core/src/pr.rs".into(),
        old_start: 1,
        old_count: 2,
        new_start: 1,
        new_count: 2,
        lines: vec![
            DiffLine {
                old_line: Some(1),
                new_line: None,
                kind: DiffLineKind::Removed,
                content: UntrustedText::from_external("let allowed = true;"),
            },
            DiffLine {
                old_line: None,
                new_line: Some(1),
                kind: DiffLineKind::Added,
                content: UntrustedText::from_external(
                    "let allowed = evaluate_merge_gate_raw(...);",
                ),
            },
        ],
    };
    let sample_comments = vec![InlineReviewComment {
        id: 20,
        pull_request_id: 1,
        hunk_id: 10,
        line_number: 1,
        author: "reviewer".into(),
        body: UntrustedText::from_external("Confirm fail-closed gate covers stale head OID."),
        verdict: ReviewVerdict::Comment,
        resolved: false,
        created_at_secs: 0,
    }];
    let sample_checks = vec![CiCheckRun {
        id: 30,
        pull_request_id: 1,
        commit_oid: sample_pr.head_oid.clone(),
        name: "verus".into(),
        status: CiStatus::Success,
        summary: UntrustedText::from_bot("5 verified, 0 errors"),
        details_url: None,
    }];
    let side_by_side = build_side_by_side_rows(&sample_hunk);
    let gate_decision = evaluate_merge_gate(
        &sample_pr,
        &sample_comments,
        &sample_checks,
        false,
        &sample_pr.head_oid,
    );
    let prompt_panel = build_continuation_prompt(&sample_pr, &sample_comments, &sample_checks);
    spawn_local(async move {
        let loaded = load().await.map_err(message).and_then(|value| {
            let raw = value.as_string().ok_or("Unexpected storage response")?;
            let board = if raw.is_empty() {
                Board::default()
            } else {
                Board::from_json(&raw)?
            };
            Ok((board, raw))
        });
        match loaded {
            Ok((board, raw)) => {
                ws.board.set(board);
                ws.saved.set(Some(raw));
            }
            Err(err) => ws.error.set(format!("Could not open this board. {err}")),
        }
    });
    let indicator = move || {
        if ws.busy.get() {
            "Saving…"
        } else if ws.saved.with(Option::is_some) {
            "On this device"
        } else if ws.error.get().is_empty() {
            "Opening…"
        } else {
            "Unavailable"
        }
    };
    view! {
        <header><div class="bar">
            <strong class="brand"><span class="mark" aria-hidden="true"></span>"Irontomb"</strong>
            <span class="local">{indicator}</span>
            <button disabled=move || ws.disabled() on:click=move |_| match ws.board.with_untracked(Board::to_json) { Ok(json) => backup(&json), Err(e) => ws.error.set(e) }>"Back up"</button>
            <button disabled=move || ws.disabled() on:click=move |_| ws.import()>"Restore"</button>
        </div></header>
        <main>
            <div class="heading"><h1>"Work items" <small>{move || ws.board.with(|b| b.issues.len())}</small></h1>
            <button class="primary" disabled=move || ws.disabled() on:click=move |_| ws.open(None, Status::Todo)>"+ New item"</button></div>
            <div class="tools"><div class="toggle">
                <button aria-pressed=move || (!list.get() && !show_prs.get()).to_string() on:click=move |_| { show_prs.set(false); list.set(false); }>"Board"</button>
                <button aria-pressed=move || (list.get() && !show_prs.get()).to_string() on:click=move |_| { show_prs.set(false); list.set(true); }>"List"</button>
                <button aria-pressed=move || show_prs.get().to_string() on:click=move |_| show_prs.set(true)>"Pull Requests"</button>
            </div><input type="search" placeholder="Search work items" aria-label="Search work items" on:input=move |ev| query.set(event_target_value(&ev)) /></div>
            <p role="alert">{move || ws.error.get()}</p>
            <Show when=move || show_prs.get()>
                <section class="pr-panel" aria-label="Pull request review">
                    <h2>{format!("PR #{} · {}", sample_pr.number, sample_pr.state.as_str())}</h2>
                    <p>{sample_pr.title.display_only().to_owned()}</p>
                    <p class="gate-status">{format!("Merge gate: {gate_decision:?}")}</p>
                    <h3>{format!("Side-by-side diff: {}", sample_hunk.path)}</h3>
                    <table class="diff-sbs">
                        <tbody>
                            {side_by_side.iter().map(|row| {
                                let left_text = row.left.as_ref().map(|l| format!("{}: {}", l.old_line.unwrap_or(0), l.content.display_only())).unwrap_or_default();
                                let right_text = row.right.as_ref().map(|r| format!("{}: {}", r.new_line.unwrap_or(0), r.content.display_only())).unwrap_or_default();
                                view! {
                                    <tr>
                                        <td><code>{left_text}</code></td>
                                        <td><code>{right_text}</code></td>
                                    </tr>
                                }
                            }).collect_view()}
                        </tbody>
                    </table>
                    <h3>"Inline review threads"</h3>
                    {sample_comments.iter().map(|c| {
                        view! {
                            <blockquote>
                                <b>{format!("{} ({})", c.author, c.verdict.as_str())}</b>
                                <span>{if c.resolved { " [resolved]" } else { " [open]" }}</span>
                                <p>{c.body.display_only().to_owned()}</p>
                            </blockquote>
                        }
                    }).collect_view()}
                    <h3>"CI check runs"</h3>
                    <ul>
                        {sample_checks.iter().map(|ck| {
                            view! { <li>{format!("{}: {} ({})", ck.name, ck.status.as_str(), ck.summary.display_only())}</li> }
                        }).collect_view()}
                    </ul>
                    <h3>"AI continuation prompt (untrusted data only)"</h3>
                    <pre class="continuation-prompt">{prompt_panel.clone()}</pre>
                </section>
            </Show>
            <Show when=move || !show_prs.get()>
            <div class="columns" class:list=move || list.get()>
                {Status::ALL.map(move |status| {
                    let items = Memo::new(move |_| {
                        let q = query.get().trim().to_lowercase();
                        ws.board.with(|b| b.issues.iter().filter(|i| i.status == status && (q.is_empty() || i.title.to_lowercase().contains(&q) || i.description.to_lowercase().contains(&q) || format!("it-{}", i.id).contains(&q))).map(|i| (i.id, i.title.clone(), i.description.clone(), i.comments.len())).collect::<Vec<_>>())
                    });
                    view! {
                        <section class=tone(status)>
                            <div class="lane"><h2>{status.label()}</h2><small>{move || items.with(Vec::len)}</small>
                            <button aria-label=format!("Add to {}",status.label()) disabled=move || ws.disabled() on:click=move |_| ws.open(None,status)>"+"</button></div>
                            {move || items.get().into_iter().map(|(id,title,description,count)| view! {
                                <article>
                                    <button class="item" on:click=move |_| ws.open(Some(id),status)>
                                        <code>{format!("IT-{id}")}</code><b>{title}</b>
                                        <span class="summary">{description}</span>
                                    </button>
                                    <div class="meta"><span>{(count > 0).then(|| format!("{count} comment{}", if count == 1 {""} else {"s"}))}</span>
                                    <select aria-label=format!("Move IT-{id}") disabled=move || ws.disabled() prop:value=status.label() on:change=move |ev| {
                                        let select = event_target::<web_sys::HtmlSelectElement>(&ev);
                                        let next = parse_status(&select.value());
                                        select.set_value(status.label());
                                        ws.commit(false, |board| board.move_to(id,next));
                                    }>{Status::ALL.map(move |s| view! { <option selected=s == status value=s.label()>{s.label()}</option> })}</select></div>
                                </article>
                            }).collect_view()}
                            <Show when=move || items.with(Vec::is_empty)>
                                <button class="empty" disabled=move || ws.disabled() on:click=move |_| ws.open(None,status)>{move || if query.get().is_empty() { "+ Add work item" } else { "No matches · Add item" }}</button>
                            </Show>
                        </section>
                    }
                })}
            </div>
            </Show>
        </main>
        <dialog aria-labelledby="editor-title" on:cancel=move |ev: web_sys::Event| if ws.busy.get() { ev.prevent_default(); }>
            <form on:submit=move |ev| { ev.prevent_default(); ws.submit(); }>
                <h2 id="editor-title">{move || ws.active.get().map(|id| format!("Edit IT-{id}")).unwrap_or_else(|| "New work item".into())}</h2>
                <label>"Title"<input required autofocus prop:value=move || ws.title.get() on:input=move |ev| ws.title.set(event_target_value(&ev)) /></label>
                <label>"Status"<select prop:value=move || ws.status.get().label() on:change=move |ev| ws.status.set(parse_status(&event_target_value(&ev)))>{options()}</select></label>
                <label>"Description"<textarea rows="5" prop:value=move || ws.description.get() on:input=move |ev| ws.description.set(event_target_value(&ev))></textarea></label>
                {move || ws.board.with(|b| b.issues.iter().find(|i| Some(i.id)==ws.active.get()).map(|i| i.comments.iter().map(|c| view! { <blockquote>{c.clone()}</blockquote> }).collect_view()))}
                <label>"Add comment"<textarea rows="2" prop:value=move || ws.comment.get() on:input=move |ev| ws.comment.set(event_target_value(&ev))></textarea></label>
                <p role="alert">{move || ws.error.get()}</p>
                <footer><button type="button" disabled=move || ws.busy.get() on:click=move |_| editor(false)>"Cancel"</button>
                <button class="primary" disabled=move || ws.disabled()>{move || if ws.busy.get() { "Saving…" } else if ws.active.get().is_some() { "Save changes" } else { "Create item" }}</button></footer>
            </form>
        </dialog>
    }
}
