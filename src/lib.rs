//! **VIper Phone OS** (`viper-phone-os` v0.1.0) — Interactive 3D in-hand Phone OS homescreen
//! for GTA VI (VIper).
//!
//! Renders an iOS / GTA VI-style Homescreen App Grid directly onto Jason & Lucia's 3D in-hand
//! phone screen (`512×1024`), featuring:
//! - Built-in **Quick Trainer** app (Teleport to Waypoint, Heal & Max Armor, Clear/Never Wanted,
//!   God Mode, Super Run, Super Jump, Repair & Flip Vehicle, Favorite Vehicle Spawner, Time &
//!   Weather).
//! - Dynamic **Mod Hub** auto-discovering all loaded VIper mods via the shared VIper Bus
//!   (`Game::mod_menus()` & `Game::exports()`) with 1-tap **Open Menu** & clickable bus commands.
//! - Full **Web-App Hosting** for installed `surfaces/apps/*/index.html` 3D phone apps (including
//!   **SYNDICATE OS** from Crime Syndicate) via `viper.phone.focus` arbitration, with `Home` or
//!   `LB + RB` returning smoothly to the VIper Phone OS Homescreen.
//! - On-phone **Settings & Live 3D Phone Diagnostics** + Launcher HTML configuration UI.

#![cfg_attr(not(test), no_std)]
#![cfg_attr(test, allow(dead_code))]

extern crate alloc;

mod config;
mod discovery;
mod mirror;
mod trainer;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

use viper::menu::{Event, Menu, MenuHandler, Page, Row};
use viper::phone::{
    write_active_app_manifest, PhoneApp, PhoneAppInfo, PhoneSession, PhoneSource,
    PHONE_FOCUS_EVENT,
};
use viper::{Args, Chord, Flow, Game, Key, Mod, Result};
use viper_rt::pad::{self, PadButton};
use viper_rt::surface::{self, DEFAULT_SHM_FILE, PHONE_NATIVE_H, PHONE_NATIVE_W};
use viper_rt::sys::{self, WidePath};

use crate::config::{Config, Theme, DEFAULT_VICENET_URL};
use crate::discovery::{
    discover_apps, serialize_os_state, AppKind, DiscoveredApp, OWN_APP_ID,
};
use crate::trainer::TrainerState;

#[cfg(not(test))]
viper::register!(register);

const PHONE_OS_HTML: &str = include_str!("phone_os.html");
const UI_VERSION: &str = "0.1.5";
const APP_TITLE: &str = "VIper Phone OS";
const APP_DIR: &str = "surfaces/apps/viper_phone_os";
const RELOAD_COOLDOWN_MS: u64 = 3_000;
const MAX_RELOAD_ATTEMPTS: u8 = 3;
const PING_INTERVAL_MS: u64 = 2_000;
const MAX_PINGS: u8 = 6;

/// Shared mutable runtime state for VIper Phone OS.
struct OsState {
    cfg: Config,
    trainer: TrainerState,
    apps: Vec<DiscoveredApp>,
    last_toast: String,
    last_scan_ms: u64,
    /// When the player launched a hosted sibling web app (e.g. SYNDICATE OS), stores its title.
    hosted_web_app: Option<String>,
    /// Prevents rapid double-triggers of the controller `LB + RB` home chord.
    lb_rb_latched: bool,
    /// Rate-limited message trace counter for `viper-phone-os.log`.
    msg_log_count: u8,
    /// Tracks whether the current-version phone HTML has connected cleanly.
    ui_connected: bool,
    /// Rate-limiting state for stale-UI reload requests so queued pre-boot messages never flood CEF.
    last_reload_req_ms: u64,
    reload_req_count: u8,
    /// Active ping handshake state so we immediately re-identify UI version even after SHM flush.
    last_ping_ms: u64,
    ping_count: u8,
    /// Rate-limited `on_open` telemetry log counter.
    open_log_count: u8,
    /// Rate-limited view transition log counter.
    view_log_count: u8,
}

impl OsState {
    fn new(cfg: Config) -> Self {
        Self {
            cfg,
            trainer: TrainerState::default(),
            apps: Vec::new(),
            last_toast: String::new(),
            last_scan_ms: 0,
            hosted_web_app: None,
            lb_rb_latched: false,
            msg_log_count: 0,
            ui_connected: false,
            last_reload_req_ms: 0,
            reload_req_count: 0,
            last_ping_ms: 0,
            ping_count: 0,
            open_log_count: 0,
            view_log_count: 0,
        }
    }

    /// Returns `true` when we should send a `{"type":"ping"}` to prompt the active phone page
    /// to report its `ui_ver` and loaded URL.
    fn should_ping(&mut self, now_ms: u64) -> bool {
        if self.ui_connected || self.ping_count >= MAX_PINGS {
            return false;
        }
        if self.ping_count > 0 && now_ms.saturating_sub(self.last_ping_ms) < PING_INTERVAL_MS {
            return false;
        }
        self.ping_count += 1;
        self.last_ping_ms = now_ms;
        true
    }

    /// Evaluates a `Hello { ui_ver }` handshake. Returns `Some(attempt)` when a reload should be
    /// requested (rate-limited to once every 3 s, max 3 attempts, and never after current UI connects).
    fn check_hello_reload(&mut self, ui_ver: &str, now_ms: u64) -> Option<u8> {
        if ui_ver == UI_VERSION {
            self.ui_connected = true;
            return None;
        }
        if self.ui_connected || self.reload_req_count >= MAX_RELOAD_ATTEMPTS {
            return None;
        }
        if self.reload_req_count > 0 && now_ms.saturating_sub(self.last_reload_req_ms) < RELOAD_COOLDOWN_MS {
            return None;
        }
        self.reload_req_count += 1;
        self.last_reload_req_ms = now_ms;
        Some(self.reload_req_count)
    }

    fn refresh_apps(&mut self, g: &Game<'_>) {
        self.apps = discover_apps(g, &self.cfg);
        self.last_scan_ms = viper_rt::sys::now_ms();
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        self.last_toast = msg.into();
    }
}

type SharedState = Rc<RefCell<OsState>>;

// ── Lightweight JSON action parser (no_std, zero dependencies) ──────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PhoneOsAction {
    Hello { ui_ver: String, url: String },
    ViewChanged { view: String },
    Refresh,
    OpenMenu { module: String },
    OpenClassicMenu { module: String },
    RunCmd { module: String, cmd: String },
    LaunchWeb { id: String },
    QtTpWaypoint,
    QtHeal,
    QtClearWanted,
    QtToggleNeverWanted,
    QtToggleGod,
    QtToggleSuperRun,
    QtToggleSuperJump,
    QtRepairVehicle,
    QtSpawnVehicle { id: String },
    QtWeather { id: String },
    QtTime { id: String },
    SetTheme { id: String },
    ToggleGrid,
    ToggleQuickTrainer,
    ToggleAutoHome,
    ToggleMirrorMenus,
    ToggleViceNet,
    StockPhone,
    Unknown(String),
}

/// Extracts a string value for `"key":"value"` from a flat JSON object.
pub fn json_str_field(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let idx = json.find(&needle)?;
    let rest = &json[idx + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    let mut chars = after.chars();
    if chars.next()? != '"' {
        return None;
    }
    let mut out = String::new();
    let mut escaped = false;
    for ch in chars {
        if escaped {
            match ch {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                'n' => out.push('\n'),
                't' => out.push('\t'),
                other => out.push(other),
            }
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

impl PhoneOsAction {
    pub fn parse(raw: &str) -> Self {
        let Some(act) = json_str_field(raw, "action") else {
            return PhoneOsAction::Unknown(String::new());
        };
        match act.as_str() {
            "hello" => PhoneOsAction::Hello {
                ui_ver: json_str_field(raw, "ui_ver").unwrap_or_default(),
                url: json_str_field(raw, "url").unwrap_or_default(),
            },
            "view" => PhoneOsAction::ViewChanged {
                view: json_str_field(raw, "view").unwrap_or_default(),
            },
            "refresh" => PhoneOsAction::Refresh,
            "open_menu" => PhoneOsAction::OpenMenu {
                module: json_str_field(raw, "module")
                    .or_else(|| json_str_field(raw, "id"))
                    .unwrap_or_default(),
            },
            "open_classic_menu" => PhoneOsAction::OpenClassicMenu {
                module: json_str_field(raw, "module")
                    .or_else(|| json_str_field(raw, "id"))
                    .unwrap_or_default(),
            },
            "run_cmd" => PhoneOsAction::RunCmd {
                module: json_str_field(raw, "module").unwrap_or_default(),
                cmd: json_str_field(raw, "cmd").unwrap_or_default(),
            },
            "launch_web" => PhoneOsAction::LaunchWeb {
                id: json_str_field(raw, "id").unwrap_or_default(),
            },
            "qt_tp_wp" => PhoneOsAction::QtTpWaypoint,
            "qt_heal" => PhoneOsAction::QtHeal,
            "qt_clear_wanted" => PhoneOsAction::QtClearWanted,
            "qt_toggle_never_wanted" => PhoneOsAction::QtToggleNeverWanted,
            "qt_toggle_god" => PhoneOsAction::QtToggleGod,
            "qt_toggle_super_run" => PhoneOsAction::QtToggleSuperRun,
            "qt_toggle_super_jump" => PhoneOsAction::QtToggleSuperJump,
            "qt_repair_veh" => PhoneOsAction::QtRepairVehicle,
            "qt_spawn_veh" => PhoneOsAction::QtSpawnVehicle {
                id: json_str_field(raw, "id").unwrap_or_default(),
            },
            "qt_weather" => PhoneOsAction::QtWeather {
                id: json_str_field(raw, "id").unwrap_or_default(),
            },
            "qt_time" => PhoneOsAction::QtTime {
                id: json_str_field(raw, "id").unwrap_or_default(),
            },
            "set_theme" => PhoneOsAction::SetTheme {
                id: json_str_field(raw, "id").unwrap_or_default(),
            },
            "toggle_grid" => PhoneOsAction::ToggleGrid,
            "toggle_quick_trainer" => PhoneOsAction::ToggleQuickTrainer,
            "toggle_auto_home" => PhoneOsAction::ToggleAutoHome,
            "toggle_mirror_menus" => PhoneOsAction::ToggleMirrorMenus,
            "toggle_vicenet" => PhoneOsAction::ToggleViceNet,
            "stock_phone" => PhoneOsAction::StockPhone,
            other => PhoneOsAction::Unknown(other.to_string()),
        }
    }
}

// ── Focus & App Switching Helpers ───────────────────────────────────────────────────────

fn reclaim_home(g: &Game<'_>, state: &SharedState, notify_user: bool) {
    {
        let mut st = state.borrow_mut();
        st.hosted_web_app = None;
        st.refresh_apps(g);
        st.set_toast("VIper Phone OS Homescreen");
    }
    write_active_app_manifest(
        OWN_APP_ID,
        APP_TITLE,
        APP_DIR,
        "cef",
        PHONE_NATIVE_W,
        PHONE_NATIVE_H,
    );
    let _ = g.emit(PHONE_FOCUS_EVENT, Args::new().with(OWN_APP_ID));
    if notify_user {
        let _ = g.notify("VIper Phone OS: Returned to Homescreen");
    }
}

fn toml_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Formats `<game>/surfaces/active_phone.toml` for an external loopback companion URL app
/// (`url = "http://127.0.0.1:..."`), matching `SurfaceSupervisor::parse_active_manifest`.
pub fn format_active_url_manifest(
    id: &str,
    title: &str,
    url: &str,
    producer: &str,
    width: u32,
    height: u32,
) -> String {
    let prod = if producer.is_empty() { "cef" } else { producer };
    format!(
        "# Managed by VIper phone surface runtime. Read by viper-play to launch the surface host.\n\
         id = \"{}\"\n\
         title = \"{}\"\n\
         producer = \"{}\"\n\
         region = \"{DEFAULT_SHM_FILE}\"\n\
         width = {width}\n\
         height = {height}\n\
         url = \"{}\"\n",
        toml_escape(id),
        toml_escape(title),
        toml_escape(prod),
        toml_escape(url)
    )
}

fn write_active_url_manifest(
    id: &str,
    title: &str,
    url: &str,
    producer: &str,
    width: u32,
    height: u32,
) {
    let dir = sys::exe_dir();
    let surfaces_dir = WidePath::join(&[&dir], "surfaces");
    if !sys::is_dir(&surfaces_dir) {
        let _ = sys::create_dir(&surfaces_dir);
    }
    let body = format_active_url_manifest(id, title, url, producer, width, height);
    let path = WidePath::join(&[&dir], "surfaces\\active_phone.toml");
    let _ = sys::write_file_atomic(&path, body.as_bytes());
}

fn launch_web_app(g: &Game<'_>, state: &SharedState, target_id: &str) -> String {
    let app = {
        let st = state.borrow();
        st.apps
            .iter()
            .find(|a| a.kind == AppKind::WebApp && a.module == target_id)
            .cloned()
    };
    let Some(app) = app else {
        return format!("Web app '{target_id}' not found");
    };

    if !app.url.is_empty() {
        write_active_url_manifest(
            &app.module,
            &app.title,
            &app.url,
            &app.producer,
            PHONE_NATIVE_W,
            PHONE_NATIVE_H,
        );
    } else {
        write_active_app_manifest(
            &app.module,
            &app.title,
            &app.app_dir,
            &app.producer,
            PHONE_NATIVE_W,
            PHONE_NATIVE_H,
        );
    }
    let _ = g.emit(PHONE_FOCUS_EVENT, Args::new().with(app.module.as_str()));

    state.borrow_mut().hosted_web_app = Some(app.title.clone());
    let _ = g.notify(&format!(
        "Phone OS: Launched {} (Home or LB+RB to return)",
        app.title
    ));
    let target_desc = if app.url.is_empty() {
        app.app_dir.as_str()
    } else {
        app.url.as_str()
    };
    viper::log!(
        "viper-phone-os: launched hosted web app '{}' ({}) -> {}",
        app.title,
        app.module,
        target_desc
    );
    format!("Launched {}", app.title)
}

fn push_snapshot(g: &Game<'_>, phone: &mut PhoneSession, state: &SharedState, force_home: bool) {
    let st = state.borrow();
    let json = serialize_os_state(
        g,
        &st.cfg,
        &st.trainer,
        &st.apps,
        phone.stats(),
        &st.last_toast,
        force_home,
    );
    phone.send_json(&json);
}

// ── 3D Phone App Implementation ─────────────────────────────────────────────────────────

struct PhoneOsApp {
    state: SharedState,
}

impl PhoneOsApp {
    fn new(state: SharedState) -> Self {
        Self { state }
    }
}

impl PhoneApp for PhoneOsApp {
    fn info(&self) -> PhoneAppInfo {
        PhoneAppInfo::new(OWN_APP_ID, APP_TITLE)
    }

    fn source(&self) -> PhoneSource {
        PhoneSource::InlineHtml(PHONE_OS_HTML)
    }

    fn on_open(&mut self, g: &Game<'_>, phone: &mut PhoneSession) -> Result<()> {
        let now_ms = viper_rt::sys::now_ms();
        let stats = phone.stats();
        let (force_home, open_idx, ui_conn, do_ping) = {
            let mut st = self.state.borrow_mut();
            st.refresh_apps(g);
            let idx = if st.open_log_count < 10 {
                st.open_log_count += 1;
                Some(st.open_log_count)
            } else {
                None
            };
            let ping = st.should_ping(now_ms);
            (st.cfg.auto_open_home, idx, st.ui_connected, ping)
        };
        if let Some(idx) = open_idx {
            viper::log!(
                "viper-phone-os: open #{idx} (seq={}, prod_pid={}, prod_state={}, prod_hb={}, blits={}, ui_connected={ui_conn})",
                stats.shm_seq,
                stats.prod_pid,
                stats.prod_state,
                stats.prod_hb_ms,
                stats.phone_blits
            );
        }
        if force_home {
            phone.set_capture_back(false);
        }
        if do_ping {
            phone.send_json("{\"type\":\"ping\"}");
        }
        push_snapshot(g, phone, &self.state, force_home);
        Ok(())
    }

    fn on_message(&mut self, g: &Game<'_>, phone: &mut PhoneSession, msg: &str) -> Result<()> {
        let action = PhoneOsAction::parse(msg);
        {
            let mut st = self.state.borrow_mut();
            if st.msg_log_count < 30 {
                st.msg_log_count += 1;
                let idx = st.msg_log_count;
                viper::log!("viper-phone-os: msg[{idx}] {:?}", action);
            }
        }
        let mut switched_away = false;

        match action {
            PhoneOsAction::Hello { ui_ver, url } => {
                let now_ms = viper_rt::sys::now_ms();
                let (was_connected, reload_attempt) = {
                    let mut st = self.state.borrow_mut();
                    let prev = st.ui_connected;
                    let attempt = st.check_hello_reload(&ui_ver, now_ms);
                    if ui_ver == UI_VERSION {
                        st.refresh_apps(g);
                    }
                    (prev, attempt)
                };
                if ui_ver == UI_VERSION {
                    if !was_connected {
                        if url.is_empty() {
                            viper::log!("viper-phone-os: phone UI v{UI_VERSION} connected cleanly");
                        } else {
                            viper::log!("viper-phone-os: phone UI v{UI_VERSION} connected cleanly (url={url})");
                        }
                    }
                } else {
                    if let Some(attempt) = reload_attempt {
                        viper::log!(
                            "viper-phone-os: stale phone UI detected (got '{ui_ver}', expected '{UI_VERSION}', url='{url}', reload {attempt}/{MAX_RELOAD_ATTEMPTS})"
                        );
                        phone.send_json("{\"type\":\"reload\"}");
                    }
                    // Don't flood `os_state` back into a stale/reloading page or pre-restart backlog.
                    return Ok(());
                }
                if let Some(mjson) = mirror::last_snapshot_json() {
                    phone.send_json(&mjson);
                }
            }
            PhoneOsAction::ViewChanged { view } => {
                // Inside subpages (quick_trainer / mod / settings), capture B/Circle as nav::BACK
                // so it returns to Homescreen instead of putting the 3D phone away!
                let capture = matches!(view.as_str(), "quick_trainer" | "mod" | "settings");
                phone.set_capture_back(capture);
                {
                    let mut st = self.state.borrow_mut();
                    if st.view_log_count < 20 {
                        st.view_log_count += 1;
                        viper::log!("viper-phone-os: view -> '{view}' (capture_back={capture})");
                    }
                }
                return Ok(());
            }
            PhoneOsAction::Refresh => {
                let mut st = self.state.borrow_mut();
                st.refresh_apps(g);
                let n = st.apps.len();
                st.set_toast(format!("Synced {n} apps on VIper Bus"));
            }
            PhoneOsAction::OpenMenu { module } => {
                let (menu_action, mod_title, use_mirror) = {
                    let st = self.state.borrow();
                    let app = st.apps.iter().find(|a| a.module == module);
                    let action = app
                        .map(|a| a.menu_action.clone())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "menu".to_string());
                    let title = app
                        .map(|a| a.title.clone())
                        .unwrap_or_else(|| discovery::pretty_title(&module));
                    (action, title, st.cfg.mirror_menus_in_phone && mirror::is_hook_installed())
                };
                if use_mirror {
                    mirror::begin_session(&module, &mod_title, viper_rt::sys::now_ms());
                } else {
                    mirror::end_session("classic");
                }
                let ok = g.open_mod_menu(&module, &menu_action);
                if !ok && use_mirror {
                    mirror::end_session("open_failed");
                }
                let msg = if ok && use_mirror {
                    format!("Opening {mod_title} in Phone...")
                } else if ok {
                    format!("{mod_title} classic menu active (Phone paused)")
                } else {
                    format!("Could not open {mod_title} menu")
                };
                self.state.borrow_mut().set_toast(msg);
            }
            PhoneOsAction::OpenClassicMenu { module } => {
                let (menu_action, mod_title) = {
                    let st = self.state.borrow();
                    let app = st.apps.iter().find(|a| a.module == module);
                    let action = app
                        .map(|a| a.menu_action.clone())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "menu".to_string());
                    let title = app
                        .map(|a| a.title.clone())
                        .unwrap_or_else(|| discovery::pretty_title(&module));
                    (action, title)
                };
                mirror::end_session("classic");
                let ok = g.open_mod_menu(&module, &menu_action);
                let msg = if ok {
                    format!("{mod_title} classic overlay open (Phone paused)")
                } else {
                    format!("Could not open {mod_title} menu")
                };
                self.state.borrow_mut().set_toast(msg);
            }
            PhoneOsAction::RunCmd { module, cmd } => {
                let toast = match g.call_export(&module, &cmd, &Args::new()) {
                    Ok(res) => {
                        if let Some(s) = res.str(0) {
                            format!("{cmd}: {s}")
                        } else if let Some(i) = res.int(0) {
                            format!("{cmd}: {i}")
                        } else {
                            format!("Ran {module}.{cmd}")
                        }
                    }
                    Err(e) => format!("{cmd}: {e}"),
                };
                self.state.borrow_mut().set_toast(toast);
            }
            PhoneOsAction::LaunchWeb { id } => {
                let toast = launch_web_app(g, &self.state, &id);
                self.state.borrow_mut().set_toast(toast);
                switched_away = true;
            }
            PhoneOsAction::QtTpWaypoint => {
                let toast = match self.state.borrow().trainer.teleport_waypoint(g) {
                    Ok(m) => m,
                    Err(e) => format!("Waypoint: {e}"),
                };
                self.state.borrow_mut().set_toast(toast);
            }
            PhoneOsAction::QtHeal => {
                let toast = match self.state.borrow().trainer.heal_and_armor(g) {
                    Ok(m) => m,
                    Err(e) => format!("Heal: {e}"),
                };
                self.state.borrow_mut().set_toast(toast);
            }
            PhoneOsAction::QtClearWanted => {
                let toast = match self.state.borrow().trainer.clear_wanted(g) {
                    Ok(m) => m,
                    Err(e) => format!("Wanted: {e}"),
                };
                self.state.borrow_mut().set_toast(toast);
            }
            PhoneOsAction::QtToggleNeverWanted => {
                let toast = match self.state.borrow_mut().trainer.toggle_never_wanted(g) {
                    Ok(m) => m,
                    Err(e) => format!("Never Wanted: {e}"),
                };
                self.state.borrow_mut().set_toast(toast);
            }
            PhoneOsAction::QtToggleGod => {
                let toast = match self.state.borrow_mut().trainer.toggle_god_mode(g) {
                    Ok(m) => m,
                    Err(e) => format!("God Mode: {e}"),
                };
                self.state.borrow_mut().set_toast(toast);
            }
            PhoneOsAction::QtToggleSuperRun => {
                let toast = match self.state.borrow_mut().trainer.toggle_super_run(g) {
                    Ok(m) => m,
                    Err(e) => format!("Super Run: {e}"),
                };
                self.state.borrow_mut().set_toast(toast);
            }
            PhoneOsAction::QtToggleSuperJump => {
                let toast = self.state.borrow_mut().trainer.toggle_super_jump();
                self.state.borrow_mut().set_toast(toast);
            }
            PhoneOsAction::QtRepairVehicle => {
                let toast = match self.state.borrow().trainer.repair_and_flip(g) {
                    Ok(m) => m,
                    Err(e) => format!("Vehicle: {e}"),
                };
                self.state.borrow_mut().set_toast(toast);
            }
            PhoneOsAction::QtSpawnVehicle { id } => {
                let toast = match self.state.borrow().trainer.spawn_favorite(g, &id) {
                    Ok(m) => m,
                    Err(e) => format!("Spawn: {e}"),
                };
                self.state.borrow_mut().set_toast(toast);
            }
            PhoneOsAction::QtWeather { id } => {
                let toast = match self.state.borrow_mut().trainer.set_weather_by_name(g, &id) {
                    Ok(m) => m,
                    Err(e) => format!("Weather: {e}"),
                };
                self.state.borrow_mut().set_toast(toast);
            }
            PhoneOsAction::QtTime { id } => {
                let toast = match self.state.borrow().trainer.set_time_preset(g, &id) {
                    Ok(m) => m,
                    Err(e) => format!("Time: {e}"),
                };
                self.state.borrow_mut().set_toast(toast);
            }
            PhoneOsAction::SetTheme { id } => {
                let mut st = self.state.borrow_mut();
                st.cfg.theme = Theme::from_slug(&id);
                st.cfg.save(g);
                let label = st.cfg.theme.label();
                st.set_toast(format!("Theme: {label}"));
            }
            PhoneOsAction::ToggleGrid => {
                let mut st = self.state.borrow_mut();
                st.cfg.grid_cols = if st.cfg.grid_cols == 4 { 3 } else { 4 };
                st.cfg.save(g);
                let cols = st.cfg.grid_cols;
                st.set_toast(format!("Homescreen Grid: {cols} Columns"));
            }
            PhoneOsAction::ToggleQuickTrainer => {
                let mut st = self.state.borrow_mut();
                st.cfg.show_quick_trainer = !st.cfg.show_quick_trainer;
                st.cfg.save(g);
                st.refresh_apps(g);
                let on = st.cfg.show_quick_trainer;
                st.set_toast(if on {
                    "Quick Trainer App: Shown"
                } else {
                    "Quick Trainer App: Hidden"
                });
            }
            PhoneOsAction::ToggleAutoHome => {
                let mut st = self.state.borrow_mut();
                st.cfg.auto_open_home = !st.cfg.auto_open_home;
                st.cfg.save(g);
                let on = st.cfg.auto_open_home;
                st.set_toast(if on {
                    "Auto-Open Homescreen: ON"
                } else {
                    "Auto-Open Homescreen: OFF"
                });
            }
            PhoneOsAction::ToggleMirrorMenus => {
                let mut st = self.state.borrow_mut();
                st.cfg.mirror_menus_in_phone = !st.cfg.mirror_menus_in_phone;
                st.cfg.save(g);
                let on = st.cfg.mirror_menus_in_phone;
                if !on {
                    mirror::end_session("disabled");
                }
                st.set_toast(if on {
                    "Mod Menus in Phone: ON"
                } else {
                    "Mod Menus in Phone: OFF (Classic Overlay)"
                });
            }
            PhoneOsAction::ToggleViceNet => {
                let mut st = self.state.borrow_mut();
                if st.cfg.vicenet_url.is_empty() {
                    st.cfg.vicenet_url = DEFAULT_VICENET_URL.to_string();
                    st.cfg.save(g);
                    st.refresh_apps(g);
                    st.set_toast("ViceNET Bridge: Enabled (localhost:8080)");
                } else {
                    st.cfg.vicenet_url.clear();
                    st.cfg.save(g);
                    st.refresh_apps(g);
                    st.set_toast("ViceNET Bridge: Disabled");
                }
            }
            PhoneOsAction::StockPhone => {
                phone.set_active(false);
                switched_away = true;
            }
            PhoneOsAction::Unknown(other) => {
                viper::log!("viper-phone-os: ignored unknown phone message '{other}'");
            }
        }

        if !switched_away {
            push_snapshot(g, phone, &self.state, false);
        }
        Ok(())
    }

    fn on_tick(&mut self, g: &Game<'_>, phone: &mut PhoneSession) -> Result<()> {
        let now = viper_rt::sys::now_ms();
        let do_ping = {
            let mut st = self.state.borrow_mut();
            if now.saturating_sub(st.last_scan_ms) >= 1500 {
                st.refresh_apps(g);
            }
            st.should_ping(now)
        };
        if do_ping {
            phone.send_json("{\"type\":\"ping\"}");
        }
        push_snapshot(g, phone, &self.state, false);
        Ok(())
    }
}

// ── Fallback In-Game Mod Menu (Alt+P, rebindable) ───────────────────────────────────────

struct PhoneOsMenu {
    state: SharedState,
}

impl PhoneOsMenu {
    fn new(state: SharedState) -> Self {
        Self { state }
    }

    fn build_rows(&self) -> Vec<Row> {
        let st = self.state.borrow();
        let hosted_label = match &st.hosted_web_app {
            Some(name) => format!("Return to Homescreen (Active: {name})"),
            None => "Claim 3D Phone Homescreen Now".to_string(),
        };
        let mod_count = st.apps.iter().filter(|a| a.kind == AppKind::BusMod).count();
        let web_count = st.apps.iter().filter(|a| a.kind == AppKind::WebApp).count();

        vec![
            Row::action(&hosted_label)
                .description("Switch the 3D in-hand phone back to the VIper Phone OS Homescreen (also Home key or LB+RB)"),
            Row::action(&format!("Wallpaper Theme: {}", st.cfg.theme.label()))
                .description("Cycle Vice Neon / Leonida Sunset / Midnight Glass / Tactical"),
            Row::toggle("4-Column App Grid", st.cfg.grid_cols == 4)
                .description("Switch between 3-column and 4-column Homescreen App Grid"),
            Row::toggle("Show Quick Trainer App", st.cfg.show_quick_trainer)
                .description("Pin the built-in Quick Trainer app on the Homescreen"),
            Row::toggle("Always Open on Homescreen", st.cfg.auto_open_home)
                .description("Return to Homescreen when reopening the 3D phone"),
            Row::toggle("Render Mod Menus Inside Phone", st.cfg.mirror_menus_in_phone)
                .description("Show mod menus on the 3D phone when opened from Phone OS (keyboard hotkeys stay classic)"),
            Row::action("Quick Trainer: Heal & Max Armor")
                .description("Restore full health, body armor & current clip"),
            Row::action("Quick Trainer: Clear Wanted Level")
                .description("Clear police pursuit immediately"),
            Row::action(&format!(
                "Rescan Mods & Web Apps ({mod_count} mods, {web_count} web)"
            ))
            .description("Refresh VIper Bus mod list and surfaces/apps/ web apps"),
        ]
    }
}

impl MenuHandler for PhoneOsMenu {
    fn open(&mut self, g: &Game<'_>) -> Result<Page> {
        self.state.borrow_mut().refresh_apps(g);
        Ok(Page::new(1, "VIper Phone OS", self.build_rows()))
    }

    fn event(&mut self, g: &Game<'_>, menu: &mut Menu, event: Event) -> Result<()> {
        match event {
            Event::Selected { row, .. } => match row {
                0 => {
                    reclaim_home(g, &self.state, true);
                    if let Some(p) = menu.page_mut() {
                        p.set_rows(self.build_rows());
                    }
                }
                1 => {
                    {
                        let mut st = self.state.borrow_mut();
                        st.cfg.theme = st.cfg.theme.next();
                        st.cfg.save(g);
                    }
                    if let Some(p) = menu.page_mut() {
                        p.set_rows(self.build_rows());
                    }
                }
                6 => {
                    let msg = self.state.borrow().trainer.heal_and_armor(g)?;
                    let _ = g.notify(&msg);
                }
                7 => {
                    let msg = self.state.borrow().trainer.clear_wanted(g)?;
                    let _ = g.notify(&msg);
                }
                8 => {
                    self.state.borrow_mut().refresh_apps(g);
                    let n = self.state.borrow().apps.len();
                    let _ = g.notify(&format!("VIper Phone OS: Found {n} apps"));
                    if let Some(p) = menu.page_mut() {
                        p.set_rows(self.build_rows());
                    }
                }
                _ => {}
            },
            Event::Toggled { row, on, .. } => {
                let mut st = self.state.borrow_mut();
                match row {
                    2 => {
                        st.cfg.grid_cols = if on { 4 } else { 3 };
                        st.cfg.save(g);
                    }
                    3 => {
                        st.cfg.show_quick_trainer = on;
                        st.cfg.save(g);
                        st.refresh_apps(g);
                    }
                    4 => {
                        st.cfg.auto_open_home = on;
                        st.cfg.save(g);
                    }
                    5 => {
                        st.cfg.mirror_menus_in_phone = on;
                        st.cfg.save(g);
                        if !on {
                            mirror::end_session("disabled");
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(())
    }
}

// ── Mod Registration ────────────────────────────────────────────────────────────────────

fn register(m: &mut Mod) {
    let cfg = Config::from_mod(m);
    let state: SharedState = Rc::new(RefCell::new(OsState::new(cfg)));

    // Primary 3D Phone OS app
    m.phone_app(PhoneOsApp::new(Rc::clone(&state)));

    // Fallback in-game menu (Alt+P, rebindable)
    m.menu(Chord::new(Key::P).alt(), PhoneOsMenu::new(Rc::clone(&state)));

    // Dedicated "Home" hotkey to return from any hosted web app (e.g. SYNDICATE OS) to Homescreen
    let st_home = Rc::clone(&state);
    m.action("phone_os_home", Key::Home, move |g| {
        reclaim_home(g, &st_home, true);
        Ok(())
    });

    // Startup: claim default 3D phone focus, log initial discovery & start maintenance timers
    let st_start = Rc::clone(&state);
    m.on_start(move |g| {
        let mirror_ok = mirror::install();
        {
            let mut st = st_start.borrow_mut();
            st.refresh_apps(g);
            let total = st.apps.len();
            let mods_n = st.apps.iter().filter(|a| a.kind == AppKind::BusMod).count();
            let web_n = st.apps.iter().filter(|a| a.kind == AppKind::WebApp).count();
            let titles: Vec<String> = st.apps.iter().map(|a| a.title.clone()).collect();
            viper::log!(
                "viper-phone-os v{UI_VERSION} started: {total} apps ({mods_n} bus mods, {web_n} web apps, mirror_hook={mirror_ok}) [{}]",
                titles.join(", ")
            );
            if st.cfg.claim_phone_on_start {
                let _ = g.emit(PHONE_FOCUS_EVENT, Args::new().with(OWN_APP_ID));
            }
        }

        // Fast 50 ms tick: Super Jump trigger, mirror lifecycle watchdog, and controller LB+RB
        // return-to-Homescreen when hosting a web app.
        let st_fast = Rc::clone(&st_start);
        g.every(50, move |g| {
            let now = viper_rt::sys::now_ms();
            if let Some(note) = mirror::tick_watchdog(
                now,
                viper_rt::bus::any_menu_blocking(now),
                surface::is_phone_rendering(now),
            ) {
                st_fast.borrow_mut().set_toast(note);
            }
            let (super_jump, hosting) = {
                let st = st_fast.borrow();
                (st.trainer.super_jump, st.hosted_web_app.is_some())
            };
            if super_jump {
                st_fast.borrow().trainer.tick_super_jump(g);
            }
            if hosting {
                let pad_state = pad::read_game_pad(now);
                let chord = pad_state.is_down(PadButton::Lb) && pad_state.is_down(PadButton::Rb);
                let mut trigger = false;
                {
                    let mut st = st_fast.borrow_mut();
                    if chord && !st.lb_rb_latched && surface::is_phone_rendering(now) {
                        st.lb_rb_latched = true;
                        trigger = true;
                    } else if !chord {
                        st.lb_rb_latched = false;
                    }
                }
                if trigger {
                    reclaim_home(g, &st_fast, true);
                }
            }
            Ok(Flow::Continue)
        });

        // 1000 ms maintenance tick: keeps Quick Trainer perks alive across respawn/model swaps.
        let st_maint = Rc::clone(&st_start);
        g.every(1000, move |g| {
            st_maint.borrow().trainer.maintain(g);
            Ok(Flow::Continue)
        });

        Ok(())
    });

    // Cleanly revert trainer perks & restore Scaleform mirror vtable hook on unload.
    let st_unload = Rc::clone(&state);
    m.on_unload(move |g| {
        mirror::uninstall();
        st_unload.borrow_mut().trainer.revert_all(g);
        Ok(())
    });

    // ── VIper Bus Commands & Exports ────────────────────────────────────────────────────

    let st_ex_home = Rc::clone(&state);
    m.command("os_home", "Switch 3D phone back to VIper Phone OS Homescreen", move |g, _| {
        reclaim_home(g, &st_ex_home, false);
        Ok(Args::new().with("Homescreen active"))
    });

    let st_ex_apps = Rc::clone(&state);
    m.command("os_apps", "List all discovered Phone OS apps & VIper Bus mods", move |g, _| {
        let mut st = st_ex_apps.borrow_mut();
        st.refresh_apps(g);
        let list: Vec<String> = st
            .apps
            .iter()
            .map(|a| format!("{}({})", a.title, a.badge))
            .collect();
        Ok(Args::new().with(list.join(", ").as_str()))
    });

    let st_ex_heal = Rc::clone(&state);
    m.command("os_quick_heal", "Quick Trainer: restore health, armor & clip", move |g, _| {
        let msg = st_ex_heal.borrow().trainer.heal_and_armor(g)?;
        Ok(Args::new().with(msg.as_str()))
    });

    let st_ex_wanted = Rc::clone(&state);
    m.command("os_clear_wanted", "Quick Trainer: clear wanted level", move |g, _| {
        let msg = st_ex_wanted.borrow().trainer.clear_wanted(g)?;
        Ok(Args::new().with(msg.as_str()))
    });

    let st_ex_time = Rc::clone(&state);
    m.command("os_time", "morning|noon|sunset|midnight: set time via Quick Trainer", move |g, args| {
        let preset = args.str(0).unwrap_or("noon");
        let msg = st_ex_time.borrow().trainer.set_time_preset(g, preset)?;
        Ok(Args::new().with(msg.as_str()))
    });

    let st_ex_open = Rc::clone(&state);
    m.command("os_open_mod", "<module>: open a VIper mod menu directly inside the 3D Phone OS", move |g, args| {
        let target = args.str(0).unwrap_or("");
        let (module, menu_action, mod_title, use_mirror) = {
            let mut st = st_ex_open.borrow_mut();
            st.refresh_apps(g);
            let app = if target.is_empty() {
                st.apps.iter().find(|a| a.kind == AppKind::BusMod && !a.menu_action.is_empty())
            } else {
                st.apps.iter().find(|a| a.module == target || a.title.eq_ignore_ascii_case(target))
            };
            let Some(app) = app else {
                return Ok(Args::new().with("mod menu not found"));
            };
            (
                app.module.clone(),
                if app.menu_action.is_empty() { "menu".to_string() } else { app.menu_action.clone() },
                app.title.clone(),
                st.cfg.mirror_menus_in_phone && mirror::is_hook_installed(),
            )
        };
        if use_mirror {
            mirror::begin_session(&module, &mod_title, viper_rt::sys::now_ms());
        }
        let ok = g.open_mod_menu(&module, &menu_action);
        if !ok && use_mirror {
            mirror::end_session("open_failed");
        }
        let msg = format!("open {module} ok={ok} mirror={use_mirror}");
        Ok(Args::new().with(msg.as_str()))
    });

    let st_ex_diag = Rc::clone(&state);
    m.export("os_diag", "Return live Phone OS & surface diagnostic summary", move |g, _| {
        let mut st = st_ex_diag.borrow_mut();
        st.refresh_apps(g);
        let s = surface::stats();
        let summary = format!(
            "apps={} hooks={} shm={} producer={} frames={} blits={} mirror_hook={} mirror_captures={}",
            st.apps.len(),
            s.hooks_installed,
            s.shm_ready,
            surface::producer_alive(),
            s.frames_uploaded,
            s.phone_blits,
            mirror::is_hook_installed(),
            mirror::capture_count()
        );
        Ok(Args::new().with(summary.as_str()))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_field_extractor_parses_strings_and_escapes() {
        let raw = r#"{"action":"run_cmd","module":"viper-trainer","cmd":"heal_me","note":"a\"b"}"#;
        assert_eq!(json_str_field(raw, "action").as_deref(), Some("run_cmd"));
        assert_eq!(json_str_field(raw, "module").as_deref(), Some("viper-trainer"));
        assert_eq!(json_str_field(raw, "cmd").as_deref(), Some("heal_me"));
        assert_eq!(json_str_field(raw, "note").as_deref(), Some("a\"b"));
        assert_eq!(json_str_field(raw, "missing"), None);
    }

    #[test]
    fn phone_os_action_parses_all_core_commands() {
        assert_eq!(
            PhoneOsAction::parse(r#"{"action":"hello","ui_ver":"0.1.5","url":"viper://app/index.html?v=abc"}"#),
            PhoneOsAction::Hello {
                ui_ver: "0.1.5".to_string(),
                url: "viper://app/index.html?v=abc".to_string(),
            }
        );
        assert_eq!(
            PhoneOsAction::parse(r#"{"action":"view","view":"quick_trainer"}"#),
            PhoneOsAction::ViewChanged { view: "quick_trainer".to_string() }
        );
        assert_eq!(PhoneOsAction::parse(r#"{"action":"refresh"}"#), PhoneOsAction::Refresh);
        assert_eq!(
            PhoneOsAction::parse(r#"{"action":"open_menu","module":"viper-bundle"}"#),
            PhoneOsAction::OpenMenu { module: "viper-bundle".to_string() }
        );
        assert_eq!(
            PhoneOsAction::parse(r#"{"action":"open_classic_menu","module":"viper-bundle"}"#),
            PhoneOsAction::OpenClassicMenu { module: "viper-bundle".to_string() }
        );
        assert_eq!(
            PhoneOsAction::parse(r#"{"action":"run_cmd","module":"mod-a","cmd":"ping"}"#),
            PhoneOsAction::RunCmd { module: "mod-a".to_string(), cmd: "ping".to_string() }
        );
        assert_eq!(
            PhoneOsAction::parse(r#"{"action":"launch_web","id":"crime_syndicate"}"#),
            PhoneOsAction::LaunchWeb { id: "crime_syndicate".to_string() }
        );
        assert_eq!(PhoneOsAction::parse(r#"{"action":"qt_tp_wp"}"#), PhoneOsAction::QtTpWaypoint);
        assert_eq!(PhoneOsAction::parse(r#"{"action":"qt_heal"}"#), PhoneOsAction::QtHeal);
        assert_eq!(PhoneOsAction::parse(r#"{"action":"qt_clear_wanted"}"#), PhoneOsAction::QtClearWanted);
        assert_eq!(PhoneOsAction::parse(r#"{"action":"qt_toggle_never_wanted"}"#), PhoneOsAction::QtToggleNeverWanted);
        assert_eq!(PhoneOsAction::parse(r#"{"action":"qt_toggle_god"}"#), PhoneOsAction::QtToggleGod);
        assert_eq!(PhoneOsAction::parse(r#"{"action":"qt_toggle_super_run"}"#), PhoneOsAction::QtToggleSuperRun);
        assert_eq!(PhoneOsAction::parse(r#"{"action":"qt_toggle_super_jump"}"#), PhoneOsAction::QtToggleSuperJump);
        assert_eq!(PhoneOsAction::parse(r#"{"action":"qt_repair_veh"}"#), PhoneOsAction::QtRepairVehicle);
        assert_eq!(
            PhoneOsAction::parse(r#"{"action":"qt_spawn_veh","id":"italirsx"}"#),
            PhoneOsAction::QtSpawnVehicle { id: "italirsx".to_string() }
        );
        assert_eq!(
            PhoneOsAction::parse(r#"{"action":"qt_weather","id":"RAIN"}"#),
            PhoneOsAction::QtWeather { id: "RAIN".to_string() }
        );
        assert_eq!(
            PhoneOsAction::parse(r#"{"action":"qt_time","id":"sunset"}"#),
            PhoneOsAction::QtTime { id: "sunset".to_string() }
        );
        assert_eq!(
            PhoneOsAction::parse(r#"{"action":"set_theme","id":"tactical"}"#),
            PhoneOsAction::SetTheme { id: "tactical".to_string() }
        );
        assert_eq!(PhoneOsAction::parse(r#"{"action":"toggle_grid"}"#), PhoneOsAction::ToggleGrid);
        assert_eq!(PhoneOsAction::parse(r#"{"action":"toggle_quick_trainer"}"#), PhoneOsAction::ToggleQuickTrainer);
        assert_eq!(PhoneOsAction::parse(r#"{"action":"toggle_auto_home"}"#), PhoneOsAction::ToggleAutoHome);
        assert_eq!(PhoneOsAction::parse(r#"{"action":"toggle_mirror_menus"}"#), PhoneOsAction::ToggleMirrorMenus);
        assert_eq!(PhoneOsAction::parse(r#"{"action":"toggle_vicenet"}"#), PhoneOsAction::ToggleViceNet);
        assert_eq!(PhoneOsAction::parse(r#"{"action":"stock_phone"}"#), PhoneOsAction::StockPhone);
    }

    #[test]
    fn stale_hello_reload_is_rate_limited_and_stops_once_current_ui_connects() {
        let mut st = OsState::new(Config::default());
        // Burst of 164 stale Hellos in 100 ms only triggers ONE reload request!
        assert_eq!(st.check_hello_reload("", 1_000), Some(1));
        for i in 1..164 {
            assert_eq!(st.check_hello_reload("", 1_000 + i), None);
        }
        // After cooldown expires, allows attempt 2 and 3, then caps at MAX_RELOAD_ATTEMPTS.
        assert_eq!(st.check_hello_reload("", 4_500), Some(2));
        assert_eq!(st.check_hello_reload("", 8_000), Some(3));
        assert_eq!(st.check_hello_reload("", 20_000), None);

        // Once current UI connects, stale Hellos are ignored completely.
        let mut st2 = OsState::new(Config::default());
        assert_eq!(st2.check_hello_reload(UI_VERSION, 1_000), None);
        assert!(st2.ui_connected);
        assert_eq!(st2.check_hello_reload("", 10_000), None);
    }

    #[test]
    fn url_manifest_matches_surface_supervisor_schema() {
        let toml = format_active_url_manifest(
            "vicenet",
            "ViceNET",
            "http://127.0.0.1:8080/phone-3d",
            "cef",
            512,
            1024,
        );
        assert!(toml.contains("id = \"vicenet\""));
        assert!(toml.contains("title = \"ViceNET\""));
        assert!(toml.contains("producer = \"cef\""));
        assert!(toml.contains("width = 512"));
        assert!(toml.contains("height = 1024"));
        assert!(toml.contains("url = \"http://127.0.0.1:8080/phone-3d\""));
        assert!(!toml.contains("app_dir ="));
    }

    #[test]
    fn phone_os_html_is_embedded_and_wires_bridge() {
        assert!(PHONE_OS_HTML.contains("viper-nav"));
        assert!(PHONE_OS_HTML.contains("window.viper.onmessage"));
        assert!(PHONE_OS_HTML.contains("window.viper.send"));
        assert!(PHONE_OS_HTML.contains("VIper Phone OS"));
        assert!(PHONE_OS_HTML.contains("leonida_sunset"));
        assert!(PHONE_OS_HTML.contains("midnight_glass"));
        assert!(PHONE_OS_HTML.contains("tactical"));
    }
}
