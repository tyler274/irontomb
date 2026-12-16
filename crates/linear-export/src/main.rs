//! Run `irontomb-linear-export /absolute/private/new-directory` on Unix with
//! LINEAR_API_KEY in the environment and Python 3 installed. Reuse the path to
//! resume or verify; use a fresh path for a new observation. The snapshot is
//! private plaintext, not an encrypted backup. Completion covers only the four
//! accessible top-level connections, not nested assets or reconciliation.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;
use uuid::Uuid;

const CONNECTIONS: [(&str, &str); 4] = [
    ("teams", "id key name archivedAt"),
    (
        "projects",
        "id name description url archivedAt teams { nodes { id } pageInfo { hasNextPage } }",
    ),
    (
        "issues",
        "id identifier title description url priority createdAt updatedAt archivedAt state { id name type } team { id } project { id } assignee { id } parent { id } cycle { id } labels { nodes { id name } pageInfo { hasNextPage } }",
    ),
    (
        "comments",
        "id body createdAt updatedAt archivedAt user { id } issue { id }",
    ),
];

#[derive(Debug, PartialEq)]
enum Failure {
    Storage,
    Integrity,
    Incomplete,
    Access,
    RetryLater,
}
type Result<T> = std::result::Result<T, Failure>;
impl From<std::io::Error> for Failure {
    fn from(_: std::io::Error) -> Self {
        Self::Storage
    }
}
impl From<serde_json::Error> for Failure {
    fn from(_: serde_json::Error) -> Self {
        Self::Integrity
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Snapshot {
    viewer: Option<String>,
    organization: Option<String>,
    finished_connections: usize,
    cursor: Option<String>,
    seen: BTreeSet<String>,
    entities: BTreeMap<String, BTreeMap<String, Value>>,
}

// A single atomic unit prevents a durable cursor from outrunning its rows.
#[derive(Serialize, Deserialize)]
struct Artifact {
    version: u8,
    sha256: String,
    snapshot: Snapshot,
}
fn digest(snapshot: &Snapshot) -> Result<String> {
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(snapshot)?)
    ))
}

struct DirectoryLock(File);

impl Drop for DirectoryLock {
    fn drop(&mut self) {
        // A concurrent fork can retain the open file description until exec.
        // Closing our descriptor alone would leave the next writer locked out.
        if self.0.unlock().is_err() {
            eprintln!("Failed to unlock snapshot directory");
        }
    }
}

#[cfg(unix)]
fn private_dir(path: &Path) -> Result<(PathBuf, DirectoryLock)> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    if !path.is_absolute() {
        return Err(Failure::Storage);
    }
    let parent = path.parent().ok_or(Failure::Storage)?.canonicalize()?;
    // Rebuild the final component: lstat follows a symlink ending in `/`.
    let path = parent.join(path.file_name().ok_or(Failure::Storage)?);
    if parent
        .ancestors()
        .any(|p| !matches!(p.join(".git").try_exists(), Ok(false)))
    {
        return Err(Failure::Storage);
    }
    if !path.try_exists()? {
        fs::DirBuilder::new().mode(0o700).create(&path)?;
        File::open(parent)?.sync_all()?;
    }
    let metadata = path.symlink_metadata()?;
    if !metadata.is_dir()
        || metadata.mode() & 0o077 != 0
        || path.canonicalize()? != path
        || path.join(".git").try_exists()?
    {
        return Err(Failure::Storage);
    }
    let dir = File::open(&path)?;
    dir.try_lock().map_err(|_| Failure::Storage)?;
    Ok((path, DirectoryLock(dir)))
}

#[cfg(not(unix))]
fn private_dir(_: &Path) -> Result<(PathBuf, DirectoryLock)> {
    Err(Failure::Storage)
}

fn load(path: &Path) -> Result<Snapshot> {
    let meta = match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Snapshot::default()),
        other => other?,
    };
    if !meta.is_file() {
        return Err(Failure::Storage);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.mode() & 0o077 != 0 || meta.nlink() != 1 {
            return Err(Failure::Storage);
        }
    }
    let artifact: Artifact = serde_json::from_reader(File::open(path)?)?;
    if artifact.version != 1 || artifact.sha256 != digest(&artifact.snapshot)? {
        return Err(Failure::Integrity);
    }
    artifact.snapshot.validate_progress()?;
    for (kind, rows) in &artifact.snapshot.entities {
        for (id, node) in rows {
            if validate_row(kind, node).as_ref() != Ok(id) {
                return Err(Failure::Integrity);
            }
        }
    }
    Ok(artifact.snapshot)
}

#[derive(Deserialize)]
struct Response {
    status: u16,
    #[serde(default)]
    delay: u64,
    #[serde(default)]
    body: Value,
}

fn request(payload: &Value) -> Result<Response> {
    let mut child = Command::new("python3")
        .args(["-I", "-S", "-c", include_str!("transport.py")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let sent = child
        .stdin
        .take()
        .ok_or(Failure::Storage)?
        .write_all(&serde_json::to_vec(payload)?);
    let output = child.wait_with_output()?;
    if sent.is_err() || !output.status.success() {
        return Err(Failure::RetryLater);
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn fetch(
    payload: &Value,
    read: &mut impl FnMut(&Value) -> Result<Response>,
    sleep: &mut impl FnMut(Duration),
) -> Result<Value> {
    for attempt in 0..=3 {
        let delay = match read(payload) {
            Err(Failure::RetryLater) => 0,
            Err(e) => return Err(e),
            Ok(reply) => {
                let errors = reply.body.get("errors");
                let limited = errors.and_then(Value::as_array).is_some_and(|list| {
                    !list.is_empty()
                        && list
                            .iter()
                            .all(|e| e["extensions"]["code"] == "RATELIMITED")
                });
                match reply.status {
                    401 | 403 => return Err(Failure::Access),
                    429 | 500 | 502 | 503 | 504 => (),
                    200 | 400 if limited => (),
                    200 if errors.is_none() => return Ok(reply.body),
                    _ => return Err(Failure::Incomplete),
                }
                reply.delay
            }
        };
        if attempt == 3 || delay > 60 {
            break;
        }
        sleep(Duration::from_secs(delay.max(1 << attempt)));
    }
    Err(Failure::RetryLater)
}

fn uuid(value: &Value) -> Result<String> {
    let id = value.as_str().ok_or(Failure::Incomplete)?;
    Ok(Uuid::parse_str(id)
        .map_err(|_| Failure::Incomplete)?
        .to_string())
}

fn require_strings(node: &Value, fields: &[&str]) -> Result<()> {
    if fields.iter().all(|field| node[*field].is_string()) {
        Ok(())
    } else {
        Err(Failure::Incomplete)
    }
}

// A selected nullable field may be explicitly null, never absent.
fn nullable_string(node: &Value, field: &str) -> Result<()> {
    match node.get(field) {
        Some(Value::Null | Value::String(_)) => Ok(()),
        _ => Err(Failure::Incomplete),
    }
}

fn nullable_references(node: &Value, fields: &[&str]) -> Result<()> {
    for field in fields {
        let reference = node.get(*field).ok_or(Failure::Incomplete)?;
        if !reference.is_null() {
            uuid(&reference["id"])?;
        }
    }
    Ok(())
}

fn validate_row(kind: &str, node: &Value) -> Result<String> {
    let id = uuid(&node["id"])?;
    nullable_string(node, "archivedAt")?;
    let connection = match kind {
        "teams" => {
            require_strings(node, &["key", "name"])?;
            return Ok(id);
        }
        "comments" => {
            require_strings(node, &["body", "createdAt", "updatedAt"])?;
            nullable_references(node, &["user", "issue"])?;
            return Ok(id);
        }
        "projects" => {
            require_strings(node, &["name", "description", "url"])?;
            &node["teams"]
        }
        "issues" => {
            require_strings(
                node,
                &["identifier", "title", "url", "createdAt", "updatedAt"],
            )?;
            nullable_string(node, "description")?;
            if !node["priority"].is_number() {
                return Err(Failure::Incomplete);
            }
            uuid(&node["state"]["id"])?;
            require_strings(&node["state"], &["name", "type"])?;
            uuid(&node["team"]["id"])?;
            nullable_references(node, &["project", "assignee", "parent", "cycle"])?;
            &node["labels"]
        }
        _ => return Err(Failure::Incomplete),
    };
    if connection["pageInfo"]["hasNextPage"] != false {
        return Err(Failure::Incomplete);
    }
    for row in connection["nodes"].as_array().ok_or(Failure::Incomplete)? {
        uuid(&row["id"])?;
        if kind == "issues" && !row["name"].is_string() {
            return Err(Failure::Incomplete);
        }
    }
    Ok(id)
}

impl Snapshot {
    fn validate_progress(&self) -> Result<()> {
        // Only accepted pages are persisted. Even an empty page creates a map
        // and binds both identities. The pristine state exists only in memory.
        for identity in [&self.viewer, &self.organization] {
            let id = identity.as_deref().ok_or(Failure::Integrity)?;
            if Uuid::parse_str(id)
                .map_err(|_| Failure::Integrity)?
                .to_string()
                != id
            {
                return Err(Failure::Integrity);
            }
        }
        let finished = self.finished_connections;
        let started = match &self.cursor {
            Some(cursor)
                if finished < CONNECTIONS.len()
                    && self.seen.contains(cursor)
                    && !self.seen.contains("") =>
            {
                finished + 1
            }
            None if self.seen.is_empty() => finished,
            _ => return Err(Failure::Integrity),
        };
        let prefix = CONNECTIONS.get(..started).ok_or(Failure::Integrity)?;
        if prefix.is_empty()
            || self.entities.len() != started
            || prefix
                .iter()
                .any(|(kind, _)| !self.entities.contains_key(*kind))
        {
            return Err(Failure::Integrity);
        }
        Ok(())
    }

    fn accept(&mut self, kind: &str, data: &Value) -> Result<()> {
        let viewer = uuid(&data["viewer"]["id"])?;
        let org = uuid(&data["viewer"]["organization"]["id"])?;
        if self.viewer.get_or_insert(viewer.clone()) != &viewer
            || self.organization.get_or_insert(org.clone()) != &org
        {
            return Err(Failure::Access);
        }
        let page = &data[kind];
        let info = &page["pageInfo"];
        let rows = page["nodes"]
            .as_array()
            .ok_or(Failure::Incomplete)?
            .iter()
            .map(|node| Ok((validate_row(kind, node)?, node.clone())))
            .collect::<Result<Vec<_>>>()?;
        if info["hasNextPage"].as_bool().ok_or(Failure::Incomplete)? {
            let next = info["endCursor"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or(Failure::Incomplete)?;
            if !self.seen.insert(next.into()) {
                return Err(Failure::Incomplete);
            }
            self.cursor = Some(next.into());
        } else {
            self.finished_connections += 1;
            self.cursor = None;
            self.seen.clear();
        }
        self.entities.entry(kind.into()).or_default().extend(rows);
        Ok(())
    }
}

fn capture(
    root: &Path,
    mut read: impl FnMut(&Value) -> Result<Response>,
    mut sleep: impl FnMut(Duration),
) -> Result<Snapshot> {
    let (root, dir) = private_dir(root)?;
    let path = root.join("snapshot.json");
    let mut state = load(&path)?;
    while let Some((kind, fields)) = CONNECTIONS.get(state.finished_connections) {
        let query = format!(
            "query Snapshot($after: String) {{ viewer {{ id organization {{ id }} }} {kind}(first: 50, after: $after, includeArchived: true) {{ nodes {{ {fields} }} pageInfo {{ hasNextPage endCursor }} }} }}"
        );
        let payload = json!({"query":query,"variables":{"after":state.cursor}});
        let body = fetch(&payload, &mut read, &mut sleep)?;
        state.accept(kind, &body["data"])?;
        state.validate_progress()?;
        let artifact = Artifact {
            version: 1,
            sha256: digest(&state)?,
            snapshot: state,
        };
        let mut tmp = tempfile::NamedTempFile::new_in(&root)?;
        serde_json::to_writer(&mut tmp, &artifact)?;
        tmp.as_file().sync_all()?;
        tmp.persist(&path).map_err(|_| Failure::Storage)?;
        dir.0.sync_all()?;
        state = artifact.snapshot;
    }
    if state.finished_connections != CONNECTIONS.len() {
        return Err(Failure::Integrity);
    }
    Ok(state)
}

fn main() -> ExitCode {
    let Some(path) = std::env::args_os().nth(1) else {
        eprintln!("usage: irontomb-linear-export /absolute/private-directory");
        return ExitCode::FAILURE;
    };
    if std::env::var_os("CI").is_some() {
        return ExitCode::FAILURE;
    }
    let counts = capture(Path::new(&path), request, std::thread::sleep).and_then(|state| {
        CONNECTIONS
            .into_iter()
            .map(|(kind, _)| {
                let rows = state.entities.get(kind).ok_or(Failure::Integrity)?;
                Ok((kind, rows.len()))
            })
            .collect::<Result<Vec<_>>>()
    });
    match counts {
        Ok(counts) => {
            for (kind, count) in counts {
                println!("{kind}: {count}");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Snapshot incomplete: {error:?}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(all(test, unix))]
#[path = "../../../tests/linear/export/capture.rs"]
mod tests;
