//! Native navigation, notifications, tray lifecycle and signed updates.
//! Untrusted links and update payloads are parsed here before the window moves.

#![forbid(unsafe_code)]

use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use url::Url;

pub const APP_SCHEME: &str = "irontomb";
pub const RUNNING_VERSION: &str = env!("CARGO_PKG_VERSION");
const UPDATE_KEY: &[u8] = b"irontomb-desktop-update-v1";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkspaceTarget {
    pub workspace: u64,
    pub issue: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NativeLink {
    Workspace(WorkspaceTarget),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Shortcut {
    FocusWorkspace,
    HideWindow,
    ToggleMute,
    NewItem,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NotificationPrefs {
    pub muted: bool,
    pub enabled: bool,
}

impl Default for NotificationPrefs {
    fn default() -> Self {
        Self {
            muted: false,
            enabled: true,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Draft {
    pub item: u64,
    pub text: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UpdateOffer {
    pub version: String,
    pub payload: Vec<u8>,
    pub signature: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeShell {
    pub visible: bool,
    pub focused_workspace: Option<u64>,
    pub focused_issue: Option<u64>,
    pub focus_count: u32,
    pub prefs: NotificationPrefs,
    pub shortcuts_enabled: bool,
    pub draft: Option<Draft>,
    pub delivered: Vec<String>,
    pub running_version: String,
    pub accepted_update: Option<String>,
    seen_links: BTreeSet<String>,
}

impl Default for NativeShell {
    fn default() -> Self {
        Self {
            visible: true,
            focused_workspace: None,
            focused_issue: None,
            focus_count: 0,
            prefs: NotificationPrefs::default(),
            shortcuts_enabled: true,
            draft: None,
            delivered: Vec::new(),
            running_version: RUNNING_VERSION.into(),
            accepted_update: None,
            seen_links: BTreeSet::new(),
        }
    }
}

pub fn parse_link(raw: &str) -> Result<NativeLink, String> {
    let url = Url::parse(raw).map_err(|_| "Unsupported URL".to_string())?;
    if url.scheme() != APP_SCHEME {
        return Err("Unsupported URL".into());
    }
    if url.username() != "" || url.password().is_some() || url.port().is_some() {
        return Err("Unsupported URL".into());
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err("Unsupported URL".into());
    }
    let host = url.host_str().ok_or("Unsupported URL")?;
    if host != "workspace" {
        return Err("Unsupported URL".into());
    }
    let mut parts = url
        .path_segments()
        .ok_or("Unsupported URL")?
        .filter(|part| !part.is_empty());
    let workspace = parse_id(parts.next().ok_or("Unsupported URL")?)?;
    let issue = match parts.next() {
        None => None,
        Some("issues") => {
            let token = parts.next().ok_or("Unsupported URL")?;
            Some(parse_issue(token)?)
        }
        Some(_) => return Err("Unsupported URL".into()),
    };
    if parts.next().is_some() {
        return Err("Unsupported URL".into());
    }
    Ok(NativeLink::Workspace(WorkspaceTarget { workspace, issue }))
}

fn parse_id(value: &str) -> Result<u64, String> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("Unsupported URL".into());
    }
    let parsed = value.parse::<u64>().map_err(|_| "Unsupported URL")?;
    if parsed == 0 {
        return Err("Unsupported URL".into());
    }
    Ok(parsed)
}

fn parse_issue(token: &str) -> Result<u64, String> {
    let digits = token.strip_prefix("IT-").unwrap_or(token);
    parse_id(digits)
}

pub fn shortcut_from_accelerator(accelerator: &str) -> Option<Shortcut> {
    match accelerator {
        "CmdOrCtrl+1" => Some(Shortcut::FocusWorkspace),
        "CmdOrCtrl+W" => Some(Shortcut::HideWindow),
        "CmdOrCtrl+Shift+M" => Some(Shortcut::ToggleMute),
        "CmdOrCtrl+N" => Some(Shortcut::NewItem),
        _ => None,
    }
}

pub fn sign_update(version: &str, payload: &[u8]) -> String {
    hex(&hmac_sha256(UPDATE_KEY, &update_message(version, payload)))
}

pub fn verify_update(offer: &UpdateOffer) -> Result<(), String> {
    if offer.version.is_empty() || offer.version == RUNNING_VERSION {
        return Err("Invalid update".into());
    }
    let expected = sign_update(&offer.version, &offer.payload);
    if !constant_eq(expected.as_bytes(), offer.signature.as_bytes()) {
        return Err("Invalid update signature".into());
    }
    Ok(())
}

fn update_message(version: &str, payload: &[u8]) -> Vec<u8> {
    let mut message = version.as_bytes().to_vec();
    message.push(0);
    message.extend_from_slice(payload);
    message
}

fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut key_block = [0u8; BLOCK];
    if key.len() > BLOCK {
        key_block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; BLOCK];
    let mut opad = [0x5cu8; BLOCK];
    for index in 0..BLOCK {
        ipad[index] ^= key_block[index];
        opad[index] ^= key_block[index];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(message);
    let inner_hash = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    outer.finalize().into()
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn constant_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |diff, (a, b)| diff | (a ^ b))
        == 0
}

impl NativeShell {
    pub fn cold_start(link: Option<&str>) -> Result<Self, String> {
        let mut shell = Self::default();
        if let Some(link) = link {
            shell.open_link(link)?;
        }
        Ok(shell)
    }

    pub fn open_link(&mut self, raw: &str) -> Result<WorkspaceTarget, String> {
        let NativeLink::Workspace(target) = parse_link(raw)?;
        if self.seen_links.insert(raw.to_string()) {
            self.focused_workspace = Some(target.workspace);
            self.focused_issue = target.issue;
            self.focus_count = self.focus_count.saturating_add(1);
            self.visible = true;
        }
        Ok(target)
    }

    pub fn apply_shortcut(&mut self, accelerator: &str) -> Result<Shortcut, String> {
        if !self.shortcuts_enabled {
            return Err("Shortcuts disabled".into());
        }
        let shortcut = shortcut_from_accelerator(accelerator).ok_or("Unknown shortcut")?;
        match shortcut {
            Shortcut::FocusWorkspace => {
                if let Some(workspace) = self.focused_workspace {
                    self.focused_workspace = Some(workspace);
                    self.visible = true;
                }
            }
            Shortcut::HideWindow => self.hide(),
            Shortcut::ToggleMute => self.prefs.muted = !self.prefs.muted,
            Shortcut::NewItem => {}
        }
        Ok(shortcut)
    }

    pub fn hide(&mut self) {
        self.visible = false;
    }

    pub fn reopen(&mut self) {
        self.visible = true;
    }

    pub fn set_draft(&mut self, item: u64, text: impl Into<String>) {
        self.draft = Some(Draft {
            item,
            text: text.into(),
        });
    }

    pub fn notify(&mut self, title: &str) -> bool {
        if !self.prefs.enabled || self.prefs.muted {
            return false;
        }
        self.delivered.push(title.to_string());
        true
    }

    pub fn apply_update(&mut self, offer: &UpdateOffer) -> Result<(), String> {
        let before = self.running_version.clone();
        if let Err(error) = verify_update(offer) {
            self.running_version = before;
            return Err(error);
        }
        self.accepted_update = Some(offer.version.clone());
        self.running_version = before;
        Ok(())
    }
}

pub fn attach(app: &tauri::App) -> Result<(), String> {
    use tauri::menu::{MenuBuilder, MenuItemBuilder};
    use tauri::tray::TrayIconBuilder;
    use tauri::{Manager, WindowEvent};

    let handle = app.handle();
    let show = MenuItemBuilder::with_id("show", "Show")
        .accelerator("CmdOrCtrl+1")
        .build(handle)
        .map_err(|error| error.to_string())?;
    let hide = MenuItemBuilder::with_id("hide", "Hide")
        .accelerator("CmdOrCtrl+W")
        .build(handle)
        .map_err(|error| error.to_string())?;
    let mute = MenuItemBuilder::with_id("mute", "Mute notifications")
        .accelerator("CmdOrCtrl+Shift+M")
        .build(handle)
        .map_err(|error| error.to_string())?;
    let menu = MenuBuilder::new(handle)
        .item(&show)
        .item(&hide)
        .item(&mute)
        .build()
        .map_err(|error| error.to_string())?;
    app.set_menu(menu).map_err(|error| error.to_string())?;

    let tray_menu = MenuBuilder::new(handle)
        .item(&show)
        .item(&hide)
        .build()
        .map_err(|error| error.to_string())?;
    let mut tray = TrayIconBuilder::new().menu(&tray_menu);
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app).map_err(|error| error.to_string())?;

    app.on_menu_event(|app, event| {
        let Some(shell) = app.try_state::<std::sync::Mutex<NativeShell>>() else {
            return;
        };
        let Ok(mut shell) = shell.lock() else {
            return;
        };
        match event.id().as_ref() {
            "show" => {
                let _ = shell.apply_shortcut("CmdOrCtrl+1");
                shell.reopen();
            }
            "hide" => {
                let _ = shell.apply_shortcut("CmdOrCtrl+W");
            }
            "mute" => {
                let _ = shell.apply_shortcut("CmdOrCtrl+Shift+M");
            }
            _ => {}
        }
        if let Some(window) = app.get_webview_window(crate::MAIN_WINDOW) {
            if shell.visible {
                let _ = window.show();
                let _ = window.set_focus();
            } else {
                let _ = window.hide();
            }
        }
    });

    if let Some(window) = app.get_webview_window(crate::MAIN_WINDOW) {
        let handle = app.handle().clone();
        window.on_window_event(move |event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if let Some(shell) = handle.try_state::<std::sync::Mutex<NativeShell>>()
                    && let Ok(mut shell) = shell.lock()
                {
                    shell.hide();
                }
                if let Some(window) = handle.get_webview_window(crate::MAIN_WINDOW) {
                    let _ = window.hide();
                }
            }
        });
    }

    if let Some(link) = std::env::args().skip(1).find(|arg| arg.contains("://"))
        && let Some(shell) = app.try_state::<std::sync::Mutex<NativeShell>>()
        && let Ok(mut shell) = shell.lock()
    {
        let _ = shell.open_link(&link);
    }
    Ok(())
}
