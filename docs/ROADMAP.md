# Restoration Roadmap (`rust`)

- Compare grounded crouch hit registration against the original client on flat terrain. Check the feet and the head for clips that lift both legs, with a hovering rig as a control. Verify the delayed arming visual and the Matrix damage multiplier in a separate client run.

- Run `cargo xtask test t4 live_suite_hero_rounds` on Windows for the [ten hero scenarios](HERO_HEADLESS_TESTS.md) with the prepared bodies before opening a PR. Check script selection, motion and recipient state first, then verify deployment, targeting and presentation with the original client. Keep the headless and client results separate.

- Verify authored overtime chase lifetimes across re-entry and late joins before retiring the compatibility clock.

- Verify the native random index and sampling algorithm before switching live stage rotation. Verify tag selection and sphere creation from a running mode graph, then check body scripts, field contact and goal delivery.

- Verify the mounted arena receivers with two peers during natural scoring and replay.

- Control overtime follow-up: verify point activity through the room, migrate fuse timing and settlement, and check live recapture presentation.

Target build: **retail client**.
- For Rust verification & Python parity status, see [STATE.md](STATE.md).
- For workspace architecture, crate boundaries, and `#60`–`#65` tracking, see [NATIVE_SERVER_ARCHITECTURE.md](NATIVE_SERVER_ARCHITECTURE.md).
- For active tasks, see [GitHub Issues](https://github.com/leafall903/ORPHEUS/issues).

- Check later Control rounds and default rotation against authored room events before retiring the remaining stage inputs. Verify definition allocation, model attachments, and dynamic contacts together before accepting natural goal scoring.

---

## Project Milestones

- Check the assembly indicator, camera and voice after team changes and same-room reconnects on the original client.

- Verify first assembly after a team switch and a reconnect with the original client. Check the selection panel, camera and voice timing.

- Verify Control respawn placement on a second submap with both teams. Body-owned deadlines and nonzero camera transitions remain open.

- Verify the delayed respawn voice in the original client with a second listener. Check that a repeated selection and a skin change remain silent.

| Milestone | Exit Criteria | Current `rust` Status |
| --- | --- | --- |
| **M0 · Research & Replay** | Pinned build provenance, extractors, deterministic encrypted protocol replay | Pinned to client; synthetic fixture CI & runtime pack validation live. |
| **M1 · Body & Weapon Init** | Soldier: 76 spawns cleanly, keeps model/weapon/ammo HUD for 60s across 10x switch & rejoin | Authored Soldier startup & encrypted loopback pass; live client 60s retest open. |
| **M2 · Rifle & Prediction** | Sustained firing, reload, and Sprint agree with client under loss | Authored rifle, reload & Sprint VM timelines pass offline; live client prediction open. |
| **M3 · Single-Player Combat** | Training bots take damage, die, respawn cleanly with visible health/kill-feed/SFX | Bot combat, respawn & nameplate wire delivery pass offline; client UI/audio open. |
| **M4 · Two-Client Combat** | Two clients agree on movement, LOS, damage & respawn under loss | Distinct local accounts can log in to one native lobby in loopback checks. Multi-room fault isolation and the two-room worker timing benchmark are live. A two-client retail match is open. |
| **M5 · Modes & Heroes** | Full match rules & declared abilities across supported heroes | Practice Range & Normal Junkenstein offline replays pass. The native lobby supports two clients browsing, joining, changing teams, and starting one custom match. Retail custom-room acceptance remains open. Generic player MoveTo finishes or aborts through authored plugs in synthetic coverage; the isolated Widowmaker hook press runs the authored trace→movement chain on real data under the reference production policy (now the Rust default), with the near-hit explosion branch and the out-of-range miss pinned on real data; the full kit passes a sixty-frame press window with zero reports under that policy (strict keeps eight support-graph reports with this upstream); on the authored clock the kit admits the press and runs the pull to the terminal; the phase-2 timer runs the authored stop action and retires the line in owner and observer projections. The full kit casts again after cooldown expiry, and a ground jump does not reset the armed cooldown. Bone-relative miss retract and live acceptance remain open. Full ability replay is open. |
| **M6 · Reliability & Cutover** | Measured p95/p99 tick latency, clean deployment, Rust matches/exceeds Python | `orpheus-wire`/`collision`/`runtime` extracted; MSRV `1.85` & Linux CI green. |

---

## Original-Client Acceptance Gates

- [ ] Verify in the client that selectable targets show damage and knockback, regain their overhead health bar after respawn and can be selected again without leaving a duplicate.

- [ ] Create a custom room from the Game Browser and verify the King's Row preview and host slot. Leave and create another room.
- [ ] Log in to the original the client without a configured Anniversary event, then verify all 24 Arcade presets in custom settings and save Lúcioball.
- [ ] Start the candidate with --debug-port and --gm-events, publish Archives from /gm, then relog with an existing and a fresh client account and check the Arcade mission and challenge cards.
- [ ] Use both retail clients to create public rooms, join in both directions, move into an occupied team with a free seat, and load the same match. Check a live team change and return or restart from the L menu.
- [ ] On King's Row, trade nonlethal hits between the two retail clients. Check that movement, aim, firing, reload and abilities stay responsive after the first hit in both directions.
- [ ] In the original the client, rename the room and both teams, move the host between teams and spectators, and save a different preset and a change within that preset. Verify the room preview and available slots.
- [ ] Start the default King's Row Hybrid room in the original client, confirm hero selection and spawn, then repeat with a saved map and preset.
- [ ] Run retail Escort as both teams and join after a checkpoint. Check assemble reselection, setup possession and headings, live L-menu team changes, cart pitch on slopes, waypoints, gate movement, audio, and the result presentation.
- [ ] Run the automatic arrival and dwell Playtest for King's Row and Dorado, then check those transitions in the original client. Connect the automatic branch's route selector, completion and presentation to the authored graph.
- [ ] Verify checkpoint broadcasts, addressed activation, and withdrawal in the prepared route tracking receivers. Connect the location-based voice path, its downstream effects, and the initial route publication. Verify effects, gate collision, and animation in the original client.
- [ ] Run the Hybrid unlock and first automatic segment overtime Playtests. Verify the full fuse during both waits, waypoint release and late-viewer state in the original King's Row client. Connect the native mode's overtime graph to the objective inputs.
- [ ] Run a retail custom Assault round as both teams. Check the locked A waypoint during setup, segment animation and sound, the A/B transition, room doors and boundaries, overtime audio, and the result camera.
- [ ] Run a retail custom Control match as both teams. Check spawn rooms, the two opening clocks, overtime, the current point before and after submap rotation, late entry, native HUD owner progress and goal, both teams' wins and percentages, music, and result presentation.
- [ ] Verify the overtime banner, fuse, and music for both teams and a late viewer in the timed modes and Control. Check a last-second touch, the burning fuse, renewed contact, and the exit on objective completion or expiry.
- [ ] Check centre and edge riders on the Dorado cart in the original client during starts, slopes and rollback. Prepared-room results are recorded in [STATE.md](STATE.md#moving-platform-support).
- [ ] In retail Dorado, keep an attacker by the cart while a defender leaves, returns within one second, and leaves again. Check postponed movement and the cart state for a viewer joining during the wait.
- [ ] Run the unattended cart Playtest. Check the wait, rollback, attacker return, and rollback floor in retail Dorado and King's Row. Verify the authored animation feedback before wiring the reverse presentation states.
- [ ] Run a retail custom Hybrid round on King's Row as both teams. Check the selected objective at A and after the handoff, the payload HUD, delayed unlock and late entry, checkpoint indicators after switching teams, and the result camera. Check the gate impact and debris on Eichenwalde and the shared capture volumes on the theme-park Hybrid map.
- [ ] Check the authored point A capture effect and announcer on both teams in retail Hybrid, including a viewer who joins after playback.
- [ ] Verify both team-specific battle-opening lines in retail Escort, Hybrid, and Assault. Join after battle starts and check that the opening line stays silent.
- [ ] Verify the delayed battle-opening actor voice on both teams in the retail client and check its recipient scope against client evidence.
- [ ] Verify authored point completion credit in the prepared Hybrid and Assault rooms, including distinct participants at Assault points A and B. Verify the capture credit display with the original client.
- [ ] Verify delayed point guidance on both teams in prepared King's Row and Hanamura rooms, then check the original client at point A, point B, and on late join.
- [ ] Check the spawn-room restriction signs after the first payload checkpoint on both Eichenwalde variants in the original client. Include a team switch and a late defender.
- [ ] Check the locked cart before A on King's Row and the unlock clip at the handoff timer boundary. Join during the animation and check the remaining playback.
- [ ] Check payload healing for nearby attackers and opposing players on the original client, including the cart's healing presentation.
- [ ] Check the placed cart effects at the unlock timer boundary on both King's Row variants and at Escort battle start on Dorado and Gibraltar. Join after the effect starts and check the current presentation.
- [ ] Check the placed cart progress presentation below and above 90% of the full route on both King's Row and Hollywood variants, Dorado, and Havana, including late join and rollback.
- [ ] In retail Dorado Escort and King's Row Hybrid, hear the cart activation line once for each team at battle start or handoff. Join after activation and check that the earlier line stays silent.
- [ ] Run the prepared cart checkpoint feedback replay, then check the effect and announcer timing in retail Escort and Hybrid on both teams and after a late join.
- [ ] In retail Dorado Escort and King's Row Hybrid, verify near-goal music on entry and withdrawal on exit. Re-enter and verify the four-second announcer wait and late joins. Bind the shortened competitive goal through the authored cart preparation path.
- [ ] Verify the final 30-second music in retail Escort, Hybrid at point A, and Assault. Check expiry, a late join, and the mix with near-goal music in Escort.
- [ ] Check the signs in Eichenwalde's last attacker spawn from each side, and the intro theme across H close and reopen in Practice Range and a custom match.
- [ ] In Paris Assault, break the riverside fence, walk through the gap in both directions, and join with a second the client after the break. Check the fracture and collision on both clients. In Hanamura, compare weapon hits and breakage on the arcade cabinets.
- [ ] Compare ray-query and movement behavior at the ray-only breakable in retail Kanezaka Deathmatch once the expanded runtime coverage passes Playtest.

### 1. Practice Range & Stock Soldier: 76
- [ ] Verify stock weapon attachment, ammo HUD, Sprint, Helix Rockets, and Biotic Field in live client the client.
- [ ] Verify projectile impact and retirement, ground-shot self-launch, and quick-melee knockback in the original client. The prepared server baseline is recorded in [STATE.md](STATE.md#practice-range-playtest-follow-up).
- [ ] Confirm several consecutive training bot kills and respawns keep the client in the room. Compare head, torso and lateral shots against the standing combat calibration.
- [ ] Verify upstairs patrol route geometry matches contact solver bounds and hitscan wall queries (use `--features inspector` to diagnose).
- [ ] Verify hostile character blocking without rubber-banding and allied pass-through with separation. Check the downed interval and the first frame of the authored bot respawn animation separately for movement and weapon contact.
- [ ] Compare allied and hostile bot firing animation, projectile interception, and the walk-back animation after displacement. Check weapon occlusion through a recorded railing gap against a shot into the adjacent solid bar.
- [ ] Compare initial placement and breakage in the original client's Practice Range. Reproduce the missing green bottles at their starting positions, and check whether the reported computer screens register weapon hits and play their authored break effects.
- [ ] Compare effective weapon damage across authored falloff thresholds. Cassidy's alternate fire already has a [room settlement regression](../fixtures/behavior/cassidy-fan-falloff-v1.json) with a 200 HP target and six controlled torso contacts.
- [ ] Verify directional hit reactions and human and nonhuman impact effects from authored body data. Verify the communication wheel, emotes and voice lines, and spawn voice cues in the original client.
- [ ] Compare the Practice Range multikill expiry and elimination eligibility against the authored graph. Verify emplaced-weapon elimination audio once the original Torbjörn turret is usable.
- [ ] Verify in the client that selectable targets show damage and knockback, regain their overhead health bar after respawn and can be selected again without leaving a duplicate.
- [ ] Resolve bot overhead health bars (#7), kill feed localized names (#8), headshot SFX (#9), and Practice Range boundary death (#13).

### 2. Junkenstein's Revenge (Normal Cassidy, Card `0x3C`)

- [ ] **Custom room start:** Verify ordinary and Endless presets, saved difficulty,
  and both defenders' countdown and return to the custom room on client.

*Headless offline replays already pass Natural Deadeye Victory, Early/Late Defeat, Team Score, Boss Speech, Combat Roll, Flashbang E-input, and all 15 Boss damage/retirement cases. All items below require live the client acceptance before checking off:*

- [ ] **Castle gate & recap HUD:** Gate mesh states (intact, 3 damaged poses, destroyed) match health visually; post-match recap displays non-zero elapsed seconds alongside Victory/Defeat heading.
- [ ] **Cassidy abilities & score:** Live primary/Fan damage, `0B8B` ultimate charge HUD, Combat Roll camera/refill, Flashbang throw & stun reaction animation, Deadeye locks & fire, and HUD team score.
- [ ] **Enemy AI & intros:** Zomnic walking speed/door attacks, Zombardier target acquisition & projectile visuals, Witch heal-vs-pistol target switching, and once-only Boss intro cameras/pursuit/voicelines across all 5 Bosses.
- [ ] **NPC Hero Gallery:** Verify visual selection, model framing, and idle animation on client for the 23 NPC Hero Gallery entries.

---

## System Checklist

- [x] **StateScript actor startup (32/32 retail heroes)**. All 32/32 retail heroes compile, start, and step through primary/secondary/ability1/ability2/ult/melee/reload cleanly in `prepared_all_32_heroes_compile_start_and_step_cleanly` with zero hero/graph hardcoding (`StateKind::GroundRay`, `ground_wave.rs`, generic `body_ruleset.rs` and `eye_height`). Original-client ability acceptance across all 32 heroes remains open.
- [x] **Track B primitives, PvP mode contracts & PvE consolidation.** Five zero-hardcoding room primitives (`rust/crates/sim/src/room_primitives.rs`), four PvP mode contracts (`rust/crates/sim/src/pvp_mode/`), breakable prop geometry (`STU_E62A2EFC`), and consolidated `rust/crates/sim/src/pve_encounter/` module are in place and verified.
- [x] **Three-Layer Modding (`orpheus-workshop` + `orpheus-lua-mod` ABI v3) & Unified `orpheus` CLI.** Native Layer 2 Workshop engine (rules, variables, Arrays, HUD Text, Chase Variable Over Time / At Rate), stacked Layer 3 sandboxed Lua 5.4 Super-Mods (ABI v3 with bilingual EN/ZH skin name lookup, golden weapons, one-key ultimate, atomic `reload`), and single unified `orpheus` CLI (`play`/`serve`/`host`/`join`/`proton`/`doctor`/`check-runtime`/`script-query`/`test-affected`).
- [ ] **Phase 3A rays and facing.** The [static ray expression](STATESCRIPT_DEVELOPMENT.md#read-the-nearest-static-ray-hit) queries the room's geometry. The [actor ray expression](STATESCRIPT_DEVELOPMENT.md#find-the-first-actor-along-a-ray) uses frozen room capsules and static occlusion. [Facing claims](STATESCRIPT_DEVELOPMENT.md#control-a-bodys-facing-for-a-state) apply a direction for the lifetime of an authored state. The observation state routes each successful ray sample into authored graph logic, even when multiple observations share an output. A graph can also declare instance values for owner snapshots and clear a derived target indicator when sampling is unavailable. [Held input declarations](STATESCRIPT_DEVELOPMENT.md#start-and-stop-states-with-held-input) register automatically, own their branch state lifetimes, and honor release and death admission. [Inspector ray samples](STATESCRIPT_DEVELOPMENT.md#inspect-statescript-ray-samples) show the source site, sampled frame, and ray outcome. Original ability mappings and client zoom acceptance remain open.
- [ ] **Research & Replay:** Generate deterministic replays covering random seeds, loss schedules, and multi-client sessions.
- [ ] **Additional character bodies.** A fresh client pack and prepared tests passed for acknowledged Practice Range possession and tutorial ray contacts. Check movement and hit feedback in the original client.
- [ ] **Subtitle settings.** The fresh client runtime and encrypted login checks passed. Confirm the four-option selector and a saved subtitle preference in the original client's sound settings.
- [ ] **Spawn-room healing and hero selection.** Prepared client rooms exercise authored membership in Practice Range, Control, Assault, Hybrid and Escort, including health, picker retries, Control submap rotation and late entry. Check treatment and picker feedback in the original client.
- [ ] Verify the standard timed-mode live score through the authored publisher in prepared Escort, Hybrid, and Assault rooms. Check both teams, objective transitions, reliable retry, and late joins. Check the original-client HUD separately.
- [ ] Verify the standard timed objective HUD goal before battle, during progress, after a point switch or cart handoff, and on late join. Check the original-client HUD separately.
- [ ] **Control respawn candidates.** Verify the authored mode publication on entry, submap rotation, reliable retry and late join. Connect the directed selector reply to the controller and verify body replacement in a separate slice.
- [ ] **Timed respawn selection.** The candidate room now consumes the authored directed reply at the existing ordinary-death deadline. Verify the prepared body replacement path, then connect authored body timing and controller receipt, including nonzero transitions. Original-client acceptance is pending.
- [ ] **Control round number.** Verify the authored wait boundary, reliable retry, final round, and late join in a prepared match. Check round presentation in the original client.
- [ ] **Control stage HUD.** Verify registered submap names, labels and lock display through opening, rotation and the final round in a prepared match. Check both teams and a late spectator in the original client.
- [ ] **Control point ownership.** Verify the scoped point activation, both ownership changes, withdrawal at results, reliable retry, and late join in prepared rooms. Check owner HUD and capture effects in the original client.
- [ ] **Control phase HUD.** Verify the authored instance and shared phase values, mode publisher, and receiver flags through acknowledged frames from waiting to results. Check the locked point, retry and spectator entry, then confirm the phase HUD in the original client.
- [ ] **Control body phase.** Verify activation and withdrawal on live bodies of both teams, the baseline for a new body during battle, and the corresponding mode stream.
- [ ] **Control round-ended registration.** Verify the ordinary and final result sources on both teams and newly spawned bodies, withdrawal during the next setup, reliable retry and spectator entry. Check the original client's round-result presentation separately.
- [ ] **Control scoreboard permission.** Verify the authored publisher transitions and withdrawal in prepared Playtest, then check Tab behavior for playing teams and late observers in the original client.
- [ ] **Timed body phase.** Verify the three phase providers, the preparation section guard, withdrawal, and the reliable mode stream in prepared Escort, Hybrid, and Assault rooms. Confirm the original client's body presentation separately.
- [ ] **Timed final body registration.** Prepared Playtest passed for both teams and bodies created during results, the reliable delta and retry, and the late-join full frame. Check the original client's result presentation.
- [ ] **Ordinary health-pack StateScript.** Placement identity, coordinates and startup bindings are derived together. The candidate mounts the authored pickup receiver through `RoomScriptWorld` and uses its VM snapshots for reliable placement deltas. Verify contact, health, cooldown, loss and late join in prepared rooms, then check effects in the original client.
- [ ] **Placed map voice.** Fresh client derivation and the Paris speaker create passed. Verify the scoped assembly publisher, proximity, authored voice timing, and reliable delivery in a normal Paris Assault room. Check playback and presentation in the original client.
- [ ] **Payload checkpoint baselines.** Validate fresh client objective bindings, first-frame bytes, retry and late join in prepared Escort and Hybrid rooms. Check checkpoint presentation in the original client.
- [ ] **Payload target tracking.** Prepared client replays passed target selection, eligibility, release timing, room activation and withdrawal, reliable retry, and late join. The normal room integrates the mounted player command with the placement and ruleset multipliers after the Hybrid unlock and automatic segment. Playtest passed range subscription, waypoint arrivals from both rail branches, waypoint dwell, and forward animation. The authored cart settlement animation and body credit delivery are queued for Playtest. Waypoint gate-tag delivery to the cart is queued for Playtest. The cart's gate provider and the receiving door graph, automatic segment selection, final result flow, and original-client cart presentation remain open.
- [ ] **Timed objective HUD.** Registration, current objective selection, cart HUD progress, and authored capture presenter placement bindings passed prepared Playtest in Escort, Hybrid, and Assault. Verify the authored point reset at room preparation, then connect the point activation and live progress producer. Check the original client through an objective switch and late join.
- [ ] **Timed capture outlines.** Prepared Assault and Hybrid setups passed the placed outline VM lock, acknowledged first frame, retry, and late-join checks. Connect the battle provider and completion effects and verify rendering in the original client.
- [ ] **Navigation & Collision ([#63](https://github.com/leafall903/ORPHEUS/issues/63)):** Shared map-agnostic static navigation queries (`walkable_ground`, `capsule_clearance`, `walk_edge`, `find_path`, `valid_spawns`, `snap_spawn_points` in `orpheus_collision::navigation`) landed and were verified across Practice Range (`0688`), King's Row (`00D4`), Temple of Anubis (`005B`), Hanamura (`0165`), and Kanezaka (`0CD3`). Prepared Paris Assault covers movement and weapon queries against fixed server-spawned scenery. Original-client acceptance and wider player and NPC contact coverage remain open.
- [x] **ECS & Script Boundary ([#65](https://github.com/leafall903/ORPHEUS/issues/65), [#120](https://github.com/leafall903/ORPHEUS/pull/120)):** Player bodies, bots, projectiles, deployed mines, active status scripts, health packs, `RoomPet`, `RoomDeployable`, and Junkenstein gate/encounter state all live natively inside `RoomSimulation`'s single `bevy_ecs::World` backed by `RoomScriptWorld` (zero dual-track world hosts or actor-flavor enum wrappers), running on dedicated per-room OS threads (`orpheus-room-<id>`).
- [x] **Workspace Modularity & Automated Quality Gates ([#60](https://github.com/leafall903/ORPHEUS/issues/60), [#64](https://github.com/leafall903/ORPHEUS/issues/64)):** 18-crate acyclic workspace (including `orpheus-sim`, `orpheus-lobby`, `orpheus-inspector`, `orpheus-workshop`, `orpheus-lua-mod`, `orpheus-relay`, `orpheus-assets`), pure-Rust v3 client CASC auto-derivation (793 StateScript graphs, 272 entity definitions, `pve_voice_174.json`, `npc_combat_profiles_174.json`, `.003` `entity_mirror_components`), zero `*partN.rs` files, zero production `.unwrap()`, `#![forbid(unsafe_code)]` outside `launcher`/`relay`, and 13 automated guardrails in `rust/tests/code_quality_gates.rs`.
- [ ] **Phase 3B displacement and 3D movement.** The [authored displacement action](STATESCRIPT_DEVELOPMENT.md#schedule-collision-checked-displacement) schedules a bounded sweep through static geometry and eligible actor capsules for players and NPCs. A moved player pose opens an owner correction window. Regular player input and NPC steering in rooms with physical geometry share that actor contact path. Shared regression and original-client movement acceptance remain open.
- [ ] **Map boundary deaths.** [Authored lethal volumes and respawn settings](STATESCRIPT_DEVELOPMENT.md#declare-map-lethal-volumes) use the room's health and body replacement paths. Verified Practice Range regions, mode timing, and original-client acceptance remain open. [#13](https://github.com/leafall903/ORPHEUS/issues/13)

- [ ] **3D Inspector & Reliability ([#62](https://github.com/leafall903/ORPHEUS/issues/62), [#84](https://github.com/leafall903/ORPHEUS/issues/84), [#121](https://github.com/leafall903/ORPHEUS/issues/121)):** Bounded read-only raycast, contact-normal, AI route/spawn, and StateScript VM overlays ([#62](https://github.com/leafall903/ORPHEUS/issues/62)) and opt-in `--debug-control` local room pause/single-step controls ([#84](https://github.com/leafall903/ORPHEUS/issues/84)) landed in the `--features inspector` web viewer; the crash in [#121](https://github.com/leafall903/ORPHEUS/issues/121) passed the maintainer's original-client retest and is closed. Recycled body-ID notice protection ([#12](https://github.com/leafall903/ORPHEUS/issues/12)) and the Quick Melee owner StateScript fix ([#156](https://github.com/leafall903/ORPHEUS/pull/156)) are also in place.
