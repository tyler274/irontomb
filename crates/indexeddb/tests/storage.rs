use irontomb_core::operations::{Action, Command, Id};

const FIXTURE: &str = include_str!("../../../tests/browser/storage/previous_schema_v1.json");

fn id(value: u64) -> Id {
    Id::new(value).unwrap()
}

fn edit(operation: u64, revision: u64, item: u64, title: &str) -> Command {
    Command {
        workspace: id(1),
        operation: id(operation),
        expected_revision: revision,
        action: Action::Edit {
            project: id(10),
            item: id(item),
            title: title.into(),
            description: if item == 40 {
                "kept".into()
            } else {
                String::new()
            },
        },
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod host {
    use super::*;
    use irontomb_indexeddb::{MemoryStore, StoreError, migrate_v1, replay};

    #[test]
    fn fixture_reload_stale_quota_and_upgrade() {
        let mut store = MemoryStore::new();
        let record = store.seed_previous_schema(FIXTURE).unwrap();
        let workspace = replay(&record).unwrap();
        let items = irontomb_indexeddb::ordered_items(&workspace, id(1), id(1), id(10)).unwrap();
        assert_eq!(
            items
                .iter()
                .map(|item| (item.id.get(), item.rank, item.title.as_str()))
                .collect::<Vec<_>>(),
            [(40, 7, "earlier"), (50, 7, "later")]
        );

        store
            .commit(
                id(1),
                edit(100, record.revision, 40, "edited"),
                record.revision,
            )
            .unwrap();
        assert_eq!(
            store.items(id(1), id(1), id(10)).unwrap()[0].title,
            "edited"
        );

        let stale = store.commit(
            id(1),
            edit(101, record.revision, 50, "tab-b"),
            record.revision,
        );
        assert_eq!(
            stale,
            Err(StoreError::Stale {
                current: record.revision + 1
            })
        );

        let (before, _) = store.load(id(1)).unwrap();
        store.inject_quota_failure(true);
        assert_eq!(
            store.commit(
                id(1),
                edit(102, before.revision, 40, "quota"),
                before.revision
            ),
            Err(StoreError::Quota)
        );
        store.inject_quota_failure(false);
        assert_eq!(store.load(id(1)).unwrap().0, before);

        store.inject_upgrade_failure(true);
        assert_eq!(
            store.seed_previous_schema(FIXTURE),
            Err(StoreError::Upgrade)
        );
        store.inject_upgrade_failure(false);
        assert_eq!(store.load(id(1)).unwrap().0, before);
        assert_eq!(migrate_v1(FIXTURE).unwrap().workspace, id(1));
    }
}

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::*;
    use irontomb_indexeddb::{
        StoreError, commit, current_schema, delete_database, inject_quota_failure,
        inject_upgrade_failure, items, load, open, read_legacy, seed_legacy_without_upgrade,
        seed_previous_schema,
    };
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    async fn reset() {
        delete_database().await.unwrap();
    }

    #[wasm_bindgen_test]
    async fn reload_preserves_edits_ordering_and_ids() {
        reset().await;
        let record = seed_previous_schema(FIXTURE).await.unwrap();
        assert_eq!(current_schema().await.unwrap(), 2);
        let before = items(id(1), id(1), id(10)).await.unwrap();
        assert_eq!(
            before
                .iter()
                .map(|item| (item.id.get(), item.rank, item.title.as_str()))
                .collect::<Vec<_>>(),
            [(40, 7, "earlier"), (50, 7, "later")]
        );
        commit(
            id(1),
            edit(100, record.revision, 40, "edited"),
            record.revision,
        )
        .await
        .unwrap();
        let (reloaded, snapshot) = load(id(1)).await.unwrap();
        assert_eq!(reloaded.workspace, id(1));
        assert_eq!(
            snapshot
                .iter()
                .map(|item| (item.id.get(), item.title.as_str()))
                .collect::<Vec<_>>(),
            [(40, "edited"), (50, "later")]
        );
    }

    #[wasm_bindgen_test]
    async fn stale_tab_cannot_overwrite_newer_data() {
        reset().await;
        let record = seed_previous_schema(FIXTURE).await.unwrap();
        let tab_a = record.revision;
        let tab_b = record.revision;
        commit(id(1), edit(100, tab_a, 40, "tab-a"), tab_a)
            .await
            .unwrap();
        let stale = commit(id(1), edit(101, tab_b, 50, "tab-b"), tab_b).await;
        assert_eq!(stale, Err(StoreError::Stale { current: tab_a + 1 }));
        let after = items(id(1), id(1), id(10)).await.unwrap();
        assert_eq!(after[0].title, "tab-a");
        assert_eq!(after[1].title, "later");
    }

    #[wasm_bindgen_test]
    async fn quota_error_leaves_prior_snapshot_readable() {
        reset().await;
        let record = seed_previous_schema(FIXTURE).await.unwrap();
        inject_quota_failure(true);
        let failed = commit(
            id(1),
            edit(100, record.revision, 40, "quota"),
            record.revision,
        )
        .await;
        assert_eq!(failed, Err(StoreError::Quota));
        inject_quota_failure(false);
        let (after, snapshot) = load(id(1)).await.unwrap();
        assert_eq!(after, record);
        assert_eq!(snapshot[0].title, "earlier");
    }

    #[wasm_bindgen_test]
    async fn failed_upgrade_leaves_prior_snapshot_readable() {
        reset().await;
        seed_legacy_without_upgrade(FIXTURE).await.unwrap();
        inject_upgrade_failure(true);
        let failed = open().await;
        assert_eq!(failed, Err(StoreError::Upgrade));
        inject_upgrade_failure(false);
        let legacy = read_legacy().await.unwrap().unwrap();
        assert!(legacy.contains("\"schema\": 1") || legacy.contains("\"schema\":1"));
        assert!(legacy.contains("\"id\": 40") || legacy.contains("\"id\":40"));
        let migrated = seed_previous_schema(FIXTURE).await.unwrap();
        let items = items(id(1), id(1), id(10)).await.unwrap();
        assert_eq!(migrated.workspace, id(1));
        assert_eq!(items[0].id, id(40));
        assert_eq!(items[1].id, id(50));
    }
}
