use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range pack with firing graph state metadata"]
fn prepared_firing_placement_drives_the_stock_weapon_graph() {
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let data = runtime.join("data");
    let catalog = StockBotCatalog {
        graphs: Arc::new(GraphStore::load(data.join("game_graphs_174.json.gz")).unwrap()),
        codecs: Arc::new(CodecTable::load(data.join("statescript_codecs_174.json")).unwrap()),
        mode: crate::game_content::PRACTICE_RANGE_MODE,
        anim_timing: None,
    };
    let bots = BotCatalog::load(data.join("ai_spawners_174.json"))
        .unwrap()
        .make(crate::game_content::PRACTICE_RANGE_MAP, |_| {
            Default::default()
        });
    let mut teams = std::collections::BTreeSet::new();
    for bot in &bots {
        if bot
            .spawn
            .placement_graphs
            .iter()
            .copied()
            .filter_map(graph_asset_index)
            .any(|index| {
                catalog
                    .graphs
                    .graph(index)
                    .is_some_and(|graph| graph.drives_ai_weapon_input())
            })
        {
            check_stock_bot_firing(&catalog, bot);
            teams.insert(bot.spawn.team);
        }
    }
    assert_eq!(teams, std::collections::BTreeSet::from([0, 1]));
}

fn check_stock_bot_firing(catalog: &StockBotCatalog, bot: &Bot) {
    use crate::script_stream::{BodyStream, ChangeKey, DeltaKind};

    let start = 100;
    let mut script = StockBotScript::start(catalog, bot, start, BodyEntry::Initial).unwrap();
    let mut held_ticks = 0;
    let mut released_after_holding = false;
    let mut projectiles = 0;
    let mut projected_volley = false;
    let mut first_held_weapon_state = None;
    for tick in start + 1..=start + 800 {
        script.advance(tick, bot);
        let held = script.component.command_buttons() & crate::commands::FIRE != 0;
        if held && first_held_weapon_state.is_none() {
            first_held_weapon_state = script.component.snapshot().map(|snapshot| {
                let active = snapshot
                    .instances
                    .values()
                    .find(|instance| instance.graph == 0x0ba3)
                    .map(|instance| {
                        instance
                            .states
                            .iter()
                            .filter_map(|(&slot, state)| state.active.then_some((slot, state.kind)))
                            .collect::<Vec<_>>()
                    });
                let variables = [31, 1216].map(|id| snapshot.variables.get(&id).cloned());
                (active, variables)
            });
        }
        held_ticks += u32::from(held);
        released_after_holding |= held_ticks > 0 && !held;
        for batch in script.take_projectiles(tick, bot) {
            if let Some(presentation) = batch.presentation {
                assert_eq!(presentation.volley.event.entity, bot.entity);
                assert_eq!(presentation.launched, tick);
                let projection = script.projection().unwrap();
                let mut projected = projection
                    .encoder
                    .project(projection.snapshot, View::Observer)
                    .unwrap();
                let instance = presentation.volley.event.instance;
                // 104319's authored client data flow reads this transient
                // instance variable from the single-shot volley's stack.
                let firing_value = |snapshot: &crate::script_snapshot_wire::ProjectedSnapshot| {
                    snapshot
                        .instance_variables(instance)
                        .and_then(|vars| vars.get(&233))
                        .cloned()
                };
                assert_ne!(firing_value(&projected), Some(Value::Bool(true)));
                assert!(!projected.has_volley(&presentation.volley));
                let mut stream = BodyStream::new(bot.entity);
                stream.create_arrived();
                let full = projection
                    .encoder
                    .queue_full(&mut stream, &projected)
                    .unwrap();
                assert!(stream.arrived(full.last).advanced);
                assert!(projected.retain_volley(&presentation.volley));
                assert_eq!(firing_value(&projected), Some(Value::Bool(true)));
                assert_eq!(
                    projected.variables.values.get(&233),
                    Some(&Value::Bool(true))
                );
                assert!(
                    projected
                        .instance_variables(instance)
                        .and_then(|vars| vars.get(&6973))
                        .is_some(),
                    "alternating muzzle variable 6973 should be preserved in volley presentation"
                );
                assert!(
                    projected
                        .instance_variables(instance)
                        .is_none_or(|vars| vars.is_empty()
                            || projected.instances[&instance].variables.bindings.is_empty()),
                    "View::Observer volley retention must preserve bindings.is_empty()"
                );
                assert_eq!(
                    projected.variables.values.get(&1226),
                    Some(&Value::Asset(0x0280_0000_0000_007f)),
                    "0BA8:8 RESET_MESSAGE must set combat AnimCategory shared_var[1226] on initial spawn for team {}",
                    bot.spawn.team
                );
                assert!(
                    projected.instances[&instance]
                        .states
                        .values()
                        .filter(|state| state.active)
                        .count()
                        >= 2,
                    "volley retention should preserve active remote subgraph Stack states for team {}",
                    bot.spawn.team
                );
                assert!(projected.has_volley(&presentation.volley));
                let delta = projection
                    .encoder
                    .queue_delta(
                        &mut stream,
                        &projected,
                        DeltaKind::Observer { resend: true },
                        crate::script_runtime::FRAME_MS as u32,
                    )
                    .unwrap()
                    .unwrap();
                assert!(
                    stream
                        .touched()
                        .contains(&ChangeKey::Variable(instance, 233))
                );
                assert!(stream.arrived(delta.last).advanced);
                assert!(stream.base().unwrap().1.has_volley(&presentation.volley));
                projected_volley = true;
            }
            for projectile in batch.flights {
                assert_eq!(projectile.source, bot.entity);
                assert_eq!(projectile.team, bot.spawn.team);
                projectiles += 1;
            }
        }
    }
    let snapshot = script.component.snapshot().unwrap();
    assert!(!script.faulted, "{:?}", snapshot.diagnostics);
    assert!(held_ticks > 0, "{:?}", snapshot.diagnostics);
    assert!(released_after_holding);
    assert!(
        projectiles > 0,
        "{first_held_weapon_state:?}; {:?}",
        snapshot.diagnostics,
    );
    // A single-shot volley can already be off. Its activation still
    // must be projected so the observer can associate the launch.
    assert!(
        projected_volley,
        "the observer never received the volley identity"
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range pack with firing graph state metadata"]
fn prepared_stock_firing_bot_walks_back_after_displacement() {
    use crate::{
        contact_world::ContactWorld,
        game_combat::{BotQueries, tests::fixture_ground},
        mover_settings::MoverCatalog,
    };

    let data = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf()
        .join("data");
    let graphs = Arc::new(GraphStore::load(data.join("game_graphs_174.json.gz")).unwrap());
    let codecs = Arc::new(CodecTable::load(data.join("statescript_codecs_174.json")).unwrap());
    let mut bot = BotCatalog::load(data.join("ai_spawners_174.json"))
        .unwrap()
        .make(crate::game_content::PRACTICE_RANGE_MAP, |_| {
            Default::default()
        })
        .into_iter()
        .find(|bot| {
            bot.spawn
                .placement_graphs
                .iter()
                .copied()
                .filter_map(graph_asset_index)
                .any(|index| {
                    graphs
                        .graph(index)
                        .is_some_and(|graph| graph.drives_ai_weapon_input())
                })
        })
        .unwrap();
    let start = [0.0; 3];
    bot.position = start;
    let aim = bot.yaw;
    let wire = bot.entity;
    let mut room = RoomSimulation::new(vec![bot]).unwrap();
    room.enable_stock_bot_scripts(graphs, codecs, crate::game_content::PRACTICE_RANGE_MODE);
    let ground = fixture_ground();
    let movers = MoverCatalog::with_entries([
        (
            crate::mover_settings::SOLDIER_BODY,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0000_1403,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0000_0000_0000_0002,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0000_16be,
            crate::mover_settings::MoverSettings::default(),
        ),
    ]);
    let contact = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let queries = BotQueries::new(false, &movers, &ground, Some(&contact));
    let first_tick = 1000;
    for tick in first_tick..first_tick + 200 {
        room.advance_stock_bots(&queries, tick);
    }
    room.body_mut(wire).unwrap().position = [2.0, 0.0, 0.0];
    let mut walked = false;
    for tick in first_tick + 200..first_tick + 380 {
        room.advance_stock_bots(&queries, tick);
        let state = room.state_mut(wire).unwrap().unwrap();
        let script = state.stock_script.as_ref().unwrap();
        walked |= script.walk_request().is_some();
        let close = state.bot.position[0].abs() < 0.4;
        if walked && close && script.walk_request().is_none() {
            assert_eq!(state.bot.yaw, aim);
            assert!(
                !script.faulted,
                "{:?}",
                script.component.snapshot().unwrap().diagnostics
            );
            return;
        }
    }
    let state = room.state_mut(wire).unwrap().unwrap();
    let script = state.stock_script.as_ref().unwrap();
    panic!(
        "walked={walked}, position={:?}, diagnostics={:?}",
        state.bot.position,
        script.component.snapshot().map(|s| &s.diagnostics)
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range pack with authored bot return"]
fn prepared_stock_firing_bot_returns_after_room_knockback() {
    use crate::{
        game_clock::{FIRST_TICK, SEND_EVERY, TICK_PERIOD},
        game_content::GameMap,
        patrol_script::PatrolScript,
    };
    use std::time::Duration;
    let _path = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let mut scene = assets.prepare(GameMap::practice_range()).unwrap();
    let patrol = PatrolScript::load().unwrap();
    let target = scene
        .simulation()
        .checked_states()
        .unwrap()
        .into_iter()
        .find(|state| {
            state.bot.spawn.team == 1
                && !state.bot.patrol_active()
                && state
                    .stock_script
                    .as_ref()
                    .is_some_and(|script| !script.subject_comp().placement_graphs.is_empty())
        })
        .expect("stock firing bot");
    let wire = target.bot.entity;
    let home = target.bot.position;
    let distance = |position: [f64; 3]| (position[0] - home[0]).hypot(position[2] - home[2]);
    let mut maximum: f64 = 0.0;
    let mut walked = false;
    let mut published_return_stride = false;
    for step in 1..=430 {
        let tick = FIRST_TICK + step;
        if step == 120 {
            scene
                .simulation_mut()
                .queue_combat_impulse(wire, tick - 1, [4.0, 5.0, 0.0])
                .unwrap();
        }
        scene.step_bots(tick, &patrol).unwrap();
        let (room, queries) = scene.bot_simulation();
        let now = TICK_PERIOD * step + Duration::from_secs(1);
        room.finish_tick(&queries, tick, now).unwrap();
        if step <= 120 {
            continue;
        }
        let state = room.state_mut(wire).unwrap().unwrap();
        let script = state.stock_script.as_ref().unwrap();
        maximum = maximum.max(distance(state.bot.position));
        walked |= script.walk_request().is_some();
        if script.walk_request().is_some() && !state.bot.has_combat_motion() {
            let pose = state.bot.movement(tick);
            let toward_home = [0, 2]
                .into_iter()
                .map(|axis| pose.velocity[axis] * (home[axis] - pose.position[axis]))
                .sum::<f64>()
                > 0.0;
            published_return_stride |= toward_home
                && pose.throttles != [0; 2]
                && tick % SEND_EVERY == 0
                && state.bot.record_due(tick, SEND_EVERY);
        }
        if maximum > 0.6
            && walked
            && distance(state.bot.position) < 0.4
            && script.walk_request().is_none()
        {
            assert!(!state.bot.has_combat_motion());
            assert!(
                published_return_stride,
                "no observer locomotion during return"
            );
            assert_eq!(state.bot.movement(tick).throttles, [0; 2]);
            return;
        }
    }
    let state = scene.simulation_mut().state_mut(wire).unwrap().unwrap();
    let script = state.stock_script.as_ref().unwrap();
    panic!(
        "home={home:?}; position={:?}; max={maximum}; requested={walked}; current={:?}; diagnostics={:?}",
        state.bot.position,
        script.walk_request(),
        script.component.snapshot().unwrap().diagnostics
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range pack with firing graph state metadata"]
fn prepared_stock_bot_projectiles_damage_live_room_bodies() {
    use std::time::Duration;

    use crate::{
        contact_world::ContactWorld,
        game_combat::{BotQueries, PlayerBodyState, tests::fixture_ground},
        game_heroes::SOLDIER,
        game_replication::BodyId,
        mover::Mover,
        mover_settings::{MoverCatalog, MoverSettings},
        script_player::fixture_body_factory,
    };

    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let data = runtime.join("data");
    let graphs = Arc::new(GraphStore::load(data.join("game_graphs_174.json.gz")).unwrap());
    let codecs = Arc::new(CodecTable::load(data.join("statescript_codecs_174.json")).unwrap());
    let fixture = |front_team: u8, rear_team: u8| {
        BotCatalog::from_json(
            &json!({
                "heroes": {
                    "0x02E000000000016B": {
                        "name":"Firing NPC", "body":"0x0400000000001403", "health":200
                    },
                    "0x02": {"name":"Fixture target", "body":"0x02", "health":100}
                },
                "maps": {"0x03": {"hints": {}, "spawners": [
                    {"hero":"0x02E000000000016B","team":1,"position":[0,0,0],
                     "rotation":[0,0,0,1],"graphs":["0x0580000000000B92"]},
                    {"hero":"0x02","team":front_team,"position":[0,0,2],"rotation":[0,0,0,1],"graphs":[]},
                    {"hero":"0x02","team":rear_team,"position":[0,0,4],
                     "rotation":[0,0,0,1],"graphs":[]}
                ]}}
            })
            .to_string(),
        )
        .unwrap()
        .make(3, |_| Default::default())
    };
    let ground = fixture_ground();
    let movers = MoverCatalog::with_entries([
        (
            crate::mover_settings::SOLDIER_BODY,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0000_1403,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0000_0000_0000_0002,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0000_16be,
            crate::mover_settings::MoverSettings::default(),
        ),
    ]);
    let queries = BotQueries::new(false, &movers, &ground, None);
    for (has_player, front_team) in [(false, 1), (true, 1), (true, 0)] {
        let bots = fixture(front_team, u8::from(has_player));
        let front = bots[1].entity;
        let npc_target = bots[2].entity;
        let mut room = RoomSimulation::new(bots).unwrap();
        room.enable_stock_bot_scripts(
            Arc::clone(&graphs),
            Arc::clone(&codecs),
            crate::game_content::PRACTICE_RANGE_MODE,
        );
        let start = crate::game_clock::FIRST_TICK;
        let player = if has_player {
            let (factory, mut spawn) = fixture_body_factory();
            spawn.frame = start;
            spawn.pose.position = [0.0, 0.0, 4.0];
            spawn.body_filter = crate::match_scene::team_bit(0).unwrap();
            let id = BodyId {
                entity: spawn.entity,
                generation: 1,
            };
            let mover = Mover::new(
                MoverSettings::default(),
                Arc::new(ContactWorld::new(Vec::new()).unwrap()),
                spawn.pose.position,
                0,
                0,
            )
            .unwrap();
            let runtime = Box::new(factory.start(spawn).unwrap());
            let state = PlayerBodyState::new(
                id,
                spawn.controller,
                spawn.slot,
                0,
                SOLDIER,
                mover,
                Some(runtime),
                start,
                None,
            );
            let initial = state.vitals().unwrap().total();
            room.spawn_player_body(state).unwrap();
            Some((id, initial))
        } else {
            None
        };
        let mut hit = false;
        for tick in start + 1..=start + 800 {
            let elapsed = Duration::from_millis(u64::from(tick - start) * FRAME_MS);
            room.finish_tick(&queries, tick, elapsed).unwrap();
            hit = match (front_team, player) {
                (0, _) => room.body_healths().unwrap()[&front] < 100.0,
                (_, Some((id, initial))) => {
                    room.player_body(id).unwrap().vitals().unwrap().total() < initial
                }
                (_, None) => room.body_healths().unwrap()[&npc_target] < 100.0,
            };
            if hit {
                break;
            }
        }
        assert!(
            hit,
            "no damage with has_player={has_player}, front_team={front_team}"
        );
        if front_team == 1 {
            assert_eq!(room.body_healths().unwrap()[&front], 100.0);
        } else if let Some((id, initial)) = player {
            assert_eq!(
                room.player_body(id).unwrap().vitals().unwrap().total(),
                initial
            );
        }
    }
}

#[test]
fn unsupported_public_stock_bot_script_does_not_remove_room_bot_or_peer_projection() {
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/stock-bot-script-isolation-v1.json"
    ))
    .unwrap();
    let cases = fixture["input"].as_array().unwrap();
    let bots = BotCatalog::from_json(
        r#"{
            "heroes": {
                "0x01": {"name":"First","body":"0x11","health":100},
                "0x02": {"name":"Second","body":"0x12","health":100}
            },
            "maps": {"0x03": {"hints": {}, "spawners": [
                {"hero":"0x01","team":1,"position":[1,0,0],"rotation":[0,0,0,1],"graphs":[]},
                {"hero":"0x02","team":1,"position":[2,0,0],"rotation":[0,0,0,1],"graphs":[]}
            ]}}
        }"#,
    )
    .unwrap()
    .make(3, |_| crate::game_bots::BotWalk::default());
    let ids: Vec<_> = bots.iter().map(|bot| bot.entity).collect();
    let mut definitions = BTreeMap::new();
    let mut graphs = Vec::new();
    for (index, (bot, case)) in bots.iter().zip(cases).enumerate() {
        let graph = 601 + index;
        definitions.insert(
            format!("0x{:016X}", bot.spawn.body),
            json!({"name": "Fixture bot", "graphs": [{"graph": graph, "m_75408640": 0}],
                   "weapons": []}),
        );
        graphs.push(json!({
            "index": graph, "items": 2, "entries": [0], "states": [], "remote": [],
            "sync_vars": [], "containers": {}, "unknown_nodes": [], "fields": {},
            "header": {"m_nodesBitCount": 2, "m_statesBitCount": 2,
                "m_remoteSyncNodesBitCount": 2, "m_syncVarsBitCount": 2},
            "nodes": [
                {"pos": 0, "rid": 0, "uid": 0, "remote": -1, "class": "STUStatescriptEntry",
                    "state": null, "server_only": false, "client_only": false,
                    "fields": {"m_outPlug": {"$": "Plug", "links": [[1, "m_inPlug"]]}}},
                {"pos": 1, "rid": 1, "uid": 1, "remote": -1, "class": "STUStatescriptActionSetVar",
                    "state": null, "server_only": false, "client_only": false,
                    "fields": {"m_ADEB6E05": true,
                        "m_out_Var": {"$": "STUConfigVarDynamic", "m_identifier": 29},
                        "m_value": case["selector"]}}
            ]
        }));
    }
    assert_eq!(ids.len(), cases.len());
    let bundle = json!({
        "version": 1, "missing": [], "bodies": {}, "entities": definitions, "graphs": graphs,
    });
    let mut room = RoomSimulation::new(bots).unwrap();
    room.enable_stock_bot_scripts(
        Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap()),
        Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
        1,
    );
    let created: Vec<_> = room
        .initial_creates()
        .unwrap()
        .iter()
        .map(|create| create.entity)
        .collect();
    assert_eq!(created, ids);
    let projected: Vec<_> = room
        .enemy_projections()
        .unwrap()
        .map(|projection| {
            projection
                .encoder
                .project(projection.snapshot, View::Observer)
                .unwrap();
            projection.snapshot.entity
        })
        .collect();
    let expected: Vec<_> = ids
        .iter()
        .zip(cases)
        .filter_map(|(&entity, case)| case["projects"].as_bool().unwrap().then_some(entity))
        .collect();
    assert_eq!(projected, expected);
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range pack"]
fn prepared_stock_bot_hello_drives_wave_animation_and_voice() {
    use std::time::Duration;

    use crate::{
        contact_world::ContactWorld,
        game_clock::{FIRST_TICK, TICK_PERIOD},
        game_combat::PlayerBodyState,
        game_combat_messages::CombatNotice,
        game_content::GameMap,
        game_replication::BodyId,
        mover::Mover,
        mover_settings::MoverSettings,
    };

    let _dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let mut prepared = assets.prepare(GameMap::practice_range()).unwrap();
    let (bot_wire, bot_pos) = {
        let room = prepared.simulation_mut();
        room.states()
            .flatten()
            .find(|s| s.bot.spawn.team == 0 && !s.bot.dead && s.stock_script.is_some())
            .map(|s| (s.bot.entity, s.bot.position))
            .expect("friendly training bot")
    };
    let player_wire = 0xa000_0201;
    let player_pos = [bot_pos[0] + 3.0, bot_pos[1], bot_pos[2] + 3.0];
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        player_pos,
        0,
        0x18,
    )
    .unwrap();
    prepared
        .simulation_mut()
        .spawn_player_body(PlayerBodyState::new(
            BodyId {
                entity: player_wire,
                generation: 1,
            },
            0xa000_0101,
            0,
            0,
            crate::game_heroes::SOLDIER,
            mover,
            None,
            FIRST_TICK,
            None,
        ))
        .unwrap();
    let start_tick = FIRST_TICK + 10;
    {
        let (room, queries) = prepared.bot_simulation();
        room.finish_tick(&queries, start_tick, Duration::from_secs(1))
            .unwrap();
        room.trigger_nearby_bot_hello_reply(player_wire, start_tick);
    }

    let mut saw_0686 = false;
    let mut saw_0341_wave_anim = false;
    let mut saw_hello_voice = false;
    for step in 1..=140u32 {
        let tick = start_tick + step;
        let now = Duration::from_secs(1) + TICK_PERIOD * step;
        let (room, queries) = prepared.bot_simulation();
        room.finish_tick(&queries, tick, now).unwrap();
        for cue in room.take_player_cues() {
            if let CombatNotice::Voice {
                speaker, stimulus, ..
            } = cue.notice
            {
                if speaker == bot_wire && stimulus == crate::actor_voice::STIMULUS_HELLO {
                    saw_hello_voice = true;
                }
            }
        }
        let state = room
            .world
            .get::<super::super::super::BotState>(room.actors_index().by_wire[&bot_wire])
            .unwrap();
        let script = state.stock_script.as_ref().unwrap();
        assert!(!script.faulted, "stock bot faulted during hello wave");
        let snapshot = script.component.snapshot().unwrap();
        for inst in snapshot.instances.values() {
            if inst.graph == 0x0686 {
                saw_0686 = true;
            }
            if inst.graph == 0x0341 && inst.states.get(&5).is_some_and(|st| st.active) {
                saw_0341_wave_anim = true;
            }
        }
    }
    assert!(saw_0686, "0x174F should play 0x0686 communication script");
    assert!(
        saw_0341_wave_anim,
        "0x0686 -> 0x0341 should activate Anim 0x02DE (state 5) wave hand animation"
    );
    assert!(
        saw_hello_voice,
        "bot should emit authored Hello voice cue alongside wave animation"
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 Practice Range pack"]
fn prepared_stock_bot_nano_boost_heal_and_mercy_resurrect() {
    use std::time::Duration;

    use crate::{
        game_clock::{FIRST_TICK, TICK_PERIOD},
        game_content::GameMap,
        script_init::Site,
        vitals::Death,
    };

    let _dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let mut prepared = assets.prepare(GameMap::practice_range()).unwrap();
    let (bot_wire, bot_pos) = {
        let room = prepared.simulation_mut();
        room.states()
            .flatten()
            .find(|s| s.bot.spawn.team == 0 && !s.bot.dead && s.stock_script.is_some())
            .map(|s| (s.bot.entity, s.bot.position))
            .expect("friendly training bot")
    };
    let mut tick = FIRST_TICK + 10;
    let mut now = Duration::from_secs(1);
    {
        let (room, queries) = prepared.bot_simulation();
        room.finish_tick(&queries, tick, now).unwrap();
    }

    // 1. Damage then heal bot: 0x0C17 must not fault on missing attacker position, and 0x003E runs cleanly.
    let hurt = Death {
        time: now.as_secs_f64(),
        frame: tick,
        killer: 0xa000_9999,
    };
    prepared
        .simulation_mut()
        .settle_health(
            bot_wire,
            super::super::super::HealthEffect::Damage(120.0),
            hurt,
            now,
        )
        .unwrap();
    prepared
        .simulation_mut()
        .settle_health(
            bot_wire,
            super::super::super::HealthEffect::Heal(20.0),
            hurt,
            now,
        )
        .unwrap();
    let (source_wire, hp_before_nano) = {
        let room = prepared.simulation_mut();
        let state = room
            .world
            .get::<super::super::super::BotState>(room.actors_index().by_wire[&bot_wire])
            .unwrap();
        assert!(!state.stock_script.as_ref().unwrap().faulted);
        let hp = state.vitals.total();
        let other = room
            .bodies()
            .unwrap()
            .find(|b| b.entity != bot_wire && !b.dead)
            .unwrap()
            .entity;
        (other, hp)
    };
    assert!(
        hp_before_nano < 150.0,
        "bot should be damaged before Nano Boost: hp={hp_before_nano}"
    );

    // 2. Apply real retail Ana Nano Boost (`0x04A0000000000269` -> `0x0B9F`) via data-driven target aura!
    //    Verifies instant +250 HP heal, +50% outgoing damage, -50% incoming damage, and clean detach.
    let nano_site = Site {
        entity: source_wire,
        instance: 1,
        graph: 0x0b9e,
        node: Some(33),
    };
    const ANA_NANO_BOOST_EFFECT: u64 = 0x04a0_0000_0000_0269;
    {
        let room = prepared.simulation_mut();
        assert_eq!(
            room.config()
                .status_scripts
                .graph_for(ANA_NANO_BOOST_EFFECT),
            Some(0x0b9f),
            "status_scripts_174.json must bind Ana Nano Boost 0x04A0...0269 -> 0x0B9F"
        );
        let immediate =
            room.attach_aura_status_script(source_wire, nano_site, bot_wire, ANA_NANO_BOOST_EFFECT);
        room.settle_test_script_requests(source_wire, immediate, tick)
            .unwrap();
    }
    tick += 1;
    now += TICK_PERIOD;
    {
        let (room, queries) = prepared.bot_simulation();
        room.finish_tick(&queries, tick, now).unwrap();
        let (out_d, in_d, _, _, _) = room.actor_combat_modifiers(bot_wire);
        assert!(
            (out_d - 1.5).abs() < 1e-3 && (in_d - 0.5).abs() < 1e-3,
            "Ana Nano Boost 0x0B9F should apply +50% dmg / -50% taken on stock bot: out_d={out_d}, in_d={in_d}"
        );
        let state = room
            .world
            .get::<super::super::super::BotState>(room.actors_index().by_wire[&bot_wire])
            .unwrap();
        assert!(
            state.vitals.total() > hp_before_nano + 50.0,
            "Ana Nano Boost 0x0B9F should instantly heal bot (+250 capped at max): before={hp_before_nano}, after={}",
            state.vitals.total()
        );
        assert!(!state.stock_script.as_ref().unwrap().faulted);
        // Detaching Nano Boost restores modifiers to baseline (1.0, 1.0).
        room.detach_aura_status_script(source_wire, nano_site, bot_wire, ANA_NANO_BOOST_EFFECT);
        let (out_after, in_after, _, _, _) = room.actor_combat_modifiers(bot_wire);
        assert!(
            (out_after - 1.0).abs() < 1e-3 && (in_after - 1.0).abs() < 1e-3,
            "Detaching Nano Boost should restore baseline modifiers: out={out_after}, in={in_after}"
        );
    }

    // 2b. Apply real retail Mercy Damage Boost (`0x04A0000000000016` -> `0x006C`) and confirm +30% damage!
    let mercy_site = Site {
        entity: source_wire,
        instance: 2,
        graph: 0x006b,
        node: Some(66),
    };
    const MERCY_DAMAGE_BOOST_EFFECT: u64 = 0x04a0_0000_0000_0016;
    {
        let room = prepared.simulation_mut();
        let immediate = room.attach_aura_status_script(
            source_wire,
            mercy_site,
            bot_wire,
            MERCY_DAMAGE_BOOST_EFFECT,
        );
        room.settle_test_script_requests(source_wire, immediate, tick)
            .unwrap();
    }
    tick += 1;
    now += TICK_PERIOD;
    {
        let (room, queries) = prepared.bot_simulation();
        room.finish_tick(&queries, tick, now).unwrap();
        let (out_d, _, _, _, _) = room.actor_combat_modifiers(bot_wire);
        assert!(
            (out_d - 1.3).abs() < 1e-3,
            "Mercy Damage Boost 0x006C should apply +30% outgoing damage on stock bot: out_d={out_d}"
        );
        room.detach_aura_status_script(
            source_wire,
            mercy_site,
            bot_wire,
            MERCY_DAMAGE_BOOST_EFFECT,
        );
        let (out_after, _, _, _, _) = room.actor_combat_modifiers(bot_wire);
        assert!(
            (out_after - 1.0).abs() < 1e-3,
            "Detaching Mercy Damage Boost should restore baseline damage: out={out_after}"
        );
    }

    // 3. Kill friendly bot -> verify SoulAnchor is recorded -> Mercy resurrects it at death_pos immediately!
    let lethal = Death {
        time: now.as_secs_f64(),
        frame: tick,
        killer: 0xa000_9999,
    };
    prepared
        .simulation_mut()
        .settle_health(
            bot_wire,
            super::super::super::HealthEffect::Damage(2000.0),
            lethal,
            now,
        )
        .unwrap();
    let resurrected = prepared.simulation_mut().try_resurrect_nearest_ally(
        0xa000_0301,
        0,
        [bot_pos[0] + 1.0, bot_pos[1], bot_pos[2]],
        tick,
        now,
        5.0,
    );
    assert!(
        resurrected.is_some_and(|a| a.bot == Some(bot_wire)),
        "Mercy Resurrect should find dead friendly bot SoulAnchor"
    );
    tick += 1;
    now += TICK_PERIOD;
    let (room, queries) = prepared.bot_simulation();
    let replacements = room.finish_tick(&queries, tick, now).unwrap();
    let replacement = replacements
        .iter()
        .find(|r| r.retired == bot_wire)
        .expect("resurrected friendly bot should respawn immediately");
    let revived = room
        .world
        .get::<super::super::super::BotState>(
            room.actors_index().by_wire[&replacement.created.entity],
        )
        .unwrap();
    assert!(!revived.bot.dead);
    let dist = (revived.bot.position[0] - bot_pos[0]).hypot(revived.bot.position[2] - bot_pos[2]);
    assert!(
        dist < 0.25,
        "resurrected bot should revive at death location (dist={dist})"
    );
    assert!(!revived.stock_script.as_ref().unwrap().faulted);
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 pack in ORPHEUS_RUNTIME_DIR"]
fn prepared_hero_targets_keep_their_scripts_through_a_weapon_kill() {
    // Tag the shared hero body graph looks for in a weapon's killing blow.
    const WEAPON_HIT_TAG: u64 = 0x0d80_0000_0000_1e1e;
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let data = runtime.join("data");
    let catalog = StockBotCatalog {
        graphs: Arc::new(GraphStore::load(data.join("game_graphs_174.json.gz")).unwrap()),
        codecs: Arc::new(CodecTable::load(data.join("statescript_codecs_174.json")).unwrap()),
        mode: crate::game_content::PRACTICE_RANGE_MODE,
        anim_timing: None,
    };
    let killer = 0xa000_0101;
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.enable_spatial_queries(
        false,
        Arc::new(crate::game_combat::tests::fixture_ground()),
        crate::script_graph::RoomSpatialNeeds::Queries,
    );
    let mover = crate::mover::Mover::new(
        Default::default(),
        Arc::new(crate::contact_world::ContactWorld::new(Vec::new()).unwrap()),
        [7.0, 0.0, 0.0],
        0,
        0x18,
    )
    .unwrap();
    room.spawn_player_body(crate::game_combat::PlayerBodyState::new(
        crate::game_replication::BodyId {
            entity: killer,
            generation: 1,
        },
        0xa000_8000,
        0,
        0,
        0,
        mover,
        None,
        100,
        None,
    ))
    .unwrap();
    room.prepare_spatial_frame(100).unwrap();
    let frame = room.spatial_frame().unwrap();
    let mut faults = Vec::new();
    let mut heroes = 0;
    for (&body, definition) in catalog.graphs.bodies() {
        let Some(hero) = definition
            .hero
            .as_deref()
            .and_then(|hero| u64::from_str_radix(hero.trim_start_matches("0x"), 16).ok())
        else {
            continue;
        };
        for tagged in [false, true] {
            let mut bot = Bot::practice_target(
                crate::game_bots::BOT_ENTITY,
                hero,
                body,
                definition.name.clone(),
                200.0,
                [0.0, 0.0, 0.0],
                0.0,
                Default::default(),
                100,
            );
            bot.slot = Some(3);
            let mut script =
                StockBotScript::start(&catalog, &bot, 100, BodyEntry::Initial).unwrap();
            script.set_spatial_frame(Arc::clone(&frame));
            for tick in 101..=130 {
                script.advance(tick, &bot);
            }
            assert!(!script.faulted, "{} faulted while alive", definition.name);
            let mut tags = crate::game_hitscan::DamageTags::EMPTY;
            if tagged {
                assert!(tags.push(WEAPON_HIT_TAG));
            }
            let impact = crate::game_hitscan::Impact {
                boost_sources: Default::default(),
                tags,
                entity: bot.entity,
                distance: 7.0,
                damage: 70.0,
                critical: false,
                loadout: None,
                impulse: None,
                geometry: None,
            };
            script.on_death(
                Death {
                    time: 131.0 * f64::from(FRAME_MS as u32) / 1000.0,
                    frame: 131,
                    killer,
                },
                Some(&impact),
            );
            if script.faulted {
                faults.push(format!(
                    "{} (tagged: {tagged}): {:?}",
                    definition.name,
                    script.component.snapshot().map(|snapshot| snapshot
                        .diagnostics
                        .iter()
                        .filter(|diagnostic| !diagnostic.server_only)
                        .cloned()
                        .collect::<Vec<_>>())
                ));
            }
        }
        heroes += 1;
    }
    assert!(heroes > 20, "only {heroes} hero bodies in the pack");
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
