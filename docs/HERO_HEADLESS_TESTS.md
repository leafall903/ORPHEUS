# Hero regressions in the headless Rust simulation

These 86 simulation tests exercise shared server behavior for ten heroes. The reference
server revision is `fe9a953c`.
The [H32 catalog](../fixtures/conformance/v2/cases/heroes_32_slots_v2.json)
provides the ability names and the checklist of 41 slots for these heroes.
Nine additional offline checks validate the live suite and its evidence rules.
The table counts simulation tests only. H32 case execution,
retail parity and original-client acceptance remain separate checks.

## Practice Range casts

Seven additional [prepared Runtime tests](../rust/src/game_service/tests/same_schedule/casts.rs)
exercise the issues reported in [#249](https://github.com/leafall903/ORPHEUS/issues/249).
They join one player over UDP, remove the scripted bots, send timed inputs and
acknowledge the resulting owner packets. Run them with a prepared runtime
runtime selected in `ORPHEUS_RUNTIME_DIR`.

```sh
cargo test --locked --release -p orpheus --lib same_schedule::casts -- --ignored --test-threads=2
```

| Input | Required observation |
| --- | --- |
| Ashe E | One leased projectile, no extra launch, a stable resting point above the floor and eventual retirement |
| Mei Q with full charge | One leased projectile through deployment and retirement, no extra launch |
| Symmetra Shift | A single launched turret remains anchored after terrain contact |
| Symmetra E, confirm, interact twice | Two simultaneous pads and a round trip between them |
| Reaper E, confirm | The body reaches the marker and stays there after marker removal |
| Mei E, confirm | Five distinct columns survive until the five-second expiry and leave the wire |
| Winston E, retry, reset cooldown and recast | Cooldown rejects the early retry. The replacement retires the first dome before both can coexist |

Each trace checks the caster's script diagnostics on every tick. These tests
do not establish that every deployable script runs without diagnostics. They
also leave turret attacks, damage to other players, visual effects, sounds and
client stability to separate tests and live acceptance.

## Test boundaries

The [room harness](../rust/crates/sim/src/game_combat/tests/hero_rooms.rs) uses
a shared test body, bots and a small collision scene. Its
[script builders](../rust/crates/sim/src/game_combat/tests/hero_rooms/scripts.rs)
supply synthetic StateScript inputs to the body VM. The tests run the relevant
movement, spatial query, projectile, status or health code in the simulation.
Some tests start with a resolved hit, a confirmed destination, an attached
effect, a charge value or a spawned entity. They establish behavior downstream
of that input. The test actor's hero identifier is a placeholder.

Damage, durations, graph references and geometry in synthetic inputs are test
parameters. For example, the firing delay in the companion test checks the
server's current scheduling. Its value still needs comparison with build
runtime pack. The [behavior contracts](BEHAVIOR_CONTRACTS.md) link the inputs.

## Coverage and follow-up

| Hero | Tests | Headless checks | Still needs prepared content or a client |
| --- | ---: | --- | --- |
| [Reaper](../rust/crates/sim/src/game_combat/tests/hero_rooms/reaper.rs) | 11 | One volley of 20 distinct pellets and per-pellet contacts through a friendly body, healing from settled damage, meter scaling and inhibition, Wraith cleanse and cancellation, blocked and repeated Shadow Steps, Blossom range, sight and abort | Target selection, real cooldowns, arrival pose and ultimate presentation |
| [Winston](../rust/crates/sim/src/game_combat/tests/hero_rooms/winston.rs) | 6 | Tesla cone selection across movement and death, Jump Pack press, gravity, repeat landings and strafe recovery, projector depletion and recast, Primal swing damage and next-frame knockback with and without control immunity | Landing hit, dome geometry and Primal form transitions |
| [Ashe](../rust/crates/sim/src/game_combat/tests/hero_rooms/ashe.rs) | 11 | Scoped and hip-fire falloff, recoil, nearest contact among bodies, landed and airborne fuses, burn and immunity, companion health, charge, firing delay, obstruction, reacquisition and owner retirement | Real deploy trajectory, navigation, objective contest and animations |
| [Bastion](../rust/crates/sim/src/game_combat/tests/hero_rooms/bastion.rs) | 6 | Two firing cadences, facing-dependent critical area, resistance across consecutive form changes and body replacement, repair cap, anti-heal and cancellation, shell contact and splash | Mode entry timing, resource costs and replicated stance |
| [Mei](../rust/crates/sim/src/game_combat/tests/hero_rooms/mei.rs) | 8 | Chill stacking, decay, isolated cleanse and refreeze, threshold from projectile contacts, icicle impact, Cryo healing and immunity, wall columns blocking both teams, gaps and moving ultimate targets | Placement on retail terrain, lifting, real freeze timing and visuals |
| [Pharah](../rust/crates/sim/src/game_combat/tests/hero_rooms/pharah.rs) | 7 | Rocket contact, team barriers, self-splash, dodging and retirement in flight, non-damaging concussion, launch and capped hover, finite and interrupted projectile sequences | Fuel consumption, authored Barrage timing and cancellation conditions |
| [Symmetra](../rust/crates/sim/src/game_combat/tests/hero_rooms/symmetra.rs) | 9 | Beam reacquisition, orb contact and splash, sentry visibility and independent retirement, protection from owner detonation, pad range, interaction and owner isolation, wall exclusion and two-sided barrier damage | Real pad definitions and placement, turret deployment, beam progression and barrier dimensions |
| [Ana](../rust/crates/sim/src/game_combat/tests/hero_rooms/ana.rs) | 13 | Ray and projectile darts, overlap with burns, per-healer credit, paired feedback at the health cap, immunity and cleanse, wake on damage with independent stun, grenade team routing and refresh, Nano modifiers and expiry | Scope transitions, exact status timings and recipient feedback |
| [Zenyatta](../rust/crates/sim/src/game_combat/tests/hero_rooms/zenyatta.rs) | 6 | Single orb and five-shot release, Harmony and anti-heal, Discord refresh, detach and body replacement, moving Transcendence recipients and caster immunity | Charge levels, orb visibility grace period and target indicators |
| [Baptiste](../rust/crates/sim/src/game_combat/tests/hero_rooms/baptiste.rs) | 9 | Three-round burst, healing splash and feedback, regeneration, boot impulse, field floor at exit, reentry, replacement, expiry and boundary death, Matrix crossings for damage, healing and projectiles | Charge acquisition, lamp deployment, Matrix placement and feedback |

Reaper's total includes [pellet emission](../rust/crates/sim/src/script_player/tests/ultimates_and_forms.rs),
[damage listeners](../rust/crates/sim/src/script_player/tests/passive_damage.rs)
and [owner movement](../rust/crates/sim/src/game_replication/tests/owner_teleport.rs).
Symmetra's total includes [sentry and barrier tests](../rust/crates/sim/src/game_combat/deployables/tests/symmetra.rs).

## Reproduction cases for shared systems

- **Competing explosives.** Shoot through two airborne fuses inserted farthest first.
  The synthetic ray enters the near capsule at 3.45 m and the far one at 7.45 m.
  Each shot retires one wire. Put a landed fuse in front of both and the two
  flights must survive that shot.
- **Sentry ownership.** Remove the middle of three same-owner sentries. Only its
  retirement reaches observers. Retiring the owner clears the two survivors.
  Sentries spawned on impact must neither link as pads nor detonate on owner fire.
- **Overlapping effects.** Hit a target with a periodic dart and a teammate's burn
  in either order. Each damage stream follows its own timer. Cleanse removes
  hostile effects and preserves allied healing. When two healers each provide
  40 HP to a target at 5 HP, the first still receives exactly 40 HP of feedback
  and the target finishes at 85 HP.
- **Body replacement.** Reuse the wire with a higher generation while an effect
  is active. Check the replacement for inherited resistance, healing, increased
  damage, minimum health or a previous body’s projectile.

## Reproduce from the workspace root

Run the focused tests without a game install.

```sh
cargo test --locked -p orpheus-sim --lib -- \
  hero_rooms:: deployables::tests::symmetra:: owner_teleport:: \
  passive_damage:: reaper_primary_projects_twenty
```

Run the nine offline checks for the [live suite](../rust/tests/conformance/suites/hero_rounds.rs).
They compare the input schedule with H32, exercise the existing wire encoder
and decoder and reject missing or contradictory evidence.

```sh
cargo test --locked --test conformance -- suite_hero_rounds::
```

Run the full default checks and the minimum supported compiler check.

```sh
cargo fmt --all -- --check
cargo test --locked --test code_quality_gates
cargo test --locked --workspace --all-targets --no-fail-fast
cargo test --locked --workspace --doc
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo +1.85.0 check --locked --workspace --all-targets --features inspector,lua-mods
```

The [public checks](../.github/workflows/public-checks.yml) also exercise
Inspector, Lua mods and Lua debug separately. Preserve the existing runtime,
CASC and live-test gates. Record the exact server revision, asset build and
scenario for any later client observations before changing acceptance status.

## Windows client verification required before a PR

**Pending.** The Mac run did not start a retail client. The
[project checklist](../AGENTS.md) requires a passing local L3 run before
opening a PR. Use a Windows installation and a prepared runtime for build
target runtime, with `ORPHEUS_GAME_DIR` and `ORPHEUS_RUNTIME_DIR` configured.
Run one client at a time. The commands below run all rounds or a single hero.

```sh
cargo xtask test t4 live_suite_hero_rounds
cargo xtask test t4 live_suite_hero_rounds --only H10-REAPER
```

Use `H10-` plus the uppercase hero slug from the
[round schedule](../fixtures/behavior/hero-ability-rounds-v1.json).
The 47 actions include extra secondary inputs and a friendly rifle shot.
In each round, one original client fires the primary weapon. The other
actions use a wire player in the same Hybrid room. Two more wire players
provide an ally and opponent. The suite checks the actual team assignments
and moves the unused player out of the lane. A setup mod handles hero
selection, health, positions, charge and cooldowns before measurement.

The suite checks the server and wire effects of each action. Examples include
firing after Phase, Stasis and a transform cycle, repeating a dome or wall
on the same body, comparing shots before and after a field or Matrix, and
observing removal on swap. Ultimate checks require charge consumption
and a voice notice for the caster, ally and opponent. A notice alone cannot
establish what was heard. Script traffic cannot establish a rendered animation.

Inspect `hero_rounds.txt` under `ORPHEUS_CONFORMANCE_REPORT_DIR` (default
`orpheus-conformance` under the system temporary directory) and check
`orpheus_server.log` for VM kills, room retirements and projection diagnostics.
Record the server revision, build, map, mode and case IDs. Verify the outstanding
mechanics in the table, movement passives, HUD, effects, animations and audio
in the original client. Keep those observations separate from synthetic tests,
wire delivery and offline Golden Trace replay.
