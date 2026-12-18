# ORPHEUS 104319 Conformance V2 Catalog (Generated)

> Generated deterministically from `fixtures/conformance/v2/cases/*.json` and `fixtures/conformance/v2/anchors_practice_range.json`.

- Total V2 cases: **313**
- Covered heroes: **32**
- Mined terrain anchors: **16**

## Case Files by Wave

| Wave | Cases | Description |
| --- | ---: | --- |
| `HEROES_32` | 288 | All 32 Overwatch 1.74 heroes x every declared ability slot (positive + counter-proof pairs). |
| `W1` | 7 | Core spawn, movement, hero selection inside/outside spawn, health packs, bot HUD names, and leave cleanup. |
| `W2` | 6 | Terrain interaction, placement collision, steep slopes, low ceilings, corner pillars, cliffs, high/low ground, and jump pads. |
| `W3` | 4 | Hitbox critical/body metamophic ratio, armor mitigation, and breakable railing ray occlusion. |
| `W4` | 4 | DOT temporal progression, deployable lifecycle zero-leak, sleep dart voice cue, and ultimate charge conservation. |
| `W5_W7` | 4 | Dual-viewer team bit consistency, Genji deflect ownership transfer, game mode objectives, and reconnect stress. |

## Assertions by Oracle Source (`O1..O6`)

| Oracle | Assertions |
| --- | ---: |
| `O1` | 154 |
| `O2` | 2 |
| `O3` | 4 |
| `O4` | 1 |
| `O5` | 8 |
| `O6` | 144 |

## Cases by Mechanism Family

| Family | Cases |
| --- | ---: |
| `bot_presence` | 1 |
| `breakables` | 1 |
| `cc_and_voice` | 1 |
| `core_movement` | 1 |
| `core_spawn` | 1 |
| `damage_mitigation` | 1 |
| `deflect_ownership` | 1 |
| `dot_temporal` | 1 |
| `entity_lifecycle` | 1 |
| `game_mode` | 1 |
| `hero_select` | 2 |
| `hero_slot_ability1` | 62 |
| `hero_slot_ability2` | 62 |
| `hero_slot_crouch` | 2 |
| `hero_slot_jump` | 2 |
| `hero_slot_primary` | 64 |
| `hero_slot_secondary` | 32 |
| `hero_slot_ultimate` | 64 |
| `hitbox_critical` | 2 |
| `map_pickup` | 1 |
| `multiplayer_visibility` | 1 |
| `session_lifecycle` | 1 |
| `stress_recovery` | 1 |
| `terrain_elevation` | 1 |
| `terrain_lethal` | 1 |
| `terrain_mobility` | 1 |
| `terrain_pad` | 1 |
| `terrain_placement` | 2 |
| `ult_conservation` | 1 |

## Mined Terrain Anchors (`T1..T8`)

| Anchor ID | Category | Map | Position | Envelope (r, n, ok) |
| --- | --- | --- | --- | --- |
| `T3-PR-01` | `T3` | `0x0800000000000688` | `[54.57, 1.00, 38.15]` | `r=0.25m, n=4, ok=true` |
| `T5-PR-01` | `T5` | `0x0800000000000688` | `[58.57, 1.00, 44.15]` | `r=0.25m, n=4, ok=true` |
| `T1-PR-01` | `T1` | `0x0800000000000688` | `[46.57, 1.00, 42.15]` | `r=0.25m, n=4, ok=true` |
| `T5-PR-02` | `T5` | `0x0800000000000688` | `[48.57, 1.00, 44.15]` | `r=0.25m, n=4, ok=true` |
| `T3-PR-02` | `T3` | `0x0800000000000688` | `[58.57, 1.00, 38.15]` | `r=0.25m, n=4, ok=true` |
| `T1-PR-02` | `T1` | `0x0800000000000688` | `[44.57, 1.00, 42.15]` | `r=0.25m, n=4, ok=true` |
| `T2-PR-01` | `T2` | `0x0800000000000688` | `[60.57, 0.85, 38.15]` | `r=0.25m, n=4, ok=true` |
| `T2-PR-02` | `T2` | `0x0800000000000688` | `[42.57, 1.41, 40.15]` | `r=0.25m, n=4, ok=true` |
| `T6-PR-01` | `T6` | `0x0800000000000688` | `[60.57, 2.72, 20.15]` | `r=0.25m, n=4, ok=true` |
| `T6-PR-02` | `T6` | `0x0800000000000688` | `[42.57, 7.00, 36.15]` | `r=0.25m, n=4, ok=true` |
| `T4-PR-01` | `T4` | `0x0800000000000688` | `[30.57, 2.03, 2.15]` | `r=0.25m, n=4, ok=true` |
| `T4-PR-02` | `T4` | `0x0800000000000688` | `[32.57, 2.06, 0.15]` | `r=0.25m, n=4, ok=true` |
| `T7-ENV-01` | `T7` | `0x080000000000069E` | `[163.94, 4.11, 267.94]` | `r=0.25m, n=4, ok=true` |
| `T7-ENV-02` | `T7` | `0x080000000000074A` | `[163.94, 4.11, 267.94]` | `r=0.25m, n=4, ok=true` |
| `T8-PR-01` | `T8` | `0x0800000000000688` | `[53.50, 1.00, 42.15]` | `r=0.25m, n=4, ok=true` |
| `T8-PR-02` | `T8` | `0x0800000000000688` | `[45.50, 1.00, 42.15]` | `r=0.25m, n=4, ok=true` |

## Known Bug Seeds (`KB-01..KB-07`)

| Seed | Case ID | Expected on Current Branch |
| --- | --- | --- |
| `KB-01` | `W1-HSELECT-OUTSIDE-01` | Current branch may flash-close hero select outside spawn instead of matching spawn-room gate |
| `KB-05` | `W1-HEALTHPACK-PICKUP-01` | Health pack pickup/cooldown or bot-area pack state diverges across branches |
| `KB-06` | `W1-BOT-HUD-NAME-01` | Bot HUD/nameplate fields (Component 29) require parity across 3-way servers |
| `KB-07` | `W1-LEAVE-CLEANUP-01` | Verify no stall or leaked entity when leaving Practice Range |
| `KB-02` | `W2-DF-SLAM-SLOPE-01` | Doomfist Seismic Slam (E) slope placement/impact divergence known on branch |
| `KB-03` | `W2-DF-METEOR-CEILING-01` | Doomfist Meteor Strike (Q) snaps to Practice Range upper floor under ceiling |
| `KB-04` | `W2-WB-GRAPPLE-CORNER-01` | Wrecking Ball grapple/roll physics known broken or divergent on current branch |

## Unverified Capability Gaps (`NOT_OBSERVABLE`)

| Capability | Referencing Cases |
| --- | ---: |
| `cap.controller_vars` | 2 |
| `cap.script_vars` | 1 |

