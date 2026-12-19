Synthetic IndexedDB fixtures for I12.

`previous_schema_v1.json` is a previous-schema workspace with two items that share rank 7. Browser tests live in `crates/indexeddb/tests/storage.rs` and run with:

```sh
cd crates/indexeddb && wasm-pack test --headless --chrome
```

The fixture contains no private exports, credentials or hosted workspace data.
