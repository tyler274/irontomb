use irontomb_desktop_ipc::native::{
    NativeShell, RUNNING_VERSION, UpdateOffer, parse_link, sign_update,
};

const COLD_START: &str = "irontomb://workspace/1/issues/IT-40";
const UNSUPPORTED: &str = "https://evil.example/workspace/1/issues/IT-40";

#[test]
fn native_cold_start_issue_link_focuses_workspace_once() {
    let mut shell = NativeShell::cold_start(Some(COLD_START)).unwrap();
    assert_eq!(shell.focused_workspace, Some(1));
    assert_eq!(shell.focused_issue, Some(40));
    assert_eq!(shell.focus_count, 1);
    assert!(shell.visible);
    shell.open_link(COLD_START).unwrap();
    assert_eq!(shell.focus_count, 1);
    assert_eq!(shell.focused_workspace, Some(1));
}

#[test]
fn native_unsupported_url_does_not_change_focus() {
    let mut shell = NativeShell::cold_start(Some(COLD_START)).unwrap();
    let before = shell.clone();
    assert_eq!(parse_link(UNSUPPORTED).unwrap_err(), "Unsupported URL");
    assert_eq!(shell.open_link(UNSUPPORTED).unwrap_err(), "Unsupported URL");
    assert_eq!(
        shell.open_link("javascript:alert(1)").unwrap_err(),
        "Unsupported URL"
    );
    assert_eq!(
        shell
            .open_link("irontomb://workspace/1/issues/IT-40?next=https://evil.example")
            .unwrap_err(),
        "Unsupported URL"
    );
    assert_eq!(shell.focused_workspace, before.focused_workspace);
    assert_eq!(shell.focused_issue, before.focused_issue);
    assert_eq!(shell.focus_count, before.focus_count);
}

#[test]
fn native_muted_notification_is_not_delivered() {
    let mut shell = NativeShell::default();
    assert!(shell.notify("item moved"));
    assert_eq!(shell.delivered, ["item moved"]);
    shell.prefs.muted = true;
    assert!(!shell.notify("muted event"));
    assert_eq!(shell.delivered, ["item moved"]);
    shell.prefs.muted = false;
    shell.prefs.enabled = false;
    assert!(!shell.notify("disabled event"));
    assert_eq!(shell.delivered, ["item moved"]);
}

#[test]
fn native_dirty_draft_survives_hide_and_reopen() {
    let mut shell = NativeShell::cold_start(Some(COLD_START)).unwrap();
    shell.set_draft(40, "unsaved title");
    shell.apply_shortcut("CmdOrCtrl+W").unwrap();
    assert!(!shell.visible);
    assert_eq!(shell.draft.as_ref().unwrap().text, "unsaved title");
    shell.reopen();
    assert!(shell.visible);
    assert_eq!(shell.draft.as_ref().unwrap().item, 40);
    assert_eq!(shell.draft.as_ref().unwrap().text, "unsaved title");
}

#[test]
fn native_shortcuts_and_notification_settings_are_respected() {
    let mut shell = NativeShell::default();
    shell.apply_shortcut("CmdOrCtrl+Shift+M").unwrap();
    assert!(shell.prefs.muted);
    assert!(!shell.notify("after mute shortcut"));
    shell.shortcuts_enabled = false;
    assert_eq!(
        shell.apply_shortcut("CmdOrCtrl+W").unwrap_err(),
        "Shortcuts disabled"
    );
    assert!(shell.visible);
}

#[test]
fn native_invalid_update_signature_keeps_running_version() {
    let mut shell = NativeShell::default();
    let payload = b"synthetic-update";
    let invalid = UpdateOffer {
        version: "0.1.1".into(),
        payload: payload.to_vec(),
        signature: "00".repeat(32),
    };
    assert_eq!(
        shell.apply_update(&invalid).unwrap_err(),
        "Invalid update signature"
    );
    assert_eq!(shell.running_version, RUNNING_VERSION);
    assert_eq!(shell.accepted_update, None);

    let valid = UpdateOffer {
        version: "0.1.1".into(),
        payload: payload.to_vec(),
        signature: sign_update("0.1.1", payload),
    };
    shell.apply_update(&valid).unwrap();
    assert_eq!(shell.accepted_update.as_deref(), Some("0.1.1"));
    assert_eq!(shell.running_version, RUNNING_VERSION);
}
