# ORPHEUS 3-Way Behavioral Conformance Suite

A pure-Rust, black-box, wire-level behavioral conformance suite (`[[test]] name = "conformance"`) designed to compare three 1.74 server implementations side-by-side:

1. **Current Rust** (`feat/memcpy-unified`)
2. **Memcpy Rust** (`integration/memcpy-104319` at `2d2b2b57`)
3. **Python** (`ZXYM12.11`)

## 4-Channel Wire Observability

Every live probe connects exclusively via the encrypted retail 104319 Lobby TCP + Game UDP wire protocols and records four channels:

1. **Combat & Physics**: `25000` (`DamageReceived`), `25001` (`Hit` with `critical`/`killed`), `25002`/`25003` (`HealConfirm`/`HealEvent`), `25004` (`Death`), `25005` (`Elimination`), movement pose & `IN_AIR`/ground flags, and component `51` HP/armor/shield pools.
2. **Entities & Lifecycle**: `OP_CREATE`, `OP_UPDATE`, `OP_DESTROY`, definition GUIDs, transforms, component `44` possessed body swaps, and projectile launch/release events.
3. **Animations & StateScript**: Per-entity StateScript chunks (weapon fire, reload, emotes, sprays, ability states).
4. **Voices**: `27500` (`Voice`) cues with speaker/listener/anchor, stimulus, and line GUIDs (spawn opening lines, ability/ult lines, headshot audio, multikill announcer, bot death, comm wheel).

## Declarative Corpora

- [tier1_heroes_32_v1.json](../fixtures/conformance/tier1_heroes_32_v1.json) — All 32 Overwatch 1.74 heroes, base HP, signature passives, ability probes, and 4-channel expectations.
- [tier2_passives_and_controls_v1.json](../fixtures/conformance/tier2_passives_and_controls_v1.json) — 44 2-peer scenarios covering hard CC counter-proof, root vs stun, hack/EMP, knockback/pull/immunity, mitigation, and signature passives.
- [tier3_team_synergies_v1.json](../fixtures/conformance/tier3_team_synergies_v1.json) — 20 multi-hero team synergy and combo scenarios.
- [tier4_core_world_v1.json](../fixtures/conformance/tier4_core_world_v1.json) — 28 full-game scenarios covering Practice Range bot headshot zones, H-key hero swaps, shooting through railings/breakables, voices, animations, entities, and core movement/economy/lobby mechanics.

## Running

Offline corpus & report-renderer tests (part of `cargo test --locked --workspace`):

```powershell
cargo test --locked --test conformance
```

Live 3-way run (requires `runtime-104319`, `target/playtest/orpheus.exe`, `%TEMP%\orpheus-memcpy.exe`, and `ZXYM12.11`):

```powershell
cargo test --locked --test conformance live_three_way_conformance -- --ignored --nocapture
```
