use super::fixture::{WorkItemFixture, id};
use super::model::{
    Activity, ActivityKind, Attachment, BulkOutcome, Conflict, Detail, Draft, ItemRecord,
};
use irontomb_core::operations::{Action, Command, Error, Id, Role, Workspace};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    workspace: u64,
    owner: u64,
    editor: u64,
    viewer: u64,
    actor: u64,
    project: u64,
    next_operation: u64,
    next_sequence: u64,
    columns: Vec<(u64, String)>,
    items: Vec<ItemRecord>,
    drafts: Vec<Draft>,
    selected: Vec<u64>,
    open: Option<u64>,
}

pub struct Session {
    workspace_id: Id,
    owner: Id,
    editor: Id,
    viewer: Id,
    actor: Id,
    project: Id,
    workspace: Workspace,
    columns: Vec<(Id, String)>,
    items: Vec<ItemRecord>,
    drafts: Vec<Draft>,
    selected: Vec<Id>,
    open: Option<Id>,
    conflict: Option<Conflict>,
    error: Option<String>,
    next_operation: u64,
    next_sequence: u64,
}

impl Session {
    pub fn open(fixture: &WorkItemFixture, actor: Id) -> Result<Self, String> {
        let workspace = fixture.workspace_state();
        let next_operation = workspace.revision().saturating_add(1).max(1);
        Ok(Self {
            workspace_id: id(fixture.workspace),
            owner: id(fixture.owner),
            editor: id(fixture.editor),
            viewer: id(fixture.viewer),
            actor,
            project: id(fixture.project),
            workspace,
            columns: fixture
                .columns
                .iter()
                .map(|column| (id(column.id), column.label.clone()))
                .collect(),
            items: fixture.records(),
            drafts: Vec::new(),
            selected: Vec::new(),
            open: fixture.items.first().map(|item| id(item.id)),
            conflict: None,
            error: None,
            next_operation,
            next_sequence: 2,
        })
    }

    pub fn actor(&self) -> Id {
        self.actor
    }

    pub fn set_actor(&mut self, actor: Id) -> Result<(), String> {
        self.workspace
            .role(self.workspace_id, actor)
            .map_err(explain)?;
        self.actor = actor;
        self.error = None;
        Ok(())
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn conflict(&self) -> Option<&Conflict> {
        self.conflict.as_ref()
    }

    pub fn items(&self) -> &[ItemRecord] {
        &self.items
    }

    pub fn selected(&self) -> &[Id] {
        &self.selected
    }

    pub fn drafts(&self) -> &[Draft] {
        &self.drafts
    }

    pub fn item(&self, item: Id) -> Option<&ItemRecord> {
        self.items.iter().find(|record| record.id == item.get())
    }

    pub fn select(&mut self, items: &[Id]) {
        self.selected = items.to_vec();
    }

    pub fn open_item(&mut self, item: Id) -> Result<Detail, String> {
        let record = self
            .item(item)
            .cloned()
            .ok_or_else(|| "That work item is not on this board.".to_string())?;
        self.open = Some(item);
        Ok(Detail {
            draft: self.draft_for(Some(item.get())),
            conflict: self
                .conflict
                .clone()
                .filter(|conflict| conflict.item == item.get()),
            item: record,
        })
    }

    pub fn detail(&self) -> Option<Detail> {
        let item = self.open?;
        Some(Detail {
            item: self.item(item)?.clone(),
            draft: self.draft_for(Some(item.get())),
            conflict: self
                .conflict
                .clone()
                .filter(|conflict| conflict.item == item.get()),
        })
    }

    pub fn activity(&self, item: Id) -> Result<Vec<Activity>, String> {
        Ok(self
            .item(item)
            .ok_or_else(|| "That work item is not on this board.".to_string())?
            .activity
            .clone())
    }

    pub fn save_draft(
        &mut self,
        item: Option<Id>,
        title: &str,
        description: &str,
        interrupted: bool,
    ) -> Result<Draft, String> {
        let base_revision = match item {
            Some(item) => {
                let current = self
                    .item(item)
                    .ok_or_else(|| "That work item is not on this board.".to_string())?
                    .revision;
                // Keep the revision the draft started from. Restamping to the live
                // revision would hide a peer edit and let Save overwrite it.
                self.draft_for(Some(item.get()))
                    .map(|draft| draft.base_revision)
                    .unwrap_or(current)
            }
            None => self.workspace.revision(),
        };
        let draft = Draft {
            item: item.map(Id::get),
            title: title.into(),
            description: description.into(),
            base_revision,
            interrupted,
        };
        self.drafts.retain(|existing| existing.item != draft.item);
        self.drafts.push(draft.clone());
        self.error = None;
        Ok(draft)
    }

    pub fn recover_draft(&self, item: Option<Id>) -> Option<Draft> {
        self.draft_for(item.map(Id::get))
    }

    pub fn attach(&mut self, item: Id, attachment: Attachment) -> Result<Attachment, String> {
        self.ensure_writable(item)?;
        if attachment.name.trim().is_empty() || attachment.digest.trim().is_empty() {
            return self.fail("Attachment references need a name and digest.");
        }
        let existing = self.item(item).and_then(|record| {
            record
                .attachments
                .iter()
                .find(|current| current.digest == attachment.digest)
                .cloned()
        });
        if let Some(existing) = existing {
            self.error = None;
            return Ok(existing);
        }
        let record = self.item_mut(item)?;
        record.attachments.push(attachment.clone());
        self.push_activity(item, ActivityKind::Attached, attachment.name.clone())?;
        self.error = None;
        Ok(attachment)
    }

    pub fn comment(&mut self, item: Id, body: &str) -> Result<(), String> {
        self.ensure_writable(item)?;
        self.apply(Action::Comment {
            project: self.project,
            item,
            body: body.into(),
        })?;
        let record = self.item_mut(item)?;
        record.comments.push(body.trim().into());
        record.revision = record.revision.saturating_add(1);
        self.push_activity(item, ActivityKind::Commented, body.trim().into())?;
        self.error = None;
        Ok(())
    }

    pub fn edit(
        &mut self,
        item: Id,
        title: &str,
        description: &str,
        base_revision: u64,
    ) -> Result<(), String> {
        self.ensure_writable(item)?;
        let current = self
            .item(item)
            .ok_or_else(|| "That work item is not on this board.".to_string())?
            .clone();
        let draft_base = self
            .draft_for(Some(item.get()))
            .map(|draft| draft.base_revision);
        if current.revision != base_revision
            || draft_base.is_some_and(|base| current.revision != base)
        {
            let conflict = Conflict {
                item: item.get(),
                base_revision: draft_base.unwrap_or(base_revision),
                current_revision: current.revision,
                local_title: title.into(),
                local_description: description.into(),
                remote_title: current.title,
                remote_description: current.description,
            };
            self.conflict = Some(conflict);
            return self.fail("This work item changed; review the conflict before saving.");
        }
        self.apply(Action::Edit {
            project: self.project,
            item,
            title: title.into(),
            description: description.into(),
        })?;
        let record = self.item_mut(item)?;
        record.title = title.trim().into();
        record.description = description.into();
        record.revision = record.revision.saturating_add(1);
        self.push_activity(item, ActivityKind::Edited, title.trim().into())?;
        self.drafts.retain(|draft| draft.item != Some(item.get()));
        self.conflict = None;
        self.error = None;
        Ok(())
    }

    pub fn commit_draft(&mut self, item: Id) -> Result<(), String> {
        let draft = self
            .draft_for(Some(item.get()))
            .ok_or_else(|| "There is no draft for this work item.".to_string())?;
        self.edit(item, &draft.title, &draft.description, draft.base_revision)
    }

    pub fn move_to(&mut self, item: Id, state: Id) -> Result<(), String> {
        self.ensure_writable(item)?;
        let rank = self
            .item(item)
            .ok_or_else(|| "That work item is not on this board.".to_string())?
            .rank;
        self.apply(Action::Move {
            project: self.project,
            item,
            state,
            rank,
        })?;
        let record = self.item_mut(item)?;
        record.state = state.get();
        record.revision = record.revision.saturating_add(1);
        self.push_activity(item, ActivityKind::Moved, state.get().to_string())?;
        self.error = None;
        Ok(())
    }

    pub fn bulk_move(&mut self, state: Id) -> Result<BulkOutcome, String> {
        if self.selected.is_empty() {
            return self.fail("Select at least one work item.");
        }
        if !self.columns.iter().any(|(column, _)| *column == state) {
            return self.fail("That column is not on this board.");
        }
        let selected = self.selected.clone();
        let mut outcome = BulkOutcome {
            applied: Vec::new(),
            denied: Vec::new(),
        };
        for item in selected {
            match self.move_to(item, state) {
                Ok(()) => outcome.applied.push(item.get()),
                Err(message) => outcome.denied.push((item.get(), message)),
            }
        }
        if outcome.applied.is_empty() && !outcome.denied.is_empty() {
            self.error = Some(outcome.denied[0].1.clone());
        } else {
            self.error = None;
        }
        Ok(outcome)
    }

    pub fn bulk_edit(&mut self, title: &str) -> Result<BulkOutcome, String> {
        if self.selected.is_empty() {
            return self.fail("Select at least one work item.");
        }
        let selected = self.selected.clone();
        let mut outcome = BulkOutcome {
            applied: Vec::new(),
            denied: Vec::new(),
        };
        for item in selected {
            let Some(record) = self.item(item).cloned() else {
                outcome
                    .denied
                    .push((item.get(), "That work item is not on this board.".into()));
                continue;
            };
            match self.edit(item, title, &record.description, record.revision) {
                Ok(()) => outcome.applied.push(item.get()),
                Err(message) => outcome.denied.push((item.get(), message)),
            }
        }
        if outcome.applied.is_empty() && !outcome.denied.is_empty() {
            self.error = Some(outcome.denied[0].1.clone());
        } else {
            self.error = None;
        }
        Ok(outcome)
    }

    /// Apply a remote write from another actor without going through the local draft.
    pub fn peer_edit(
        &mut self,
        actor: Id,
        item: Id,
        title: &str,
        description: &str,
    ) -> Result<(), String> {
        let previous = self.actor;
        self.actor = actor;
        let result = (|| {
            self.ensure_writable(item)?;
            self.apply(Action::Edit {
                project: self.project,
                item,
                title: title.into(),
                description: description.into(),
            })?;
            let record = self.item_mut(item)?;
            record.title = title.trim().into();
            record.description = description.into();
            record.revision = record.revision.saturating_add(1);
            self.push_activity(item, ActivityKind::Edited, title.trim().into())?;
            Ok(())
        })();
        self.actor = previous;
        result
    }

    pub fn persist(&self) -> Result<String, String> {
        let snapshot = Snapshot {
            workspace: self.workspace_id.get(),
            owner: self.owner.get(),
            editor: self.editor.get(),
            viewer: self.viewer.get(),
            actor: self.actor.get(),
            project: self.project.get(),
            next_operation: self.next_operation,
            next_sequence: self.next_sequence,
            columns: self
                .columns
                .iter()
                .map(|(id, label)| (id.get(), label.clone()))
                .collect(),
            items: self.items.clone(),
            drafts: self.drafts.clone(),
            selected: self.selected.iter().map(|id| id.get()).collect(),
            open: self.open.map(Id::get),
        };
        serde_json::to_string(&snapshot).map_err(|error| error.to_string())
    }

    fn draft_for(&self, item: Option<u64>) -> Option<Draft> {
        self.drafts.iter().find(|draft| draft.item == item).cloned()
    }

    fn item_mut(&mut self, item: Id) -> Result<&mut ItemRecord, String> {
        self.items
            .iter_mut()
            .find(|record| record.id == item.get())
            .ok_or_else(|| "That work item is not on this board.".to_string())
    }

    fn ensure_writable(&mut self, item: Id) -> Result<(), String> {
        let role = self
            .workspace
            .role(self.workspace_id, self.actor)
            .map_err(explain)?;
        if role == Role::Viewer {
            return self.fail("You cannot change this work item.");
        }
        let record = self
            .item(item)
            .ok_or_else(|| "That work item is not on this board.".to_string())?;
        if record.restricted && self.actor != self.owner {
            return self.fail("You cannot change this work item.");
        }
        Ok(())
    }

    fn apply(&mut self, action: Action) -> Result<(), String> {
        let command = Command {
            workspace: self.workspace_id,
            operation: id(self.next_operation),
            expected_revision: self.workspace.revision(),
            action,
        };
        self.next_operation = self.next_operation.saturating_add(1);
        self.workspace
            .apply(self.actor, command)
            .map(|_| ())
            .map_err(explain)
            .inspect_err(|message| {
                self.error = Some(message.clone());
            })
    }

    fn push_activity(
        &mut self,
        item: Id,
        kind: ActivityKind,
        detail: String,
    ) -> Result<(), String> {
        let sequence = self.next_sequence;
        self.next_sequence = self.next_sequence.saturating_add(1);
        let actor = self.actor.get();
        self.item_mut(item)?.activity.push(Activity {
            sequence,
            actor,
            kind,
            detail,
        });
        Ok(())
    }

    fn fail<T>(&mut self, message: &str) -> Result<T, String> {
        self.error = Some(message.into());
        Err(message.into())
    }
}

pub fn open_fixture(fixture: &WorkItemFixture) -> Result<Session, String> {
    Session::open(fixture, id(fixture.owner))
}

/// Replay the synthetic work-item trace and return observation JSON.
pub fn replay_trace(fixture_json: &str) -> Result<String, String> {
    let fixture: WorkItemFixture =
        serde_json::from_str(fixture_json).map_err(|error| error.to_string())?;
    let mut session = open_fixture(&fixture)?;
    let mut events = Vec::new();

    session.save_draft(
        Some(id(fixture.interrupted_draft.item)),
        &fixture.interrupted_draft.title,
        &fixture.interrupted_draft.description,
        true,
    )?;
    events.push(observe("save_draft", &session, false));

    session.attach(id(40), fixture.attachment.clone())?;
    events.push(observe("attach", &session, false));
    session.attach(id(40), fixture.attachment.clone())?;
    events.push(observe("duplicate_attach", &session, false));

    session.set_actor(id(fixture.editor))?;
    session.select(&[id(40), id(50)]);
    session.bulk_move(id(12))?;
    events.push(observe("bulk_move_editor", &session, false));

    session.set_actor(id(fixture.owner))?;
    session.save_draft(
        Some(id(fixture.concurrent_edit.item)),
        &fixture.concurrent_edit.local_title,
        &fixture.concurrent_edit.local_description,
        true,
    )?;
    session.peer_edit(
        id(fixture.owner),
        id(fixture.concurrent_edit.item),
        &fixture.concurrent_edit.remote_title,
        &fixture.concurrent_edit.remote_description,
    )?;
    // UI Save writes the open form with interrupted=false, then commits.
    session.save_draft(
        Some(id(fixture.concurrent_edit.item)),
        &fixture.concurrent_edit.local_title,
        &fixture.concurrent_edit.local_description,
        false,
    )?;
    let conflict = session
        .commit_draft(id(fixture.concurrent_edit.item))
        .is_err()
        && session.conflict().is_some()
        && session
            .item(id(fixture.concurrent_edit.item))
            .is_some_and(|item| item.title == fixture.concurrent_edit.remote_title);
    events.push(observe("concurrent_edit", &session, conflict));
    serde_json::to_string(&events).map_err(|error| error.to_string())
}

fn observe(op: &str, session: &Session, conflict: bool) -> serde_json::Value {
    let mut state = serde_json::Map::new();
    for item in session.items() {
        let draft = session.recover_draft(Some(id(item.id)));
        state.insert(
            item.id.to_string(),
            serde_json::json!({
                "title": item.title,
                "description": item.description,
                "state": item.state,
                "restricted": item.restricted,
                "revision": item.revision,
                "attachments": item.attachments,
                "activity": item.activity.iter().map(|event| match event.kind {
                    ActivityKind::Created => "created",
                    ActivityKind::Edited => "edited",
                    ActivityKind::Moved => "moved",
                    ActivityKind::Commented => "commented",
                    ActivityKind::Attached => "attached",
                }).collect::<Vec<_>>(),
                "draft": draft.map(|draft| serde_json::json!({
                    "title": draft.title,
                    "description": draft.description,
                    "interrupted": draft.interrupted,
                    "base_revision": draft.base_revision,
                })),
            }),
        );
    }
    if op == "concurrent_edit" {
        serde_json::json!({"op": op, "conflict": conflict, "state": state})
    } else {
        serde_json::json!({"op": op, "state": state})
    }
}

pub fn reload_offline(json: &str) -> Result<Session, String> {
    let snapshot: Snapshot = serde_json::from_str(json).map_err(|error| error.to_string())?;
    let fixture = WorkItemFixture {
        workspace: snapshot.workspace,
        owner: snapshot.owner,
        editor: snapshot.editor,
        viewer: snapshot.viewer,
        project: snapshot.project,
        columns: snapshot
            .columns
            .iter()
            .map(|(id, label)| super::fixture::ColumnFixture {
                id: *id,
                label: label.clone(),
            })
            .collect(),
        items: snapshot
            .items
            .iter()
            .map(|item| super::fixture::ItemFixture {
                id: item.id,
                title: item.title.clone(),
                description: item.description.clone(),
                rank: item.rank,
                state: item.state,
                restricted: item.restricted,
            })
            .collect(),
        attachment: snapshot
            .items
            .iter()
            .flat_map(|item| item.attachments.iter())
            .next()
            .cloned()
            .unwrap_or(super::model::Attachment {
                id: 70,
                name: "notes.txt".into(),
                mime: "text/plain".into(),
                size: 12,
                digest: "sha256:notes".into(),
                uri: "local:notes.txt".into(),
            }),
        interrupted_draft: super::fixture::DraftFixture {
            item: snapshot.open.unwrap_or(40),
            title: String::new(),
            description: String::new(),
        },
        concurrent_edit: super::fixture::ConcurrentFixture {
            item: snapshot.open.unwrap_or(40),
            remote_title: String::new(),
            remote_description: String::new(),
            local_title: String::new(),
            local_description: String::new(),
        },
    };
    let mut session = Session::open(&fixture, id(snapshot.actor))?;
    session.workspace = rebuild_workspace(&snapshot)?;
    session.items = snapshot.items;
    session.drafts = snapshot.drafts;
    session.selected = snapshot.selected.into_iter().map(id).collect();
    session.open = snapshot.open.map(id);
    session.next_operation = snapshot
        .next_operation
        .max(session.workspace.revision().saturating_add(1));
    session.next_sequence = snapshot.next_sequence;
    session.conflict = None;
    session.error = None;
    Ok(session)
}

fn rebuild_workspace(snapshot: &Snapshot) -> Result<Workspace, String> {
    let mut workspace = Workspace::new(id(snapshot.workspace), id(snapshot.owner));
    let mut operation = 1u64;
    let apply = |workspace: &mut Workspace, operation: &mut u64, actor: u64, action: Action| {
        let command = Command {
            workspace: id(snapshot.workspace),
            operation: id(*operation),
            expected_revision: workspace.revision(),
            action,
        };
        workspace
            .apply(id(actor), command)
            .map_err(|error| format!("{error:?}"))?;
        *operation += 1;
        Ok::<(), String>(())
    };
    if snapshot.viewer != snapshot.owner {
        apply(
            &mut workspace,
            &mut operation,
            snapshot.owner,
            Action::SetMember {
                user: id(snapshot.viewer),
                role: Some(Role::Viewer),
            },
        )?;
    }
    if snapshot.editor != snapshot.owner {
        apply(
            &mut workspace,
            &mut operation,
            snapshot.owner,
            Action::SetMember {
                user: id(snapshot.editor),
                role: Some(Role::Editor),
            },
        )?;
    }
    apply(
        &mut workspace,
        &mut operation,
        snapshot.owner,
        Action::CreateProject {
            project: id(snapshot.project),
            states: snapshot
                .columns
                .iter()
                .map(|(id_value, _)| id(*id_value))
                .collect(),
        },
    )?;
    for item in &snapshot.items {
        apply(
            &mut workspace,
            &mut operation,
            snapshot.owner,
            Action::Create {
                project: id(snapshot.project),
                item: id(item.id),
                title: item.title.clone(),
                state: id(item.state),
                rank: item.rank,
            },
        )?;
        if !item.description.is_empty()
            || item.title
                != item
                    .activity
                    .first()
                    .map(|event| event.detail.clone())
                    .unwrap_or_default()
        {
            apply(
                &mut workspace,
                &mut operation,
                snapshot.owner,
                Action::Edit {
                    project: id(snapshot.project),
                    item: id(item.id),
                    title: item.title.clone(),
                    description: item.description.clone(),
                },
            )?;
        }
        for body in &item.comments {
            apply(
                &mut workspace,
                &mut operation,
                snapshot.owner,
                Action::Comment {
                    project: id(snapshot.project),
                    item: id(item.id),
                    body: body.clone(),
                },
            )?;
        }
    }
    Ok(workspace)
}

fn explain(error: Error) -> String {
    match error {
        Error::Forbidden => "You cannot change this work item.".into(),
        Error::Stale { current } => format!("Work item changed; current revision {current}."),
        Error::InvalidState => "That column is not on this board.".into(),
        Error::InvalidText => "Title cannot be blank.".into(),
        Error::NotFound => "That work item is not on this board.".into(),
        Error::Deleted => "That work item was deleted.".into(),
        Error::WrongWorkspace => "Wrong workspace.".into(),
        Error::OperationConflict => "That operation was already used.".into(),
        Error::RevisionExhausted => "Revision space is exhausted.".into(),
        Error::DuplicateId => "That identifier is already used.".into(),
    }
}
