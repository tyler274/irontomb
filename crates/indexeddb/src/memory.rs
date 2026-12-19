use crate::error::StoreError;
use crate::record::{
    ItemSnapshot, LogEntry, SCHEMA_VERSION, WorkspaceRecord, decode, empty_record, encode,
    migrate_v1, ordered_items, replay,
};
use irontomb_core::operations::{Command, Id, Workspace};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
pub struct MemoryStore {
    records: BTreeMap<u64, WorkspaceRecord>,
    quota_fail: bool,
    upgrade_fail: bool,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn inject_quota_failure(&mut self, fail: bool) {
        self.quota_fail = fail;
    }

    pub fn inject_upgrade_failure(&mut self, fail: bool) {
        self.upgrade_fail = fail;
    }

    pub fn seed_previous_schema(&mut self, json: &str) -> Result<WorkspaceRecord, StoreError> {
        let record = migrate_v1(json)?;
        if self.upgrade_fail {
            return Err(StoreError::Upgrade);
        }
        self.records.insert(record.workspace.get(), record.clone());
        Ok(record)
    }

    pub fn create(&mut self, workspace: Id, owner: Id) -> Result<WorkspaceRecord, StoreError> {
        if self.records.contains_key(&workspace.get()) {
            return Err(StoreError::Corrupt);
        }
        let record = empty_record(workspace, owner);
        self.records.insert(workspace.get(), record.clone());
        Ok(record)
    }

    pub fn load(&self, workspace: Id) -> Result<(WorkspaceRecord, Workspace), StoreError> {
        let record = self
            .records
            .get(&workspace.get())
            .cloned()
            .ok_or(StoreError::Missing)?;
        let live = replay(&record)?;
        Ok((record, live))
    }

    pub fn items(
        &self,
        workspace: Id,
        actor: Id,
        project: Id,
    ) -> Result<Vec<ItemSnapshot>, StoreError> {
        let (_, live) = self.load(workspace)?;
        ordered_items(&live, workspace, actor, project)
    }

    pub fn commit(
        &mut self,
        actor: Id,
        command: Command,
        expected_revision: u64,
    ) -> Result<WorkspaceRecord, StoreError> {
        let (mut record, mut live) = self.load(command.workspace)?;
        if record.revision != expected_revision {
            return Err(StoreError::Stale {
                current: record.revision,
            });
        }
        if command.expected_revision != expected_revision {
            return Err(StoreError::Stale {
                current: record.revision,
            });
        }
        let revision = live.apply(actor, command.clone())?;
        record.log.push(LogEntry { actor, command });
        record.revision = revision;
        record.schema = SCHEMA_VERSION;
        let encoded = encode(&record)?;
        if self.quota_fail {
            return Err(StoreError::Quota);
        }
        let stored = decode(&encoded)?;
        self.records.insert(stored.workspace.get(), stored.clone());
        Ok(stored)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::migrate_v1;
    use irontomb_core::operations::Action;

    fn id(value: u64) -> Id {
        Id::new(value).unwrap()
    }

    const FIXTURE: &str = include_str!("../../../tests/browser/storage/previous_schema_v1.json");

    #[test]
    fn reload_preserves_edits_order_and_ids() {
        let mut store = MemoryStore::new();
        store.seed_previous_schema(FIXTURE).unwrap();
        let (record, _) = store.load(id(1)).unwrap();
        let command = Command {
            workspace: id(1),
            operation: id(100),
            expected_revision: record.revision,
            action: Action::Edit {
                project: id(10),
                item: id(40),
                title: "edited".into(),
                description: "kept".into(),
            },
        };
        store.commit(id(1), command, record.revision).unwrap();
        let items = store.items(id(1), id(1), id(10)).unwrap();
        assert_eq!(
            items
                .iter()
                .map(|item| (item.id.get(), item.title.as_str()))
                .collect::<Vec<_>>(),
            [(40, "edited"), (50, "later")]
        );
    }

    #[test]
    fn stale_tab_cannot_overwrite_newer_data() {
        let mut store = MemoryStore::new();
        store.seed_previous_schema(FIXTURE).unwrap();
        let (record, _) = store.load(id(1)).unwrap();
        let first = Command {
            workspace: id(1),
            operation: id(100),
            expected_revision: record.revision,
            action: Action::Edit {
                project: id(10),
                item: id(40),
                title: "tab-a".into(),
                description: "kept".into(),
            },
        };
        store.commit(id(1), first, record.revision).unwrap();
        let stale = Command {
            workspace: id(1),
            operation: id(101),
            expected_revision: record.revision,
            action: Action::Edit {
                project: id(10),
                item: id(50),
                title: "tab-b".into(),
                description: String::new(),
            },
        };
        assert_eq!(
            store.commit(id(1), stale, record.revision),
            Err(StoreError::Stale {
                current: record.revision + 1
            })
        );
        let items = store.items(id(1), id(1), id(10)).unwrap();
        assert_eq!(items[0].title, "tab-a");
        assert_eq!(items[1].title, "later");
    }

    #[test]
    fn quota_failure_leaves_prior_snapshot_readable() {
        let mut store = MemoryStore::new();
        store.seed_previous_schema(FIXTURE).unwrap();
        let (before, _) = store.load(id(1)).unwrap();
        store.inject_quota_failure(true);
        let command = Command {
            workspace: id(1),
            operation: id(100),
            expected_revision: before.revision,
            action: Action::Edit {
                project: id(10),
                item: id(40),
                title: "quota".into(),
                description: "kept".into(),
            },
        };
        assert_eq!(
            store.commit(id(1), command, before.revision),
            Err(StoreError::Quota)
        );
        store.inject_quota_failure(false);
        let (after, _) = store.load(id(1)).unwrap();
        assert_eq!(after, before);
        assert_eq!(
            store.items(id(1), id(1), id(10)).unwrap()[0].title,
            "earlier"
        );
    }

    #[test]
    fn failed_upgrade_leaves_prior_snapshot_readable() {
        let mut store = MemoryStore::new();
        store.seed_previous_schema(FIXTURE).unwrap();
        let (before, _) = store.load(id(1)).unwrap();
        store.inject_upgrade_failure(true);
        assert_eq!(
            store.seed_previous_schema(FIXTURE),
            Err(StoreError::Upgrade)
        );
        store.inject_upgrade_failure(false);
        let (after, _) = store.load(id(1)).unwrap();
        assert_eq!(after, before);
        assert_eq!(migrate_v1(FIXTURE).unwrap().workspace, id(1));
    }
}
