//! Dynamic VIper Mod Hub & installed web phone-app discovery + JSON state serialization.
//!
//! Discovers:
//! 1. Built-in VIper Phone OS apps (`Quick Trainer`, `Settings`).
//! 2. Installed external web phone apps under `<game>/surfaces/apps/<id>/index.html` (including
//!    **SYNDICATE OS** from Crime Syndicate and any future `PhoneApp` mod writing `app.toml`).
//! 3. Every loaded VIper mod on the shared VIper Bus (`Game::mod_menus()` + `Game::exports()`),
//!    styled with curated app icons, gradients, and clickable bus commands + 1-tap "Open Menu".

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use viper::phone::json_escape;
use viper::Game;
use viper_rt::bus;
use viper_rt::sys::{self, WidePath};

use crate::config::Config;
use crate::trainer::{TrainerState, FAV_VEHICLES, TIME_PRESETS, WEATHER_PRESETS};

/// Our own Phone OS app ID (skipped when scanning sibling web apps).
pub const OWN_APP_ID: &str = "viper_phone_os";
/// Our own package/bus name (skipped when listing sibling mods).
pub const OWN_MODULE: &str = "viper-phone-os";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppKind {
    /// Built-in native Phone OS app (`quick_trainer`, `settings`).
    BuiltIn,
    /// Full hosted web app under `surfaces/apps/<id>/index.html` (e.g. `crime_syndicate`).
    WebApp,
    /// Loaded VIper mod discovered via `Game::mod_menus()` / `Game::exports()`.
    BusMod,
}

impl AppKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            AppKind::BuiltIn => "builtin",
            AppKind::WebApp => "webapp",
            AppKind::BusMod => "mod",
        }
    }
}

/// One clickable command/action belonging to a discovered VIper mod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModCommand {
    pub name: String,
    pub help: String,
}

/// One App Icon rendered on the VIper Phone OS Homescreen App Grid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredApp {
    pub id: String,
    pub title: String,
    pub glyph: String,
    pub color_a: &'static str,
    pub color_b: &'static str,
    pub badge: &'static str,
    pub kind: AppKind,
    /// For `BusMod`: bus module package name.
    pub module: String,
    /// For `BusMod`: registered menu action name (empty if no menu).
    pub menu_action: String,
    /// For `WebApp`: relative `app_dir` (`surfaces/apps/<id>`) and `producer` (`cef`).
    pub app_dir: String,
    pub producer: String,
    /// Clickable bus exports/commands for this mod.
    pub commands: Vec<ModCommand>,
}

/// Visual styling preset for known VIper mods and web apps.
pub struct AppBrand {
    pub title: Option<&'static str>,
    pub glyph: &'static str,
    pub color_a: &'static str,
    pub color_b: &'static str,
}

/// Returns curated brand styling for known VIper mods, or a deterministic vibrant palette for any
/// newly installed community mod.
pub fn brand_for(key: &str) -> AppBrand {
    let k = key.to_ascii_lowercase();
    if k.contains("crime_syndicate") || k.contains("crime-syndicate") || k.contains("syndicate") {
        return AppBrand { title: Some("SYNDICATE OS"), glyph: "S", color_a: "#ff2e63", color_b: "#ff7a00" };
    }
    if k.contains("trainer") || k.contains("default-mod") || k.contains("default_mod") || k.contains("viper-bundle") || k.contains("viper_bundle") {
        return AppBrand { title: Some("Pro Trainer"), glyph: "V", color_a: "#7c3aed", color_b: "#06b6d4" };
    }
    if k.contains("appearance") {
        return AppBrand { title: Some("Appearance"), glyph: "A", color_a: "#ec4899", color_b: "#f59e0b" };
    }
    if k.contains("outfit") {
        return AppBrand { title: Some("Outfit Tools"), glyph: "O", color_a: "#f43f5e", color_b: "#a855f7" };
    }
    if k.contains("nemesis") {
        return AppBrand { title: Some("Nemesis"), glyph: "N", color_a: "#dc2626", color_b: "#7f1d1d" };
    }
    if k.contains("jasons-house") || k.contains("jasons_house") {
        return AppBrand { title: Some("Jason's House"), glyph: "J", color_a: "#0ea5e9", color_b: "#10b981" };
    }
    if k.contains("manual-transmission") || k.contains("manual_transmission") {
        return AppBrand { title: Some("Shifter"), glyph: "M", color_a: "#f97316", color_b: "#ef4444" };
    }
    if k.contains("flight") || k.contains("aircraft") {
        return AppBrand { title: Some("Aircraft"), glyph: "F", color_a: "#0284c7", color_b: "#38bdf8" };
    }
    if k.contains("snapmatic") {
        return AppBrand { title: Some("Snapmatic+"), glyph: "C", color_a: "#14b8a6", color_b: "#6366f1" };
    }
    if k.contains("unlock-map") || k.contains("unlock_map") || k.contains("atlas") {
        return AppBrand { title: Some("Leonida Map"), glyph: "L", color_a: "#22c55e", color_b: "#06b6d4" };
    }
    if k.contains("first-response") || k.contains("first_response") {
        return AppBrand { title: Some("LFR Dispatch"), glyph: "9", color_a: "#2563eb", color_b: "#ef4444" };
    }
    if k.contains("safehouse") {
        return AppBrand { title: Some("Safehouses"), glyph: "H", color_a: "#eab308", color_b: "#f97316" };
    }
    if k.contains("dualsense") {
        return AppBrand { title: Some("DualSense"), glyph: "D", color_a: "#3b82f6", color_b: "#8b5cf6" };
    }
    if k.contains("mission-selector") || k.contains("mission_selector") {
        return AppBrand { title: Some("Missions"), glyph: "★", color_a: "#f59e0b", color_b: "#dc2626" };
    }

    // Deterministic vibrant palette for any other mod.
    const PALETTES: &[(&str, &str)] = &[
        ("#6366f1", "#22d3ee"),
        ("#ec4899", "#fb7185"),
        ("#10b981", "#34d399"),
        ("#f59e0b", "#fb923c"),
        ("#8b5cf6", "#c084fc"),
        ("#06b6d4", "#3b82f6"),
    ];
    let mut hash = 5381usize;
    for b in k.bytes() {
        hash = hash.wrapping_mul(33).wrapping_add(b as usize);
    }
    let (a, b) = PALETTES[hash % PALETTES.len()];
    AppBrand { title: None, glyph: "", color_a: a, color_b: b }
}

/// Converts a raw slug (`viper-jasons-house-restored` / `crime_syndicate`) into a readable title.
pub fn pretty_title(raw: &str) -> String {
    let base = raw
        .strip_prefix("viper-")
        .or_else(|| raw.strip_prefix("viper_"))
        .unwrap_or(raw);
    let mut out = String::new();
    for word in base.split(['-', '_', ' ']).filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    if out.is_empty() {
        raw.to_string()
    } else {
        out
    }
}

fn monogram(title: &str) -> String {
    title
        .chars()
        .find(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase().to_string())
        .unwrap_or_else(|| "M".to_string())
}

/// Parses a `key = "value"` string field from a simple flat TOML file (`app.toml`).
pub fn parse_toml_str(toml: &str, key: &str) -> Option<String> {
    for line in toml.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let Some((k, v)) = t.split_once('=') else { continue };
        if k.trim() != key {
            continue;
        }
        let v = v.trim();
        if let Some(inner) = v.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
            return Some(inner.replace("\\\"", "\"").replace("\\\\", "\\"));
        }
        return Some(v.to_string());
    }
    None
}

/// Well-known web phone app directory slugs probed directly in addition to `list_dir` so apps
/// stored in overlay/virtual filesystems are always discovered reliably.
const KNOWN_WEB_APP_IDS: &[&str] = &["crime_syndicate"];

/// Scans `<game>/surfaces/apps/` for installed web phone apps (`index.html`, optional `app.toml`).
pub fn scan_installed_web_apps(extra_candidates: &[String]) -> Vec<DiscoveredApp> {
    let mut out = Vec::new();
    let dir = sys::exe_dir();
    let mut candidate_ids: Vec<String> = Vec::new();

    let apps_root = WidePath::join(&[&dir], "surfaces\\apps");
    if let Some(entries) = sys::list_dir(&apps_root) {
        for entry in entries {
            if entry.is_dir && !entry.name.is_empty() && !entry.name.starts_with('.') {
                candidate_ids.push(entry.name);
            }
        }
    }

    for &known in KNOWN_WEB_APP_IDS {
        if !candidate_ids.iter().any(|x| x == known) {
            candidate_ids.push(known.to_string());
        }
    }
    for cand in extra_candidates {
        if !cand.is_empty() && !candidate_ids.iter().any(|x| x == cand) {
            candidate_ids.push(cand.clone());
        }
    }

    for id in candidate_ids {
        if id.is_empty() || id == OWN_APP_ID || id.starts_with('.') {
            continue;
        }
        let index_path = WidePath::join(&[&dir], &format!("surfaces\\apps\\{id}\\index.html"));
        if sys::read_file(&index_path, 16).is_none() {
            continue;
        }

        let meta_path = WidePath::join(&[&dir], &format!("surfaces\\apps\\{id}\\app.toml"));
        let meta_txt = sys::read_file(&meta_path, 4096)
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_default();

        let brand = brand_for(&id);
        let title = parse_toml_str(&meta_txt, "title")
            .or_else(|| brand.title.map(String::from))
            .unwrap_or_else(|| pretty_title(&id));
        let producer = parse_toml_str(&meta_txt, "producer").unwrap_or_else(|| "cef".to_string());
        let app_dir = parse_toml_str(&meta_txt, "app_dir")
            .unwrap_or_else(|| format!("surfaces/apps/{id}"));
        let glyph = if brand.glyph.is_empty() {
            monogram(&title)
        } else {
            brand.glyph.to_string()
        };

        out.push(DiscoveredApp {
            id: format!("web:{id}"),
            title,
            glyph,
            color_a: brand.color_a,
            color_b: brand.color_b,
            badge: "WEB",
            kind: AppKind::WebApp,
            module: id,
            menu_action: String::new(),
            app_dir,
            producer,
            commands: Vec::new(),
        });
    }

    out.sort_by(|a, b| a.title.cmp(&b.title));
    out
}

/// Builds the complete ordered list of Homescreen apps:
/// 1. Built-in `Quick Trainer` (when enabled)
/// 2. Installed Web Phone Apps (e.g. `SYNDICATE OS`)
/// 3. Dynamically discovered loaded VIper Mods (`Game::mod_menus()` + `Game::exports()`)
/// 4. Built-in `Settings`
pub fn discover_apps(g: &Game<'_>, cfg: &Config) -> Vec<DiscoveredApp> {
    let mut apps = Vec::new();

    if cfg.show_quick_trainer {
        apps.push(DiscoveredApp {
            id: "builtin:quick_trainer".to_string(),
            title: "Quick Trainer".to_string(),
            glyph: "⚡".to_string(),
            color_a: "#7c3aed",
            color_b: "#00e5ff",
            badge: "OS",
            kind: AppKind::BuiltIn,
            module: String::new(),
            menu_action: String::new(),
            app_dir: String::new(),
            producer: String::new(),
            commands: Vec::new(),
        });
    }

    // Dynamically discover loaded VIper mods via the shared VIper Bus.
    let menus = g.mod_menus();
    let exports = g.exports();

    // Derive extra web-app folder candidates from loaded bus mods (e.g. `viper-foo-bar` -> `foo_bar`).
    let mut web_candidates: Vec<String> = Vec::new();
    for m in &menus {
        let slug = m.module.replace('-', "_");
        if let Some(stripped) = slug.strip_prefix("viper_") {
            web_candidates.push(stripped.to_string());
        }
        web_candidates.push(slug);
    }

    // Installed Web Phone Apps (e.g. SYNDICATE OS).
    let web_apps = scan_installed_web_apps(&web_candidates);
    apps.extend(web_apps);

    let mut bus_mods: Vec<DiscoveredApp> = Vec::new();

    let upsert_mod = |list: &mut Vec<DiscoveredApp>, module: &str, title_hint: Option<&str>| -> usize {
        if let Some(i) = list.iter().position(|a| a.module == module) {
            return i;
        }
        let brand = brand_for(module);
        let title = brand
            .title
            .map(String::from)
            .or_else(|| title_hint.filter(|t| !t.is_empty()).map(String::from))
            .unwrap_or_else(|| pretty_title(module));
        let glyph = if brand.glyph.is_empty() {
            monogram(&title)
        } else {
            brand.glyph.to_string()
        };
        list.push(DiscoveredApp {
            id: format!("mod:{module}"),
            title,
            glyph,
            color_a: brand.color_a,
            color_b: brand.color_b,
            badge: "MOD",
            kind: AppKind::BusMod,
            module: module.to_string(),
            menu_action: String::new(),
            app_dir: String::new(),
            producer: String::new(),
            commands: Vec::new(),
        });
        list.len() - 1
    };

    for m in &menus {
        if m.module == OWN_MODULE || m.module == "viper_phone_os" {
            continue;
        }
        let idx = upsert_mod(&mut bus_mods, &m.module, Some(&m.title));
        if bus_mods[idx].menu_action.is_empty() {
            bus_mods[idx].menu_action = m.action.clone();
        }
    }

    for ex in &exports {
        if !ex.running || ex.module == OWN_MODULE || ex.module == "viper_phone_os" {
            continue;
        }
        // Only expose user-facing commands and regular exports (skip internal pad/menu metadata).
        if ex.kind != bus::KIND_COMMAND && ex.kind != bus::KIND_EXPORT {
            continue;
        }
        let idx = upsert_mod(&mut bus_mods, &ex.module, None);
        if bus_mods[idx].commands.len() < 16
            && !bus_mods[idx].commands.iter().any(|c| c.name == ex.name)
        {
            bus_mods[idx].commands.push(ModCommand {
                name: ex.name.clone(),
                help: ex.help.clone(),
            });
        }
    }

    // Put Pro Trainer / Trainer first among discovered mods, then alphabetical.
    bus_mods.sort_by(|a, b| {
        let rank = |m: &DiscoveredApp| {
            if m.title == "Pro Trainer" { 0 } else { 1 }
        };
        rank(a).cmp(&rank(b)).then_with(|| a.title.cmp(&b.title))
    });
    apps.extend(bus_mods);

    // Built-in Settings app always last.
    apps.push(DiscoveredApp {
        id: "builtin:settings".to_string(),
        title: "Settings".to_string(),
        glyph: "⚙".to_string(),
        color_a: "#475569",
        color_b: "#0ea5e9",
        badge: "OS",
        kind: AppKind::BuiltIn,
        module: String::new(),
        menu_action: String::new(),
        app_dir: String::new(),
        producer: String::new(),
        commands: Vec::new(),
    });

    apps
}

/// Serializes the full Phone OS state snapshot to compact JSON for `phone_os.html`.
pub fn serialize_os_state(
    g: &Game<'_>,
    cfg: &Config,
    trainer: &TrainerState,
    apps: &[DiscoveredApp],
    stats: viper_rt::surface::SurfaceStats,
    toast: &str,
    force_home: bool,
) -> String {
    let (hour, min) = g.clock();
    let clock = format!("{hour:02}:{min:02}");

    let (hp, max_hp, wanted, cash) = match g.player() {
        Ok(me) => {
            let hp = me.health().unwrap_or(100);
            let max_hp = me.max_health().unwrap_or(100).max(1);
            let wanted = me.wanted_level().unwrap_or(0);
            let cash = me.wallet().map(|w| w.total).unwrap_or(0);
            (hp, max_hp, wanted, cash)
        }
        Err(_) => (100, 100, 0, 0),
    };

    let mut out = String::with_capacity(4096);
    out.push_str("{\"type\":\"os_state\",\"os\":true");
    out.push_str(&format!(",\"clock\":\"{clock}\""));
    out.push_str(&format!(",\"hp\":{hp},\"max_hp\":{max_hp},\"wanted\":{wanted},\"cash\":{cash}"));
    out.push_str(&format!(
        ",\"theme\":\"{}\",\"theme_label\":\"{}\",\"grid_cols\":{},\"show_quick_trainer\":{},\"auto_open_home\":{},\"force_home\":{}",
        cfg.theme.slug(),
        json_escape(cfg.theme.label()),
        cfg.grid_cols,
        cfg.show_quick_trainer,
        cfg.auto_open_home,
        force_home
    ));
    out.push_str(&format!(
        ",\"trainer\":{{\"god\":{},\"never_wanted\":{},\"super_run\":{},\"super_jump\":{},\"weather\":\"{}\"}}",
        trainer.god_mode,
        trainer.never_wanted,
        trainer.super_run,
        trainer.super_jump,
        json_escape(trainer.weather_label())
    ));
    out.push_str(&format!(
        ",\"diag\":{{\"producer\":{},\"hooks\":{},\"shm\":{},\"frames\":{},\"blits\":{},\"seq\":{},\"mod_count\":{},\"web_count\":{}}}",
        viper_rt::surface::producer_alive(),
        stats.hooks_installed,
        stats.shm_ready,
        stats.frames_uploaded,
        stats.phone_blits,
        stats.shm_seq,
        apps.iter().filter(|a| a.kind == AppKind::BusMod).count(),
        apps.iter().filter(|a| a.kind == AppKind::WebApp).count()
    ));
    out.push_str(&format!(",\"toast\":\"{}\"", json_escape(toast)));

    // Favorite vehicles metadata
    out.push_str(",\"fav_vehicles\":[");
    for (i, v) in FAV_VEHICLES.iter().enumerate() {
        if i > 0 { out.push(','); }
        out.push_str(&format!(
            "{{\"id\":\"{}\",\"label\":\"{}\"}}",
            json_escape(v.id),
            json_escape(v.label)
        ));
    }
    out.push(']');

    // Weather presets
    out.push_str(",\"weathers\":[");
    for (i, &(code, label)) in WEATHER_PRESETS.iter().enumerate() {
        if i > 0 { out.push(','); }
        out.push_str(&format!(
            "{{\"id\":\"{}\",\"label\":\"{}\"}}",
            json_escape(code),
            json_escape(label)
        ));
    }
    out.push(']');

    // Time presets
    out.push_str(",\"times\":[");
    for (i, &(id, label, _, _)) in TIME_PRESETS.iter().enumerate() {
        if i > 0 { out.push(','); }
        out.push_str(&format!(
            "{{\"id\":\"{}\",\"label\":\"{}\"}}",
            json_escape(id),
            json_escape(label)
        ));
    }
    out.push(']');

    // Discovered apps list
    out.push_str(",\"apps\":[");
    for (i, a) in apps.iter().enumerate() {
        if i > 0 { out.push(','); }
        out.push_str(&format!(
            "{{\"id\":\"{}\",\"title\":\"{}\",\"glyph\":\"{}\",\"ca\":\"{}\",\"cb\":\"{}\",\"badge\":\"{}\",\"kind\":\"{}\",\"module\":\"{}\",\"has_menu\":{},\"cmds\":[",
            json_escape(&a.id),
            json_escape(&a.title),
            json_escape(&a.glyph),
            a.color_a,
            a.color_b,
            a.badge,
            a.kind.as_str(),
            json_escape(&a.module),
            !a.menu_action.is_empty()
        ));
        for (ci, c) in a.commands.iter().enumerate() {
            if ci > 0 { out.push(','); }
            out.push_str(&format!(
                "{{\"name\":\"{}\",\"help\":\"{}\"}}",
                json_escape(&c.name),
                json_escape(&c.help)
            ));
        }
        out.push_str("]}");
    }
    out.push_str("]}");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_title_formats_mod_slugs_cleanly() {
        assert_eq!(pretty_title("viper-jasons-house-restored"), "Jasons House Restored");
        assert_eq!(pretty_title("crime_syndicate"), "Crime Syndicate");
        assert_eq!(pretty_title("viper_trainer"), "Trainer");
    }

    #[test]
    fn brand_matches_curated_mods_and_assigns_fallback_palette() {
        let syn = brand_for("crime_syndicate");
        assert_eq!(syn.title, Some("SYNDICATE OS"));
        assert_eq!(syn.glyph, "S");

        let tr = brand_for("viper_trainer");
        assert_eq!(tr.title, Some("Pro Trainer"));

        let custom = brand_for("some-brand-new-mod");
        assert_eq!(custom.title, None);
        assert!(custom.color_a.starts_with('#'));
        assert!(custom.color_b.starts_with('#'));
    }

    #[test]
    fn toml_string_parser_extracts_app_metadata() {
        let raw = r#"
# comment
id = "crime_syndicate"
title = "SYNDICATE OS"
producer = "cef"
app_dir = "surfaces/apps/crime_syndicate"
"#;
        assert_eq!(parse_toml_str(raw, "id").as_deref(), Some("crime_syndicate"));
        assert_eq!(parse_toml_str(raw, "title").as_deref(), Some("SYNDICATE OS"));
        assert_eq!(parse_toml_str(raw, "producer").as_deref(), Some("cef"));
        assert_eq!(parse_toml_str(raw, "app_dir").as_deref(), Some("surfaces/apps/crime_syndicate"));
        assert_eq!(parse_toml_str(raw, "missing"), None);
    }
}
