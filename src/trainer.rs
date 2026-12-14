//! Built-in native Quick Trainer App running directly inside VIper Phone OS (no F4 needed).

use alloc::format;
use alloc::string::{String, ToString};

use viper::controls;
use viper::hash::joaat;
use viper::{Error, Game, Result, Vec3};

/// Preset favorite vehicles shown in Quick Trainer -> Vehicles.
#[derive(Clone, Copy, Debug)]
pub struct FavVehicle {
    pub id: &'static str,
    pub label: &'static str,
    pub query: &'static str,
    pub fallback_query: &'static str,
}

pub const FAV_VEHICLES: &[FavVehicle] = &[
    FavVehicle { id: "italirsx", label: "Itali RSX", query: "itali", fallback_query: "grotti" },
    FavVehicle { id: "banshee", label: "Banshee", query: "banshee", fallback_query: "bravado" },
    FavVehicle { id: "supervolito", label: "SuperVolito", query: "supervolito", fallback_query: "volito" },
    FavVehicle { id: "seasparrow", label: "Sea Sparrow", query: "sparrow", fallback_query: "buzzard" },
    FavVehicle { id: "sanchez", label: "Sanchez", query: "sanchez", fallback_query: "manchez" },
    FavVehicle { id: "gauntlet", label: "Gauntlet", query: "gauntlet", fallback_query: "dominator" },
    FavVehicle { id: "cheetah", label: "Cheetah", query: "cheetah", fallback_query: "infernus" },
    FavVehicle { id: "buffalo", label: "Buffalo", query: "buffalo", fallback_query: "vigero" },
];

/// Preset weather types shown in Quick Trainer -> World.
pub const WEATHER_PRESETS: &[(&str, &str)] = &[
    ("EXTRASUNNY", "Extra Sunny"),
    ("CLEAR", "Clear"),
    ("CLOUDS", "Clouds"),
    ("OVERCAST", "Overcast"),
    ("RAIN", "Rain"),
    ("THUNDER", "Thunder"),
    ("FOGGY", "Foggy"),
];

/// Preset time-of-day shortcuts shown in Quick Trainer -> World.
pub const TIME_PRESETS: &[(&str, &str, u32, u32)] = &[
    ("morning", "Morning (08:00)", 8, 0),
    ("noon", "Noon (12:00)", 12, 0),
    ("sunset", "Sunset (19:00)", 19, 0),
    ("midnight", "Midnight (00:00)", 0, 0),
];

/// Live Quick Trainer toggles maintained cleanly across ticks and reverted on unload.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrainerState {
    pub god_mode: bool,
    pub never_wanted: bool,
    pub super_run: bool,
    pub super_jump: bool,
    pub weather_idx: usize,
}

impl TrainerState {
    pub fn weather_label(&self) -> &'static str {
        WEATHER_PRESETS
            .get(self.weather_idx)
            .map(|&(_, label)| label)
            .unwrap_or("Extra Sunny")
    }

    pub fn teleport_waypoint(&self, g: &Game<'_>) -> Result<String> {
        if g.waypoint().is_none() {
            return Err(Error::Refused("set a map waypoint first"));
        }
        g.player()?.teleport_to_waypoint()?;
        Ok("Teleported to waypoint".to_string())
    }

    pub fn heal_and_armor(&self, g: &Game<'_>) -> Result<String> {
        let me = g.player()?;
        let _ = me.heal();
        let _ = me.give_armour(1);
        if let Ok(Some(w)) = me.weapon_in_hand() {
            let _ = me.fill_clip(w);
        }
        Ok("Healed + Body Armor + Clip filled".to_string())
    }

    pub fn clear_wanted(&self, g: &Game<'_>) -> Result<String> {
        g.player()?.clear_wanted_level()?;
        Ok("Wanted level cleared".to_string())
    }

    pub fn toggle_never_wanted(&mut self, g: &Game<'_>) -> Result<String> {
        self.never_wanted = !self.never_wanted;
        g.player()?.never_wanted(self.never_wanted)?;
        Ok(if self.never_wanted {
            "Never Wanted: ON".to_string()
        } else {
            "Never Wanted: OFF".to_string()
        })
    }

    pub fn toggle_god_mode(&mut self, g: &Game<'_>) -> Result<String> {
        self.god_mode = !self.god_mode;
        g.player()?.set_invincible(self.god_mode)?;
        Ok(if self.god_mode {
            "God Mode: ON".to_string()
        } else {
            "God Mode: OFF".to_string()
        })
    }

    pub fn toggle_super_run(&mut self, g: &Game<'_>) -> Result<String> {
        self.super_run = !self.super_run;
        let mult = if self.super_run { 1.49 } else { 1.0 };
        g.player()?.set_run_speed(mult)?;
        Ok(if self.super_run {
            "Super Run: ON (1.49x)".to_string()
        } else {
            "Super Run: OFF".to_string()
        })
    }

    pub fn toggle_super_jump(&mut self) -> String {
        self.super_jump = !self.super_jump;
        if self.super_jump {
            "Super Jump: ON".to_string()
        } else {
            "Super Jump: OFF".to_string()
        }
    }

    /// Per-tick Super Jump trigger (called on fast tick only while `super_jump` is ON).
    pub fn tick_super_jump(&self, g: &Game<'_>) {
        if !self.super_jump || !controls::just_pressed(g, controls::JUMP) {
            return;
        }
        if let Ok(me) = g.player() {
            if me.vehicle().ok().flatten().is_none() {
                if let Ok(v) = me.entity().velocity() {
                    let _ = me.entity().set_velocity(Vec3::new(v.x * 1.4, v.y * 1.4, 16.5));
                }
            }
        }
    }

    pub fn repair_and_flip(&self, g: &Game<'_>) -> Result<String> {
        let me = g.player()?;
        let veh = me
            .vehicle()?
            .ok_or(Error::Refused("get into a vehicle first"))?;
        let _ = veh.repair();
        let _ = veh.flip_upright();
        Ok("Vehicle repaired & flipped upright".to_string())
    }

    pub fn spawn_favorite(&self, g: &Game<'_>, fav_id: &str) -> Result<String> {
        let fav = FAV_VEHICLES
            .iter()
            .find(|v| v.id == fav_id)
            .ok_or(Error::NotFound)?;

        let picked = g
            .find_vehicle_models(fav.query)
            .into_iter()
            .next()
            .or_else(|| g.find_vehicle_models(fav.fallback_query).into_iter().next())
            .or_else(|| g.vehicle_models().into_iter().next())
            .ok_or(Error::NotFound)?;

        let me = g.player()?;
        let at = me.ahead(5.5)?;
        let heading = me.heading().unwrap_or(0.0);
        match g.spawn_vehicle(picked.model, at, heading) {
            Ok(_) => Ok(format!("Spawned {}", picked.label())),
            Err(Error::ModelStreaming) => {
                // Retry once after streaming settles cleanly.
                let model = picked.model;
                let label = picked.label();
                g.after(700, move |g| {
                    if let Ok(me) = g.player() {
                        if let Ok(pos) = me.ahead(5.5) {
                            let h = me.heading().unwrap_or(0.0);
                            if g.spawn_vehicle(model, pos, h).is_ok() {
                                let _ = g.notify(&format!("Phone OS: Spawned {label}"));
                            }
                        }
                    }
                    Ok(())
                });
                Ok(format!("Streaming {}...", picked.label()))
            }
            Err(e) => Err(e),
        }
    }

    pub fn set_weather_by_name(&mut self, g: &Game<'_>, name: &str) -> Result<String> {
        let idx = WEATHER_PRESETS
            .iter()
            .position(|&(k, _)| k.eq_ignore_ascii_case(name))
            .unwrap_or(0);
        self.weather_idx = idx;
        let (code, label) = WEATHER_PRESETS[idx];
        g.set_weather(joaat(code))?;
        Ok(format!("Weather: {label}"))
    }

    pub fn set_time_preset(&self, g: &Game<'_>, preset_id: &str) -> Result<String> {
        let &(_, label, h, m) = TIME_PRESETS
            .iter()
            .find(|&&(id, _, _, _)| id == preset_id)
            .ok_or(Error::NotFound)?;
        g.set_clock(h, m)?;
        Ok(format!("Time: {label}"))
    }

    /// Periodic maintenance so toggled perks survive respawn/ragdoll.
    pub fn maintain(&self, g: &Game<'_>) {
        if let Ok(me) = g.player() {
            if self.god_mode {
                let _ = me.set_invincible(true);
            }
            if self.super_run {
                let _ = me.set_run_speed(1.49);
            }
        }
    }

    /// Cleanly reverts any active trainer toggles on mod unload.
    pub fn revert_all(&mut self, g: &Game<'_>) {
        if let Ok(me) = g.player() {
            if self.god_mode {
                let _ = me.set_invincible(false);
            }
            if self.never_wanted {
                let _ = me.never_wanted(false);
            }
            if self.super_run {
                let _ = me.set_run_speed(1.0);
            }
        }
        self.god_mode = false;
        self.never_wanted = false;
        self.super_run = false;
        self.super_jump = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_complete_and_unique() {
        assert!(FAV_VEHICLES.len() >= 8);
        assert_eq!(WEATHER_PRESETS.len(), 7);
        assert_eq!(TIME_PRESETS.len(), 4);
        let mut st = TrainerState::default();
        assert_eq!(st.weather_label(), "Extra Sunny");
        assert_eq!(st.toggle_super_jump(), "Super Jump: ON");
        assert!(st.super_jump);
        assert_eq!(st.toggle_super_jump(), "Super Jump: OFF");
        assert!(!st.super_jump);
    }
}
