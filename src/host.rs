//! Gizlet OS `GIZLET_HOST_SOCK` line-delimited JSON-RPC client, background worker,
//! and built-in `--demo` / `INSTALLER_DEMO=1` mock provider.

use crate::rules::{Catalog, RELATIVE_RULES_PATH};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::io::{self, BufRead, BufReader, Lines, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

pub const ENV: &str = "GIZLET_HOST_SOCK";

/// Required permissions for core installer functionality.
pub const CORE_PERMISSIONS: [&str; 4] = ["apps.read", "apps.launch", "assets.scan", "store.install"];

const FAST_TIMEOUT: Duration = Duration::from_secs(15);
const SLOW_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostError {
    pub code: String,
    pub message: String,
    pub permission: Option<String>,
}

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for HostError {}

impl HostError {
    fn gone() -> Self {
        Self { code: "io_error".into(), message: "the host proxy closed the connection".into(), permission: None }
    }

    pub fn is_permission_denied(&self) -> bool {
        self.code == "permission_denied"
    }

    pub fn is_cancelled(&self) -> bool {
        self.code == "user_cancelled"
    }

    pub fn is_kids_blocked(&self) -> bool {
        self.code == "kids_mode_blocked"
    }
}

#[derive(Clone, Debug)]
pub struct HelloInfo {
    #[allow(dead_code)]
    pub mode: String,
    pub kids_mode: bool,
    pub capabilities: BTreeSet<String>,
    pub language: Option<String>,
    pub theme: String,
    pub swap_ab: Option<bool>,
}

impl Default for HelloInfo {
    fn default() -> Self {
        Self {
            mode: "app".into(),
            kids_mode: false,
            capabilities: BTreeSet::new(),
            language: None,
            theme: "dark".into(),
            swap_ab: None,
        }
    }
}

impl HelloInfo {
    pub fn from_json(v: &Value) -> Self {
        let p = &v["profile"];
        let capabilities = v["capabilities"]
            .as_array()
            .map(|arr| arr.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        Self {
            mode: v["mode"].as_str().unwrap_or("app").to_string(),
            kids_mode: v["kids_mode"].as_bool().unwrap_or(false),
            capabilities,
            language: p["language"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
            theme: p["theme"].as_str().filter(|s| !s.is_empty()).unwrap_or("dark").to_string(),
            swap_ab: p["swap_ab"].as_bool(),
        }
    }

    pub fn can(&self, perm: &str) -> bool {
        self.capabilities.contains(perm)
    }

    pub fn missing_core_permissions(&self) -> Vec<String> {
        CORE_PERMISSIONS.iter().filter(|&&p| !self.can(p)).map(|&p| p.to_string()).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledApp {
    pub id: String,
    pub name: String,
    pub localized_name: String,
    pub playability: Option<String>,
    pub version: String,
}

impl InstalledApp {
    pub fn from_json(v: &Value) -> Option<Self> {
        let id = v["id"].as_str()?.to_string();
        let name = v["name"].as_str().unwrap_or(&id).to_string();
        let localized_name = v["localized_name"].as_str().filter(|s| !s.is_empty()).unwrap_or(&name).to_string();
        Some(Self {
            id,
            name,
            localized_name,
            playability: v["playability"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
            version: v["version"].as_str().unwrap_or("").to_string(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadJob {
    pub id: String,
    pub name: String,
    pub repo: String,
    pub active: bool,
    pub removing: bool,
    pub stage: Option<String>,
    pub done: u64,
    pub total: u64,
}

impl DownloadJob {
    pub fn from_json(v: &Value) -> Option<Self> {
        let id = v["id"].as_str()?.to_string();
        let name = v["name"].as_str().unwrap_or(&id).to_string();
        let prog = &v["progress"];
        Some(Self {
            id,
            name,
            repo: v["repo"].as_str().unwrap_or("").to_string(),
            active: v["active"].as_bool().unwrap_or(false),
            removing: v["removing"].as_bool().unwrap_or(false),
            stage: prog["stage"].as_str().map(str::to_string),
            done: prog["done"].as_u64().unwrap_or(0),
            total: prog["total"].as_u64().unwrap_or(0),
        })
    }

    pub fn percent(&self) -> Option<u8> {
        if self.total == 0 {
            None
        } else {
            Some(((self.done as f64 / self.total as f64) * 100.0).round().clamp(0.0, 100.0) as u8)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VolumeStatus {
    pub key: String,
    pub label: String,
    pub indexed: bool,
    pub indexed_at: Option<String>,
    pub indexed_files: usize,
    pub indexed_zips: usize,
    pub scan_mode: Option<String>,
}

impl VolumeStatus {
    pub fn from_json(v: &Value) -> Option<Self> {
        let key = v["key"].as_str()?.to_string();
        let label = v["label"].as_str().filter(|s| !s.is_empty()).unwrap_or(&key).to_string();
        Some(Self {
            key,
            label,
            indexed: v["indexed"].as_bool().unwrap_or(false),
            indexed_at: v["indexed_at"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
            indexed_files: v["indexed_files"].as_u64().unwrap_or(0) as usize,
            indexed_zips: v["indexed_zips"].as_u64().unwrap_or(0) as usize,
            scan_mode: v["scan_mode"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanMatch {
    pub volume: String,
    pub label: String,
    pub display_path: String,
    pub zip_entry: Option<String>,
}

impl ScanMatch {
    pub fn from_json(v: &Value) -> Option<Self> {
        let volume = v["volume"].as_str()?.to_string();
        let label = v["label"].as_str().filter(|s| !s.is_empty()).unwrap_or(&volume).to_string();
        let display_path = v["display_path"].as_str()?.to_string();
        Some(Self {
            volume,
            label,
            display_path,
            zip_entry: v["zip_entry"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleScanResult {
    pub id: String,
    pub asset: String,
    pub repo: String,
    pub matches: Vec<ScanMatch>,
}

impl RuleScanResult {
    pub fn from_json(v: &Value) -> Option<Self> {
        let id = v["id"].as_str()?.to_string();
        let asset = v["asset"].as_str()?.to_string();
        let repo = v["repo"].as_str().unwrap_or("").to_string();
        let matches = v["matches"]
            .as_array()
            .map(|arr| arr.iter().filter_map(ScanMatch::from_json).collect())
            .unwrap_or_default();
        Some(Self { id, asset, repo, matches })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanSnapshot {
    pub unindexed_volumes: Vec<(String, String)>,
    pub results: Vec<RuleScanResult>,
}

impl ScanSnapshot {
    pub fn from_json(v: &Value) -> Self {
        let unindexed_volumes = v["unindexed_volumes"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        let key = item["key"].as_str()?.to_string();
                        let label = item["label"].as_str().filter(|s| !s.is_empty()).unwrap_or(&key).to_string();
                        Some((key, label))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let results = v["results"]
            .as_array()
            .map(|arr| arr.iter().filter_map(RuleScanResult::from_json).collect())
            .unwrap_or_default();
        Self { unindexed_volumes, results }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstallOutcome {
    pub accepted: bool,
    pub queued: Vec<String>,
    pub already_installed: Vec<String>,
    pub rejected: Vec<String>,
}

impl InstallOutcome {
    pub fn from_json(v: &Value) -> Self {
        let strs = |k: &str| {
            v[k].as_array()
                .map(|arr| arr.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                .unwrap_or_default()
        };
        Self {
            accepted: v["accepted"].as_bool().unwrap_or(false),
            queued: strs("queued"),
            already_installed: strs("already_installed"),
            rejected: strs("rejected"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchOutcome {
    ExitToRun,
    DemoLaunched(String),
}

#[derive(Clone, Debug, Default)]
pub struct HostSnapshot {
    pub installed: HashMap<String, InstalledApp>,
    pub downloads: Vec<DownloadJob>,
    pub volumes: Vec<VolumeStatus>,
    pub scan: ScanSnapshot,
    pub missing_permissions: BTreeSet<String>,
    pub error: Option<HostError>,
}

enum WireMessage {
    Answer { id: u64, result: Result<Value, HostError> },
    Event { event: String, data: Value },
    Closed,
}

/// Low-level JSON-RPC client speaking Gizlet OS's line-delimited Unix socket protocol.
pub struct UnixHost {
    pub hello: HelloInfo,
    writer: UnixStream,
    next: u64,
    incoming: Receiver<WireMessage>,
    pending_events: Vec<(String, Value)>,
}

impl UnixHost {
    pub fn from_env() -> Option<io::Result<Self>> {
        let path = std::env::var_os(ENV).filter(|p| !p.is_empty())?;
        Some(Self::connect(Path::new(&path)))
    }

    pub fn connect(path: &Path) -> io::Result<Self> {
        let stream = UnixStream::connect(path)?;
        Self::from_stream(stream)
    }

    pub fn from_stream(stream: UnixStream) -> io::Result<Self> {
        let mut lines = BufReader::new(stream.try_clone()?).lines();
        let first = lines.next().ok_or_else(|| io::Error::other("host proxy closed before hello"))??;
        let hello_val: Value = serde_json::from_str(&first).map_err(io::Error::other)?;
        if hello_val["type"] != "hello" {
            return Err(io::Error::other(format!("unexpected host proxy greeting: {first}")));
        }
        let hello = HelloInfo::from_json(&hello_val);
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new().name("host-reader".into()).spawn(move || read_loop(lines, tx));
        Ok(Self { hello, writer: stream, next: 1, incoming: rx, pending_events: Vec::new() })
    }

    pub fn call(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value, HostError> {
        let id = self.next;
        self.next += 1;
        let line = json!({ "id": id, "method": method, "params": params });
        writeln!(self.writer, "{line}").map_err(|_| HostError::gone())?;
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.incoming.recv_timeout(left) {
                Ok(WireMessage::Answer { id: answered, result }) if answered == id => return result,
                Ok(WireMessage::Answer { .. }) => {}
                Ok(WireMessage::Event { event, data }) => self.pending_events.push((event, data)),
                Ok(WireMessage::Closed) | Err(RecvTimeoutError::Disconnected) => return Err(HostError::gone()),
                Err(RecvTimeoutError::Timeout) => {
                    return Err(HostError {
                        code: "io_error".into(),
                        message: format!("{method} timed out"),
                        permission: None,
                    });
                }
            }
        }
    }

    pub fn take_events(&mut self) -> Vec<(String, Value)> {
        let mut out = std::mem::take(&mut self.pending_events);
        while let Ok(msg) = self.incoming.try_recv() {
            match msg {
                WireMessage::Event { event, data } => out.push((event, data)),
                WireMessage::Closed => out.push(("closed".into(), Value::Null)),
                WireMessage::Answer { .. } => {}
            }
        }
        out
    }
}

fn read_loop(lines: Lines<BufReader<UnixStream>>, tx: Sender<WireMessage>) {
    for line in lines {
        let Ok(text) = line else { break };
        let Ok(value) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let msg = if value["type"] == "event" {
            let Some(event) = value["event"].as_str() else { continue };
            WireMessage::Event { event: event.to_string(), data: value["data"].clone() }
        } else if let Some(id) = value["id"].as_u64() {
            let result = if value["ok"].as_bool().unwrap_or(false) {
                Ok(value["result"].clone())
            } else {
                Err(HostError {
                    code: value["error"]["code"].as_str().unwrap_or("internal").to_string(),
                    message: value["error"]["message"].as_str().unwrap_or("request failed").to_string(),
                    permission: value["error"]["permission"].as_str().map(str::to_string),
                })
            };
            WireMessage::Answer { id, result }
        } else {
            continue;
        };
        if tx.send(msg).is_err() {
            return;
        }
    }
    let _ = tx.send(WireMessage::Closed);
}

/// Built-in desktop `--demo` / `INSTALLER_DEMO=1` provider synthesizing realistic state from `Catalog`.
pub struct DemoHost {
    hello: HelloInfo,
    catalog: Catalog,
    installed: HashMap<String, InstalledApp>,
    downloads: Vec<(DownloadJob, Instant)>,
    volumes: Vec<VolumeStatus>,
    scan: ScanSnapshot,
    usb_indexed: bool,
}

impl DemoHost {
    pub fn new(catalog: &Catalog) -> Self {
        let mut caps = BTreeSet::new();
        for p in ["apps.read", "apps.launch", "status.read", "assets.scan", "store.install"] {
            caps.insert(p.to_string());
        }
        let hello = HelloInfo {
            mode: "app".into(),
            kids_mode: false,
            capabilities: caps,
            language: std::env::var("GIZLET_LANG").ok(),
            theme: std::env::var("GIZLET_THEME").unwrap_or_else(|_| "dark".into()),
            swap_ab: Some(std::env::var("GIZLET_SWAP_AB").is_ok_and(|v| v == "1")),
        };

        let volumes = vec![
            VolumeStatus {
                key: "uuid:TF2-EASYROMS".into(),
                label: "EASYROMS".into(),
                indexed: true,
                indexed_at: Some("2026-12-21T10:30:00Z".into()),
                indexed_files: 1842,
                indexed_zips: 316,
                scan_mode: Some("fast".into()),
            },
            VolumeStatus {
                key: "uuid:USB-01".into(),
                label: "USB-01".into(),
                indexed: false,
                indexed_at: None,
                indexed_files: 0,
                indexed_zips: 0,
                scan_mode: None,
            },
        ];

        let mut installed = HashMap::new();
        let mut downloads = Vec::new();
        let mut results = Vec::new();
        let total = catalog.games.len();
        let now = Instant::now();

        for (idx, game) in catalog.games.iter().enumerate() {
            let localized = game.names.get("zh-CN").cloned().unwrap_or_else(|| game.name.clone());
            // Distribute states so Tab 0 displays Installable, Installing, Installed (ready + warn), and Not Found.
            let is_installable = idx < 2;
            let is_installing = total >= 6 && idx == 2;
            let is_installed_ready = (total >= 4 && idx == 3) || (total < 4 && idx == 1);
            let is_installed_warn = total >= 8 && idx == 4;

            if is_installed_ready || is_installed_warn {
                let playability = if is_installed_warn { "missing" } else { "ready" };
                installed.insert(
                    game.id.clone(),
                    InstalledApp {
                        id: game.id.clone(),
                        name: game.name.clone(),
                        localized_name: localized.clone(),
                        playability: Some(playability.into()),
                        version: "1.0.0".into(),
                    },
                );
            }

            if is_installing {
                downloads.push((
                    DownloadJob {
                        id: game.id.clone(),
                        name: localized,
                        repo: game.repo.clone(),
                        active: true,
                        removing: false,
                        stage: Some("downloading".into()),
                        done: 640,
                        total: 1000,
                    },
                    now + Duration::from_secs(30),
                ));
            }

            if is_installable || is_installing || is_installed_ready {
                let use_zip = idx % 2 == 1;
                for slot in &game.slots {
                    let m = demo_match(&catalog.slug, &game.name, &slot.asset, &slot.kind, "EASYROMS", use_zip);
                    results.push(RuleScanResult {
                        id: game.id.clone(),
                        asset: slot.asset.clone(),
                        repo: game.repo.clone(),
                        matches: vec![m],
                    });
                }
            }
        }

        let scan = ScanSnapshot { unindexed_volumes: vec![("uuid:USB-01".into(), "USB-01".into())], results };

        Self { hello, catalog: catalog.clone(), installed, downloads, volumes, scan, usb_indexed: false }
    }

    fn advance_downloads(&mut self) {
        let now = Instant::now();
        let mut still = Vec::new();
        for (mut job, finish_at) in self.downloads.drain(..) {
            if now >= finish_at {
                self.installed.insert(
                    job.id.clone(),
                    InstalledApp {
                        id: job.id.clone(),
                        name: job.name.clone(),
                        localized_name: job.name.clone(),
                        playability: Some("ready".into()),
                        version: "1.0.0".into(),
                    },
                );
            } else {
                if job.total == 0 {
                    job.total = 1000;
                }
                let remaining = finish_at.saturating_duration_since(now).as_secs_f64();
                let frac = (1.0 - (remaining / 4.0).clamp(0.0, 1.0)).max(job.done as f64 / job.total as f64);
                job.done = (frac * job.total as f64).round() as u64;
                still.push((job, finish_at));
            }
        }
        self.downloads = still;
    }

    fn snapshot(&mut self) -> HostSnapshot {
        self.advance_downloads();
        HostSnapshot {
            installed: self.installed.clone(),
            downloads: self.downloads.iter().map(|(j, _)| j.clone()).collect(),
            volumes: self.volumes.clone(),
            scan: self.scan.clone(),
            missing_permissions: BTreeSet::new(),
            error: None,
        }
    }

    fn refresh_index(&mut self) -> (usize, usize, HostSnapshot) {
        if !self.usb_indexed {
            self.usb_indexed = true;
            if let Some(usb) = self.volumes.iter_mut().find(|v| v.key == "uuid:USB-01") {
                usb.indexed = true;
                usb.indexed_at = Some("2026-12-21T10:35:00Z".into());
                usb.indexed_files = 428;
                usb.indexed_zips = 64;
                usb.scan_mode = Some("fast".into());
            }
            self.scan.unindexed_volumes.clear();
            // Unlock up to 2 previously unmatched games on USB-01 so pressing Y has visible feedback.
            let mut added = 0usize;
            for game in &self.catalog.games {
                if added >= 2 {
                    break;
                }
                let already_matched = self.scan.results.iter().any(|r| r.id == game.id && !r.matches.is_empty());
                if already_matched || self.installed.contains_key(&game.id) {
                    continue;
                }
                for slot in &game.slots {
                    let m = demo_match(&self.catalog.slug, &game.name, &slot.asset, &slot.kind, "USB-01", false);
                    self.scan.results.push(RuleScanResult {
                        id: game.id.clone(),
                        asset: slot.asset.clone(),
                        repo: game.repo.clone(),
                        matches: vec![m],
                    });
                }
                added += 1;
            }
        }
        let total_files: usize = self.volumes.iter().map(|v| v.indexed_files).sum();
        let refreshed = self.volumes.len();
        (refreshed, total_files, self.snapshot())
    }

    fn install(&mut self, repos: &[String]) -> InstallOutcome {
        let mut queued = Vec::new();
        let mut already_installed = Vec::new();
        let mut rejected = Vec::new();
        let finish_at = Instant::now() + Duration::from_secs(3);

        for repo in repos {
            let Some(game) = self.catalog.games.iter().find(|g| g.repo == *repo) else {
                rejected.push(repo.clone());
                continue;
            };
            if self.installed.contains_key(&game.id) {
                already_installed.push(repo.clone());
                continue;
            }
            if !self.downloads.iter().any(|(d, _)| d.repo == *repo || d.id == game.id) {
                let localized = game.names.get("zh-CN").cloned().unwrap_or_else(|| game.name.clone());
                self.downloads.push((
                    DownloadJob {
                        id: game.id.clone(),
                        name: localized,
                        repo: game.repo.clone(),
                        active: true,
                        removing: false,
                        stage: Some("downloading".into()),
                        done: 200,
                        total: 1000,
                    },
                    finish_at,
                ));
            }
            queued.push(repo.clone());
        }

        InstallOutcome {
            accepted: !queued.is_empty() || !already_installed.is_empty(),
            queued,
            already_installed,
            rejected,
        }
    }
}

fn demo_match(slug: &str, game_name: &str, asset: &str, kind: &str, label: &str, use_zip: bool) -> ScanMatch {
    let clean: String = game_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_') { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let stem = if clean.is_empty() { "game".to_string() } else { clean };
    let volume = if label == "USB-01" { "uuid:USB-01" } else { "uuid:TF2-EASYROMS" }.to_string();

    if kind == "dir" {
        let folder = stem.to_ascii_lowercase().replace(' ', "-");
        return ScanMatch {
            volume,
            label: label.to_string(),
            display_path: format!("ports/{folder}"),
            zip_entry: None,
        };
    }

    if asset == "bios" {
        return ScanMatch {
            volume,
            label: label.to_string(),
            display_path: format!("bios/{slug}.zip"),
            zip_entry: None,
        };
    }

    if slug == "port" {
        return ScanMatch {
            volume,
            label: label.to_string(),
            display_path: format!("ports/{stem}.pck"),
            zip_entry: None,
        };
    }

    let ext = match slug {
        "nes" => "nes",
        "snes" => "sfc",
        "gb" => "gb",
        "gbc" => "gbc",
        "gba" => "gba",
        "pce" => "pce",
        "wswan" => "wsc",
        "psp" => "iso",
        "dc" => "chd",
        "naomi" | "atomiswave" => "zip",
        _ => "rom",
    };

    if use_zip && ext != "zip" && ext != "chd" && ext != "iso" {
        ScanMatch {
            volume,
            label: label.to_string(),
            display_path: format!("roms/{slug}/{stem}.zip"),
            zip_entry: Some(format!("{stem} (World).{ext}")),
        }
    } else {
        ScanMatch {
            volume,
            label: label.to_string(),
            display_path: format!("roms/{slug}/{stem}.{ext}"),
            zip_entry: None,
        }
    }
}

pub enum HostCmd {
    RefreshAll,
    PollProgress,
    RefreshIndex,
    Install { repos: Vec<String>, batch: bool },
    Launch { id: String, display_name: String },
    DrainEvents,
}

pub enum HostReply {
    Snapshot(Box<HostSnapshot>),
    Progress { installed: Option<HashMap<String, InstalledApp>>, downloads: Option<Vec<DownloadJob>> },
    IndexRefreshed { volumes_refreshed: usize, indexed_files: usize, snapshot: Box<HostSnapshot> },
    InstallResult { batch: bool, result: Result<InstallOutcome, HostError> },
    LaunchResult { display_name: String, result: Result<LaunchOutcome, HostError> },
    Event(String),
}

enum Backend {
    Live(UnixHost),
    Demo(Box<DemoHost>),
    Offline(String),
}

impl Backend {
    fn fetch_snapshot(&mut self) -> HostSnapshot {
        match self {
            Backend::Demo(d) => d.snapshot(),
            Backend::Offline(msg) => HostSnapshot {
                error: Some(HostError { code: "offline".into(), message: msg.clone(), permission: None }),
                ..HostSnapshot::default()
            },
            Backend::Live(h) => {
                let mut snap = HostSnapshot::default();
                for p in h.hello.missing_core_permissions() {
                    snap.missing_permissions.insert(p);
                }

                if h.hello.can("apps.read") {
                    match h.call("apps.list", json!({}), FAST_TIMEOUT) {
                        Ok(v) => {
                            if let Some(arr) = v["apps"].as_array() {
                                for item in arr {
                                    if let Some(app) = InstalledApp::from_json(item) {
                                        snap.installed.insert(app.id.clone(), app);
                                    }
                                }
                            }
                        }
                        Err(e) => record_error(&mut snap, e),
                    }
                }

                if h.hello.can("status.read") {
                    if let Ok(v) = h.call("downloads.list", json!({}), FAST_TIMEOUT) {
                        if let Some(arr) = v["jobs"].as_array() {
                            snap.downloads = arr.iter().filter_map(DownloadJob::from_json).collect();
                        }
                    }
                }

                if h.hello.can("assets.scan") {
                    match h.call("assets.volumes", json!({}), FAST_TIMEOUT) {
                        Ok(v) => {
                            if let Some(arr) = v["volumes"].as_array() {
                                snap.volumes = arr.iter().filter_map(VolumeStatus::from_json).collect();
                            }
                        }
                        Err(e) => record_error(&mut snap, e),
                    }

                    match h.call(
                        "assets.scan",
                        json!({ "rules_path": RELATIVE_RULES_PATH, "mode": "fast" }),
                        Duration::from_secs(30),
                    ) {
                        Ok(v) => snap.scan = ScanSnapshot::from_json(&v),
                        Err(e) => record_error(&mut snap, e),
                    }
                }

                snap
            }
        }
    }

    fn poll_progress(&mut self) -> (Option<HashMap<String, InstalledApp>>, Option<Vec<DownloadJob>>) {
        match self {
            Backend::Demo(d) => {
                let snap = d.snapshot();
                (Some(snap.installed), Some(snap.downloads))
            }
            Backend::Offline(_) => (None, None),
            Backend::Live(h) => {
                let installed = if h.hello.can("apps.read") {
                    h.call("apps.list", json!({}), FAST_TIMEOUT).ok().map(|v| {
                        let mut map = HashMap::new();
                        if let Some(arr) = v["apps"].as_array() {
                            for item in arr {
                                if let Some(app) = InstalledApp::from_json(item) {
                                    map.insert(app.id.clone(), app);
                                }
                            }
                        }
                        map
                    })
                } else {
                    None
                };
                let downloads = if h.hello.can("status.read") {
                    h.call("downloads.list", json!({}), FAST_TIMEOUT).ok().map(|v| {
                        v["jobs"]
                            .as_array()
                            .map(|arr| arr.iter().filter_map(DownloadJob::from_json).collect())
                            .unwrap_or_default()
                    })
                } else {
                    None
                };
                (installed, downloads)
            }
        }
    }

    fn refresh_index(&mut self) -> Result<(usize, usize, HostSnapshot), HostError> {
        match self {
            Backend::Demo(d) => Ok(d.refresh_index()),
            Backend::Offline(msg) => Err(HostError { code: "offline".into(), message: msg.clone(), permission: None }),
            Backend::Live(h) => {
                let res = h.call("assets.refresh_index", json!({ "mode": "fast" }), SLOW_TIMEOUT)?;
                let refreshed = res["volumes_refreshed"].as_u64().unwrap_or(0) as usize;
                let files = res["indexed_files"].as_u64().unwrap_or(0) as usize;
                let snap = self.fetch_snapshot();
                Ok((refreshed, files, snap))
            }
        }
    }

    fn store_install(&mut self, repos: &[String]) -> Result<InstallOutcome, HostError> {
        match self {
            Backend::Demo(d) => Ok(d.install(repos)),
            Backend::Offline(msg) => Err(HostError { code: "offline".into(), message: msg.clone(), permission: None }),
            Backend::Live(h) => {
                let v = h.call("store.install", json!({ "repos": repos }), SLOW_TIMEOUT)?;
                Ok(InstallOutcome::from_json(&v))
            }
        }
    }

    fn launch_app(&mut self, id: &str) -> Result<LaunchOutcome, HostError> {
        match self {
            Backend::Demo(_) => Ok(LaunchOutcome::DemoLaunched(id.to_string())),
            Backend::Offline(msg) => Err(HostError { code: "offline".into(), message: msg.clone(), permission: None }),
            Backend::Live(h) => {
                let v = h.call("apps.launch", json!({ "id": id }), FAST_TIMEOUT)?;
                if v["handoff"].as_str() == Some("exit_to_run") {
                    Ok(LaunchOutcome::ExitToRun)
                } else {
                    Err(HostError {
                        code: "internal".into(),
                        message: format!("unexpected apps.launch reply: {v}"),
                        permission: None,
                    })
                }
            }
        }
    }

    fn drain_events(&mut self) -> Vec<String> {
        match self {
            Backend::Live(h) => h.take_events().into_iter().map(|(e, _)| e).collect(),
            Backend::Demo(_) | Backend::Offline(_) => Vec::new(),
        }
    }
}

fn record_error(snap: &mut HostSnapshot, err: HostError) {
    if err.is_permission_denied() {
        if let Some(perm) = &err.permission {
            snap.missing_permissions.insert(perm.clone());
        }
    } else if snap.error.is_none() {
        snap.error = Some(err);
    }
}

pub struct StartupState {
    pub hello: HelloInfo,
    pub is_demo: bool,
    pub offline_reason: Option<String>,
    pub initial_snapshot: Option<HostSnapshot>,
    pub worker: HostWorker,
}

/// Non-blocking handle to the background host-proxy worker thread.
pub struct HostWorker {
    tx: Sender<HostCmd>,
    rx: Receiver<HostReply>,
}

impl HostWorker {
    /// Connects to `GIZLET_HOST_SOCK` (or initializes demo/offline mode) and spawns the worker thread.
    /// When `sync_initial` is true (e.g. demo/capture mode), populates `initial_snapshot` before returning.
    pub fn start(force_demo: bool, sync_initial: bool, catalog: &Catalog) -> StartupState {
        let (mut backend, hello, is_demo, offline_reason) = if force_demo {
            let demo = DemoHost::new(catalog);
            let hello = demo.hello.clone();
            (Backend::Demo(Box::new(demo)), hello, true, None)
        } else {
            match UnixHost::from_env() {
                Some(Ok(live)) => {
                    let hello = live.hello.clone();
                    (Backend::Live(live), hello, false, None)
                }
                Some(Err(e)) => {
                    let msg = format!("host proxy error: {e}");
                    (Backend::Offline(msg.clone()), HelloInfo::default(), false, Some(msg))
                }
                None => {
                    let msg = "GIZLET_HOST_SOCK is not set".to_string();
                    (Backend::Offline(msg.clone()), HelloInfo::default(), false, Some(msg))
                }
            }
        };

        let initial_snapshot =
            if sync_initial || is_demo || offline_reason.is_some() { Some(backend.fetch_snapshot()) } else { None };

        let (cmd_tx, cmd_rx) = mpsc::channel::<HostCmd>();
        let (rep_tx, rep_rx) = mpsc::channel::<HostReply>();

        let _ = std::thread::Builder::new().name("host-worker".into()).spawn(move || {
            while let Ok(cmd) = cmd_rx.recv() {
                match cmd {
                    HostCmd::RefreshAll => {
                        let snap = backend.fetch_snapshot();
                        if rep_tx.send(HostReply::Snapshot(Box::new(snap))).is_err() {
                            break;
                        }
                    }
                    HostCmd::PollProgress => {
                        let (installed, downloads) = backend.poll_progress();
                        if rep_tx.send(HostReply::Progress { installed, downloads }).is_err() {
                            break;
                        }
                    }
                    HostCmd::RefreshIndex => match backend.refresh_index() {
                        Ok((volumes_refreshed, indexed_files, snapshot)) => {
                            let reply = HostReply::IndexRefreshed {
                                volumes_refreshed,
                                indexed_files,
                                snapshot: Box::new(snapshot),
                            };
                            if rep_tx.send(reply).is_err() {
                                break;
                            }
                        }
                        Err(e) => {
                            let mut snap = backend.fetch_snapshot();
                            record_error(&mut snap, e);
                            if rep_tx.send(HostReply::Snapshot(Box::new(snap))).is_err() {
                                break;
                            }
                        }
                    },
                    HostCmd::Install { repos, batch } => {
                        let result = backend.store_install(&repos);
                        if rep_tx.send(HostReply::InstallResult { batch, result }).is_err() {
                            break;
                        }
                    }
                    HostCmd::Launch { id, display_name } => {
                        let result = backend.launch_app(&id);
                        if rep_tx.send(HostReply::LaunchResult { display_name, result }).is_err() {
                            break;
                        }
                    }
                    HostCmd::DrainEvents => {
                        for event in backend.drain_events() {
                            if rep_tx.send(HostReply::Event(event)).is_err() {
                                return;
                            }
                        }
                    }
                }
            }
        });

        let worker = HostWorker { tx: cmd_tx, rx: rep_rx };
        if initial_snapshot.is_none() {
            worker.send(HostCmd::RefreshAll);
        }

        StartupState { hello, is_demo, offline_reason, initial_snapshot, worker }
    }

    pub fn send(&self, cmd: HostCmd) {
        let _ = self.tx.send(cmd);
    }

    pub fn poll(&self) -> Vec<HostReply> {
        let mut out = Vec::new();
        while let Ok(reply) = self.rx.try_recv() {
            out.push(reply);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_host_roundtrips_json_rpc_over_socket_pair() {
        let (client_sock, mut server_sock) = UnixStream::pair().unwrap();

        let server = std::thread::spawn(move || {
            let hello = json!({
                "type": "hello",
                "version": 1,
                "mode": "app",
                "kids_mode": false,
                "capabilities": ["apps.read", "apps.launch", "status.read", "assets.scan", "store.install"],
                "profile": { "id": "default", "name": "Test", "language": "zh-CN", "theme": "dark", "swap_ab": true }
            });
            writeln!(server_sock, "{hello}").unwrap();

            let mut reader = BufReader::new(server_sock.try_clone().unwrap());
            for expected_method in ["apps.list", "assets.volumes", "assets.scan", "store.install", "apps.launch"] {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let req: Value = serde_json::from_str(&line).unwrap();
                assert_eq!(req["method"], expected_method);
                let id = req["id"].as_u64().unwrap();
                let result = match expected_method {
                    "apps.list" => {
                        json!({ "apps": [{ "id": "io.gizlet.nes.1943", "name": "1943", "playability": "ready" }] })
                    }
                    "assets.volumes" => {
                        json!({ "volumes": [{ "key": "uuid:TF2", "label": "EASYROMS", "indexed": true, "indexed_files": 42, "indexed_zips": 5, "scan_mode": "fast" }] })
                    }
                    "assets.scan" => {
                        assert_eq!(req["params"]["rules_path"], "rules/asset-rules.json");
                        json!({
                            "unindexed_volumes": [],
                            "results": [{
                                "id": "io.gizlet.nes.contra",
                                "asset": "rom",
                                "repo": "gizlet.io/idy/nes-contra",
                                "matches": [{ "volume": "uuid:TF2", "label": "EASYROMS", "display_path": "roms/nes/Contra.nes" }]
                            }]
                        })
                    }
                    "store.install" => {
                        json!({ "accepted": true, "queued": ["gizlet.io/idy/nes-contra"], "already_installed": [], "rejected": [] })
                    }
                    "apps.launch" => json!({ "handoff": "exit_to_run" }),
                    _ => unreachable!(),
                };
                writeln!(server_sock, "{}", json!({ "id": id, "ok": true, "result": result })).unwrap();
            }
        });

        let mut host = UnixHost::from_stream(client_sock).unwrap();
        assert_eq!(host.hello.language.as_deref(), Some("zh-CN"));
        assert_eq!(host.hello.swap_ab, Some(true));
        assert!(host.hello.missing_core_permissions().is_empty());

        let apps = host.call("apps.list", json!({}), FAST_TIMEOUT).unwrap();
        assert_eq!(apps["apps"].as_array().unwrap().len(), 1);

        let vols = host.call("assets.volumes", json!({}), FAST_TIMEOUT).unwrap();
        let parsed_vol = VolumeStatus::from_json(&vols["volumes"][0]).unwrap();
        assert_eq!(parsed_vol.label, "EASYROMS");
        assert!(parsed_vol.indexed);

        let scan_val = host
            .call("assets.scan", json!({ "rules_path": RELATIVE_RULES_PATH, "mode": "fast" }), FAST_TIMEOUT)
            .unwrap();
        let scan = ScanSnapshot::from_json(&scan_val);
        assert_eq!(scan.results.len(), 1);
        assert_eq!(scan.results[0].matches[0].display_path, "roms/nes/Contra.nes");

        let inst_val =
            host.call("store.install", json!({ "repos": ["gizlet.io/idy/nes-contra"] }), FAST_TIMEOUT).unwrap();
        let inst = InstallOutcome::from_json(&inst_val);
        assert!(inst.accepted);
        assert_eq!(inst.queued, vec!["gizlet.io/idy/nes-contra"]);

        let launch_val = host.call("apps.launch", json!({ "id": "io.gizlet.nes.1943" }), FAST_TIMEOUT).unwrap();
        assert_eq!(launch_val["handoff"], "exit_to_run");

        server.join().unwrap();
    }

    #[test]
    fn demo_host_builds_all_states_and_refreshes_unindexed_volume() {
        let json = r##"{
            "schema": 1,
            "slug": "nes",
            "title": "NES Installer",
            "entries": [
                { "repo": "gizlet.io/idy/g1", "id": "io.gizlet.nes.g1", "name": "G1", "asset": "rom", "kind": "file", "detect": [] },
                { "repo": "gizlet.io/idy/g2", "id": "io.gizlet.nes.g2", "name": "G2", "asset": "rom", "kind": "file", "detect": [] },
                { "repo": "gizlet.io/idy/g3", "id": "io.gizlet.nes.g3", "name": "G3", "asset": "rom", "kind": "file", "detect": [] },
                { "repo": "gizlet.io/idy/g4", "id": "io.gizlet.nes.g4", "name": "G4", "asset": "rom", "kind": "file", "detect": [] },
                { "repo": "gizlet.io/idy/g5", "id": "io.gizlet.nes.g5", "name": "G5", "asset": "rom", "kind": "file", "detect": [] },
                { "repo": "gizlet.io/idy/g6", "id": "io.gizlet.nes.g6", "name": "G6", "asset": "rom", "kind": "file", "detect": [] },
                { "repo": "gizlet.io/idy/g7", "id": "io.gizlet.nes.g7", "name": "G7", "asset": "rom", "kind": "file", "detect": [] },
                { "repo": "gizlet.io/idy/g8", "id": "io.gizlet.nes.g8", "name": "G8", "asset": "rom", "kind": "file", "detect": [] }
            ]
        }"##;
        let catalog = Catalog::from_json_str(json).unwrap();
        let mut demo = DemoHost::new(&catalog);
        let snap = demo.snapshot();
        assert_eq!(snap.volumes.len(), 2);
        assert!(snap.volumes[0].indexed);
        assert!(!snap.volumes[1].indexed);
        assert!(!snap.installed.is_empty());
        assert!(!snap.downloads.is_empty());
        assert!(!snap.scan.results.is_empty());

        let (refreshed, files, snap2) = demo.refresh_index();
        assert_eq!(refreshed, 2);
        assert!(files > 1842);
        assert!(snap2.volumes.iter().all(|v| v.indexed));
        assert!(snap2.scan.results.len() > snap.scan.results.len());
    }
}
