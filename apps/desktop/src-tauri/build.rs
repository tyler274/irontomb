fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "load_board",
            "save_board",
            "move_item",
            "import_browser_backup",
            "export_indexeddb",
            "select_restore_destination",
            "restore_backup",
        ]),
    ))
    .expect("failed to run tauri-build");
}
