//! User configuration for VIper Phone OS (synced with `mods/viper_phone_os.toml`).

use alloc::string::String;
use viper::{Game, Mod};

use crate::discovery::validate_loopback_url;

/// Default ViceNET 3D phone endpoint used when toggled ON inside the in-game Settings app.
pub const DEFAULT_VICENET_URL: &str = "http://127.0.0.1:8080/phone-3d";

/// Selectable 3D Phone OS wallpaper themes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    ViceNeon,
    LeonidaSunset,
    MidnightGlass,
    Tactical,
}

impl Theme {
    pub const ALL: &'static [Theme] = &[
        Theme::ViceNeon,
        Theme::LeonidaSunset,
        Theme::MidnightGlass,
        Theme::Tactical,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Theme::ViceNeon => "vice_neon",
            Theme::LeonidaSunset => "leonida_sunset",
            Theme::MidnightGlass => "midnight_glass",
            Theme::Tactical => "tactical",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Theme::ViceNeon => "Vice Neon",
            Theme::LeonidaSunset => "Leonida Sunset",
            Theme::MidnightGlass => "Midnight Glass",
            Theme::Tactical => "Tactical",
        }
    }

    pub fn from_slug(s: &str) -> Self {
        match s.trim() {
            "leonida_sunset" => Theme::LeonidaSunset,
            "midnight_glass" => Theme::MidnightGlass,
            "tactical" => Theme::Tactical,
            _ => Theme::ViceNeon,
        }
    }

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

/// Persistent VIper Phone OS settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub theme: Theme,
    /// Number of columns on the Homescreen App Grid (`3` or `4`).
    pub grid_cols: u8,
    /// Show the built-in Quick Trainer app icon on the Homescreen.
    pub show_quick_trainer: bool,
    /// Return to Homescreen whenever the 3D phone is reopened (`false` remembers last app).
    pub auto_open_home: bool,
    /// Claim 3D phone focus as default launcher when the game starts.
    pub claim_phone_on_start: bool,
    /// Render other VIper mods' menus directly inside the 3D phone when opened from Phone OS
    /// (keyboard hotkeys still open classic floating menus as fallback).
    pub mirror_menus_in_phone: bool,
    /// Optional loopback URL for the ViceNET companion 3D phone view (empty = disabled).
    pub vicenet_url: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: Theme::ViceNeon,
            grid_cols: 3,
            show_quick_trainer: true,
            auto_open_home: true,
            claim_phone_on_start: true,
            mirror_menus_in_phone: true,
            vicenet_url: String::new(),
        }
    }
}

impl Config {
    pub const fn clamp_cols(c: u64) -> u8 {
        if c == 4 { 4 } else { 3 }
    }

    pub fn from_mod(m: &mut Mod) -> Self {
        let mut cfg = Self::default();
        if let Some(s) = m.setting("theme") {
            cfg.theme = Theme::from_slug(s);
        }
        if let Some(c) = m.setting_u64("grid_cols") {
            cfg.grid_cols = Self::clamp_cols(c);
        }
        if let Some(v) = m.setting_bool("show_quick_trainer") {
            cfg.show_quick_trainer = v;
        }
        if let Some(v) = m.setting_bool("auto_open_home") {
            cfg.auto_open_home = v;
        }
        if let Some(v) = m.setting_bool("claim_phone_on_start") {
            cfg.claim_phone_on_start = v;
        }
        if let Some(v) = m.setting_bool("mirror_menus_in_phone") {
            cfg.mirror_menus_in_phone = v;
        }
        if let Some(raw_url) = m.setting("vicenet_url") {
            cfg.vicenet_url = validate_loopback_url(raw_url).unwrap_or_default();
        }
        cfg
    }

    pub fn save(&self, g: &Game<'_>) {
        let s = g.settings();
        let _ = s.set("theme", self.theme.slug());
        let _ = s.set("grid_cols", self.grid_cols);
        let _ = s.set("show_quick_trainer", self.show_quick_trainer);
        let _ = s.set("auto_open_home", self.auto_open_home);
        let _ = s.set("claim_phone_on_start", self.claim_phone_on_start);
        let _ = s.set("mirror_menus_in_phone", self.mirror_menus_in_phone);
        let _ = s.set("vicenet_url", self.vicenet_url.as_str());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_roundtrips_and_cycles() {
        for &t in Theme::ALL {
            assert_eq!(Theme::from_slug(t.slug()), t);
        }
        assert_eq!(Theme::from_slug("unknown"), Theme::ViceNeon);
        assert_eq!(Theme::ViceNeon.next(), Theme::LeonidaSunset);
        assert_eq!(Theme::Tactical.next(), Theme::ViceNeon);
    }

    #[test]
    fn config_defaults_and_grid_clamping() {
        let cfg = Config::default();
        assert_eq!(cfg.theme, Theme::ViceNeon);
        assert_eq!(cfg.grid_cols, 3);
        assert!(cfg.show_quick_trainer);
        assert!(cfg.auto_open_home);
        assert!(cfg.claim_phone_on_start);
        assert!(cfg.mirror_menus_in_phone);
        assert!(cfg.vicenet_url.is_empty());
        assert_eq!(Config::clamp_cols(4), 4);
        assert_eq!(Config::clamp_cols(2), 3);
        assert_eq!(Config::clamp_cols(9), 3);
    }
}
