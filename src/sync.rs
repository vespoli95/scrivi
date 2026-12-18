use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::store::{valid_category_height, valid_category_icon, valid_category_width};
use crate::theme::{valid_app_theme, valid_category_color, DEFAULT_THEME};
use crate::updates::{CancelSignal, APP_VERSION};

pub const SYNC_SCHEMA_VERSION: u32 = 1;
pub const SYNC_GIST_FILENAME: &str = "scrivi-sync.json";
pub const DEFAULT_GITHUB_API_BASE: &str = "https://api.github.com";
const MAX_GIST_RESPONSE_BYTES: u64 = 16 << 20;
const AUTO_SYNC_INTERVAL: Duration = Duration::from_secs(30);

pub fn now_utc_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncTheme {
    pub value: String,
    pub updated_at: i64,
}

impl Default for SyncTheme {
    fn default() -> Self {
        Self {
            value: DEFAULT_THEME.to_string(),
            updated_at: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncCategory {
    pub sync_id: String,
    pub name: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub color: String,
    pub position: i64,
    #[serde(default)]
    pub width: Option<i64>,
    #[serde(default)]
    pub height: Option<i64>,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncTodo {
    pub sync_id: String,
    pub title: String,
    pub done: bool,
    pub category_sync_id: String,
    #[serde(default)]
    pub parent_sync_id: Option<String>,
    pub position: i64,
    #[serde(default)]
    pub high_priority: bool,
    #[serde(default)]
    pub completed_at: Option<i64>,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncCompletedItem {
    pub sync_id: String,
    pub title: String,
    #[serde(default)]
    pub category_name: String,
    #[serde(default)]
    pub category_icon: String,
    pub completed_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncTombstone {
    pub entity_type: String,
    pub sync_id: String,
    pub deleted_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncSnapshot {
    pub schema_version: u32,
    #[serde(default)]
    pub theme: SyncTheme,
    #[serde(default)]
    pub categories: Vec<SyncCategory>,
    #[serde(default)]
    pub todos: Vec<SyncTodo>,
    #[serde(default)]
    pub completed_items: Vec<SyncCompletedItem>,
    #[serde(default)]
    pub tombstones: Vec<SyncTombstone>,
}

impl Default for SyncSnapshot {
    fn default() -> Self {
        Self {
            schema_version: SYNC_SCHEMA_VERSION,
            theme: SyncTheme::default(),
            categories: Vec::new(),
            todos: Vec::new(),
            completed_items: Vec::new(),
            tombstones: Vec::new(),
        }
    }
}

impl SyncSnapshot {
    pub fn canonicalize(&mut self) {
        self.schema_version = SYNC_SCHEMA_VERSION;
        self.categories
            .sort_by(|a, b| a.position.cmp(&b.position).then_with(|| a.sync_id.cmp(&b.sync_id)));
        self.todos.sort_by(|a, b| {
            a.category_sync_id
                .cmp(&b.category_sync_id)
                .then_with(|| a.parent_sync_id.cmp(&b.parent_sync_id))
                .then_with(|| a.position.cmp(&b.position))
                .then_with(|| a.sync_id.cmp(&b.sync_id))
        });
        self.completed_items.sort_by(|a, b| {
            b.completed_at
                .cmp(&a.completed_at)
                .then_with(|| a.sync_id.cmp(&b.sync_id))
        });
        self.tombstones.sort_by(|a, b| {
            a.entity_type
                .cmp(&b.entity_type)
                .then_with(|| a.sync_id.cmp(&b.sync_id))
        });
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncConfig {
    pub token: String,
    pub gist_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncStatus {
    Disabled,
    Idle { last_synced_ms: Option<i64> },
    Syncing,
    Error(String),
}

/// Deterministic offline-first LWW + tombstone merge across local and remote snapshots.
pub fn merge_snapshots(local: &SyncSnapshot, remote: &SyncSnapshot) -> SyncSnapshot {
    let mut theme = if local.theme.updated_at > remote.theme.updated_at {
        local.theme.clone()
    } else {
        remote.theme.clone()
    };
    if !valid_app_theme(&theme.value) {
        theme.value = DEFAULT_THEME.to_string();
    }

    let mut tombstone_map: BTreeMap<(String, String), i64> = BTreeMap::new();
    for t in local.tombstones.iter().chain(remote.tombstones.iter()) {
        if t.sync_id.is_empty()
            || (t.entity_type != "category"
                && t.entity_type != "todo"
                && t.entity_type != "completed_item")
        {
            continue;
        }
        let key = (t.entity_type.clone(), t.sync_id.clone());
        tombstone_map
            .entry(key)
            .and_modify(|existing| *existing = (*existing).max(t.deleted_at))
            .or_insert(t.deleted_at);
    }

    // Merge categories by sync_id (LWW, tie-break remote)
    let mut cat_by_id: HashMap<String, SyncCategory> = HashMap::new();
    for cat in &remote.categories {
        if cat.sync_id.is_empty() {
            continue;
        }
        cat_by_id
            .entry(cat.sync_id.clone())
            .and_modify(|existing| {
                if cat.updated_at > existing.updated_at {
                    *existing = cat.clone();
                }
            })
            .or_insert_with(|| cat.clone());
    }
    for cat in &local.categories {
        if cat.sync_id.is_empty() {
            continue;
        }
        cat_by_id
            .entry(cat.sync_id.clone())
            .and_modify(|existing| {
                if cat.updated_at > existing.updated_at {
                    *existing = cat.clone();
                }
            })
            .or_insert_with(|| cat.clone());
    }

    let mut live_categories: Vec<SyncCategory> = cat_by_id
        .into_values()
        .filter_map(|mut cat| {
            let deleted_at = tombstone_map
                .get(&("category".to_string(), cat.sync_id.clone()))
                .copied();
            if deleted_at.is_some_and(|d| d >= cat.updated_at) {
                return None;
            }
            cat.name = cat.name.trim().to_string();
            if cat.name.is_empty() {
                return None;
            }
            if !valid_category_icon(&cat.icon) {
                cat.icon.clear();
            }
            if !valid_category_color(&cat.color) {
                cat.color.clear();
            }
            if !valid_category_width(cat.width) {
                cat.width = None;
            }
            if !valid_category_height(cat.height) {
                cat.height = None;
            }
            Some(cat)
        })
        .collect();

    // Deduplicate case-insensitive category names (oldest/smallest sync_id wins)
    live_categories.sort_by(|a, b| {
        a.updated_at
            .cmp(&b.updated_at)
            .then_with(|| a.sync_id.cmp(&b.sync_id))
    });
    let mut seen_names: HashMap<String, (String, i64)> = HashMap::new();
    let mut category_remap: HashMap<String, String> = HashMap::new();
    let mut surviving_categories: Vec<SyncCategory> = Vec::with_capacity(live_categories.len());
    for cat in live_categories {
        let lower = cat.name.to_lowercase();
        if let Some((winner_id, winner_updated_at)) = seen_names.get(&lower) {
            category_remap.insert(cat.sync_id.clone(), winner_id.clone());
            let delete_ts = cat.updated_at.max(*winner_updated_at);
            tombstone_map
                .entry(("category".to_string(), cat.sync_id))
                .and_modify(|d| *d = (*d).max(delete_ts))
                .or_insert(delete_ts);
        } else {
            seen_names.insert(lower, (cat.sync_id.clone(), cat.updated_at));
            surviving_categories.push(cat);
        }
    }
    let valid_cat_ids: HashSet<String> = surviving_categories
        .iter()
        .map(|c| c.sync_id.clone())
        .collect();

    // Merge todos by sync_id (LWW, tie-break remote)
    let mut todo_by_id: HashMap<String, SyncTodo> = HashMap::new();
    for todo in &remote.todos {
        if todo.sync_id.is_empty() {
            continue;
        }
        todo_by_id
            .entry(todo.sync_id.clone())
            .and_modify(|existing| {
                if todo.updated_at > existing.updated_at {
                    *existing = todo.clone();
                }
            })
            .or_insert_with(|| todo.clone());
    }
    for todo in &local.todos {
        if todo.sync_id.is_empty() {
            continue;
        }
        todo_by_id
            .entry(todo.sync_id.clone())
            .and_modify(|existing| {
                if todo.updated_at > existing.updated_at {
                    *existing = todo.clone();
                }
            })
            .or_insert_with(|| todo.clone());
    }

    let mut live_todos: HashMap<String, SyncTodo> = todo_by_id
        .into_values()
        .filter_map(|mut todo| {
            let deleted_at = tombstone_map
                .get(&("todo".to_string(), todo.sync_id.clone()))
                .copied();
            if deleted_at.is_some_and(|d| d >= todo.updated_at) {
                return None;
            }
            if let Some(mapped) = category_remap.get(&todo.category_sync_id) {
                todo.category_sync_id = mapped.clone();
            }
            if !valid_cat_ids.contains(&todo.category_sync_id) {
                return None;
            }
            todo.title = todo.title.trim().to_string();
            if todo.title.is_empty() {
                return None;
            }
            todo.completed_at = todo
                .done
                .then_some(todo.completed_at.unwrap_or(todo.updated_at));
            Some((todo.sync_id.clone(), todo))
        })
        .collect();

    // Enforce max nesting depth = 1 and matching category with parent
    let parent_meta: HashMap<String, (String, Option<String>)> = live_todos
        .iter()
        .map(|(id, t)| (id.clone(), (t.category_sync_id.clone(), t.parent_sync_id.clone())))
        .collect();
    for todo in live_todos.values_mut() {
        if let Some(pid) = &todo.parent_sync_id {
            let valid_parent = pid != &todo.sync_id
                && parent_meta
                    .get(pid)
                    .is_some_and(|(p_cat, p_parent)| {
                        p_cat == &todo.category_sync_id && p_parent.is_none()
                    });
            if !valid_parent {
                todo.parent_sync_id = None;
            }
        }
    }

    // Merge completed_items by sync_id (LWW, tie-break remote)
    let mut completed_by_id: HashMap<String, SyncCompletedItem> = HashMap::new();
    for item in &remote.completed_items {
        if item.sync_id.is_empty() {
            continue;
        }
        completed_by_id
            .entry(item.sync_id.clone())
            .and_modify(|existing| {
                if item.updated_at > existing.updated_at {
                    *existing = item.clone();
                }
            })
            .or_insert_with(|| item.clone());
    }
    for item in &local.completed_items {
        if item.sync_id.is_empty() {
            continue;
        }
        completed_by_id
            .entry(item.sync_id.clone())
            .and_modify(|existing| {
                if item.updated_at > existing.updated_at {
                    *existing = item.clone();
                }
            })
            .or_insert_with(|| item.clone());
    }
    let live_completed: Vec<SyncCompletedItem> = completed_by_id
        .into_values()
        .filter_map(|mut item| {
            let deleted_at = tombstone_map
                .get(&("completed_item".to_string(), item.sync_id.clone()))
                .copied();
            if deleted_at.is_some_and(|d| d >= item.updated_at) {
                return None;
            }
            item.title = item.title.trim().to_string();
            if item.title.is_empty() {
                return None;
            }
            if !valid_category_icon(&item.category_icon) {
                item.category_icon.clear();
            }
            Some(item)
        })
        .collect();

    let tombstones = tombstone_map
        .into_iter()
        .map(|((entity_type, sync_id), deleted_at)| SyncTombstone {
            entity_type,
            sync_id,
            deleted_at,
        })
        .collect();

    let mut merged = SyncSnapshot {
        schema_version: SYNC_SCHEMA_VERSION,
        theme,
        categories: surviving_categories,
        todos: live_todos.into_values().collect(),
        completed_items: live_completed,
        tombstones,
    };
    merged.canonicalize();
    merged
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn percent_decode(input: &str) -> Result<String, String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' => {
                if i + 2 >= bytes.len() {
                    return Err("invalid percent encoding in pairing code".into());
                }
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3])
                    .map_err(|_| "invalid percent encoding in pairing code".to_string())?;
                let val = u8::from_str_radix(hex, 16)
                    .map_err(|_| "invalid percent encoding in pairing code".to_string())?;
                out.push(val);
                i += 3;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| "invalid UTF-8 in pairing code".into())
}

pub fn format_pairing_uri(token: &str, gist_id: &str) -> String {
    format!(
        "scrivi://pair?token={}&gist={}",
        percent_encode(token.trim()),
        percent_encode(gist_id.trim())
    )
}

pub fn parse_pairing_uri(raw: &str) -> Result<(String, String), String> {
    let trimmed = raw.trim();
    let query = trimmed
        .strip_prefix("scrivi://pair?")
        .ok_or_else(|| "pairing code must start with scrivi://pair?".to_string())?;
    let mut token = None;
    let mut gist = None;
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        let decoded = percent_decode(v)?;
        match k {
            "token" => token = Some(decoded.trim().to_string()),
            "gist" => gist = Some(decoded.trim().to_string()),
            _ => {}
        }
    }
    let token = token.filter(|s| !s.is_empty()).ok_or_else(|| {
        "pairing code is missing the GitHub token".to_string()
    })?;
    let gist = gist.filter(|s| !s.is_empty()).ok_or_else(|| {
        "pairing code is missing the Gist ID".to_string()
    })?;
    Ok((token, gist))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchGistResult {
    NotModified,
    Updated {
        snapshot: SyncSnapshot,
        etag: Option<String>,
    },
}

#[derive(Serialize)]
struct CreateGistRequest {
    description: &'static str,
    public: bool,
    files: BTreeMap<String, GistFileContent>,
}

#[derive(Serialize)]
struct UpdateGistRequest {
    files: BTreeMap<String, GistFileContent>,
}

#[derive(Serialize)]
struct GistFileContent {
    content: String,
}

#[derive(Deserialize)]
struct GistResponse {
    id: String,
    #[serde(default)]
    files: HashMap<String, GistFileResponse>,
}

#[derive(Deserialize)]
struct GistFileResponse {
    content: Option<String>,
    #[serde(default)]
    truncated: bool,
    raw_url: Option<String>,
}

fn read_limited_body(resp: ureq::Response) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    resp.into_reader()
        .take(MAX_GIST_RESPONSE_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|e| format!("read sync response: {e}"))?;
    if body.len() as u64 > MAX_GIST_RESPONSE_BYTES {
        return Err("sync response exceeds size limit".into());
    }
    Ok(body)
}

fn apply_github_headers(req: ureq::Request, token: &str) -> ureq::Request {
    req.set("Authorization", &format!("Bearer {token}"))
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", &format!("scrivi/{APP_VERSION}"))
        .set("X-GitHub-Api-Version", "2022-11-28")
}

fn format_gist_http_error(action: &str, err: ureq::Error) -> String {
    match err {
        ureq::Error::Status(401, _) => {
            format!("{action}: GitHub rejected the token (401 Unauthorized)")
        }
        ureq::Error::Status(403, _) => {
            format!("{action}: GitHub denied access or rate-limited (403)")
        }
        ureq::Error::Status(404, _) => format!("{action}: sync Gist not found (404)"),
        ureq::Error::Status(code, _) => format!("{action}: GitHub returned HTTP {code}"),
        ureq::Error::Transport(_) => format!("{action}: network connection failed"),
    }
}

pub fn create_sync_gist(
    agent: &ureq::Agent,
    api_base: &str,
    token: &str,
    snapshot: &SyncSnapshot,
) -> Result<(String, Option<String>), String> {
    let mut canonical = snapshot.clone();
    canonical.canonicalize();
    let content =
        serde_json::to_string_pretty(&canonical).map_err(|e| format!("serialize sync: {e}"))?;
    let mut files = BTreeMap::new();
    files.insert(SYNC_GIST_FILENAME.to_string(), GistFileContent { content });
    let payload = CreateGistRequest {
        description: "Scrivi synced todos",
        public: false,
        files,
    };
    let payload_json =
        serde_json::to_string(&payload).map_err(|e| format!("serialize sync: {e}"))?;
    let url = format!("{}/gists", api_base.trim_end_matches('/'));
    let resp = apply_github_headers(agent.post(&url), token)
        .set("Content-Type", "application/json")
        .send_string(&payload_json)
        .map_err(|e| format_gist_http_error("create sync Gist", e))?;
    let etag = resp.header("ETag").map(str::to_string);
    let body = read_limited_body(resp)?;
    let parsed: GistResponse =
        serde_json::from_slice(&body).map_err(|e| format!("parse Gist response: {e}"))?;
    if parsed.id.trim().is_empty() {
        return Err("GitHub returned an empty Gist ID".into());
    }
    Ok((parsed.id, etag))
}

pub fn fetch_sync_gist(
    agent: &ureq::Agent,
    api_base: &str,
    token: &str,
    gist_id: &str,
    etag: Option<&str>,
) -> Result<FetchGistResult, String> {
    let url = format!(
        "{}/gists/{}",
        api_base.trim_end_matches('/'),
        gist_id.trim()
    );
    let mut req = apply_github_headers(agent.get(&url), token);
    if let Some(tag) = etag.filter(|s| !s.trim().is_empty()) {
        req = req.set("If-None-Match", tag);
    }
    let resp = match req.call() {
        Ok(resp) => resp,
        Err(ureq::Error::Status(304, _)) => return Ok(FetchGistResult::NotModified),
        Err(err) => return Err(format_gist_http_error("fetch sync Gist", err)),
    };
    if resp.status() == 304 {
        return Ok(FetchGistResult::NotModified);
    }
    let new_etag = resp.header("ETag").map(str::to_string);
    let body = read_limited_body(resp)?;
    let parsed: GistResponse =
        serde_json::from_slice(&body).map_err(|e| format!("parse Gist response: {e}"))?;
    let Some(file) = parsed.files.get(SYNC_GIST_FILENAME) else {
        return Ok(FetchGistResult::Updated {
            snapshot: SyncSnapshot::default(),
            etag: new_etag,
        });
    };

    let raw_content = if file.truncated {
        let raw_url = file
            .raw_url
            .as_deref()
            .ok_or_else(|| "truncated Gist file has no raw_url".to_string())?;
        let raw_resp = agent
            .get(raw_url)
            .set("User-Agent", &format!("scrivi/{APP_VERSION}"))
            .call()
            .map_err(|e| format_gist_http_error("fetch raw sync file", e))?;
        let raw_bytes = read_limited_body(raw_resp)?;
        String::from_utf8(raw_bytes).map_err(|_| "sync file is not valid UTF-8".to_string())?
    } else {
        file.content.clone().unwrap_or_default()
    };

    if raw_content.trim().is_empty() {
        return Ok(FetchGistResult::Updated {
            snapshot: SyncSnapshot::default(),
            etag: new_etag,
        });
    }

    let mut snapshot: SyncSnapshot =
        serde_json::from_str(&raw_content).map_err(|e| format!("parse sync data: {e}"))?;
    if snapshot.schema_version > SYNC_SCHEMA_VERSION {
        return Err(format!(
            "remote sync format v{} is newer than this app supports (v{SYNC_SCHEMA_VERSION}); please update Scrivi",
            snapshot.schema_version
        ));
    }
    snapshot.canonicalize();
    Ok(FetchGistResult::Updated {
        snapshot,
        etag: new_etag,
    })
}

pub fn update_sync_gist(
    agent: &ureq::Agent,
    api_base: &str,
    token: &str,
    gist_id: &str,
    snapshot: &SyncSnapshot,
) -> Result<Option<String>, String> {
    let mut canonical = snapshot.clone();
    canonical.canonicalize();
    let content =
        serde_json::to_string_pretty(&canonical).map_err(|e| format!("serialize sync: {e}"))?;
    let mut files = BTreeMap::new();
    files.insert(SYNC_GIST_FILENAME.to_string(), GistFileContent { content });
    let payload = UpdateGistRequest { files };
    let payload_json =
        serde_json::to_string(&payload).map_err(|e| format!("serialize sync: {e}"))?;
    let url = format!(
        "{}/gists/{}",
        api_base.trim_end_matches('/'),
        gist_id.trim()
    );
    let resp = apply_github_headers(agent.patch(&url), token)
        .set("Content-Type", "application/json")
        .send_string(&payload_json)
        .map_err(|e| format_gist_http_error("upload sync Gist", e))?;
    Ok(resp.header("ETag").map(str::to_string))
}

#[derive(Debug)]
pub enum SyncCommand {
    SyncNow {
        snapshot: SyncSnapshot,
        force_push: bool,
    },
    Configure {
        token: String,
        gist_id: Option<String>,
        snapshot: SyncSnapshot,
    },
    Disconnect,
    Shutdown,
}

#[derive(Debug)]
pub enum SyncEvent {
    Status(SyncStatus),
    Configured {
        config: SyncConfig,
        merged: SyncSnapshot,
        etag: Option<String>,
    },
    Merged {
        snapshot: SyncSnapshot,
        etag: Option<String>,
    },
    ConfigureFailed(String),
    RequestSnapshot,
}

pub struct SyncController {
    cancel: CancelSignal,
    cmd_tx: mpsc::Sender<SyncCommand>,
    event_rx: mpsc::Receiver<SyncEvent>,
}

impl SyncController {
    pub fn start(
        ctx: egui::Context,
        initial_config: Option<SyncConfig>,
        initial_etag: Option<String>,
        initial_snapshot: SyncSnapshot,
        api_base: String,
    ) -> Self {
        let cancel = CancelSignal::new();
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let worker_cancel = cancel.clone();

        thread::spawn(move || {
            let agent = ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(20))
                .build();
            let mut config = initial_config;
            let mut etag = initial_etag;

            let emit = |ev: SyncEvent| {
                let _ = event_tx.send(ev);
                ctx.request_repaint();
            };

            let run_sync_cycle = |cfg: &SyncConfig,
                                  etag: &mut Option<String>,
                                  local_snapshot: SyncSnapshot,
                                  force_push: bool| {
                emit(SyncEvent::Status(SyncStatus::Syncing));
                match fetch_sync_gist(&agent, &api_base, &cfg.token, &cfg.gist_id, etag.as_deref()) {
                    Ok(FetchGistResult::NotModified) => {
                        if force_push {
                            match update_sync_gist(
                                &agent,
                                &api_base,
                                &cfg.token,
                                &cfg.gist_id,
                                &local_snapshot,
                            ) {
                                Ok(new_etag) => {
                                    if new_etag.is_some() {
                                        *etag = new_etag.clone();
                                    }
                                    emit(SyncEvent::Merged {
                                        snapshot: local_snapshot,
                                        etag: etag.clone(),
                                    });
                                    emit(SyncEvent::Status(SyncStatus::Idle {
                                        last_synced_ms: Some(now_utc_ms()),
                                    }));
                                }
                                Err(err) => {
                                    emit(SyncEvent::Status(SyncStatus::Error(err)));
                                }
                            }
                        } else {
                            emit(SyncEvent::Status(SyncStatus::Idle {
                                last_synced_ms: Some(now_utc_ms()),
                            }));
                        }
                    }
                    Ok(FetchGistResult::Updated {
                        snapshot: mut remote,
                        etag: fetched_etag,
                    }) => {
                        remote.canonicalize();
                        let mut merged = merge_snapshots(&local_snapshot, &remote);
                        merged.canonicalize();
                        let mut final_etag = fetched_etag;
                        if merged != remote {
                            match update_sync_gist(
                                &agent,
                                &api_base,
                                &cfg.token,
                                &cfg.gist_id,
                                &merged,
                            ) {
                                Ok(patch_etag) => {
                                    if patch_etag.is_some() {
                                        final_etag = patch_etag;
                                    }
                                }
                                Err(err) => {
                                    emit(SyncEvent::Status(SyncStatus::Error(err)));
                                    return;
                                }
                            }
                        }
                        *etag = final_etag.clone();
                        emit(SyncEvent::Merged {
                            snapshot: merged,
                            etag: final_etag,
                        });
                        emit(SyncEvent::Status(SyncStatus::Idle {
                            last_synced_ms: Some(now_utc_ms()),
                        }));
                    }
                    Err(err) => {
                        emit(SyncEvent::Status(SyncStatus::Error(err)));
                    }
                }
            };

            if let Some(cfg) = &config {
                run_sync_cycle(cfg, &mut etag, initial_snapshot, false);
            } else {
                emit(SyncEvent::Status(SyncStatus::Disabled));
            }

            loop {
                if worker_cancel.is_canceled() {
                    break;
                }
                match cmd_rx.recv_timeout(AUTO_SYNC_INTERVAL) {
                    Ok(SyncCommand::Shutdown) => break,
                    Ok(SyncCommand::Disconnect) => {
                        config = None;
                        etag = None;
                        emit(SyncEvent::Status(SyncStatus::Disabled));
                    }
                    Ok(SyncCommand::SyncNow {
                        snapshot,
                        force_push,
                    }) => {
                        if let Some(cfg) = &config {
                            run_sync_cycle(cfg, &mut etag, snapshot, force_push);
                        } else {
                            emit(SyncEvent::Status(SyncStatus::Disabled));
                        }
                    }
                    Ok(SyncCommand::Configure {
                        token,
                        gist_id,
                        snapshot,
                    }) => {
                        let token = token.trim().to_string();
                        let gist_id = gist_id
                            .map(|g| g.trim().to_string())
                            .filter(|g| !g.is_empty());
                        if token.is_empty() {
                            emit(SyncEvent::ConfigureFailed(
                                "enter a GitHub token with gist scope".into(),
                            ));
                            continue;
                        }
                        emit(SyncEvent::Status(SyncStatus::Syncing));
                        let res = match gist_id {
                            Some(id) => {
                                match fetch_sync_gist(&agent, &api_base, &token, &id, None) {
                                    Ok(FetchGistResult::Updated {
                                        snapshot: mut remote,
                                        etag: fetched_etag,
                                    }) => {
                                        remote.canonicalize();
                                        let merged = merge_snapshots(&snapshot, &remote);
                                        let mut final_etag = fetched_etag;
                                        if merged != remote {
                                            match update_sync_gist(
                                                &agent, &api_base, &token, &id, &merged,
                                            ) {
                                                Ok(patch_etag) => {
                                                    if patch_etag.is_some() {
                                                        final_etag = patch_etag;
                                                    }
                                                    Ok((id, merged, final_etag))
                                                }
                                                Err(err) => Err(err),
                                            }
                                        } else {
                                            Ok((id, merged, final_etag))
                                        }
                                    }
                                    Ok(FetchGistResult::NotModified) => {
                                        Ok((id, snapshot, None))
                                    }
                                    Err(err) => Err(err),
                                }
                            }
                            None => match create_sync_gist(&agent, &api_base, &token, &snapshot) {
                                Ok((id, created_etag)) => Ok((id, snapshot, created_etag)),
                                Err(err) => Err(err),
                            },
                        };
                        match res {
                            Ok((id, mut merged, new_etag)) => {
                                merged.canonicalize();
                                let new_cfg = SyncConfig {
                                    token,
                                    gist_id: id,
                                };
                                config = Some(new_cfg.clone());
                                etag = new_etag.clone();
                                emit(SyncEvent::Configured {
                                    config: new_cfg,
                                    merged,
                                    etag: new_etag,
                                });
                                emit(SyncEvent::Status(SyncStatus::Idle {
                                    last_synced_ms: Some(now_utc_ms()),
                                }));
                            }
                            Err(err) => {
                                emit(SyncEvent::ConfigureFailed(err.clone()));
                                if config.is_some() {
                                    emit(SyncEvent::Status(SyncStatus::Error(err)));
                                } else {
                                    emit(SyncEvent::Status(SyncStatus::Disabled));
                                }
                            }
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if config.is_some() {
                            emit(SyncEvent::RequestSnapshot);
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });

        Self {
            cancel,
            cmd_tx,
            event_rx,
        }
    }

    pub fn send(&self, cmd: SyncCommand) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn try_recv(&self) -> Option<SyncEvent> {
        self.event_rx.try_recv().ok()
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
        let _ = self.cmd_tx.send(SyncCommand::Shutdown);
    }
}

impl Drop for SyncController {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    fn cat(sync_id: &str, name: &str, pos: i64, updated_at: i64) -> SyncCategory {
        SyncCategory {
            sync_id: sync_id.into(),
            name: name.into(),
            icon: String::new(),
            color: String::new(),
            position: pos,
            width: None,
            height: None,
            updated_at,
        }
    }

    fn todo(
        sync_id: &str,
        title: &str,
        cat_id: &str,
        parent_id: Option<&str>,
        pos: i64,
        updated_at: i64,
    ) -> SyncTodo {
        SyncTodo {
            sync_id: sync_id.into(),
            title: title.into(),
            done: false,
            category_sync_id: cat_id.into(),
            parent_sync_id: parent_id.map(str::to_string),
            position: pos,
            high_priority: false,
            completed_at: None,
            updated_at,
        }
    }

    #[test]
    fn test_merge_snapshots_lww_tombstones_subitems_and_dedupe() {
        let mut local_cat = cat("cat-life", "Life", 0, 100);
        local_cat.width = Some(480);
        local_cat.height = Some(360);

        let local_dup_cat = cat("cat-work-local", "work", 1, 200);
        let deleted_cat = cat("cat-gone", "Gone", 2, 100);

        let local = SyncSnapshot {
            schema_version: 1,
            theme: SyncTheme {
                value: "Ocean".into(),
                updated_at: 250,
            },
            categories: vec![local_cat.clone(), local_dup_cat, deleted_cat],
            todos: vec![
                todo("t-parent", "Groceries", "cat-life", None, 0, 100),
                todo("t-child-keep", "Milk", "cat-life", Some("t-parent"), 0, 100),
                todo(
                    "t-child-orphan",
                    "Orphan",
                    "cat-life",
                    Some("t-deleted-parent"),
                    1,
                    150,
                ),
                todo("t-deleted-parent", "Temp", "cat-life", None, 2, 100),
                todo("t-dup-item", "Report", "cat-work-local", None, 0, 210),
                todo("t-edited", "Old title", "cat-life", None, 3, 120),
            ],
            completed_items: vec![],
            tombstones: vec![SyncTombstone {
                entity_type: "todo".into(),
                sync_id: "t-deleted-parent".into(),
                deleted_at: 200,
            }],
        };

        let mut remote_cat = cat("cat-life", "Life", 0, 150);
        remote_cat.width = Some(480);
        remote_cat.height = Some(360);
        remote_cat.color = "Sage".into();

        let remote_work = cat("cat-work-remote", "Work", 1, 150);

        let mut remote_edited = todo("t-edited", "New remote title", "cat-life", None, 3, 220);
        remote_edited.high_priority = true;

        let remote = SyncSnapshot {
            schema_version: 1,
            theme: SyncTheme {
                value: "Rose".into(),
                updated_at: 180,
            },
            categories: vec![remote_cat, remote_work],
            todos: vec![
                todo("t-parent", "Groceries", "cat-life", None, 0, 100),
                todo("t-mobile-new", "Call dentist", "cat-life", None, 4, 240),
                remote_edited,
                todo("t-under-gone", "Vanished", "cat-gone", None, 0, 110),
            ],
            completed_items: vec![],
            tombstones: vec![SyncTombstone {
                entity_type: "category".into(),
                sync_id: "cat-gone".into(),
                deleted_at: 200,
            }],
        };

        let merged = merge_snapshots(&local, &remote);
        assert_eq!(merged.theme.value, "Ocean");
        assert_eq!(merged.theme.updated_at, 250);

        // cat-gone removed; cat-work-local merged into older cat-work-remote
        let cat_ids: Vec<&str> = merged.categories.iter().map(|c| c.sync_id.as_str()).collect();
        assert_eq!(cat_ids, vec!["cat-life", "cat-work-remote"]);
        let life = &merged.categories[0];
        assert_eq!(life.color, "Sage");
        assert_eq!(life.width, Some(480));
        assert_eq!(life.height, Some(360));

        // t-deleted-parent and t-under-gone removed; t-child-orphan promoted to top-level;
        // t-dup-item remapped to cat-work-remote; t-edited took remote LWW
        let by_id: HashMap<&str, &SyncTodo> = merged
            .todos
            .iter()
            .map(|t| (t.sync_id.as_str(), t))
            .collect();
        assert!(!by_id.contains_key("t-deleted-parent"));
        assert!(!by_id.contains_key("t-under-gone"));
        assert_eq!(by_id["t-child-keep"].parent_sync_id.as_deref(), Some("t-parent"));
        assert_eq!(by_id["t-child-orphan"].parent_sync_id, None);
        assert_eq!(by_id["t-dup-item"].category_sync_id, "cat-work-remote");
        assert_eq!(by_id["t-edited"].title, "New remote title");
        assert!(by_id["t-edited"].high_priority);
        assert_eq!(by_id["t-mobile-new"].title, "Call dentist");

        // Re-merging merged with either side is idempotent
        assert_eq!(merge_snapshots(&merged, &remote), merged);
        assert_eq!(merge_snapshots(&local, &merged), merged);
    }

    #[test]
    fn test_pairing_uri_roundtrip_and_validation() {
        let uri = format_pairing_uri("ghp_abc+123/xyz=", "9f8e7d6c");
        assert_eq!(
            uri,
            "scrivi://pair?token=ghp_abc%2B123%2Fxyz%3D&gist=9f8e7d6c"
        );
        let (token, gist) = parse_pairing_uri(&format!("  {uri}\n")).unwrap();
        assert_eq!(token, "ghp_abc+123/xyz=");
        assert_eq!(gist, "9f8e7d6c");

        assert!(parse_pairing_uri("https://example.com").is_err());
        assert!(parse_pairing_uri("scrivi://pair?token=abc").is_err());
        assert!(parse_pairing_uri("scrivi://pair?gist=123").is_err());
        assert!(parse_pairing_uri("scrivi://pair?token=%ZZ&gist=123").is_err());
    }

    fn spawn_gist_mock_server(
        handler: impl Fn(&str, &str, &[(String, String)], &str) -> (u16, Vec<(String, String)>, String)
            + Send
            + Sync
            + 'static,
    ) -> (String, CancelSignal, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = CancelSignal::new();
        let stop_thread = stop.clone();
        let handler = Arc::new(handler);

        let handle = thread::spawn(move || {
            while !stop_thread.is_canceled() {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let mut reader = BufReader::new(stream.try_clone().unwrap());
                        let mut req_line = String::new();
                        if reader.read_line(&mut req_line).is_err() || req_line.is_empty() {
                            continue;
                        }
                        let mut parts = req_line.split_whitespace();
                        let method = parts.next().unwrap_or("");
                        let path = parts.next().unwrap_or("/");
                        let mut headers = Vec::new();
                        let mut content_length = 0usize;
                        loop {
                            let mut line = String::new();
                            if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                                break;
                            }
                            if let Some((k, v)) = line.split_once(':') {
                                if k.eq_ignore_ascii_case("content-length") {
                                    content_length = v.trim().parse().unwrap_or(0);
                                }
                                headers.push((k.trim().to_string(), v.trim().to_string()));
                            }
                        }
                        let mut body_buf = vec![0u8; content_length];
                        if content_length > 0 {
                            let _ = reader.read_exact(&mut body_buf);
                        }
                        let req_body = String::from_utf8_lossy(&body_buf).to_string();
                        let (status, resp_headers, resp_body) =
                            handler(method, path, &headers, &req_body);
                        let reason = match status {
                            200 => "OK",
                            201 => "Created",
                            304 => "Not Modified",
                            401 => "Unauthorized",
                            404 => "Not Found",
                            _ => "Status",
                        };
                        let mut head = format!("HTTP/1.1 {status} {reason}\r\nConnection: close\r\n");
                        for (k, v) in &resp_headers {
                            head.push_str(&format!("{k}: {v}\r\n"));
                        }
                        if status != 304 {
                            head.push_str(&format!("Content-Length: {}\r\n", resp_body.len()));
                        }
                        head.push_str("\r\n");
                        let _ = stream.write_all(head.as_bytes());
                        if status != 304 {
                            let _ = stream.write_all(resp_body.as_bytes());
                        }
                        let _ = stream.flush();
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        (format!("http://{addr}"), stop, handle)
    }

    #[test]
    fn test_gist_client_create_fetch_etag_and_patch() {
        let stored_content = Arc::new(Mutex::new(String::new()));
        let stored_etag = Arc::new(Mutex::new(String::from("\"etag-v1\"")));
        let stored_content_srv = stored_content.clone();
        let stored_etag_srv = stored_etag.clone();

        let (base_url, stop, handle) = spawn_gist_mock_server(move |method, path, headers, body| {
            let auth = headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("authorization"))
                .map(|(_, v)| v.as_str());
            if auth != Some("Bearer test-secret-token") {
                return (401, vec![], "{}".into());
            }
            match (method, path) {
                ("POST", "/gists") => {
                    let parsed: serde_json::Value = serde_json::from_str(body).unwrap();
                    assert_eq!(parsed["public"], false);
                    let content = parsed["files"][SYNC_GIST_FILENAME]["content"]
                        .as_str()
                        .unwrap()
                        .to_string();
                    *stored_content_srv.lock().unwrap() = content.clone();
                    let etag = stored_etag_srv.lock().unwrap().clone();
                    let resp = serde_json::json!({
                        "id": "gist-123",
                        "files": { SYNC_GIST_FILENAME: { "content": content } }
                    });
                    (201, vec![("ETag".into(), etag)], resp.to_string())
                }
                ("GET", "/gists/gist-123") => {
                    let cur_etag = stored_etag_srv.lock().unwrap().clone();
                    let req_etag = headers
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case("if-none-match"))
                        .map(|(_, v)| v.as_str());
                    if req_etag == Some(cur_etag.as_str()) {
                        return (304, vec![("ETag".into(), cur_etag)], String::new());
                    }
                    let content = stored_content_srv.lock().unwrap().clone();
                    let resp = serde_json::json!({
                        "id": "gist-123",
                        "files": { SYNC_GIST_FILENAME: { "content": content } }
                    });
                    (200, vec![("ETag".into(), cur_etag)], resp.to_string())
                }
                ("PATCH", "/gists/gist-123") => {
                    let parsed: serde_json::Value = serde_json::from_str(body).unwrap();
                    let content = parsed["files"][SYNC_GIST_FILENAME]["content"]
                        .as_str()
                        .unwrap()
                        .to_string();
                    *stored_content_srv.lock().unwrap() = content.clone();
                    *stored_etag_srv.lock().unwrap() = "\"etag-v2\"".into();
                    let resp = serde_json::json!({
                        "id": "gist-123",
                        "files": { SYNC_GIST_FILENAME: { "content": content } }
                    });
                    (200, vec![("ETag".into(), "\"etag-v2\"".into())], resp.to_string())
                }
                _ => (404, vec![], "{}".into()),
            }
        });

        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(5))
            .build();
        let initial = SyncSnapshot {
            schema_version: 1,
            theme: SyncTheme {
                value: "Pastel".into(),
                updated_at: 10,
            },
            categories: vec![cat("c1", "Life", 0, 10)],
            todos: vec![todo("t1", "Milk", "c1", None, 0, 10)],
            completed_items: vec![],
            tombstones: vec![],
        };

        let (gist_id, etag1) =
            create_sync_gist(&agent, &base_url, "test-secret-token", &initial).unwrap();
        assert_eq!(gist_id, "gist-123");
        assert_eq!(etag1.as_deref(), Some("\"etag-v1\""));

        // Matching ETag returns NotModified
        assert_eq!(
            fetch_sync_gist(
                &agent,
                &base_url,
                "test-secret-token",
                &gist_id,
                etag1.as_deref()
            )
            .unwrap(),
            FetchGistResult::NotModified
        );

        // Fresh fetch returns snapshot
        let fetched =
            fetch_sync_gist(&agent, &base_url, "test-secret-token", &gist_id, None).unwrap();
        assert_eq!(
            fetched,
            FetchGistResult::Updated {
                snapshot: initial.clone(),
                etag: Some("\"etag-v1\"".into()),
            }
        );

        // Patch updates snapshot and returns new ETag
        let mut updated = initial;
        updated.todos.push(todo("t2", "Eggs", "c1", None, 1, 20));
        let etag2 =
            update_sync_gist(&agent, &base_url, "test-secret-token", &gist_id, &updated).unwrap();
        assert_eq!(etag2.as_deref(), Some("\"etag-v2\""));

        // Bad token error never leaks token text
        let err = fetch_sync_gist(&agent, &base_url, "bad-token-xyz", &gist_id, None).unwrap_err();
        assert!(!err.contains("bad-token-xyz"));
        assert!(err.contains("401"));

        stop.cancel();
        let _ = handle.join();
    }
}
