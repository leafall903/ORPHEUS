# ORPHEUS Behavioral Conformance Suite

A pure-Rust, black-box, wire-level behavioral conformance suite (`[[test]] name = "conformance"`) organized into **two tiers** so contributors without a game client and GitHub Actions CI can enforce real gameplay regressions while local engineers run full `104319` live-client checks.

## Multi-Tier Architecture (`cargo xtask test`)

| Tier | Command | Dependencies | What It Covers |
| --- | --- | --- | --- |
| **T0: Static & Lint** | `cargo xtask test t0` | None | `cargo fmt --all -- --check`, `code_quality_gates` (24/24, incl. Gate 20 tier tags & Gate 21 anti-fake-green), default & `inspector,lua-mods` `clippy --workspace --all-targets -- -D warnings`. |
| **T1: Unit (`--lib`)** | `cargo xtask test t1` | None | `cargo test --workspace --lib` across all crates (no game install required). |
| **T2: Integration** | `cargo xtask test t2` | None | `conformance`, `cli_unified`, `protocol`, `runtime_preflight`, including offline Golden Trace replay (`golden_trace_offline_client_prediction_regression`) and 5 deep-water suites (`cross_hero_interactions`, `late_join_and_ghost_state`, `micro_los_and_real_maps`, `netcode_fuzz_and_isolation`, `soak_and_perf_sla`). |
| **T3a: Prepared 104319** | `cargo xtask test t3a` | Local `runtime-104319-fresh` | Full headless 104319 regressions across `statescript` (32), `sim` (288), `lobby` (14), `physics` (5), `content` (3), `bnet` (2), `wire` (2) via `OnceLock<Arc<SharedRuntime104319>>`. |
| **T3b: Live CASC & PE** | `cargo xtask test t3b` | Local `104319` game install | `orpheus-assets --test live_104319` (6/6: full CASC derivation oracle, PE `header_prefixes`, 32-hero skeletal crouch capsules, raycast receiver extraction). |
| **T4: Live L3 Client** | `cargo xtask test t4 <suite>` | Local `104319` client | Real hidden-window client acceptance via `L3SoloSession` / `L3DuelSession` / `HybridLiveRig (1+N)` (5 roles: `AllyWounded`, `AllyFullHp`, `EnemyShielded`, `EnemyTarget`, `Spectator`). **Opt-in only**; never launched by CI or `pre-merge`. |
| **Pre-Merge / Fuzz** | `cargo xtask test pre-merge` / `cargo xtask fuzz-spatial` | `runtime-104319-fresh` | `T0 + T1 + T2 + T3a` combined gate; headless 6-map × 32-hero spatial fuzzer (`5,080` runs / `146,624` ticks / `0` alarms). |

GitHub Actions CI always runs `cargo test --locked --workspace --all-targets --no-run` on both default and `inspector,lua-mods` lanes so `#[ignore]` live tests never bitrot, alongside `cargo run --release --example nightly_stress` (112,500-tick Soak, 6v6 62.5 Hz SLA, 50,000-seed Fuzz) in the nightly workflow.

## 4-Channel Wire Observability

Every live probe connects exclusively via the encrypted retail `104319` Lobby TCP + Game UDP wire protocols and records four channels:

1. **Combat & Physics**: `25000` (`DamageReceived`), `25001` (`Hit` with `critical`/`killed`), `25002`/`25003` (`HealConfirm`/`HealEvent`), `25004` (`Death`), `25005` (`Elimination`), movement pose & `IN_AIR`/ground flags, and component `51` HP/armor/shield pools.
2. **Entities & Lifecycle**: `OP_CREATE`, `OP_UPDATE`, `OP_DESTROY`, definition GUIDs, transforms, component `44` possessed body swaps, and projectile launch/release events.
3. **Animations & StateScript**: Per-entity StateScript chunks (weapon fire, reload, emotes, sprays, ability states).
4. **Voices**: `27500` (`Voice`) cues with speaker/listener/anchor, stimulus, and line GUIDs.

## Directory Layout & Public Harness

Legacy `batch1`/`batch2`/`batch3` naming and the deprecated 3-way (`PythonZxym`/`MemcpyRust`) runners have been removed. Suites are grouped by hero/mechanic:

- `rust/tests/conformance/live_harness.rs` — Reusable public API for live tests: `LiveSoloSession`, `LiveDuelSession`, `HybridLiveRig` (`1` hidden `104319` client + `N` pure-Rust Wire peers), `WirePeerRole`, `WirePeerSlot`, `assert_zero_vm_kills`, `assert_three_way_voice_matrix`, `assert_component26_team_coloring`, case filtering (`case_enabled`, `has_case_filter`), and Golden Trace helpers.
- `rust/tests/conformance/roster.rs` — Centralized runtime-roster hero GUID resolver (`hero_guid` / `hero_guid_hex`).
- `rust/tests/conformance/suites/` — `ui_and_mobility.rs`, `barriers_and_absorbs.rs`, `cc_cleanse_and_sustain.rs`, `summons_forms_and_amps.rs`, `mobility_edge_ults_and_stress.rs`, plus 5 deep-water offline/UDP suites (`cross_hero_interactions.rs`, `late_join_and_ghost_state.rs`, `micro_los_and_real_maps.rs`, `netcode_fuzz_and_isolation.rs`, `soak_and_perf_sla.rs`).
- `rust/tests/fuzz_spatial/` — Headless T3a 6-map × 32-hero hazard miner (`miner.rs`) and runner (`runner.rs`) with independent 2.5m–6.0m mid-range breakable railing checks (`doomfist`, `junkrat`, `pharah`, `reinhardt`), one-sided front-face tunnel detection, and corner-detour validation.
- `fixtures/conformance/golden_traces/` — Pure-data Golden Trace JSON fixtures (currently **22** real client-recorded traces; input timelines + client prediction samples, zero copyrighted assets). See [GOLDEN_TRACE.md](GOLDEN_TRACE.md).
- `fixtures/conformance/synthetic_physics_traces/` — Synthetic offline physics regression traces separated from real client-recorded Golden Traces.
- `fixtures/conformance/v2/` — Declarative V2 hero/slot cases and generated catalog.

## Skill-Fix Acceptance Criteria

1. Do **not** loosen any existing assertion or error threshold (`mean`, `max`, `matched >= N`, `srv_xz`).
2. Add or update unit/protocol tests (L1/L2) plus a live probe in the matching module under `rust/tests/conformance/suites/`.
3. Export a pure-data Golden Trace from the passing live run when client prediction is involved, and wire it into `fixtures/conformance/golden_traces/`.
4. Keep every non-test `.rs` file strictly under `1,500` lines and keep zero `.py` files in the repo (`cargo test --locked --test code_quality_gates`).
5. Separate headless CI results from local live-client L3 acceptance in the PR description.

## Running

Headless CI suite (runs as part of `cargo test --locked --workspace`):

```powershell
cargo test --locked --test conformance
```

Compile-check all tests including `#[ignore]` live suites:

```powershell
cargo test --locked --workspace --all-targets --no-run
```

Targeted live-client run (filters by case ID substring):

```powershell
$env:ORPHEUS_CONFORMANCE_ONLY = "B1-DF-SLAM-GND-01"
cargo test --locked --test conformance live_suite_ui_and_mobility -- --ignored --nocapture
```

Exporting a pure-data Golden Trace during a live run:

```powershell
$env:ORPHEUS_EXPORT_GOLDEN_TRACE_DIR = "fixtures/conformance/golden_traces"
cargo test --locked --test conformance live_suite_ui_and_mobility -- --ignored --nocapture
```
