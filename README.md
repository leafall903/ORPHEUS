# ORPHEUS

[![Build](https://github.com/leafall903/ORPHEUS/actions/workflows/public-checks.yml/badge.svg?branch=main)](https://github.com/leafall903/ORPHEUS/actions/workflows/public-checks.yml?query=branch%3Amain)
[![Release](https://img.shields.io/github/v/release/leafall903/ORPHEUS)](https://github.com/leafall903/ORPHEUS/releases)
[![License: AGPL v3](https://img.shields.io/badge/License-AGPL_v3-blue.svg)](LICENSE)
[![Discord](https://img.shields.io/badge/Discord-Join-5865F2?logo=discord&logoColor=white)](https://discord.gg/6TjFpGxMsW)

[简体中文](README.zh-CN.md) · [Releases](https://github.com/leafall903/ORPHEUS/releases) · [Architecture](docs/NATIVE_SERVER_ARCHITECTURE.md) · [Lua Mod API](docs/LUA_MOD_API.md) · [Status](docs/STATE.md) · [Roadmap](docs/ROADMAP.md)

Open-source dedicated server for **Overwatch 1** (`1.74.0.0.104319`), written in Rust. It runs local Battle.net auth, lobby, and 62.5 Hz match servers (Practice Range, Junkenstein's Revenge, and Custom Games), reading the required game data directly from a local 1.74 client install. Supports Workshop scripts (`.ow`), Lua 5.4 mods, and a local web 3D inspector.

## Quick Start

Requires Windows and a local Overwatch `1.74.0.0.104319` client (`_retail_\Overwatch.exe`).

Download the latest archive from [Releases](https://github.com/leafall903/ORPHEUS/releases), extract it, and run:

```powershell
.\orpheus.exe play --game "D:\Overwatch" --windowed
```

`--game` is only needed on the first run — the path is saved afterwards, and extracted runtime data is cached in `%LOCALAPPDATA%\ORPHEUS\runtime-104319`. If the client shows a login screen, enter any username and password to reach the main menu. Add `--debug-port 3726 --debug-control` to enable the web 3D inspector at `http://127.0.0.1:3726`.

## Workshop

![The VAXTA aim trainer running in the 104319 client](docs/assets/workshop-vaxta.jpg)

ORPHEUS runs Overwatch Workshop scripts (`.ow`) in custom games. To play the bundled aim trainer:

1. `PLAY` > `GAME BROWSER` > `+ CREATE` > `SETTINGS`
2. Click `Import Code`, type `VAXTA` and press Enter
3. Go back and press `START`

**Your own mode:** save its script text, in English, as `assets/workshop/MYMODE.ow` next to `orpheus.exe` (up to eight characters, `A-Z` and `0-9`) and import `MYMODE`. Codes are read from this folder, not from the internet. To play a mode in your own language, see [Translating a mode](docs/WORKSHOP.md#translating-a-mode).

**Works:** rules, loops, subroutines, variables, dummy bots, HUD and in-world texts, basic effects. A rule with an unknown action, value or event is skipped, the unknown names are listed in the server log, and the other rules still run.

**Not yet:** choosing the map (imported modes play in the Workshop Chamber), hitscan, beam and most melee damage from dummy bots, player move speed, match time control, ring effects. The full list and how to add an action are in [Workshop development](docs/WORKSHOP.md).

## Building from Source

Requires Rust `1.85+` and x64 MSVC Build Tools. Run Cargo from the repository root:

```powershell
git clone https://github.com/leafall903/ORPHEUS.git
cd ORPHEUS

cargo run --profile playtest --features "inspector,lua-mods" --bin orpheus -- play --windowed --debug-port 3726 --debug-control
```

To load Workshop rules or Lua mods (type `reload` in the server console to hot-reload):

```powershell
.\orpheus.exe play --workshop-script assets/workshop/parkour_and_arena.ow --mod-script assets/mods/custom_skins.lua
```

## Dedicated Server & CLI

```powershell
orpheus serve --host 192.168.1.10   # Dedicated server (defaults to 127.0.0.1)
orpheus host                        # Host on all LAN interfaces
orpheus join 192.168.1.10:1119      # Connect local client to a server
orpheus doctor                      # Check client install, cache, and ports
cargo test --locked --workspace     # Run test suite (no game files required)
```

For Linux / Steam Proton manual injection, see [docs/PROTON_HELPER.md](docs/PROTON_HELPER.md).

## Documentation & License

- [Architecture](docs/NATIVE_SERVER_ARCHITECTURE.md) · [Runtime Data](data/README.md) · [Lua Mod API](docs/LUA_MOD_API.md) · [Behavior Contracts](docs/BEHAVIOR_CONTRACTS.md) · [Status](docs/STATE.md) · [Roadmap](docs/ROADMAP.md) · [Branch Guide](docs/BRANCH_TRANSITION.md) · [Contributing](CONTRIBUTING.md)
- Licensed under [GNU AGPLv3](LICENSE) (`AGPL-3.0-only`; see [NOTICE](NOTICE) for preserved upstream MIT notices and [CREDITS.md](CREDITS.md) for upstream research credits). ORPHEUS is an independent community project and is not affiliated with Blizzard Entertainment; no game assets or keys are distributed here.
