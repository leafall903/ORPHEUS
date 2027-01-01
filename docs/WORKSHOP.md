# Workshop development

How the Workshop layer is built, how to extend it, and what is known to be missing. It is written for contributors and for coding agents.

The Workshop is its own rule engine. It reads the text the `104319` client copies to the clipboard and runs it in Rust. It is not StateScript, but it uses StateScript in two places: texts and effects are drawn by scripts the game ships, and abilities, ammo and cooldowns are changed through the hero's running script.

## Where things are

| Step | File |
| --- | --- |
| Import Code finds `assets/workshop/<CODE>.ow` | `rust/src/server/custom_rooms.rs` |
| Names in every language | `rust/crates/assets/src/workshop_names.rs`, `rust/crates/workshop/src/names.rs` |
| Text to rules and actions | `rust/crates/workshop/src/parser.rs`, `parser_actions.rs`, `ast.rs` |
| Names that are not supported yet | `rust/crates/workshop/src/validate.rs` |
| Running rules, waits and loops | `rust/crates/workshop/src/vm.rs`, `control_flow.rs` |
| Values such as `Position Of` | `rust/crates/workshop/src/values.rs`, `missing_values.rs` |
| What a rule asks the room to do | `WorkshopEffect` in `rust/crates/workshop/src/world.rs` |
| Doing it in the match | `rust/crates/sim/src/game_combat/workshop_bridge.rs`, `workshop_actions.rs` |
| Damage, death and join events | `rust/crates/sim/src/game_combat/workshop_events.rs` |
| Texts and effects on the client | `rust/crates/sim/src/game_replication/delivery/workshop_ui.rs` |
| Dummy bot movement and buttons | `rust/crates/sim/src/game_bots/workshop_control.rs` |
| Cooldowns and ability charges | `rust/crates/statescript/src/script_init/workshop_ops.rs` |

`orpheus-workshop` knows nothing about the match. It gets a view of the room and returns a list of effects, so its tests need no game files.

## Adding an action

`Set Ability Cooldown` is a small example that touches every step. Search for `SetAbilityCooldown`:

1. Add the action to `ast.rs` and parse it in `parser_actions.rs`.
2. Check its arguments in `validate.rs`.
3. Run it (`bot_control.rs` here, `vm.rs` for most others) and return a `WorkshopEffect`.
4. Apply that effect in `workshop_bridge.rs`.
5. Add a test next to `actions_tests.rs`.

A new value needs its name in `validate.rs` and its result in `values.rs` or `missing_values.rs`.

## Translating a mode

A mode shows its texts in the language they were written in. To play one in your own language:

1. Copy the script under a new name, for example `VAXTA.ow` to `VAXTACN.ow` (up to eight characters, `A-Z` and `0-9`).
2. Translate only the text in quotes inside `Custom String("...")`. Keep `{0}`, `{1}` and `{2}`: the mode puts numbers and names there. Rules, actions and hero names can stay in English.
3. Save the file as UTF-8 and import the new name, here `VAXTACN`.

A translated line should not be much longer than the original, or it may not fit above its orb.

## Scripts copied in another language

The client copies a script in its active language, so a Chinese client writes `规则` where an English one writes `rule`. The server recognizes the language from the words in the script and turns it into the English one before parsing. No language is written into the code: the words come from the client's own files when the runtime pack is prepared and end up in `data/workshop_names_174.json`, one list per language.

- The server's own language does not matter. It reads every language whose texts are in its `104319` client install.
- Some languages leave part of the Workshop in English. Such a mixed script is read too.
- Text in quotes, comments and the script's own variables are left as they are.
- Where a language uses one word for two things, what follows the word decides: an opening parenthesis or an opening brace. This does not settle every case. French uses `Haut` for both `Up` and `Top`, and it is read as `Up`.
- Newer versions of the game renamed some words. A word this client does not know is reported in the log like any unknown name.

## Testing

```powershell
# No game files needed, a few seconds
cargo test --locked -p orpheus-workshop
cargo test --locked -p orpheus-statescript ability_cooldown

# With a prepared runtime: every hero is killed once and its script must keep running
$env:ORPHEUS_RUNTIME_DIR = 'C:\path\to\runtime'
cargo test --locked -p orpheus-sim prepared_hero_targets_keep -- --ignored
```

In the game:

- Write the smallest script that shows the problem, for example one bot standing still, and save it as `assets/workshop/TEST.ow`. Import `TEST` to play it.
- Start the server with `--debug-port 3726` and open `/workshop/hud` to read the texts the server is showing.
- Compare with the Practice Range. If the same thing is broken there, the cause is in the shared game code, not in the Workshop.
- Test data must have the shape of the real data. The cooldown command once passed its test and did nothing in the game, because the test wrote the button in a form the game never uses.

Follow [AGENTS.md](../AGENTS.md): no hero, map or script numbers in the code. A fix for one hero should be a rule that all heroes with the same kind of ability share.

## Known gaps

| Gap | What is known | Start at |
| --- | --- | --- |
| `Set Move Speed` on a player | A speed scale other than 1 in the movement record makes the client leave the match. Bots use a separate path in `workshop_control.rs`. | `apply_workshop_player_scales` in `workshop_bridge.rs` |
| `Set Facing` on a player | Turns bots only; the player's camera stays where it is. | `turn_workshop_bot` in `workshop_room.rs` |
| Damage from dummy bots | Only travelling projectiles hurt. Hitscan, beam and most melee weapons do not. In a check of 32 heroes, 15 hurt the player. | `game_combat/stock_bot/` |
| `Set Match Time` and pausing | Read, but the match clock does not follow. | `apply_workshop_room_action` in the sim crate |
| `Ring` effect | Created, but not visible. | `workshop_ui.rs` |
| Moving an effect | A text follows a position that changes, an effect stays where it was created. | `effect_variables` in `workshop_ui.rs` |
| `Custom Color` | Shown as the nearest named color. | `color` in `workshop_ui.rs` |
| `Big Message` | Shown as a small message. | `push_workshop_message` in `workshop_bridge.rs` |
| Texts and effects in objective modes | Not drawn in Assault, Escort, Hybrid and Control, whose own scripts drive the mode entity. Imported modes run as Skirmish and are not affected; a script loaded for the whole server is. | `step_workshop_ui` in `workshop_ui.rs` |
| `Set Move Speed` and `Set Gravity` on a bot | Work only while the bot also has a Workshop facing, throttle or button. | `is_active` in `game_bots/workshop_control.rs` |
| `Server Load Average` and `Server Load Peak` | Both give the current load. | `missing_values.rs` |
| Map choice | A script cannot name its map. Imported modes play in the Workshop Chamber. | `custom_rooms.rs` |

Heroes played with VAXTA so far: Soldier: 76, Cassidy, Widowmaker and Tracer. Others may have problems of their own.
