# VIper Phone OS

Turn Jason and Lucia's 3D in-hand phone into a complete, interactive **VIper Phone OS** homescreen with clickable apps for built-in trainer tools, every installed VIper mod, and full web-based phone apps like **SYNDICATE OS** (`Crime Syndicate`).

## Features

- **3D In-Hand Homescreen App Grid (`512×1024`)** — Live status bar (game clock, wanted stars, health bar, cash), smooth 30 Hz 2D D-Pad / arrow navigation, 3-column or 4-column app grid, and 4 selectable wallpaper themes (`Vice Neon`, `Leonida Sunset`, `Midnight Glass`, `Tactical`).
- **Built-In Quick Trainer App** — Run trainer actions directly on the 3D phone without opening F4:
  - **Player**: Teleport to Waypoint, Heal & Body Armor, Clear Wanted, Never Wanted toggle, God Mode toggle, Super Run toggle.
  - **Vehicles**: Repair & Flip Upright, plus 1-tap favorites (`Itali RSX`, `Banshee`, `SuperVolito`, `Sea Sparrow`, `Sanchez`, `Gauntlet`, `Buffalo`, `Cheetah`).
  - **World**: Weather switcher (`Extra Sunny`, `Clear`, `Clouds`, `Overcast`, `Rain`, `Thunder`, `Foggy`) and Time of Day (`Morning`, `Noon`, `Sunset`, `Midnight`).
- **Dynamic Mod Hub (Auto-Discovery)** — Automatically scans all loaded VIper mods on the shared VIper Bus (`mod_menus` + registered bus commands/exports) and gives each installed mod its own styled App Icon on the Homescreen (Pro Trainer, Appearance Menu, Outfit Lock, Leonida Nemesis, Jason's House Restored, Manual Transmission, Aircraft Tools, Better Snapmatic, Leonida Atlas, First Response, and any other mod!). Tap any mod icon to open its phone screen with **Open Mod Menu** + clickable bus commands.
- **Full Hosted Web-App Launcher (`SYNDICATE OS` & future web apps)** — Automatically detects installed web phone apps under `surfaces/apps/*/index.html` (such as `SYNDICATE OS` from Crime Syndicate) and displays them right on the Homescreen. Clicking launches their full native web UI with clean `viper.phone.focus` arbitration; press `Home` (keyboard) or `L1+R1` (`LB+RB` on controller) anytime to return to the VIper Phone OS Homescreen!
- **Settings & Diagnostics App** — Switch wallpapers, toggle grid density & Quick Trainer, and inspect live 3D phone telemetry (surface producer status, frames uploaded, blits, SHM sequence, discovered mod count).

## Controls

| Action | Default Binding |
|---|---|
| Navigate Homescreen & Apps | `D-Pad` / `Arrow Keys` / `Numpad 2/4/6/8` |
| Open App / Trigger Action | `A` (`Cross`) / `Enter` |
| Switch Tabs inside an App | `LB / RB` (`L1 / R1`) / `Q / E` |
| Toggle VIper Phone OS <-> Stock GTA VI Phone | `Y` (`Triangle`) / `Tab` |
| Return to Homescreen from a Hosted Web App | `Home` / `LB + RB` (`L1 + R1`) |
| Close 3D Phone | `B` (`Circle`) / `Backspace` / `Esc` |
| Open Fallback OS Settings Menu | `Alt+P` (rebindable) |

## Adding an External Companion App (e.g. ViceNET)

Any local companion tool running on `127.0.0.1` / `localhost` can register an app icon on the VIper Phone OS Homescreen with zero code changes by creating `<game>/surfaces/apps/<id>/app.toml`:

```toml
title = "ViceNET"
url = "http://127.0.0.1:8080/phone-3d"
icon = "V"
color = "#ec4899"
color_b = "#06b6d4"
```

- Only strict loopback URLs (`http://127.0.0.1:...`, `http://localhost:...`, `http://[::1]:...`) are accepted.
- Listen to `window.addEventListener("viper-nav", e => ...)` (`e.detail.dir`: `up`, `down`, `left`, `right`, `select`, `back`, `next`, `prev`) for 30 Hz D-pad navigation.
- Press `Home` or `LB+RB` (`L1+R1`) anytime to return to the VIper Phone OS Homescreen.
- You can also configure an optional **ViceNET Bridge URL** directly in the VIper Launcher Settings UI (`vicenet_url`).
