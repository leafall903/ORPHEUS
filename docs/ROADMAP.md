## S43 native weapon observers

Check native incoming shots, repeated sounds and owner responsiveness in a full 6v6 room. Client acceptance pending.

## S42 full ranked map pool

Check full matches on Paris and Horizon Lunar Colony, including side swaps. Client acceptance pending.

## S41 ranked opening sides

Check attack-first spawn, defender return, new match rotation and 6v6 rosters in the native client. Client acceptance pending.

## S40 ranked objective HUD

Verify timer, metres and side swap on both teams in an original 104319 client. Client acceptance pending.

# Restoration Roadmap (`rust`)

## S39 local deployment

Verify trap visual continuity, wall deflection and blinking light in the 104319 client.

## S38 local presentation

Check first-person device handling, flashing light, wall alignment and trap visibility in the original 104319 client.

## S37 local placement

Verify placement, delayed secondary, replacement and detonation on the 104319 client. Audio and model visibility require a live run.

## S36 client acceptance

Verify wall orientation, air detonation, trap visibility and movement lock, and expiry sound and visuals on the 104319 client.

## Local S29 possession return

Check steering, camera, remote detonation and possession return after destruction on 104319.

## Local S28 actor lifetimes

Verify caster death before shield expiry and manually steer and detonate a tire with owner and remote views on 104319.

## Local S27 competitive rotation

Verify competitive handoffs on Escort, Hybrid and Assault, including zero-time unlocks and same-side repeat attacks. Check Control remains independent.

## Local S26 Winston

Check Tesla Cannon, melee, Jump Pack and barrier movement in a live 104319 client before closing OW-001 through OW-004.

## Local S25 Winston

Check Tesla Cannon, melee, Jump Pack and barrier movement in a live 104319 client before closing OW-001 through OW-004.

## Local S24 Winston

Check Tesla Cannon, melee, Jump Pack and barrier movement in a live 104319 client before closing OW-001 through OW-004.

## Local S23 Winston

Check Tesla Cannon, melee, Jump Pack and barrier movement in a live 104319 client before closing OW-001 through OW-004.

## Local S22 ranked return

- Verify that the client returns home after commendations and shows the account result in chat. Native animated SR presentation remains unresolved.

## Local S21 overhead HUD

- Check overhead names and enemy health contrast on a local client.

## Local S20 native shell transition

- Verify shell visibility and the pilot exit on a live client, including re-entry and respawn.

## Local S19 bot navigation

- Check long runs around spawn exits and corners with 11 bots, including under combat load.

## Local S18 competitive post-match

- Verify team pose, highlight camera, replay effects and SR screen with a native client. Check observer retirement.

## Local S17 competitive handoff

- Check second map load and final rank screen on the 104319 client.

## Local S16 competitive results

- Verify team swap handoff, final intro and updated party rating in client. Add time bank replay rounds.

## Local S15 competitive assembly

- Verify teammate portraits, generated player frames, and control before spawn doors open. Recheck swapping during assembly.

## Local S14 competitive loading

- Verify competitive loading, both team panels, role icons and repeat entry. Check unranked loading separately.

## Local S13 competitive

- Verify native role requests, flex, multi-select and cancellation, open queue and the versus presentation on the original client.

## Local S12 competitive

- Verify native role requests, fallback choices and cancellation, open queue and the versus presentation on the original client.

## Local S11 AI

- Check weapon and ability response under full custom-room load. Compare action confirmation tails, stalled owner streams, movement gaps and bot survival after deaths.

## Local S10 AI

- Compare the longest consecutive omitted-movement sequence and owner correction delays against S9 in a custom match with 11 manually added bots. Check reliable traffic and skill effects after recovery.

## Local S9 AI

- Verify close-range world cadence under 11 native bots. Compare standard and proximity cadence on the same custom map and distinguish missed acknowledgements from motion omissions.

## Local AI S8

- Check spawn staging, repeated wall contact, difficulty and close-range stutter across custom maps. Compare acknowledged datagrams and simulation timings near a live player.

## Local OW-024 S7

- Verify impact, drag and release on selectable practice partners in the original client. Recheck held fire and partner replacement.

## Local AI516-ANA1

- Independently confirm model animation, effects and kill-feed rendering on the original client. Headless StateScript and wire checks remain separate from graphical acceptance.

## Local AI516-SLEEP1

- Compare original-client sleep poses for ordinary players, selected Practice Range heroes and alternate bodies. Keep original-client acceptance distinct from server state and wire verification.

## Local feedback follow-up

- Use an isolated original-client session when one is available to validate actual on-screen feedback/killfeed/audio, Practice Range hint/ribbon display and D.Va camera/audio.
- Confirm the goal/reset semantics and native mode integration before activating stock map sound cues. Do not infer original feedback from a neighboring effect or from synthetic props.

## Local event ACK follow-up

- If an isolated native client is available, verify kill UI and audio with a delayed packet and with the hard retirement fallback. The replay establishes reliable/world ordering only.
- Confirm original map prop event registrations and named feedback before extending map interactions.

## Local broad audit follow-up

- Manually verify the original client displays the death/kill HUD after delayed mode and reliable ACK across the bot retirement grace. Do not lengthen corpse retention without showing a live regression.
- Confirm real map wiring for reset/goal prop cue kinds before assigning effects. Do not change the paused RANGE4 hero target console.

## Local room event follow-up

- Preserve the released RANGE4 training console while independently testing the room health batch and pending combat notification paths.
- Validate original client elimination popups and audio in a manual session; separately identify stock map registrations and typed feedback for reset/goal prop cues before presenting them.

## Local AI516-RANGE4

Check the local H prompt on approach and its removal when leaving. Test one H tap, bottom bar only, confirm a new dummy, cancel and reopen, then return to spawn to verify ordinary H. Check Esc in the original client. A server send or delivery acknowledgement alone cannot confirm rendering.

## Local AI516-RANGE3

Verify on the original client that a single H shows only the training bar, that H again and Esc release input, and that confirming a new target sends 1213. Check that spawn-room H still selects the player.

## Local AI516-RANGE2

Manual acceptance pending. Approach the training target console, tap and release H, leave the picker open for several seconds, cancel, reopen and confirm a new target. Check that the owner keeps the same body, and verify normal H selection back at spawn.

## Local AI5.14 acceptance

Compare live-client throw prediction with room trajectories. Check companion entry, exit and retirement from both owner and observer views.

## Local Native Squad 5.0.0 follow-up

Check in-client targeting, duplicate and return transitions, ultimate durations, remote visibility of caster-local target tags, elimination chat, and pack visuals. Compare the local scene overlay with remaining vehicle and building reports. Verify login with VPN on and off separately from loopback diagnostics.

## Local Native Squad follow-up

Validate the native controller path with real clients, review multi-stage and targeted ultimates, alternate weapons, mech transitions and named armour pools. Test longer matches and scripted rounds. Continue preserving strict engine table lookup outside opted-in local seats.

Target build: **Overwatch 1 retail 1.74.0.0.104319**.
- For Rust verification & Python parity status, see [STATE.md](STATE.md).
- For workspace architecture, crate boundaries, and `#60`–`#65` tracking, see [NATIVE_SERVER_ARCHITECTURE.md](NATIVE_SERVER_ARCHITECTURE.md).
- For active tasks, see [GitHub Issues](https://github.com/leafall903/ORPHEUS/issues).

---

## Project Milestones

| Milestone | Exit Criteria | Current `rust` Status |
| --- | --- | --- |
| **M0 · Research & Replay** | Pinned build provenance, extractors, deterministic encrypted protocol replay | Pinned to 104319; synthetic fixture CI & runtime pack validation live. |
| **M1 · Body & Weapon Init** | Soldier: 76 spawns cleanly, keeps model/weapon/ammo HUD for 60s across 10x switch & rejoin | Authored Soldier startup & encrypted loopback pass; live client 60s retest open. |
| **M2 · Rifle & Prediction** | Sustained firing, reload, and Sprint agree with client under loss | Authored rifle, reload & Sprint VM timelines pass offline; live client prediction open. |
| **M3 · Single-Player Combat** | Training bots take damage, die, respawn cleanly with visible health/kill-feed/SFX | Bot combat, respawn & nameplate wire delivery pass offline; client UI/audio open. |
| **M4 · Two-Client Combat** | Two clients agree on movement, LOS, damage & respawn under loss | Distinct local accounts can log in to one native lobby in loopback checks. Multi-room fault isolation and the two-room worker timing benchmark are live. A two-client retail match is open. |
| **M5 · Modes & Heroes** | Full match rules & declared abilities across supported heroes | Practice Range & Normal Junkenstein offline replays pass. The native lobby supports two clients browsing, joining, changing teams, and starting one custom match. Retail custom-room acceptance remains open. Generic player MoveTo finishes or aborts through authored plugs in synthetic coverage; the isolated Widowmaker hook press runs the authored trace→movement chain on real data under the reference production policy (now the Rust default), with the near-hit explosion branch and the out-of-range miss pinned on real data; the full kit passes a sixty-frame press window with zero reports under that policy (strict keeps eight support-graph reports with this upstream); on the authored clock the kit admits the press and runs the pull to the terminal; the phase-2 timer runs the authored stop action and retires the line in owner and observer projections. The full kit casts again after cooldown expiry, and a ground jump does not reset the armed cooldown. Bone-relative miss retract and live acceptance remain open. Full ability replay is open. |
| **M6 · Reliability & Cutover** | Measured p95/p99 tick latency, clean deployment, Rust matches/exceeds Python | `orpheus-wire`/`collision`/`runtime` extracted; MSRV `1.85` & Linux CI green. |

---

## Original-Client Acceptance Gates

- [ ] Create a custom room from the Game Browser and verify the King's Row preview and host slot. Leave and create another room.
- [ ] Use both retail clients to create public rooms, join in both directions, move into an occupied team with a free seat, and load the same match. Check a live team change and return or restart from the L menu.
- [ ] On King's Row, trade nonlethal hits between the two retail clients. Check that movement, aim, firing, reload and abilities stay responsive after the first hit in both directions.
- [ ] In the original 104319 client, rename the room and both teams, move the host between teams and spectators, and save a different preset and a change within that preset. Verify the room preview and available slots.
- [ ] Start the default King's Row Hybrid room in the original client, confirm hero selection and spawn, then repeat with a saved map and preset.
- [ ] Run retail Escort as both teams and join after a checkpoint. Check assemble reselection, setup possession and headings, live L-menu team changes, cart pitch on slopes, waypoints, gate movement, audio, and the result presentation.
- [ ] Run a retail custom Assault round as both teams. Check the locked A waypoint during setup, segment animation and sound, the A/B transition, room doors and boundaries, overtime audio, and the result camera.
- [ ] Run a retail custom Control match as both teams. Check spawn rooms, the two opening clocks, overtime, round rollover, late entry, and native HUD, music, and result presentation.
- [ ] Verify the overtime banner, fuse, and music for both teams and a late viewer in the timed modes and Control. Check a last-second touch, the burning fuse, renewed contact, and the exit on objective completion or expiry.
- [ ] Run a retail custom Hybrid round on King's Row as both teams. Check the A-to-payload HUD handoff, delayed unlock and late entry, checkpoint indicators after switching teams, and the result camera. Check the gate impact and debris on Eichenwalde and the shared capture volumes on Blizzard World.
- [ ] Check the locked cart before A on King's Row, the signs in Eichenwalde's last attacker spawn from each side, and the intro theme across H close and reopen in Practice Range and a custom match.

### 1. Practice Range & Stock Soldier: 76
- [ ] Verify stock weapon attachment, ammo HUD, Sprint, Helix Rockets, and Biotic Field in live client `104319`.
- [ ] Verify projectile impact and retirement, ground-shot self-launch, and quick-melee knockback in the original client. The prepared server baseline is recorded in [STATE.md](STATE.md#practice-range-playtest-follow-up).
- [ ] Confirm several consecutive training bot kills and respawns keep the client in the room. Compare head, torso and lateral shots against the standing combat calibration.
- [ ] Verify upstairs patrol route geometry matches contact solver bounds and hitscan wall queries (use `--features inspector` to diagnose).
- [ ] Verify hostile character blocking without rubber-banding and allied pass-through with separation. Check the downed interval and the first frame of the authored bot respawn animation separately for movement and weapon contact.
- [ ] Compare allied and hostile bot firing animation, projectile interception, and the walk-back animation after displacement. Check weapon occlusion through a recorded railing gap against a shot into the adjacent solid bar.
- [ ] Compare initial placement and breakage in the original client's Practice Range. Reproduce the missing green bottles at their starting positions, and check whether the reported computer screens register weapon hits and play their authored break effects.
- [ ] Compare effective weapon damage across authored falloff thresholds. Cassidy's alternate fire already has a [room settlement regression](../fixtures/behavior/cassidy-fan-falloff-v1.json) with a 200 HP target and six controlled torso contacts.
- [ ] Verify directional hit reactions and human and nonhuman impact effects from authored body data. Verify the communication wheel, emotes and voice lines, and spawn voice cues in the original client.
- [ ] Compare the Practice Range multikill expiry and elimination eligibility against the authored graph. Verify emplaced-weapon elimination audio once the original Torbjörn turret is usable.
- [ ] Resolve bot overhead health bars (#7), kill feed localized names (#8), headshot SFX (#9), and Practice Range boundary death (#13).

### 2. Junkenstein's Revenge (Normal Cassidy, Card `0x3C`)

*Headless offline replays already pass Natural Deadeye Victory, Early/Late Defeat, Team Score, Boss Speech, Combat Roll, Flashbang E-input, and all 15 Boss damage/retirement cases. All items below require live 104319 client acceptance before checking off:*

- [ ] **Castle gate & recap HUD:** Gate mesh states (intact, 3 damaged poses, destroyed) match health visually; post-match recap displays non-zero elapsed seconds alongside Victory/Defeat heading.
- [ ] **Cassidy abilities & score:** Live primary/Fan damage, `0B8B` ultimate charge HUD, Combat Roll camera/refill, Flashbang throw & stun reaction animation, Deadeye locks & fire, and HUD team score.
- [ ] **Enemy AI & intros:** Zomnic walking speed/door attacks, Zombardier target acquisition & projectile visuals, Witch heal-vs-pistol target switching, and once-only Boss intro cameras/pursuit/voicelines across all 5 Bosses.
- [ ] **NPC Hero Gallery:** Verify visual selection, model framing, and idle animation on client for the 23 NPC Hero Gallery entries.

---

## System Checklist

- [x] **StateScript actor startup (32/32 retail heroes)**. All 32/32 retail heroes compile, start, and step through primary/secondary/ability1/ability2/ult/melee/reload cleanly in `prepared_all_32_heroes_compile_start_and_step_cleanly` with zero hero/graph hardcoding (`StateKind::GroundRay`, `ground_wave.rs`, generic `body_ruleset.rs` and `eye_height`). Original-client ability acceptance across all 32 heroes remains open.
- [x] **Track B primitives, PvP mode contracts & PvE consolidation.** Five zero-hardcoding room primitives (`rust/crates/sim/src/room_primitives.rs`), four PvP mode contracts (`rust/crates/sim/src/pvp_mode/`), breakable prop geometry (`STU_E62A2EFC`), and consolidated `rust/crates/sim/src/pve_encounter/` module are in place and verified.
- [x] **Three-Layer Modding (`orpheus-workshop` + `orpheus-lua-mod` ABI v3) & Unified `orpheus` CLI.** Native Layer 2 OW1 Workshop engine (rules, variables, Arrays, HUD Text, Chase Variable Over Time / At Rate), stacked Layer 3 sandboxed Lua 5.4 Super-Mods (ABI v3 with bilingual EN/ZH skin name lookup, golden weapons, one-key ultimate, atomic `reload`), and single unified `orpheus` CLI (`play`/`serve`/`host`/`join`/`proton`/`doctor`/`check-runtime`/`script-query`/`test-affected`).
- [ ] **Phase 3A rays and facing.** The [static ray expression](STATESCRIPT_DEVELOPMENT.md#read-the-nearest-static-ray-hit) queries the room's geometry. The [actor ray expression](STATESCRIPT_DEVELOPMENT.md#find-the-first-actor-along-a-ray) uses frozen room capsules and static occlusion. [Facing claims](STATESCRIPT_DEVELOPMENT.md#control-a-bodys-facing-for-a-state) apply a direction for the lifetime of an authored state. The observation state routes each successful ray sample into authored graph logic, even when multiple observations share an output. A graph can also declare instance values for owner snapshots and clear a derived target indicator when sampling is unavailable. [Held input declarations](STATESCRIPT_DEVELOPMENT.md#start-and-stop-states-with-held-input) register automatically, own their branch state lifetimes, and honor release and death admission. [Inspector ray samples](STATESCRIPT_DEVELOPMENT.md#inspect-statescript-ray-samples) show the source site, sampled frame, and ray outcome. Original ability mappings and client zoom acceptance remain open.
- [ ] **Research & Replay:** Generate deterministic replays covering random seeds, loss schedules, and multi-client sessions.
- [ ] **Navigation & Collision ([#63](https://github.com/leafall903/ORPHEUS/issues/63)):** Shared map-agnostic static navigation queries (`walkable_ground`, `capsule_clearance`, `walk_edge`, `find_path`, `valid_spawns`, `snap_spawn_points` in `orpheus_collision::navigation`) landed and were verified across Practice Range (`0688`), King's Row (`00D4`), Temple of Anubis (`005B`), Hanamura (`0165`), and Kanezaka (`0CD3`). Shared player and NPC contact behavior still requires prepared and original-client verification.
- [x] **ECS & Script Boundary ([#65](https://github.com/leafall903/ORPHEUS/issues/65), [#120](https://github.com/leafall903/ORPHEUS/pull/120)):** Player bodies, bots, projectiles, deployed mines, active status scripts, health packs, `RoomPet`, `RoomDeployable`, and Junkenstein gate/encounter state all live natively inside `RoomSimulation`'s single `bevy_ecs::World` backed by `RoomScriptWorld` (zero dual-track world hosts or actor-flavor enum wrappers), running on dedicated per-room OS threads (`orpheus-room-<id>`).
- [x] **Workspace Modularity & Automated Quality Gates ([#60](https://github.com/leafall903/ORPHEUS/issues/60), [#64](https://github.com/leafall903/ORPHEUS/issues/64)):** 18-crate acyclic workspace (including `orpheus-sim`, `orpheus-lobby`, `orpheus-inspector`, `orpheus-workshop`, `orpheus-lua-mod`, `orpheus-relay`, `orpheus-assets`), pure-Rust v3 104319 CASC auto-derivation (793 StateScript graphs, 272 entity definitions, `pve_voice_174.json`, `npc_combat_profiles_174.json`, `.003` `entity_mirror_components`), zero `*partN.rs` files, zero production `.unwrap()`, `#![forbid(unsafe_code)]` outside `launcher`/`relay`, and 13 automated guardrails in `rust/tests/code_quality_gates.rs`.
- [ ] **Phase 3B displacement and 3D movement.** The [authored displacement action](STATESCRIPT_DEVELOPMENT.md#schedule-collision-checked-displacement) schedules a bounded sweep through static geometry and eligible actor capsules for players and NPCs. A moved player pose opens an owner correction window. Regular player input and NPC steering in rooms with physical geometry share that actor contact path. Shared regression and original-client movement acceptance remain open.
- [ ] **Map boundary deaths.** [Authored lethal volumes and respawn settings](STATESCRIPT_DEVELOPMENT.md#declare-map-lethal-volumes) use the room's health and body replacement paths. Verified Practice Range regions, mode timing, and original-client acceptance remain open. [#13](https://github.com/leafall903/ORPHEUS/issues/13)

- [ ] **3D Inspector & Reliability ([#62](https://github.com/leafall903/ORPHEUS/issues/62), [#84](https://github.com/leafall903/ORPHEUS/issues/84), [#121](https://github.com/leafall903/ORPHEUS/issues/121)):** Bounded read-only raycast, contact-normal, AI route/spawn, and StateScript VM overlays ([#62](https://github.com/leafall903/ORPHEUS/issues/62)) and opt-in `--debug-control` local room pause/single-step controls ([#84](https://github.com/leafall903/ORPHEUS/issues/84)) landed in the `--features inspector` web viewer; the crash in [#121](https://github.com/leafall903/ORPHEUS/issues/121) passed the maintainer's original-client retest and is closed. Recycled body-ID notice protection ([#12](https://github.com/leafall903/ORPHEUS/issues/12)) and the Quick Melee owner StateScript fix ([#156](https://github.com/leafall903/ORPHEUS/pull/156)) are also in place.


## PELLET1

Compare close-range client impact visuals against authoritative actor endpoints and independent off-axis pellets.


## CONTACT1

Validate local client rendering for short-range side hits, including cases with a wall immediately behind the target.


## CONTACT2

Verify the client renders side hits and the attached volley, including first-person sound, under local latency. Audit long-lived body lease renewal before the shorter wide-pattern windows expire.
