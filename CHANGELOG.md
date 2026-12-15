# Changelog

## v0.1.5

- **Fixed Left-Stick Phantom Phone Navigation (`viper` `562e79b`)**: `PhoneRuntime` now strictly ignores analog Left Stick deflection (`left_stick_x/y`) so walking or driving with the 3D phone out (especially with XInput bridges like DualSense Edge Mapper) NEVER fires phantom `Up`/`Down`/`Left`/`Right` cursor moves — only the D-Pad navigates the 3D phone!
- **Stronger Native Stock-Phone D-Pad & Accept Isolation (`viper` `562e79b`)**: `block_phone_game_controls()` now also suppresses related physical bindings for D-Pad Up/Down/Left/Right and Accept (`Cross`/`A`) while keeping `Circle`/`B` cancel and walking/camera/driving sticks 100% native, preventing GTA VI's native stock phone from reacting underneath VIper Phone OS.
- **Active `ping` Handshake & Live Producer Telemetry**: `on_open` and `on_tick` now send `{"type":"ping"}` until `v0.1.5` acknowledges with `ui_ver` + loaded URL, and log live `seq`, `prod_pid`, `prod_state`, `prod_hb`, and `blits` (plus sanitized manifest folder tail) so we can always verify live browser host state even after startup SHM flush. Also fixed read-only `window.viper` assignment in `phone_os.html`.

## v0.1.4

- **Fixed Persistent SHM Stale-Message Flood (`viper` `aacd8c7`)**: opening an existing `phone_surface.shm` now drains all stale queued `producer -> consumer` messages from prior sessions and pre-world CEF boot respawns (fixing the 164-message `Hello { ui_ver: "" }` burst that triggered rapid reload loops on first phone open).
- **Double Cache-Busting for CEF Updates**: `active_phone.toml` now writes `url = "viper://app/index.html?v=<content_hash>"` alongside `# content_hash = ...` and logs materialization status (`html_ok` / `toml_ok`), guaranteeing both parsed-field manifest watchers and Chromium's URL loader immediately serve the updated UI on every update.
- **Rate-Limited Stale-UI Handshake & Visible Version Badge**: capped stale-UI reload requests to at most 1 per 3 s (max 3 attempts, silenced once `v0.1.4` connects), logged `phone UI v0.1.4 connected cleanly` + view transitions, prevented `bridge.js` DOM spatial fallback before initial state render, and added `v0.1.4` to the Homescreen subtitle.

## v0.1.3

- **Fixed Stale CEF Cache on Mod Updates (`viper` `3e1e509`)**: `active_phone.toml` now embeds an automatic content hash of the inline Phone OS HTML (`# content_hash = ...`) plus a live `ui_ver` reload handshake, guaranteeing CEF immediately loads the updated Phone OS UI after every update instead of keeping the previous version cached across launches!
- **Real `B` / `Circle` Subpage Back Navigation**: pressing `B` / `Circle` / `Backspace` inside Quick Trainer, Mod Hub cards, or Settings now returns smoothly to the Phone OS Homescreen instead of closing the entire 3D phone (pressing `B` / `Circle` on the Homescreen puts the phone away cleanly).
- **Direct Row-0 Focus & Clean Tab Switching**: removed header/tab focus stops so opening Quick Trainer, any Mod card, or Settings immediately highlights the first action (`Open <Mod> in Phone` is now 1 tap away), while `D-Pad Left / Right` switches Quick Trainer tabs cleanly and never triggers Select, Back, or vertical scroll.
- **Distinct Mod Tile Names**: `DualSense Options` (`DualSense`) and `DualSense Edge & Touchpad Mapper` (`Edge Mapper`) now get distinct icons and names, with automatic duplicate-title disambiguation for any future mods.
- **Compact Nav & Mirror Diagnostics**: logs the first 30 nav inputs (with pad source breakdown) and every mirror capture/close lifecycle event to `mods/viper-phone-os.log`.

## v0.1.2

- **Universal In-Phone Mod Menu UI (`Mod Menus Inside Phone`, ON by default)**: opening any VIper mod's menu from the Phone OS Mod Hub now renders that mod's full live menu directly on Jason & Lucia's 3D phone screen (title, breadcrumb path, counter, search bar, toggles, submenus, value controls, keybinds, and descriptions) while hiding the classic floating Scaleform overlay! Works automatically with **every** already-compiled VIper mod.
- **Classic Keyboard Fallback & Zero Duplicate Controls**: keyboard hotkeys (and the optional **Open Classic Overlay** button) continue to open classic Scaleform menus as fallback; updated VIper SDK (`a927aff`) immediately suspends 3D phone input capture whenever any mod menu is open (`bus::any_menu_blocking`), eliminating duplicate controls between the phone and mod menus.
- **Clean D-Pad Left/Right & Single-Source Pad Arbitration**: upgraded 3D phone navigation to use `Arbiter` + `ChordFilter` + canonical Key/Pad deduplication (matching VIper menus), disabled duplicate `keydown` handling inside CEF, and ensured D-Pad Left/Right strictly moves horizontally on the Homescreen, switches tabs in Quick Trainer, and never cross-fires as Select, Back, or vertical scroll.

## v0.1.1

- Added generic **external loopback companion app** support in `<game>/surfaces/apps/<id>/app.toml`: any local companion app (such as **ViceNET**) can now drop an `app.toml` with a loopback `url = "http://127.0.0.1:..."` or `http://localhost:...` plus optional `title`, `icon`, `color`, and `color_b` fields, and VIper Phone OS will automatically pin a `NET` app tile on the Homescreen and launch it directly onto the 3D phone glass (`Home` / `L1+R1` returns to the Homescreen).
- Enforced strict **loopback-only URL validation** (`127.0.0.1`, `localhost`, `[::1]` only; rejects remote hosts, userinfo spoofing, non-HTTP schemes, and invalid ports) and CSS hex color / icon sanitization.
- Added an optional **ViceNET Bridge URL** setting (`vicenet_url`, default blank/disabled, placeholder `http://127.0.0.1:8080/phone-3d`) in both the Launcher HTML Settings UI and the on-phone Settings app, with zero hard dependency when ViceNET is not installed.

## v0.1.0

- Initial release of **VIper Phone OS** (`viper-phone-os`) built on VIper SDK `6d53771` (30 Hz pre-gate D-pad navigation, 15 ms fast debounce, zero stock-phone flash, 900 ms control-block hitch guard, and multi-app `viper.phone.focus` arbitration).
- Interactive 3D Phone OS Homescreen App Grid (`3-col` / `4-col`) with live clock, wanted stars, health, cash, and 4 wallpaper themes (`Vice Neon`, `Leonida Sunset`, `Midnight Glass`, `Tactical`).
- Built-in **Quick Trainer** native phone app (Teleport to Waypoint, Heal & Armor, Clear/Never Wanted, God Mode, Super Run, Vehicle Repair/Flip, Favorite Vehicle Spawner, Weather & Time of Day).
- Dynamic **Mod Hub** auto-discovering all loaded VIper mods, mod menus (`Game::mod_menus`), bus commands (`Game::exports`), and installed web phone apps (`surfaces/apps/*/index.html` including **SYNDICATE OS**).
- Seamless hosted web-app launching with `Home` / `L1+R1` return to Homescreen.
- Custom VIper Launcher HTML settings UI (`viper_phone_os.ui.html`) and fallback in-game menu (`Alt+P`).
