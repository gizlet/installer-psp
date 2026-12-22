//! Installer application state, grouping/matching resolution, filter tabs, and controller actions.

use crate::host::{
    DownloadJob, HelloInfo, HostCmd, HostError, HostReply, HostSnapshot, HostWorker, InstalledApp, LaunchOutcome,
    ScanSnapshot, StartupState, VolumeStatus,
};
use crate::input::{Button, Controls};
use crate::rules::{Catalog, GameEntry};
use crate::text::Lang;
use std::collections::{BTreeSet, HashMap, HashSet};

pub const TABS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterTab {
    All = 0,
    Installable = 1,
    Installed = 2,
    NotFound = 3,
}

impl FilterTab {
    pub fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Installable,
            2 => Self::Installed,
            3 => Self::NotFound,
            _ => Self::All,
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::All => lang.pick("全部", "All"),
            Self::Installable => lang.pick("可安装", "Installable"),
            Self::Installed => lang.pick("已安装", "Installed"),
            Self::NotFound => lang.pick("未找到", "Not Found"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Playability {
    Ready,
    Missing,
    Offline,
    Other(String),
}

impl Playability {
    pub fn from_opt(raw: Option<&str>) -> Self {
        match raw {
            None | Some("ready") => Self::Ready,
            Some("missing") => Self::Missing,
            Some("offline") => Self::Offline,
            Some(other) => Self::Other(other.to_string()),
        }
    }

    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchSummary {
    pub volume_label: String,
    pub display_path: String,
    pub zip_entry: Option<String>,
    pub extra_slots: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowState {
    Installable { loc: MatchSummary },
    Installing { percent: Option<u8>, stage: Option<String>, loc: Option<MatchSummary> },
    Installed { playability: Playability, loc: Option<MatchSummary> },
    NotFound { missing_slots: Vec<String>, found_preview: Option<String> },
}

impl RowState {
    fn sort_rank(&self) -> u8 {
        match self {
            RowState::Installable { .. } => 0,
            RowState::Installing { .. } => 1,
            RowState::Installed { .. } => 2,
            RowState::NotFound { .. } => 3,
        }
    }

    pub fn matches_tab(&self, tab: FilterTab) -> bool {
        match tab {
            FilterTab::All => true,
            FilterTab::Installable => matches!(self, RowState::Installable { .. } | RowState::Installing { .. }),
            FilterTab::Installed => matches!(self, RowState::Installed { .. }),
            FilterTab::NotFound => matches!(self, RowState::NotFound { .. }),
        }
    }
}

#[derive(Clone, Debug)]
pub struct GameRow {
    pub game: GameEntry,
    pub state: RowState,
    pub original_index: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Info,
    Warn,
    Error,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub until: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BusyKind {
    Loading,
    RefreshingIndex,
    Installing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BannerKind {
    Error,
    Warn,
    Busy,
}

#[derive(Clone, Debug)]
pub struct Banner {
    pub kind: BannerKind,
    pub text: String,
}

pub struct App {
    pub catalog: Catalog,
    pub rules_error: Option<String>,
    pub lang: Lang,
    pub light_theme: bool,
    pub is_demo: bool,
    pub hide_demo_badge: bool,
    pub hello: HelloInfo,
    pub offline_reason: Option<String>,
    pub missing_permissions: BTreeSet<String>,
    pub host_error: Option<HostError>,

    pub volumes: Vec<VolumeStatus>,
    pub installed: HashMap<String, InstalledApp>,
    pub downloads: Vec<DownloadJob>,
    pub scan: ScanSnapshot,
    pub pending_installs: HashSet<String>,

    pub rows: Vec<GameRow>,
    pub tab: FilterTab,
    pub selected: [usize; TABS],
    pub scroll: [f32; TABS],
    pub target_scroll: [f32; TABS],

    pub busy: Option<BusyKind>,
    pub toast: Option<Toast>,
    pub now: f64,
    pub tab_since: f64,
    pub last_poll: f64,
    pub last_event_drain: f64,
    pub quit: bool,

    worker: HostWorker,
}

impl App {
    pub fn new(catalog: Catalog, rules_error: Option<String>, startup: StartupState, now: f64) -> Self {
        let lang = if let Ok(env_lang) = std::env::var("GIZLET_LANG") {
            Lang::from_code(&env_lang)
        } else if let Some(ref prof_lang) = startup.hello.language {
            Lang::from_code(prof_lang)
        } else {
            Lang::detect()
        };
        let light_theme = startup.hello.theme.eq_ignore_ascii_case("light");
        let missing_permissions: BTreeSet<String> = if startup.is_demo || startup.offline_reason.is_some() {
            BTreeSet::new()
        } else {
            startup.hello.missing_core_permissions().into_iter().collect()
        };
        let busy = if startup.initial_snapshot.is_none() && startup.offline_reason.is_none() {
            Some(BusyKind::Loading)
        } else {
            None
        };

        let mut app = Self {
            catalog,
            rules_error,
            lang,
            light_theme,
            is_demo: startup.is_demo,
            hide_demo_badge: false,
            hello: startup.hello,
            offline_reason: startup.offline_reason,
            missing_permissions,
            host_error: None,
            volumes: Vec::new(),
            installed: HashMap::new(),
            downloads: Vec::new(),
            scan: ScanSnapshot::default(),
            pending_installs: HashSet::new(),
            rows: Vec::new(),
            tab: FilterTab::All,
            selected: [0; TABS],
            scroll: [0.0; TABS],
            target_scroll: [0.0; TABS],
            busy,
            toast: None,
            now,
            tab_since: now,
            last_poll: now,
            last_event_drain: now,
            quit: false,
            worker: startup.worker,
        };

        if let Some(snap) = startup.initial_snapshot {
            app.apply_snapshot(snap);
        } else {
            app.recompute_rows();
        }
        app
    }

    pub fn toast(&mut self, text: String, kind: ToastKind) {
        self.toast = Some(Toast { text, kind, until: self.now + 4.0 });
    }

    pub fn apply_snapshot(&mut self, snap: HostSnapshot) {
        self.installed = snap.installed;
        self.downloads = snap.downloads;
        self.volumes = snap.volumes;
        self.scan = snap.scan;
        for p in snap.missing_permissions {
            self.missing_permissions.insert(p);
        }
        if snap.error.as_ref().is_some_and(|e| e.code != "offline") {
            self.host_error = snap.error;
        }
        self.prune_pending_installs();
        self.recompute_rows();
    }

    fn prune_pending_installs(&mut self) {
        let installed = &self.installed;
        let games = &self.catalog.games;
        self.pending_installs.retain(|repo| {
            let Some(g) = games.iter().find(|g| g.repo == *repo) else {
                return false;
            };
            !installed.contains_key(&g.id)
        });
    }

    pub fn recompute_rows(&mut self) {
        let mut rows = compute_game_rows(
            &self.catalog.games,
            &self.installed,
            &self.downloads,
            &self.pending_installs,
            &self.scan,
        );
        rows.sort_by_key(|r| (r.state.sort_rank(), r.original_index));
        self.rows = rows;
        self.clamp_selections();
    }

    fn clamp_selections(&mut self) {
        for i in 0..TABS {
            let count = self.count_for_tab(FilterTab::from_index(i));
            if count == 0 {
                self.selected[i] = 0;
                self.scroll[i] = 0.0;
                self.target_scroll[i] = 0.0;
            } else if self.selected[i] >= count {
                self.selected[i] = count - 1;
            }
        }
    }

    pub fn visible_rows(&self) -> Vec<&GameRow> {
        self.rows.iter().filter(|r| r.state.matches_tab(self.tab)).collect()
    }

    pub fn count_for_tab(&self, tab: FilterTab) -> usize {
        self.rows.iter().filter(|r| r.state.matches_tab(tab)).count()
    }

    pub fn installable_repos(&self) -> Vec<String> {
        self.rows
            .iter()
            .filter_map(|r| match &r.state {
                RowState::Installable { .. } if !r.game.repo.is_empty() => Some(r.game.repo.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn active_banner(&self) -> Option<Banner> {
        let lang = self.lang;
        if let Some(err) = &self.rules_error {
            return Some(Banner {
                kind: BannerKind::Error,
                text: match lang {
                    Lang::Zh => format!("规则文件加载失败：{err}"),
                    Lang::En => format!("Failed to load rules: {err}"),
                },
            });
        }
        if let Some(reason) = &self.offline_reason {
            return Some(Banner {
                kind: BannerKind::Warn,
                text: match lang {
                    Lang::Zh => format!("未连接到质子 OS 主机服务（{reason}）；桌面预览请使用 --demo"),
                    Lang::En => {
                        format!("Gizlet OS host service unavailable ({reason}); pass --demo for desktop preview")
                    }
                },
            });
        }
        if self.hello.kids_mode {
            return Some(Banner {
                kind: BannerKind::Warn,
                text: lang
                    .pick(
                        "当前处于儿童模式：存储扫描与商店安装已受限",
                        "Kids Mode is active: local scanning and Store installs are restricted",
                    )
                    .to_string(),
            });
        }
        if !self.missing_permissions.is_empty() {
            let list: Vec<&str> = self.missing_permissions.iter().map(String::as_str).collect();
            let joined = list.join(", ");
            return Some(Banner {
                kind: BannerKind::Warn,
                text: match lang {
                    Lang::Zh => format!("缺少权限：{joined} — 请在系统「应用详情 → 权限」中开启"),
                    Lang::En => format!("Missing permissions: {joined} — enable in App Details -> Permissions"),
                },
            });
        }
        if let Some(busy) = &self.busy {
            let text = match busy {
                BusyKind::Loading => lang.pick("正在扫描本地存储卷 L1 索引…", "Scanning local L1 storage indexes…"),
                BusyKind::RefreshingIndex => {
                    lang.pick("正在刷新存储卷 L1 文件索引，请稍候…", "Refreshing volume L1 file index…")
                }
                BusyKind::Installing => {
                    lang.pick("正在请求商店安装，请在系统确认框中确认…", "Waiting for Store install confirmation…")
                }
            };
            return Some(Banner { kind: BannerKind::Busy, text: text.to_string() });
        }
        if let Some(err) = &self.host_error {
            return Some(Banner {
                kind: BannerKind::Error,
                text: match lang {
                    Lang::Zh => format!("主机服务返回错误：{} ({})", err.message, err.code),
                    Lang::En => format!("Host error: {} ({})", err.message, err.code),
                },
            });
        }
        None
    }

    pub fn set_tab(&mut self, idx: usize) {
        self.tab = FilterTab::from_index(idx.min(TABS - 1));
        self.tab_since = self.now;
    }

    pub fn update(&mut self, c: &Controls, now: f64, dt: f32) {
        self.now = now;
        if self.toast.as_ref().is_some_and(|t| t.until < now) {
            self.toast = None;
        }

        // Process asynchronous replies from the host worker thread.
        for reply in self.worker.poll() {
            self.handle_reply(reply);
        }

        // Periodically drain host events & poll live download progress.
        if now - self.last_event_drain >= 0.4 {
            self.last_event_drain = now;
            self.worker.send(HostCmd::DrainEvents);
        }
        let has_active_installs = !self.downloads.is_empty() || !self.pending_installs.is_empty();
        if has_active_installs && self.busy.is_none() && now - self.last_poll >= 1.5 {
            self.last_poll = now;
            self.worker.send(HostCmd::PollProgress);
        }

        // Smooth scroll interpolation.
        let t = self.tab.index();
        let diff = self.target_scroll[t] - self.scroll[t];
        if diff.abs() < 0.5 {
            self.scroll[t] = self.target_scroll[t];
        } else {
            self.scroll[t] += diff * (dt * 14.0).clamp(0.0, 1.0);
        }

        if c.pressed(Button::B) {
            self.quit = true;
            return;
        }
        if c.pressed(Button::Select) {
            self.lang = self.lang.toggle();
        }
        if c.pressed(Button::L1) {
            let next = (self.tab.index() + TABS - 1) % TABS;
            self.set_tab(next);
        }
        if c.pressed(Button::R1) {
            let next = (self.tab.index() + 1) % TABS;
            self.set_tab(next);
        }

        let count = self.count_for_tab(self.tab);
        let tab_idx = self.tab.index();
        if count > 0 {
            if c.nav(Button::Down) {
                self.selected[tab_idx] = (self.selected[tab_idx] + 1).min(count - 1);
            }
            if c.nav(Button::Up) {
                self.selected[tab_idx] = self.selected[tab_idx].saturating_sub(1);
            }
            if c.pressed(Button::R2) {
                self.selected[tab_idx] = (self.selected[tab_idx] + 5).min(count - 1);
            }
            if c.pressed(Button::L2) {
                self.selected[tab_idx] = self.selected[tab_idx].saturating_sub(5);
            }
        }

        if c.pressed(Button::Y) {
            self.trigger_refresh_index();
        }
        if c.pressed(Button::X) {
            self.trigger_batch_install();
        }
        if c.pressed(Button::A) {
            self.trigger_primary_action();
        }
    }

    fn handle_reply(&mut self, reply: HostReply) {
        let lang = self.lang;
        match reply {
            HostReply::Snapshot(snap) => {
                self.busy = None;
                self.apply_snapshot(*snap);
            }
            HostReply::Progress { installed, downloads } => {
                if let Some(map) = installed {
                    self.installed = map;
                }
                if let Some(jobs) = downloads {
                    self.downloads = jobs;
                }
                self.prune_pending_installs();
                self.recompute_rows();
            }
            HostReply::IndexRefreshed { volumes_refreshed, indexed_files, snapshot } => {
                self.busy = None;
                self.host_error = None;
                self.apply_snapshot(*snapshot);
                let msg = match lang {
                    Lang::Zh => format!("已刷新 {volumes_refreshed} 个存储卷（{indexed_files} 个文件）"),
                    Lang::En => format!("Refreshed {volumes_refreshed} volume(s) ({indexed_files} files)"),
                };
                self.toast(msg, ToastKind::Success);
            }
            HostReply::InstallResult { batch, result } => {
                self.busy = None;
                match result {
                    Ok(out) => {
                        for r in &out.queued {
                            self.pending_installs.insert(r.clone());
                        }
                        self.recompute_rows();
                        self.worker.send(HostCmd::PollProgress);
                        let msg = if !out.queued.is_empty() {
                            let n = out.queued.len();
                            match lang {
                                Lang::Zh => {
                                    if batch {
                                        format!("已加入安装队列：{n} 款游戏")
                                    } else {
                                        "已加入后台安装队列".into()
                                    }
                                }
                                Lang::En => {
                                    if batch {
                                        format!("Queued {n} game(s) for install")
                                    } else {
                                        "Queued for install".into()
                                    }
                                }
                            }
                        } else if !out.already_installed.is_empty() {
                            lang.pick("选中的游戏已经安装", "Selected game(s) already installed").into()
                        } else {
                            lang.pick("商店未能接受该安装请求", "Store could not queue the requested package").into()
                        };
                        let kind = if !out.queued.is_empty() { ToastKind::Success } else { ToastKind::Warn };
                        self.toast(msg, kind);
                    }
                    Err(err) => self.handle_host_error(err),
                }
            }
            HostReply::LaunchResult { display_name, result } => match result {
                Ok(LaunchOutcome::ExitToRun) => {
                    self.quit = true;
                }
                Ok(LaunchOutcome::DemoLaunched(_)) => {
                    let msg = match lang {
                        Lang::Zh => format!("演示模式：即将启动《{display_name}》"),
                        Lang::En => format!("Demo mode: would launch {display_name}"),
                    };
                    self.toast(msg, ToastKind::Success);
                }
                Err(err) => self.handle_host_error(err),
            },
            HostReply::Event(event) => match event.as_str() {
                "downloads.changed" => {
                    self.worker.send(HostCmd::PollProgress);
                }
                "session.handoff" => {
                    self.quit = true;
                }
                _ => {}
            },
        }
    }

    fn handle_host_error(&mut self, err: HostError) {
        let lang = self.lang;
        if err.is_cancelled() {
            self.toast(lang.pick("已取消安装", "Install cancelled").into(), ToastKind::Info);
            return;
        }
        if err.is_kids_blocked() {
            self.toast(
                lang.pick("儿童模式下无法执行此操作", "This action is blocked in Kids Mode").into(),
                ToastKind::Warn,
            );
            return;
        }
        if err.is_permission_denied() {
            if let Some(p) = err.permission.clone() {
                self.missing_permissions.insert(p.clone());
                let msg = match lang {
                    Lang::Zh => format!("缺少权限 {p}：请在应用详情中开启"),
                    Lang::En => format!("Missing permission {p}: enable in App Details"),
                };
                self.toast(msg, ToastKind::Warn);
                return;
            }
        }
        let msg = match err.code.as_str() {
            "assets_missing" => lang.pick("缺少必需的本地游戏文件", "Required local game data is missing").into(),
            "assets_offline" => {
                lang.pick("游戏数据所在的存储卷当前未挂载", "Storage volume for game data is offline").into()
            }
            "space_exhausted" => lang.pick("存储空间不足，无法安装", "Not enough storage space").into(),
            _ => match lang {
                Lang::Zh => format!("操作失败：{}", err.message),
                Lang::En => format!("Action failed: {}", err.message),
            },
        };
        self.toast(msg, ToastKind::Error);
    }

    fn trigger_refresh_index(&mut self) {
        if self.busy.is_some() {
            return;
        }
        if self.offline_reason.is_some() {
            self.toast(self.lang.pick("主机服务离线，无法刷新索引", "Host service is offline").into(), ToastKind::Warn);
            return;
        }
        if !self.is_demo && !self.hello.can("assets.scan") {
            self.missing_permissions.insert("assets.scan".into());
            self.toast(
                self.lang.pick("缺少 assets.scan 权限，请在应用详情中开启", "Enable assets.scan in App Details").into(),
                ToastKind::Warn,
            );
            return;
        }
        self.busy = Some(BusyKind::RefreshingIndex);
        self.worker.send(HostCmd::RefreshIndex);
    }

    fn trigger_batch_install(&mut self) {
        if self.busy.is_some() {
            return;
        }
        let repos = self.installable_repos();
        if repos.is_empty() {
            self.toast(
                self.lang.pick("当前没有待安装的可安装游戏", "No matched games waiting to install").into(),
                ToastKind::Info,
            );
            return;
        }
        if !self.is_demo && !self.hello.can("store.install") {
            self.missing_permissions.insert("store.install".into());
            self.toast(
                self.lang
                    .pick("缺少 store.install 权限，请在应用详情中开启", "Enable store.install in App Details")
                    .into(),
                ToastKind::Warn,
            );
            return;
        }
        self.busy = Some(BusyKind::Installing);
        self.worker.send(HostCmd::Install { repos, batch: true });
    }

    fn trigger_primary_action(&mut self) {
        if self.busy.is_some() {
            return;
        }
        let visible = self.visible_rows();
        let idx = self.selected[self.tab.index()];
        let Some(row) = visible.get(idx).cloned().cloned() else {
            return;
        };
        let display_name = row.game.display_name(self.lang).to_string();
        match row.state {
            RowState::Installable { .. } => {
                if row.game.repo.is_empty() {
                    self.toast(
                        self.lang.pick("此条目未配置商店仓库地址", "No Store repository key for this item").into(),
                        ToastKind::Warn,
                    );
                    return;
                }
                if !self.is_demo && !self.hello.can("store.install") {
                    self.missing_permissions.insert("store.install".into());
                    self.toast(
                        self.lang
                            .pick("缺少 store.install 权限，请在应用详情中开启", "Enable store.install in App Details")
                            .into(),
                        ToastKind::Warn,
                    );
                    return;
                }
                self.busy = Some(BusyKind::Installing);
                self.worker.send(HostCmd::Install { repos: vec![row.game.repo], batch: false });
            }
            RowState::Installed { playability, .. } => {
                if !playability.is_ready() {
                    let msg = match playability {
                        Playability::Offline => self.lang.pick(
                            "存储卷未挂载：请插入对应 TF2 卡或 U 盘",
                            "Volume offline: insert TF2 card or USB drive",
                        ),
                        _ => self
                            .lang
                            .pick("本地游戏数据缺失，请检查文件或刷新索引", "Required local game data is missing"),
                    };
                    self.toast(msg.into(), ToastKind::Warn);
                    return;
                }
                if !self.is_demo && !self.hello.can("apps.launch") {
                    self.missing_permissions.insert("apps.launch".into());
                    self.toast(
                        self.lang
                            .pick("缺少 apps.launch 权限，请在应用详情中开启", "Enable apps.launch in App Details")
                            .into(),
                        ToastKind::Warn,
                    );
                    return;
                }
                self.worker.send(HostCmd::Launch { id: row.game.id, display_name });
            }
            RowState::Installing { .. } => {
                self.toast(
                    self.lang.pick("正在后台下载安装中，请稍候…", "Install is already in progress…").into(),
                    ToastKind::Info,
                );
            }
            RowState::NotFound { .. } => {
                self.toast(
                    self.lang
                        .pick(
                            "未找到本地匹配文件，放入文件后按 Y 刷新索引",
                            "No matching local files; add files and press Y",
                        )
                        .into(),
                    ToastKind::Info,
                );
            }
        }
    }
}

/// Computes grouped row states from rules, installed apps, active downloads, and stateless L1 scan results.
pub fn compute_game_rows(
    games: &[GameEntry],
    installed: &HashMap<String, InstalledApp>,
    downloads: &[DownloadJob],
    pending_installs: &HashSet<String>,
    scan: &ScanSnapshot,
) -> Vec<GameRow> {
    let mut rows = Vec::with_capacity(games.len());

    for (original_index, game) in games.iter().enumerate() {
        // Match every declared slot against scan.results.
        let mut slot_matches = Vec::with_capacity(game.slots.len());
        let mut missing_slots = Vec::new();
        let mut found_preview: Option<String> = None;

        for slot in &game.slots {
            let best = scan
                .results
                .iter()
                .find(|r| {
                    r.id == game.id
                        && r.asset == slot.asset
                        && (r.repo.is_empty() || game.repo.is_empty() || r.repo == game.repo)
                        && !r.matches.is_empty()
                })
                .and_then(|r| r.matches.first());

            if let Some(m) = best {
                if found_preview.is_none() {
                    found_preview = Some(format!("{}: {}/{}", slot.asset, m.label, m.display_path));
                }
                slot_matches.push((slot.asset.clone(), m.clone()));
            } else {
                missing_slots.push(slot.asset.clone());
            }
        }

        let all_slots_matched = !game.slots.is_empty() && missing_slots.is_empty();
        let loc = if all_slots_matched {
            let primary_asset = &game.slots[game.primary_slot_index()].asset;
            let primary = slot_matches
                .iter()
                .find(|(a, _)| a == primary_asset)
                .or_else(|| slot_matches.first())
                .map(|(_, m)| m.clone());
            primary.map(|m| {
                let extra_slots =
                    slot_matches.iter().filter(|(a, _)| a != primary_asset).map(|(a, _)| a.clone()).collect();
                MatchSummary {
                    volume_label: m.label,
                    display_path: m.display_path,
                    zip_entry: m.zip_entry,
                    extra_slots,
                }
            })
        } else {
            None
        };

        let active_dl = downloads
            .iter()
            .find(|d| !d.removing && (d.id == game.id || (!game.repo.is_empty() && d.repo == game.repo)));

        let state = if let Some(inst) = installed.get(&game.id) {
            RowState::Installed { playability: Playability::from_opt(inst.playability.as_deref()), loc }
        } else if let Some(job) = active_dl {
            RowState::Installing { percent: job.percent(), stage: job.stage.clone(), loc }
        } else if !game.repo.is_empty() && pending_installs.contains(&game.repo) {
            RowState::Installing { percent: None, stage: Some("queued".into()), loc }
        } else if let Some(loc) = loc {
            RowState::Installable { loc }
        } else {
            RowState::NotFound { missing_slots, found_preview }
        };

        rows.push(GameRow { game: game.clone(), state, original_index });
    }

    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{RuleScanResult, ScanMatch};
    use crate::rules::SlotSpec;
    use std::collections::BTreeMap;

    fn sample_multi_slot_game() -> GameEntry {
        GameEntry {
            repo: "gizlet.io/idy/naomi-alien-front".into(),
            id: "io.gizlet.naomi.alien-front".into(),
            name: "Alien Front".into(),
            names: BTreeMap::from([("zh-CN".into(), "异形前线".into())]),
            slots: vec![
                SlotSpec { asset: "rom".into(), kind: "file".into() },
                SlotSpec { asset: "bios".into(), kind: "file".into() },
            ],
        }
    }

    #[test]
    fn multi_slot_game_requires_all_slots_to_be_installable() {
        let game = sample_multi_slot_game();
        // Only `rom` matched -> still NotFound with missing `bios` hint.
        let partial_scan = ScanSnapshot {
            unindexed_volumes: Vec::new(),
            results: vec![RuleScanResult {
                id: game.id.clone(),
                asset: "rom".into(),
                repo: game.repo.clone(),
                matches: vec![ScanMatch {
                    volume: "uuid:TF2".into(),
                    label: "EASYROMS".into(),
                    display_path: "roms/naomi/alienfnt.zip".into(),
                    zip_entry: None,
                }],
            }],
        };
        let rows = compute_game_rows(std::slice::from_ref(&game), &HashMap::new(), &[], &HashSet::new(), &partial_scan);
        match &rows[0].state {
            RowState::NotFound { missing_slots, found_preview } => {
                assert_eq!(missing_slots, &vec!["bios".to_string()]);
                assert!(found_preview.as_deref().unwrap().contains("alienfnt.zip"));
            }
            other => panic!("expected NotFound for partial match, got {other:?}"),
        }

        // Both `rom` and `bios` matched -> Installable with extra_slots = ["bios"].
        let mut full_scan = partial_scan;
        full_scan.results.push(RuleScanResult {
            id: game.id.clone(),
            asset: "bios".into(),
            repo: game.repo.clone(),
            matches: vec![ScanMatch {
                volume: "uuid:TF2".into(),
                label: "EASYROMS".into(),
                display_path: "bios/naomi.zip".into(),
                zip_entry: None,
            }],
        });
        let rows = compute_game_rows(&[game], &HashMap::new(), &[], &HashSet::new(), &full_scan);
        match &rows[0].state {
            RowState::Installable { loc } => {
                assert_eq!(loc.volume_label, "EASYROMS");
                assert_eq!(loc.display_path, "roms/naomi/alienfnt.zip");
                assert_eq!(loc.extra_slots, vec!["bios".to_string()]);
            }
            other => panic!("expected Installable, got {other:?}"),
        }
    }

    #[test]
    fn download_and_installed_states_take_precedence() {
        let game = sample_multi_slot_game();
        let dl = DownloadJob {
            id: game.id.clone(),
            name: "Alien Front".into(),
            repo: game.repo.clone(),
            active: true,
            removing: false,
            stage: Some("downloading".into()),
            done: 50,
            total: 100,
        };
        let rows = compute_game_rows(
            std::slice::from_ref(&game),
            &HashMap::new(),
            &[dl],
            &HashSet::new(),
            &ScanSnapshot::default(),
        );
        assert!(matches!(rows[0].state, RowState::Installing { percent: Some(50), .. }));

        let mut installed = HashMap::new();
        installed.insert(
            game.id.clone(),
            InstalledApp {
                id: game.id.clone(),
                name: "Alien Front".into(),
                localized_name: "异形前线".into(),
                playability: Some("missing".into()),
                version: "1.0.0".into(),
            },
        );
        let rows = compute_game_rows(&[game], &installed, &[], &HashSet::new(), &ScanSnapshot::default());
        assert!(matches!(rows[0].state, RowState::Installed { playability: Playability::Missing, .. }));
    }
}
