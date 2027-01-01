# Ostrovok — Dynamic Island for Windows

**[English](README.md) · [Русский](README.ru.md)** · **[Website →](https://qutlawsoasis-debug.github.io/Ostrovok/)** · **[Download Latest Release →](https://github.com/qutlawsoasis-debug/Ostrovok/releases/latest)**

[![Latest Release](https://img.shields.io/github/v/release/qutlawsoasis-debug/Ostrovok?style=flat-square&label=release&color=b9a4ff)](https://github.com/qutlawsoasis-debug/Ostrovok/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%2F%2011%20x64-7fc8ff?style=flat-square)](https://github.com/qutlawsoasis-debug/Ostrovok/releases/latest)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust%20%2B%20egui-f4a261?style=flat-square)](Cargo.toml)

A lightweight **Dynamic Island / MacBook notch** desktop overlay for Windows 10 and 11, written in pure **Rust** (`eframe`/`egui` + OpenGL/GLSL 3.30) and shipped as a **single portable `.exe`** (~8.5 MB, no admin rights required).

When idle, Ostrovok folds into a thin strip at the top edge of your screen. In pill mode it shows the clock, animated pet, active mic/camera indicators, synced karaoke lyrics, and live GPU weather effects. Hover to expand it into a full desktop command panel.

<p align="center"><img src="docs/home.png" alt="Ostrovok expanded panel — Home dashboard" width="760"></p>

<p align="center"><img src="docs/pill.png" alt="Ostrovok collapsed pill with live karaoke lyrics and GPU rain refraction" width="520"></p>

<p align="center"><img src="docs/snow.png" alt="Ostrovok with GPU snow and frost inside the glass" width="760"></p>

## Highlights

- **Smart Pill & Notch Physics**
  - Snaps cleanly to the top center (or any screen edge when dragged); double-click the top grip to re-center.
  - Auto-folds into a thin edge strip when idle (configurable).
  - **8 animated pets** (Eyes, Robot, Cat, Ghost, Slime, Fox, Panda, Owl) with live animated preview picker, blinking, cursor tracking, and reactions to music/notifications.
- **GPU Live Weather (strictly inside the pill)**
  - Real-time GLSL 3.30 **raindrop refraction** over text, icons, and the equalizer (`glCopyTexSubImage2D`).
  - Subtle multi-layer snowfall and frost inside the pill during snow.
  - **Seasonal Winter Mode**: smooth 60 FPS desktop snow (auto-pauses in games), organic window snowdrifts, and a thin garland above the taskbar.
- **Music Player & Synced Karaoke**
  - Works with Windows SMTC (Spotify, browsers, desktop players), cover art accent coloring, scrubbing, and a **48-bar interpolated equalizer** driven by real system audio.
  - **Duration-aware `lrclib.net` lyrics**: matches the closest track duration, parses `Artist - Track` YouTube/SoundCloud titles, supports `[offset:ms]` and inline timestamps, accounts for SMTC `StartTime`, and paces word highlighting naturally.
- **Audio Mixer & Output Hotkeys**
  - Compact **radial per-app volume dials** (scroll ±5%, Shift ±1%, drag, click to mute) with background helper filtering (`steamwebhelper`, `msedgewebview2`, etc.).
  - **Exact audio output switching** via global hotkeys (instant, conflict detection) with a **device-targeted confirmation chime** played through the newly selected headphones/speakers.
- **Gaming & System Diagnostics**
  - Live **router vs. internet ping**, jitter, packet loss, spike graph, and post-match summaries.
  - Real **hardware & OS checks** (no guesswork): screen refresh rate vs. native max Hz, **live driver update checker** (NVIDIA GeForce API + Windows Update Agent for Ethernet/Wi-Fi, audio, Bluetooth, chipset, AMD/Intel GPU), Bluetooth Hands-Free / 192+ kHz audio stutter warnings, RAM pressure & background CPU hogs, active power plan (`FriendlyName`), Game Mode, and uptime.
  - Tracks genuine **100%-off free game giveaways** on Steam (verified via `appdetails` `price_overview`) and Epic Games.
- **Desktop Widgets & Customization**
  - Optional standalone desktop widgets (Clock + Date, Mini-player, System CPU/RAM/Disk) using `UpdateLayeredWindow` — draggable, auto-hide in fullscreen games.
  - **9 restrained mineral themes** (`Graphite`, `OLED`, `Slate`, `Sage`, `Sand`, `Bordeaux`, `Cobalt`, `Smoke`, `Granite`), custom accent/background colors, panel corner radius, rim intensity, transparency slider, and 9-tap **frosted backdrop blur** on open panels.
  - **AMD / Intel compatibility mode** (`SetWindowRgn`, safe GLSL 3.30 without unguarded `pow`/`normalize`/`atan`).
- **Productivity & Utilities**
  - **`Alt + Space` Launcher**: app search (layout-mistake aware), calculator, quick timers/reminders/todos, web search.
  - **Smart Clipboard**: searchable text & screenshot history with pinning, quick transforms (`UPPER`, `lower`, `One-line`, `Translit`, `Layout fix`), smart action hints, and right-click OCR.
  - **Screen-Text OCR** (`ms-screenclip:` + native Windows `OcrEngine`) right from the Home quick bar.
  - **Screenshots** with red frame annotation without modifying the original PNG.
  - **Notification Inbox**: toast alerts for Telegram, Discord, WhatsApp, and other messengers (kept in memory only).
  - **Control Center, System Monitor & Power**: grouped cards for quick toggles, folders, network settings, power actions with two-click confirm, and a collapsible power timer accordion.
- **Auto-Updater**: checks GitHub Releases silently, verifies size & PE header, and rolls back automatically if an update fails.

## Screenshots

| | |
|---|---|
| ![Audio Mixer & Output Hotkeys](docs/sound.png) Audio mixer & output hotkeys | ![Game Ping & Network](docs/game.png) Game ping, jitter & diagnostics |
| ![Weather](docs/weather.png) Hourly forecast & sky arc | ![System Monitor](docs/system.png) CPU, RAM, disk & processes |
| ![Notifications](docs/inbox.png) Messenger inbox | ![Snow Effect](docs/snow.png) GPU snow & frost inside the glass |

## Installation

1. Download **`Ostrovok.exe`** from **[Latest Release](https://github.com/qutlawsoasis-debug/Ostrovok/releases/latest)** and run it.
2. Open Settings → **Install** (or run `Ostrovok.exe --install`) to place it in `%LOCALAPPDATA%\Programs\Ostrovok` with a Start Menu shortcut. No admin privileges needed.
3. Settings are stored locally in `%APPDATA%\Ostrovok\settings.json`.

> **SmartScreen / Antivirus note:** Windows Defender may flag a new unsigned executable because it listens to clipboard updates, captures regions on demand, and registers hotkeys. The full source code is available in this repository to inspect and compile locally for personal use.

## Privacy & Network

Ostrovok sends **zero telemetry** to the author. External requests happen only for enabled features:

- `open-meteo.com` — city lookup and weather forecast;
- `lrclib.net` — artist, title, and duration for synced lyrics (toggleable);
- `api.github.com` — release update checks (toggleable);
- `gfwsl.geforce.com` — latest NVIDIA WHQL Game Ready driver version check;
- Steam / Epic Games — public lists of current free games;
- Google / Google Translate — opened in your browser only on explicit click.

Notifications stay in RAM until restart. Equalizer analysis runs 100% locally.

## Build from Source

Requires [Rust](https://rustup.rs) (stable, MSVC) on Windows 10/11 (64-bit):

```bash
cargo test
cargo build --release
```

Output binary: `target\release\ostrovok.exe`.

## License

Proprietary / Source-Available (All Rights Reserved) — see [`LICENSE`](LICENSE) and [`NOTICE.md`](NOTICE.md). Viewing, downloading official builds for personal non-commercial use, and compiling locally for verification are permitted; redistribution and standalone forks require permission. Contributions are welcome via Pull Request — see [`CONTRIBUTING.md`](CONTRIBUTING.md).
