use super::*;
use crate::game_combat::{
    BOT_RESPAWN_TIME,
    tests::{fixture_bots, fixture_ground},
};
use crate::game_combat::{RoomScriptRequests, script_requests::MAX_BODY_SCRIPT_REQUESTS};
use std::sync::Arc;

#[test]
fn contact_damage_and_impulse_follow_room_team_wall_and_body_admission() {
    use crate::{mover_settings::MoverCatalog, script_graph::RoomSpatialNeeds};
    let bots = fixture_bots();
    let (source, target) = (bots[0].entity, bots[1].entity);
    for free_for_all in [false, true] {
        let mut room = RoomSimulation::new(fixture_bots()).unwrap();
        room.enable_spatial_queries(
            free_for_all,
            Arc::new(fixture_ground()),
            RoomSpatialNeeds::Queries,
        );
        room.enable_spatial_actor_rays(Arc::new(MoverCatalog::with_entries([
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
        ])));
        let tick = 7;
        room.prepare_spatial_frame(tick).unwrap();
        let frame = &room.spatial().spatial_frame.as_ref().unwrap().1;
        let targets = frame
            .hostile_contact_targets(source, [2.0, 0.5, 0.0], [1.0, 0.5, 0.0], 0.25, 0x18)
            .unwrap();
        assert_eq!(
            targets
                .iter()
                .map(|target| target.entity)
                .collect::<Vec<_>>(),
            if free_for_all { vec![target] } else { vec![] }
        );
        if !free_for_all {
            continue;
        }
        assert!(
            frame
                .hostile_contact_targets(source, [2.0, 0.5, 0.0], [-3.0, 0.5, 0.25], 0.25, 0x18)
                .unwrap()
                .is_empty()
        );
        let mut requests = RoomScriptRequests::default();
        assert!(!requests.queue_contact_damage(
            frame,
            tick,
            25.0,
            &[(target, None), (target, None)]
        ));
        assert!(requests.queue_contact_damage(
            frame,
            tick,
            25.0,
            &[(target, Some([5.0, 2.0, 0.0]))]
        ));
        let source = room.sample_health_body(source).unwrap();
        let [effect] = requests.take().try_into().ok().unwrap();
        room.settle_script_request(effect, source, tick, Duration::ZERO)
            .unwrap();
        assert_eq!(room.body_healths().unwrap()[&target], 75.0);
        assert!(
            room.state_mut(target)
                .unwrap()
                .unwrap()
                .bot
                .has_combat_motion()
        );
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires tagged 104319 Practice Range graphs and authored static ray profiles"]
fn prepared_stock_quick_melee_reapplies_damage_and_knockback_each_swing() {
    use crate::{
        commands::Command,
        game_clock::FIRST_TICK,
        game_combat::{PlayerBodyState, script_eye_position},
        game_combat_messages::CombatNotice,
        game_content::GameMap,
        game_heroes::SOLDIER,
        game_instance::RETAIL_QUANTA,
        game_replication::{BodyId, BodyStep},
        match_scene::team_bit,
        script_player::OwnerBodySpawn,
        script_snapshot_wire::View,
    };

    let _path = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let mut scene = assets.prepare(GameMap::practice_range()).unwrap();
    scene.clear_scripted_bots_for_test();
    let hero = assets.heroes().get(SOLDIER).unwrap();
    let mut mover = scene.player_spawn_mover(hero.body, 0).unwrap();
    let owner = 0xa000_0100;
    let id = BodyId {
        entity: owner + 1,
        generation: 1,
    };
    let spawn = OwnerBodySpawn {
        slot: 0,
        controller: owner,
        entity: id.entity,
        body_filter: team_bit(0).unwrap(),
        frame: FIRST_TICK,
        pose: mover.pose(),
        eye_position: script_eye_position(hero.guid, &mover),
        skin: 0,
        quanta: RETAIL_QUANTA,
    };
    let mut runtime = scene.owner_body_runtime(hero, spawn).unwrap().unwrap();
    let source_pose = scene.player_spawn_mover(hero.body, 0).unwrap();
    let room = scene.simulation_mut();
    room.spawn_player_body(PlayerBodyState::new(
        id,
        owner,
        0,
        0,
        hero.guid,
        source_pose,
        None,
        FIRST_TICK,
        None,
    ))
    .unwrap();
    let target = room
        .bodies()
        .unwrap()
        .find(|bot| bot.spawn.team == 1)
        .unwrap()
        .entity;
    let [x, y, z] = mover.pose().position;
    let in_range = [x - 1.5, y, z];
    let bot = room.body_mut(target).unwrap();
    bot.position = in_range;
    // The source is near level geometry. Isolate capsule movement from that
    // obstruction while keeping the map's authored combat line-of-sight.
    bot.attach_collision(
        &crate::mover_settings::MoverSettings::default(),
        Arc::new(crate::contact_world::ContactWorld::new(Vec::new()).unwrap()),
        0x10,
        |_, _, _, _| Some(y),
    );
    let health = room.body_healths().unwrap()[&target];
    let patrol = crate::patrol_script::PatrolScript::load().unwrap();
    let mut hit_frames = Vec::new();
    let mut displaced_frames = Vec::new();
    let mut pending_knockback = None;
    for dt in 1..250 {
        let frame = FIRST_TICK + dt;
        if let Some((hit_frame, before)) = pending_knockback.take() {
            scene.step_bots(frame, &patrol).unwrap();
            let bot = scene.simulation_mut().body_mut(target).unwrap();
            assert!(
                bot.position[0] < before,
                "frame {frame}: before x={before}, after={:?}, velocity={:?}",
                bot.position,
                bot.velocity
            );
            displaced_frames.push(hit_frame);
        }
        if matches!(dt, 120 | 220) {
            // Reset the same body's pose to isolate reactivation from range.
            let bot = scene.simulation_mut().body_mut(target).unwrap();
            bot.clear_velocity_changes();
            bot.velocity = [0.0; 3];
            bot.position = if dt == 120 { in_range } else { [x - 8.0, y, z] };
        }
        let command = Command {
            frame,
            yaw: -16384,
            buttons: if matches!(dt, 20 | 120 | 220) {
                0x800
            } else {
                0
            },
            ..Command::default()
        };
        mover
            .step(scene.movement_index(), command, 0.016, |_, _| {})
            .unwrap();
        let room = scene.simulation_mut();
        room.prepare_spatial_frame(frame).unwrap();
        runtime.set_spatial_frame(Arc::clone(
            &room.spatial().spatial_frame.as_ref().unwrap().1,
        ));
        runtime.advance(command, &mover, BodyStep::Posed).unwrap();
        let source = room.sample_health_body(id.entity).unwrap();
        let requests = runtime.take_script_requests();
        let snapshot = runtime.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "frame {frame}: {:?}",
            snapshot.diagnostics
        );
        if !requests.is_empty() {
            for view in [View::Owner, View::Observer] {
                runtime.encoder().project(snapshot, view).unwrap();
            }
        }
        for effect in requests {
            let before_health = room.body_healths().unwrap()[&target];
            room.settle_script_request(effect, source, frame, Duration::ZERO)
                .unwrap();
            if room.body_healths().unwrap()[&target] < before_health {
                hit_frames.push(frame);
                let bot = room.body_mut(target).unwrap();
                assert!(
                    bot.has_combat_motion(),
                    "frame {frame}: melee impulse was not queued (target_health={:?})",
                    room.body_healths().unwrap().get(&target)
                );
                pending_knockback = Some((frame, bot.position[0]));
            }
        }
    }
    let room = scene.simulation_mut();
    assert_eq!(hit_frames.len(), 2);
    assert_eq!(displaced_frames, hit_frames);
    assert_eq!(room.body_healths().unwrap()[&target], health - 60.0);
    let all_cues = room.take_player_cues();
    let cues: Vec<_> = all_cues
        .into_iter()
        .filter(|cue| {
            if matches!(cue.notice, CombatNotice::Hit { .. }) {
                true
            } else {
                assert!(
                    matches!(cue.notice, CombatNotice::Voice { .. }),
                    "unexpected non-hit cue: {:?}",
                    cue.notice
                );
                false
            }
        })
        .collect();
    assert_eq!(cues.len(), hit_frames.len());
    for (cue, shot_frame) in cues.into_iter().zip(hit_frames) {
        assert_eq!(cue.owner, owner);
        assert_eq!(cue.listener, id);
        assert_eq!(
            cue.notice,
            CombatNotice::Hit {
                target,
                dealt: 30.0,
                critical: false,
                killed: false,
                shot_frame,
            }
        );
    }
}

#[test]
fn tagged_shield_damage_uses_the_room_balance_at_settlement() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/tagged-shield-damage-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let mut tags = crate::script_init::HitTags::EMPTY;
    for tag in input["shield_hit_tags"].as_array().unwrap() {
        assert!(tags.push(orpheus_core::parse_guid(tag.as_str().unwrap()).unwrap()));
    }
    let bots = fixture_bots();
    let target = bots[1].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    room.enable_spatial_queries(
        false,
        Arc::new(fixture_ground()),
        crate::script_graph::RoomSpatialNeeds::Queries,
    );
    let tick = 3;
    room.prepare_spatial_frame(tick).unwrap();
    let frame = room.spatial_frame().unwrap();
    let mut requests = RoomScriptRequests::default();
    let pulse = input["pulse"].as_f64().unwrap();
    assert!(requests.queue_health_with_tags(&frame, target, -pulse, tags));
    assert!(requests.queue_health_with_tags(&frame, target, -pulse, tags));
    let body = &mut room.state_mut(target).unwrap().unwrap().vitals;
    let before = body.total();
    let new_shield = input["timed_shields"].as_f64().unwrap();
    let handle = body
        .add_timed_pool(crate::vitals::PoolKind::Shields, new_shield, new_shield)
        .unwrap();
    room.settle_test_script_requests(target, requests.take(), tick)
        .unwrap();
    let body = &room.state_mut(target).unwrap().unwrap().vitals;
    assert_eq!(body.pool_current(handle), Some(0.0));
    assert_eq!(body.total(), before);
    assert!(body.death().is_none());
}

#[test]
fn authored_health_settlement_uses_bot_health_and_death_lifecycle() {
    let bots = fixture_bots();
    let source = bots[0].entity;
    let target = bots[1].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    let source_body = room.sample_health_body(source).unwrap();
    room.enable_spatial_queries(
        false,
        Arc::new(fixture_ground()),
        crate::script_graph::RoomSpatialNeeds::Queries,
    );
    let tick = 3;
    let now = Duration::from_millis(48);
    room.prepare_spatial_frame(tick).unwrap();
    let frame = Arc::clone(&room.spatial().spatial_frame.as_ref().unwrap().1);
    let mut requests = RoomScriptRequests::default();
    assert!(!requests.queue_health(&frame, target, f64::NAN));
    assert!(!requests.queue_health(&frame, target, 0.0));
    assert!(!requests.queue_health(&frame, 0, 1.0));

    for (amount, expected, changed) in [
        (-25.0, 75.0, true),
        (f64::MAX, 100.0, true),
        (-200.0, 0.0, true),
        (100.0, 0.0, false),
    ] {
        assert!(requests.queue_health(&frame, target, amount));
        for request in requests.take() {
            room.settle_script_request(request, source_body, tick, now)
                .unwrap();
        }
        assert_eq!(room.body_healths().unwrap()[&target], expected);
        let updates = room.take_scripted_health();
        assert_eq!(updates.len(), usize::from(changed));
        assert!(updates.iter().all(|update| update.entity == target));
    }
    let (death, respawn) = room.observed_bot_death(target).unwrap().unwrap();
    assert_eq!(death.killer, source);
    assert_eq!(death.frame, tick);
    assert_eq!(respawn, now + BOT_RESPAWN_TIME);
}

#[test]
fn scripted_kill_respawns_once_when_combat_is_inactive() {
    #[derive(serde::Deserialize)]
    struct Contract {
        schema_version: u32,
        input: Input,
        expected: Expected,
    }
    #[derive(serde::Deserialize)]
    struct Input {
        kill_tick: u32,
        kill_time_ms: u64,
        health_change: f64,
    }
    #[derive(serde::Deserialize)]
    struct Expected {
        replacement_counts: [usize; 3],
        fresh_health: f64,
    }

    let contract: Contract = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/training-bot-scripted-respawn-v1.json"
    ))
    .unwrap();
    assert_eq!(contract.schema_version, 1);
    let tick = contract.input.kill_tick;
    let now = Duration::from_millis(contract.input.kill_time_ms);
    let due = now + BOT_RESPAWN_TIME;
    let one_ns = Duration::from_nanos(1);
    let [before_due, at_due, after_due] = contract.expected.replacement_counts;

    let bots = fixture_bots();
    let source = bots[0].entity;
    let target = bots[1].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    let source_body = room.sample_health_body(source).unwrap();
    let target_body = room.sample_health_body(target).unwrap();
    let ground = Arc::new(fixture_ground());
    let movers = crate::mover_settings::MoverCatalog::with_entries([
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
    ]);
    let queries = crate::scene_assets::BotQueries::new(false, &movers, &ground, None);
    room.enable_spatial_queries(
        false,
        Arc::clone(&ground),
        crate::script_graph::RoomSpatialNeeds::Queries,
    );
    room.prepare_spatial_frame(tick).unwrap();

    let mut requests = RoomScriptRequests::default();
    let frame = &room.spatial().spatial_frame.as_ref().unwrap().1;
    assert!(requests.queue_health(frame, target, contract.input.health_change));
    for request in requests.take() {
        room.settle_script_request(request, source_body, tick, now)
            .unwrap();
    }
    assert_eq!(room.observed_bot_death(target).unwrap().unwrap().1, due);
    assert!(!room.config().combat_active);

    let early = room.finish_tick(&queries, tick + 1, due - one_ns).unwrap();
    assert_eq!(early.len(), before_due);
    assert!(room.sample_health_body(target) == Some(target_body));

    let replacements = room.finish_tick(&queries, tick + 2, due).unwrap();
    assert_eq!(replacements.len(), at_due);
    let [replacement] = replacements.as_slice() else {
        panic!("expected one replacement at the respawn deadline");
    };
    assert_eq!(replacement.retired, target);
    let fresh = replacement.created.entity;
    assert_ne!(fresh, target);
    assert!(matches!(
        &replacement.created.operation,
        Some(Operation::Create(_))
    ));
    assert!(room.sample_health_body(target).is_none());
    assert!(room.world.get_entity(target_body.entity).is_err());
    let fresh_body = room.sample_health_body(fresh).unwrap();
    assert_ne!(fresh_body.entity, target_body.entity);
    assert_eq!(
        room.body_healths().unwrap()[&fresh],
        contract.expected.fresh_health
    );

    let repeated = room.finish_tick(&queries, tick + 3, due + one_ns).unwrap();
    assert_eq!(repeated.len(), after_due);
    assert!(room.sample_health_body(fresh) == Some(fresh_body));
    assert!(room.sample_health_body(source) == Some(source_body));
    assert!(!room.config().combat_active);
}

#[test]
fn authored_health_queue_has_a_body_local_limit() {
    let bots = fixture_bots();
    let target = bots[0].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    room.enable_spatial_queries(
        false,
        Arc::new(fixture_ground()),
        crate::script_graph::RoomSpatialNeeds::Queries,
    );
    room.prepare_spatial_frame(3).unwrap();
    let frame = &room.spatial().spatial_frame.as_ref().unwrap().1;
    let mut requests = RoomScriptRequests::default();
    for _ in 0..MAX_BODY_SCRIPT_REQUESTS {
        assert!(requests.queue_health(frame, target, -1.0));
    }
    assert!(!requests.queue_health(frame, target, -1.0));
    assert_eq!(requests.take().len(), MAX_BODY_SCRIPT_REQUESTS);
    assert!(requests.queue_health(frame, target, -1.0));
}

#[test]
fn admitted_health_batches_keep_order_and_skip_replaced_targets_at_settlement() {
    use crate::game_combat::BotState;

    let bots = fixture_bots();
    let first = bots[0].entity;
    let second = bots[1].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    let source = room.sample_health_body(first).unwrap();
    room.enable_spatial_queries(
        false,
        Arc::new(fixture_ground()),
        crate::script_graph::RoomSpatialNeeds::Queries,
    );
    let mut requests = RoomScriptRequests::default();
    let tick = 3;
    let now = Duration::from_millis(48);
    room.prepare_spatial_frame(tick).unwrap();
    let frame = &room.spatial().spatial_frame.as_ref().unwrap().1;
    assert!(requests.queue_health_changes(frame, &[(second, -20.0), (first, -10.0)]));
    assert_eq!(room.body_healths().unwrap()[&first], 100.0);
    assert_eq!(room.body_healths().unwrap()[&second], 100.0);
    for request in requests.take() {
        room.settle_script_request(request, source, tick, now)
            .unwrap();
    }
    assert_eq!(
        room.take_scripted_health()
            .into_iter()
            .map(|update| update.entity)
            .collect::<Vec<_>>(),
        [second, first],
    );

    room.prepare_spatial_frame(tick + 1).unwrap();
    let frame = &room.spatial().spatial_frame.as_ref().unwrap().1;
    assert!(requests.queue_health_changes(frame, &[(second, 10.0), (first, -5.0)]));
    // Model replacement between admission and settlement while keeping the public ID.
    let previous = room.actors_index().by_wire[&second];
    let body = room.world.entity_mut(previous).take::<BotState>().unwrap();
    assert!(room.world.despawn(previous));
    let replacement = room.world.spawn(body).id();
    assert_ne!(previous, replacement);
    assert_eq!(
        room.actors_index_mut().by_wire.insert(second, replacement),
        Some(previous)
    );
    for request in requests.take() {
        room.settle_script_request(request, source, tick + 1, now)
            .unwrap();
    }
    assert_eq!(room.body_healths().unwrap()[&first], 85.0);
    assert_eq!(room.body_healths().unwrap()[&second], 80.0);
    let updates = room.take_scripted_health();
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].entity, first);
}

#[test]
fn scripted_health_damage_emits_bot_and_player_hurt_voice_cues_and_ignores_heal() {
    use crate::{
        combat_voice::CombatVoiceCatalog, contact_world::ContactWorld,
        game_combat::PlayerBodyState, game_heroes::SOLDIER, game_replication::BodyId, mover::Mover,
        mover_settings::MoverSettings, script_player::fixture_body_factory,
    };

    let bots = fixture_bots();
    let bot = bots[1].entity;
    let npc_attacker = bots[0].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    let (factory, spawn) = fixture_body_factory();
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        spawn.pose.position,
        0,
        0x08,
    )
    .unwrap();
    let player = BodyId {
        entity: spawn.entity,
        generation: 1,
    };
    room.spawn_player_body(PlayerBodyState::new(
        player,
        spawn.controller,
        spawn.slot,
        0,
        SOLDIER,
        mover,
        Some(Box::new(factory.start(spawn).unwrap())),
        spawn.frame,
        None,
    ))
    .unwrap();
    let catalog = CombatVoiceCatalog::from_json(
        r#"{
            "hurt_cooldown_ticks": 5,
            "hurt": {
                "minor": { "stimulus": "0x0EE0000000000003", "lines": ["0x0760000000000006"] },
                "bot_death": { "stimulus": "0x0EE0000000000001", "lines": ["0x076000000000819E"] }
            }
        }"#,
    )
    .unwrap();
    room.set_combat_voice(Arc::new(catalog));

    let dealer = Death {
        time: 0.1,
        frame: 10,
        killer: player.entity,
    };
    assert!(
        room.settle_health(
            bot,
            HealthEffect::Damage(10.0),
            Death {
                killer: npc_attacker,
                ..dealer
            },
            Duration::from_millis(155),
        )
        .unwrap()
    );
    assert!(room.take_player_cues().is_empty());
    assert!(
        room.settle_health(
            bot,
            HealthEffect::Damage(20.0),
            dealer,
            Duration::from_millis(160)
        )
        .unwrap()
    );
    // Heal never emits a hurt cue even after cooldown.
    assert!(
        room.settle_health(
            bot,
            HealthEffect::Heal(5.0),
            Death {
                frame: 20,
                ..dealer
            },
            Duration::from_millis(320),
        )
        .unwrap()
    );
    assert!(
        room.settle_health(
            player.entity,
            HealthEffect::Damage(25.0),
            Death {
                killer: bot,
                frame: 11,
                time: 0.176,
            },
            Duration::from_millis(176),
        )
        .unwrap()
    );

    let cues = room.take_player_cues();
    assert_eq!(cues.len(), 2);
    assert_eq!(
        cues[0].notice,
        crate::game_combat_messages::CombatNotice::Voice {
            anchor: bot,
            speaker: bot,
            listener: player.entity,
            stimulus: 0x0EE0_0000_0000_0003,
            line: 0x0760_0000_0000_0006,
        }
    );
    assert_eq!(
        cues[1].notice,
        crate::game_combat_messages::CombatNotice::Voice {
            anchor: player.entity,
            speaker: player.entity,
            listener: player.entity,
            stimulus: 0x0EE0_0000_0000_0003,
            line: 0x0760_0000_0000_0006,
        }
    );
}

#[test]
fn crit_immune_target_suppresses_critical_damage_and_critical_notice_flag() {
    use crate::contact_world::ContactWorld;
    use crate::game_combat::player::PlayerBodyState;
    use crate::game_combat_messages::CombatNotice;
    use crate::game_hitscan::Impact;
    use crate::mover::Mover;
    use crate::mover_settings::MoverSettings;
    use crate::room_script_world::components::ScriptTagsAndModsComponent;
    use crate::script_codecs::CodecTable;
    use crate::script_graph::GraphStore;
    use crate::script_init::{CombatModEntry, HitTags, Site};
    use crate::vitals::ArmorRule;

    let shooter_hero = 0x02e0_0000_0000_000a_u64;
    let shooter_body = 0x0400_0000_0000_000a_u64;
    let target_hero = 0x02e0_0000_0000_000b_u64;
    let target_body = 0x0400_0000_0000_000b_u64;
    let prof_25 = 0x03b0_0000_0000_0025_u64;
    let prof_10 = 0x03b0_0000_0000_0010_u64;

    let bundle = serde_json::json!({
        "version": 1,
        "missing": [],
        "critical_profiles": {
            "0x03B0000000000025": { "multiplier": 2.5 },
            "0x03B0000000000010": { "multiplier": 1.0 }
        },
        "bodies": {
            "0x040000000000000A": {
                "name": "Sniper",
                "weapons": [],
                "components": [],
                "graphs": [],
                "critical_profile": "0x03B0000000000025"
            },
            "0x040000000000000B": {
                "name": "Fortified",
                "weapons": [],
                "components": [],
                "graphs": [],
                "critical_profile": "0x03B0000000000025"
            }
        },
        "entities": {},
        "graphs": []
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    let codecs = Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap());

    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.config_mut().script_graphs = Some((Arc::clone(&graphs), 0));
    room.enable_stock_bot_scripts(graphs, codecs, 1);

    let spawn = |room: &mut RoomSimulation, entity, owner, slot, team, hero, body| {
        let mover = Mover::new(
            MoverSettings::default(),
            Arc::new(ContactWorld::new(Vec::new()).unwrap()),
            [0.0, 0.0, 0.0],
            0,
            8,
        )
        .unwrap();
        let id = crate::game_replication::BodyId {
            entity,
            generation: 1,
        };
        let mut state = PlayerBodyState::new(id, owner, slot, team, hero, mover, None, 1, None);
        state.body_template = body;
        state.set_test_halted_vitals(crate::vitals::Vitals::new(400.0, 0.0, 0.0));
        room.spawn_player_body(state).unwrap();
        id
    };
    let shooter = spawn(&mut room, 0xa000_0101, 1, 0, 0, shooter_hero, shooter_body);
    let target = spawn(&mut room, 0xa000_0202, 2, 1, 1, target_hero, target_body);

    // Confirm actor_body_definition returns body_template (0x0400...), not hero (0x02E0...).
    assert_eq!(room.actor_body_definition(shooter.entity), shooter_body);

    // Attach 1.0x crit-immune override profile to the target via ScriptTagsAndModsComponent.
    let target_ent = *room
        .actors_index()
        .players_by_wire
        .get(&target.entity)
        .unwrap();
    let mut tags = ScriptTagsAndModsComponent::default();
    tags.combat_mods.insert(
        Site {
            entity: target.entity,
            instance: 1,
            graph: 1,
            node: Some(1),
        },
        CombatModEntry {
            stat: 0,
            multiplicative: false,
            value: 0.0,
            cc_immune: false,
            critical_profile: Some(prof_10),
        },
    );
    room.world.entity_mut(target_ent).insert(tags);
    assert!(prof_25 != prof_10);

    // Verify 300 headshot scales by 1.0 / 2.5 = 0.4 -> 120 body damage, and critical flag is false.
    let mult = room
        .actor_critical_profile_multiplier(shooter.entity, target.entity)
        .unwrap();
    assert!((mult - 0.4).abs() < 1e-6);

    let impact = Impact {
        boost_sources: Default::default(),
        tags: HitTags::EMPTY,
        entity: target.entity,
        distance: 10.0,
        damage: 300.0,
        critical: true,
        loadout: None,
        impulse: None,
        geometry: None,
    };
    let hit = room
        .apply_player_impact_with_armor(
            shooter.entity,
            10,
            crate::game_combat::ShotContext {
                team: 0,
                quanta: 0,
                tick: 10,
                now: Duration::from_millis(160),
            },
            &impact,
            ArmorRule::Standard,
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        hit.notices[0],
        Some(CombatNotice::Hit {
            target: target.entity,
            dealt: 120.0,
            critical: false,
            killed: false,
            shot_frame: 10,
        })
    );
}
