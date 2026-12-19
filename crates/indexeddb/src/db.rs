#![cfg(target_arch = "wasm32")]

use crate::error::StoreError;
use crate::record::{
    ItemSnapshot, LogEntry, PREVIOUS_SCHEMA, SCHEMA_VERSION, WorkspaceRecord, decode, empty_record,
    encode, migrate_v1, ordered_items, replay,
};
use irontomb_core::operations::{Action, Command, Id};
use js_sys::{Array, Promise};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    DomException, IdbDatabase, IdbIndexParameters, IdbObjectStore, IdbObjectStoreParameters,
    IdbOpenDbRequest, IdbRequest, IdbTransaction, IdbTransactionMode, IdbVersionChangeEvent,
};

const DB_NAME: &str = "irontomb-workspaces";
const META: &str = "meta";
const WORKSPACES: &str = "workspaces";
const ITEMS: &str = "items";
const SCHEMA_KEY: &str = "schema";
const LEGACY_KEY: &str = "legacy";

thread_local! {
    static QUOTA_FAIL: RefCell<bool> = const { RefCell::new(false) };
    static UPGRADE_FAIL: RefCell<bool> = const { RefCell::new(false) };
}

pub fn inject_quota_failure(fail: bool) {
    QUOTA_FAIL.with(|flag| *flag.borrow_mut() = fail);
}

pub fn inject_upgrade_failure(fail: bool) {
    UPGRADE_FAIL.with(|flag| *flag.borrow_mut() = fail);
}

fn quota_fail() -> bool {
    QUOTA_FAIL.with(|flag| *flag.borrow())
}

fn upgrade_fail() -> bool {
    UPGRADE_FAIL.with(|flag| *flag.borrow())
}

fn js_error(value: JsValue) -> StoreError {
    if let Some(exception) = value.dyn_ref::<DomException>() {
        if exception.name() == "QuotaExceededError" {
            return StoreError::Quota;
        }
        return StoreError::IndexedDb(exception.message());
    }
    if let Some(message) = value.as_string() {
        if message.contains("QuotaExceeded") {
            return StoreError::Quota;
        }
        return StoreError::IndexedDb(message);
    }
    StoreError::IndexedDb(format!("{value:?}"))
}

async fn await_request(req: IdbRequest) -> Result<JsValue, StoreError> {
    let promise = Promise::new(&mut |resolve, reject| {
        let success = Closure::once({
            let req = req.clone();
            let resolve = resolve.clone();
            move |_event: web_sys::Event| {
                let value = req.result().unwrap_or(JsValue::UNDEFINED);
                let _ = resolve.call1(&JsValue::UNDEFINED, &value);
            }
        });
        let error = Closure::once({
            let req = req.clone();
            let reject = reject.clone();
            move |_event: web_sys::Event| {
                let value = req
                    .error()
                    .ok()
                    .flatten()
                    .map(JsValue::from)
                    .unwrap_or_else(|| JsValue::from_str("indexeddb request failed"));
                let _ = reject.call1(&JsValue::UNDEFINED, &value);
            }
        });
        req.set_onsuccess(Some(success.as_ref().unchecked_ref()));
        req.set_onerror(Some(error.as_ref().unchecked_ref()));
        success.forget();
        error.forget();
    });
    JsFuture::from(promise).await.map_err(js_error)
}

async fn transaction_done(tx: &IdbTransaction) -> Result<(), StoreError> {
    let promise = Promise::new(&mut |resolve, reject| {
        let complete = Closure::once({
            let resolve = resolve.clone();
            move |_event: web_sys::Event| {
                let _ = resolve.call1(&JsValue::UNDEFINED, &JsValue::UNDEFINED);
            }
        });
        let abort = Closure::once({
            let tx = tx.clone();
            let reject = reject.clone();
            move |_event: web_sys::Event| {
                let error = tx
                    .error()
                    .map(JsValue::from)
                    .unwrap_or_else(|| JsValue::from_str("transaction aborted"));
                let _ = reject.call1(&JsValue::UNDEFINED, &error);
            }
        });
        tx.set_oncomplete(Some(complete.as_ref().unchecked_ref()));
        tx.set_onabort(Some(abort.as_ref().unchecked_ref()));
        complete.forget();
        abort.forget();
    });
    JsFuture::from(promise).await.map_err(js_error)?;
    Ok(())
}

fn factory() -> Result<web_sys::IdbFactory, StoreError> {
    web_sys::window()
        .ok_or_else(|| StoreError::IndexedDb("window unavailable".into()))?
        .indexed_db()
        .map_err(js_error)?
        .ok_or_else(|| StoreError::IndexedDb("indexedDB unavailable".into()))
}

fn create_store(
    db: &IdbDatabase,
    name: &str,
    key_path: Option<&str>,
) -> Result<IdbObjectStore, StoreError> {
    match key_path {
        Some(path) => {
            let params = IdbObjectStoreParameters::new();
            params.set_key_path(&JsValue::from_str(path));
            db.create_object_store_with_optional_parameters(name, &params)
                .map_err(js_error)
        }
        None => db.create_object_store(name).map_err(js_error),
    }
}

fn create_index(
    store: &IdbObjectStore,
    name: &str,
    key_path: &JsValue,
    unique: bool,
) -> Result<(), StoreError> {
    let params = IdbIndexParameters::new();
    params.set_unique(unique);
    store
        .create_index_with_str_sequence_and_optional_parameters(name, key_path, &params)
        .map_err(js_error)?;
    Ok(())
}

fn upgrade_schema(event: &IdbVersionChangeEvent, db: &IdbDatabase) -> Result<(), StoreError> {
    if upgrade_fail() {
        return Err(StoreError::Upgrade);
    }
    let old = event.old_version() as u32;
    if old < PREVIOUS_SCHEMA {
        create_store(db, META, None)?;
        create_store(db, WORKSPACES, None)?;
    }
    if old < SCHEMA_VERSION && !db.object_store_names().contains(ITEMS) {
        let items = create_store(db, ITEMS, Some("key"))?;
        create_index(
            &items,
            "by_workspace",
            &JsValue::from_str("workspace"),
            false,
        )?;
        let order = Array::of2(&JsValue::from_str("workspace"), &JsValue::from_str("order"));
        create_index(&items, "by_project_order", &order, false)?;
    }
    Ok(())
}

async fn open_at(version: u32) -> Result<IdbDatabase, StoreError> {
    let request: IdbOpenDbRequest = factory()?
        .open_with_u32(DB_NAME, version)
        .map_err(js_error)?;
    let failed = Rc::new(Cell::new(false));
    let upgrade = Closure::wrap(Box::new({
        let request = request.clone();
        let failed = Rc::clone(&failed);
        move |event: IdbVersionChangeEvent| {
            let db = request
                .result()
                .ok()
                .and_then(|value| value.dyn_into::<IdbDatabase>().ok());
            let Some(db) = db else {
                failed.set(true);
                return;
            };
            if upgrade_schema(&event, &db).is_err() {
                failed.set(true);
                if let Some(tx) = request.transaction() {
                    let _ = tx.abort();
                }
            }
        }
    }) as Box<dyn FnMut(_)>);
    request.set_onupgradeneeded(Some(upgrade.as_ref().unchecked_ref()));
    let opened = await_request(request.clone().unchecked_into()).await;
    upgrade.forget();
    let database = match opened {
        Ok(value) => value
            .dyn_into::<IdbDatabase>()
            .map_err(|_| StoreError::IndexedDb("open did not return a database".into())),
        Err(_) if upgrade_fail() || failed.get() => Err(StoreError::Upgrade),
        Err(error) => Err(error),
    };
    if failed.get() {
        if let Ok(db) = &database {
            db.close();
        }
        return Err(StoreError::Upgrade);
    }
    database
}

pub async fn open() -> Result<IdbDatabase, StoreError> {
    open_at(SCHEMA_VERSION).await
}

pub async fn delete_database() -> Result<(), StoreError> {
    inject_quota_failure(false);
    inject_upgrade_failure(false);
    let req = factory()?.delete_database(DB_NAME).map_err(js_error)?;
    await_request(req.unchecked_into()).await?;
    Ok(())
}

fn object_store(tx: &IdbTransaction, name: &str) -> Result<IdbObjectStore, StoreError> {
    tx.object_store(name).map_err(js_error)
}

fn parse_json(text: &str) -> Result<JsValue, StoreError> {
    js_sys::JSON::parse(text).map_err(|_| StoreError::Corrupt)
}

/// Canonical workspace JSON is stored as text. Parsing it through JavaScript
/// would round integer IDs above 2^53.
async fn get_text(store: &IdbObjectStore, key: &str) -> Result<Option<String>, StoreError> {
    let value = await_request(store.get(&JsValue::from_str(key)).map_err(js_error)?).await?;
    if value.is_undefined() || value.is_null() {
        return Ok(None);
    }
    value.as_string().map(Some).ok_or(StoreError::Corrupt)
}

async fn put_text(store: &IdbObjectStore, key: &str, text: &str) -> Result<(), StoreError> {
    if quota_fail() {
        return Err(StoreError::Quota);
    }
    await_request(
        store
            .put_with_key(&JsValue::from_str(text), &JsValue::from_str(key))
            .map_err(js_error)?,
    )
    .await?;
    Ok(())
}

fn project_ids(record: &WorkspaceRecord) -> Vec<Id> {
    record
        .log
        .iter()
        .filter_map(|entry| match entry.command.action {
            Action::CreateProject { project, .. } => Some(project),
            _ => None,
        })
        .collect()
}

async fn write_projection(tx: &IdbTransaction, record: &WorkspaceRecord) -> Result<(), StoreError> {
    if quota_fail() {
        return Err(StoreError::Quota);
    }
    let workspace = replay(record)?;
    let items = object_store(tx, ITEMS)?;
    let existing = await_request(
        items
            .index("by_workspace")
            .map_err(js_error)?
            .get_all_keys_with_key(&JsValue::from_str(&record.workspace.get().to_string()))
            .map_err(js_error)?,
    )
    .await?;
    let keys = Array::from(&existing);
    for key in keys.iter() {
        await_request(items.delete(&key).map_err(js_error)?).await?;
    }
    for project in project_ids(record) {
        for item in ordered_items(&workspace, record.workspace, record.owner, project)? {
            let projection = serde_json::json!({
                "key": format!("{}:{}", record.workspace.get(), item.id.get()),
                "workspace": record.workspace.get().to_string(),
                "project": project.get().to_string(),
                "id": item.id.get().to_string(),
                "rank": item.rank.to_string(),
                "order": format!("{:020}:{:020}", project.get(), item.id.get()),
                "title": item.title,
                "state": item.state.get().to_string(),
            });
            await_request(
                items
                    .put(&parse_json(&projection.to_string())?)
                    .map_err(js_error)?,
            )
            .await?;
        }
    }
    Ok(())
}

async fn read_record(db: &IdbDatabase, workspace: Id) -> Result<WorkspaceRecord, StoreError> {
    let tx = db
        .transaction_with_str_and_mode(WORKSPACES, IdbTransactionMode::Readonly)
        .map_err(js_error)?;
    let json = match object_store(&tx, WORKSPACES) {
        Ok(store) => get_text(&store, &workspace.get().to_string()).await,
        Err(error) => Err(error),
    };
    let json = match json {
        Ok(json) => json,
        Err(error) => {
            abort_transaction(&tx).await;
            return Err(error);
        }
    };
    transaction_done(&tx).await?;
    decode(&json.ok_or(StoreError::Missing)?)
}

async fn abort_transaction(tx: &IdbTransaction) {
    let _ = tx.abort();
    let _ = transaction_done(tx).await;
}

async fn persist(
    db: &IdbDatabase,
    record: &WorkspaceRecord,
    expected: Option<u64>,
) -> Result<(), StoreError> {
    let names = Array::of3(
        &JsValue::from_str(META),
        &JsValue::from_str(WORKSPACES),
        &JsValue::from_str(ITEMS),
    );
    let tx = db
        .transaction_with_str_sequence_and_mode(&names, IdbTransactionMode::Readwrite)
        .map_err(js_error)?;
    let written = persist_in(&tx, record, expected).await;
    if written.is_err() {
        abort_transaction(&tx).await;
        return written;
    }
    transaction_done(&tx).await
}

async fn persist_in(
    tx: &IdbTransaction,
    record: &WorkspaceRecord,
    expected: Option<u64>,
) -> Result<(), StoreError> {
    let workspaces = object_store(tx, WORKSPACES)?;
    let key = record.workspace.get().to_string();
    if let Some(expected) = expected {
        match get_text(&workspaces, &key).await? {
            Some(current) => {
                let current = decode(&current)?;
                if current.revision != expected {
                    return Err(StoreError::Stale {
                        current: current.revision,
                    });
                }
            }
            None if expected != 0 => return Err(StoreError::Missing),
            None => {}
        }
    }
    let encoded = encode(record)?;
    put_text(&workspaces, &key, &encoded).await?;
    write_projection(tx, record).await?;
    put_text(
        &object_store(tx, META)?,
        SCHEMA_KEY,
        &SCHEMA_VERSION.to_string(),
    )
    .await
}

fn finish<T>(db: &IdbDatabase, result: Result<T, StoreError>) -> Result<T, StoreError> {
    db.close();
    result
}

pub async fn load(workspace: Id) -> Result<(WorkspaceRecord, Vec<ItemSnapshot>), StoreError> {
    let db = open().await?;
    let loaded = read_record(&db, workspace).await;
    finish(&db, loaded).and_then(|record| {
        let live = replay(&record)?;
        let mut items = Vec::new();
        for project in project_ids(&record) {
            items.extend(ordered_items(&live, workspace, record.owner, project)?);
        }
        Ok((record, items))
    })
}

pub async fn create(workspace: Id, owner: Id) -> Result<WorkspaceRecord, StoreError> {
    let db = open().await?;
    let created = async {
        if read_record(&db, workspace).await.is_ok() {
            return Err(StoreError::Corrupt);
        }
        let record = empty_record(workspace, owner);
        persist(&db, &record, None).await?;
        Ok(record)
    }
    .await;
    finish(&db, created)
}

pub async fn seed_legacy_without_upgrade(json: &str) -> Result<(), StoreError> {
    let previous = open_at(PREVIOUS_SCHEMA).await?;
    let seeded = async {
        let tx = previous
            .transaction_with_str_and_mode(WORKSPACES, IdbTransactionMode::Readwrite)
            .map_err(js_error)?;
        // Legacy snapshots are stored as JSON text so a failed v2 upgrade cannot rewrite them.
        if quota_fail() {
            abort_transaction(&tx).await;
            return Err(StoreError::Quota);
        }
        let written = async {
            await_request(
                object_store(&tx, WORKSPACES)?
                    .put_with_key(&JsValue::from_str(json), &JsValue::from_str(LEGACY_KEY))
                    .map_err(js_error)?,
            )
            .await?;
            Ok(())
        }
        .await;
        if written.is_err() {
            abort_transaction(&tx).await;
            return written;
        }
        transaction_done(&tx).await
    }
    .await;
    finish(&previous, seeded)
}

pub async fn read_legacy() -> Result<Option<String>, StoreError> {
    let db = match open_at(PREVIOUS_SCHEMA).await {
        Ok(db) => db,
        Err(_) => open().await?,
    };
    let read = async {
        let tx = db
            .transaction_with_str_and_mode(WORKSPACES, IdbTransactionMode::Readonly)
            .map_err(js_error)?;
        let json = get_text(&object_store(&tx, WORKSPACES)?, LEGACY_KEY).await;
        if json.is_err() {
            abort_transaction(&tx).await;
            return json;
        }
        transaction_done(&tx).await?;
        json
    }
    .await;
    finish(&db, read)
}

pub async fn migrate_legacy() -> Result<WorkspaceRecord, StoreError> {
    let json = read_legacy().await?.ok_or(StoreError::Missing)?;
    let record = migrate_v1(&json)?;
    let db = open().await?;
    let migrated = persist(&db, &record, None).await.map(|()| record);
    finish(&db, migrated)
}

pub async fn seed_previous_schema(json: &str) -> Result<WorkspaceRecord, StoreError> {
    seed_legacy_without_upgrade(json).await?;
    migrate_legacy().await
}

pub async fn commit(
    actor: Id,
    command: Command,
    expected_revision: u64,
) -> Result<WorkspaceRecord, StoreError> {
    let db = open().await?;
    let committed = async {
        let mut record = read_record(&db, command.workspace).await?;
        if record.revision != expected_revision || command.expected_revision != expected_revision {
            return Err(StoreError::Stale {
                current: record.revision,
            });
        }
        let mut live = replay(&record)?;
        let revision = live.apply(actor, command.clone())?;
        record.log.push(LogEntry { actor, command });
        record.revision = revision;
        record.schema = SCHEMA_VERSION;
        persist(&db, &record, Some(expected_revision)).await?;
        Ok(record)
    }
    .await;
    finish(&db, committed)
}

pub async fn items(workspace: Id, actor: Id, project: Id) -> Result<Vec<ItemSnapshot>, StoreError> {
    let db = open().await?;
    let loaded = read_record(&db, workspace).await;
    finish(&db, loaded).and_then(|record| {
        let live = replay(&record)?;
        ordered_items(&live, workspace, actor, project)
    })
}

pub async fn current_schema() -> Result<u32, StoreError> {
    let db = open().await?;
    let version = db.version() as u32;
    finish(&db, Ok(version))
}
