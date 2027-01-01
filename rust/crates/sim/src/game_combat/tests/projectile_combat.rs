use super::*;

#[test]
fn room_messages_and_host_health_events_reach_npc_bodies_on_their_next_frames() {
    use crate::{
        game_clock::TICK_PERIOD,
        game_pools::HealthPools,
        mover_settings::MoverCatalog,
        npc_catalog::NpcDefinition,
        script_codecs::CodecTable,
        script_enemy::EnemySpawn,
        script_graph::GraphStore,
        script_init::{CreationKind, EntityCreation, RoomMessage},
        script_wire::{Value, Variables},
    };
    use serde_json::json;

    const HERO: u64 = 0x02e0_0000_0050_0101;
    const BODY: u64 = 0x0400_0000_0050_0102;
    const MESSAGE: u64 = 71;
    const SENDER_SLOT: u32 = 7;
    const PAYLOAD_SLOT: u32 = 8;
    const PARAMETER: u32 = 9;
    const HOST_DELTA_SLOT: u32 = 18;
    const ADMITTED_SLOT: u32 = 19;
    const CONTROL_SLOT: u32 = 20;
    const EXCLUDED_TAG: &str = "0x0D60000000500114";

    let entity_var = |id| json!({"$":"STUConfigVarDynamic","m_identifier":id,"m_60DB8F99":true});
    let priority = json!({"level":3,"above_equals":false});
    let variable = json!({"scope":"entity","id":CONTROL_SLOT});
    let nodes = [
        json!({
            "pos":0,"uid":0,"rid":0,"remote":-1,"state":null,
            "class":"STUStatescriptEntryGameMessage","server_only":true,"client_only":false,
            "room_message_entry":true,"fields":{
                "m_gameMessage":{"m_gameMessage":format!("0x{MESSAGE:016X}")},
                "m_B60ABDA4":entity_var(SENDER_SLOT),
                "m_params":[{"m_B5051BCE":format!("0x{PARAMETER:016X}"),
                    "m_out_Var":entity_var(PAYLOAD_SLOT)}],
                "m_outPlug":{"$":"Plug","links":[[4,"m_inPlug"]]}
            }
        }),
        json!({
            "pos":1,"uid":1,"rid":1,"remote":-1,"state":null,
            "class":"EntryHostEvent","server_only":true,"client_only":false,
            "host_event_entry":"health_applied","fields":{
                "m_params":[{"m_B5051BCE":"0x0000000000000003",
                    "m_out_Var":entity_var(HOST_DELTA_SLOT)}],
                "m_outPlug":{"$":"Plug","links":[]}
            }
        }),
        json!({
            "pos":2,"uid":2,"rid":2,"remote":-1,"state":0,
            "class":"authored.input_lock","server_only":true,"client_only":false,
            "state_behavior":"button_lock","fields":{"button":1}
        }),
        json!({
            "pos":3,"uid":3,"rid":3,"remote":-1,"state":1,
            "class":"authored.speed_scale","server_only":true,"client_only":false,
            "state_behavior":"movement_scale","fields":{"factor":0.5}
        }),
        json!({
            "pos":4,"uid":4,"rid":4,"remote":-1,"state":null,
            "class":"authored.sender_filter","server_only":true,"client_only":false,
            "action_behavior":"branch","fields":{
                "m_condition":{"$":"EntityMatches","entity":entity_var(SENDER_SLOT),
                    "filter":{"alive":true,"tags":{"none":[EXCLUDED_TAG]}}},
                "m_truePlug":{"$":"Plug","links":[[5,"m_inPlug"]]},
                "m_falsePlug":{"$":"Plug","links":[]}
            }
        }),
        json!({
            "pos":5,"uid":5,"rid":5,"remote":-1,"state":null,
            "class":"authored.priority_gate","server_only":true,"client_only":false,
            "action_behavior":"branch","fields":{
                "m_condition":{"$":"StackAllows","variable":variable,"priority":priority},
                "m_truePlug":{"$":"Plug","links":[[6,"m_beginPlug"],[7,"m_inPlug"]]},
                "m_falsePlug":{"$":"Plug","links":[]}
            }
        }),
        json!({
            "pos":6,"uid":6,"rid":6,"remote":-1,"state":2,
            "class":"authored.control_claim","server_only":true,"client_only":false,
            "state_behavior":"stack_claim","fields":{
                "variable":variable,"priority":priority,"value":true,"duration_frames":2,
                "m_topSubgraphPlug":{"$":"Plug","links":[[2,"m_beginPlug"],[3,"m_beginPlug"]],
                    "m_FF3DAF1E":[0,1]}
            }
        }),
        json!({
            "pos":7,"uid":7,"rid":7,"remote":-1,"state":null,
            "class":"STUStatescriptActionSetVar","server_only":true,"client_only":false,
            "fields":{"m_value":entity_var(PAYLOAD_SLOT),"m_out_Var":entity_var(ADMITTED_SLOT)}
        }),
    ];
    let bundle = json!({
        "version":1,"bodies":{},"missing":[],
        "graphs":[{
            "index":123,"items":8,"states":[2,3,6],"entries":[0,1],"remote":[],"sync_vars":[],
            "fields":{},"containers":{},"unknown_nodes":[],
            "header":{"m_nodesBitCount":4,"m_statesBitCount":4,
                "m_remoteSyncNodesBitCount":4,"m_syncVarsBitCount":4},
            "nodes":nodes
        }],
        "junkenstein":{
            "pairs":{"0x02E0000000500101":{"body":"0x0400000000500102",
                "controller":"0x0400000000500103"}},
            "entities":{
                "0x0400000000500102":{"hero":"0x02E0000000500101","name":"Body",
                    "manager":null,"weapons":[],"target_tags":[],"graphs":[{"graph":123,"m_75408640":0}]},
                "0x0400000000500103":{"hero":null,"name":"Controller",
                    "manager":null,"weapons":[],"graphs":[{"graph":123,"m_75408640":0}]}
            }
        }
    });
    let load = |bundle: &serde_json::Value| {
        Arc::new(GraphStore::from_json(&serde_json::to_vec(bundle).unwrap()).unwrap())
    };
    let graphs = load(&bundle);
    let mut tagged_bundle = bundle;
    tagged_bundle["junkenstein"]["entities"]["0x0400000000500102"]["target_tags"] =
        json!([EXCLUDED_TAG]);
    let tagged_graphs = load(&tagged_bundle);
    let codecs = Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap());
    let definition = NpcDefinition {
        hero: HERO,
        body: BODY,
        name: "Message test".into(),
        pools: HealthPools {
            health: 100.0,
            armour: 0.0,
            shields: 0.0,
        },
    };
    let request = EntityCreation {
        position: [1.0, 2.0, 3.0],
        kind: CreationKind::Hero {
            hero: HERO,
            team: 1,
            yaw: 0.0,
            flags: [Value::Bool(false), Value::Bool(false)],
            controller: None,
            skin: None,
        },
    };
    let context = FIXTURE_CONTEXT;
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let mut spawn = |graphs| {
        room.create_enemy(EnemySpawn {
            graphs,
            codecs: Arc::clone(&codecs),
            definition: &definition,
            request: &request,
            mode: 0,
            mode_variables: Arc::new(Variables::new()),
            tick: context.tick,
            walk: crate::game_bots::BotWalk::default(),
            gate: None,
        })
        .unwrap()
    };
    let sender = spawn(Arc::clone(&graphs));
    let receiver = spawn(Arc::clone(&graphs));
    let excluded_sender = spawn(tagged_graphs);
    let ground = Arc::new(fixture_ground());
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
            0x0400_0000_0050_0102,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0050_0202,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0052_0402,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0000_16be,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0000_0000_0000_0002,
            crate::mover_settings::MoverSettings::default(),
        ),
    ]);
    let queries = BotQueries::new(false, &movers, &ground, None);
    let needs = graphs.room_spatial_needs();
    assert_eq!(needs, crate::script_graph::RoomSpatialNeeds::EntityTags);
    room.enable_spatial_queries(false, Arc::clone(&ground), needs);
    room.prepare_spatial_frame(context.tick).unwrap();

    let stage = |room: &RoomSimulation, payload| {
        let frame = &room.spatial().spatial_frame.as_ref().unwrap().1;
        let mut outbox = RoomScriptRequests::default();
        let message = RoomMessage {
            id: MESSAGE,
            parameters: Variables::from([(PARAMETER, Value::Integer(payload))]),
        };
        assert!(!outbox.queue_message(frame, receiver + 1, message.clone()));
        assert!(outbox.queue_message(frame, receiver, message));
        outbox.take().pop().unwrap()
    };
    let send = |room: &mut RoomSimulation, source, payload, when, now| {
        let envelope = stage(room, payload);
        room.settle_script_request(envelope, source, when, now)
            .unwrap();
    };
    let sender_body = room.sample_health_body(sender).unwrap();
    let excluded_body = room.sample_health_body(excluded_sender).unwrap();
    send(&mut room, sender_body, 17, context.tick, context.now);

    let observed = |room: &RoomSimulation, wire, controller| {
        let enemy = state(room, wire).unwrap().enemy.as_ref().unwrap();
        assert_eq!(enemy.fault, None);
        let component = if controller {
            &enemy.scripts.controller
        } else {
            &enemy.scripts.body
        };
        let variables = &component.snapshot().unwrap().variables;
        (
            variables.get(&SENDER_SLOT).cloned(),
            variables.get(&PAYLOAD_SLOT).cloned(),
            variables.get(&ADMITTED_SLOT).cloned(),
        )
    };
    let lock_active = |room: &RoomSimulation, wire, controller| {
        let enemy = state(room, wire).unwrap().enemy.as_ref().unwrap();
        let component = if controller {
            &enemy.scripts.controller
        } else {
            &enemy.scripts.body
        };
        component.snapshot().unwrap().instances[&1]
            .states
            .get(&0)
            .is_some_and(|state| state.active)
    };
    let speed_scale = |room: &RoomSimulation, wire, frame| {
        state(room, wire)
            .unwrap()
            .enemy
            .as_ref()
            .unwrap()
            .scripts
            .movement_speed_scale(frame)
    };
    assert!(!lock_active(&room, receiver, false));
    assert_eq!(observed(&room, receiver, false), (None, None, None));
    assert_eq!(speed_scale(&room, receiver, context.tick), 1.0);
    room.finish_tick(&queries, context.tick, context.now)
        .unwrap();
    assert!(!lock_active(&room, receiver, false));
    assert_eq!(observed(&room, receiver, false), (None, None, None));
    room.finish_tick(&queries, context.tick + 1, context.now + TICK_PERIOD)
        .unwrap();
    assert_eq!(
        observed(&room, receiver, false),
        (
            Some(Value::Entity(sender)),
            Some(Value::Integer(17)),
            Some(Value::Integer(17))
        )
    );
    assert_eq!(observed(&room, receiver, true), (None, None, None));
    assert_eq!(observed(&room, sender, false), (None, None, None));
    assert!(lock_active(&room, receiver, false));
    assert!(!lock_active(&room, receiver, true));
    assert!(!lock_active(&room, sender, false));
    assert_eq!(speed_scale(&room, receiver, context.tick + 1), 1.0);
    assert_eq!(speed_scale(&room, receiver, context.tick + 2), 0.5);
    assert_eq!(speed_scale(&room, sender, context.tick + 2), 1.0);

    let host_delta = |room: &RoomSimulation, wire| {
        let enemy = state(room, wire).unwrap().enemy.as_ref().unwrap();
        let delta = |component: &crate::script_init::Component| {
            component
                .snapshot()
                .unwrap()
                .variables
                .get(&HOST_DELTA_SLOT)
                .cloned()
        };
        (delta(&enemy.scripts.body), delta(&enemy.scripts.controller))
    };
    room.enable_host_health_events();
    let tick = context.tick + 2;
    let now = context.now + 2 * TICK_PERIOD;
    send(&mut room, sender_body, 18, tick - 1, now - TICK_PERIOD);
    room.settle_health(
        receiver,
        HealthEffect::Damage(25.0),
        crate::vitals::Death {
            time: now.as_secs_f64(),
            frame: tick,
            killer: sender,
        },
        now,
    )
    .unwrap();
    room.finish_tick(&queries, tick, now).unwrap();
    assert_eq!(host_delta(&room, receiver), (None, None));
    assert_eq!(host_delta(&room, sender), (None, None));
    assert_eq!(
        observed(&room, receiver, false),
        (
            Some(Value::Entity(sender)),
            Some(Value::Integer(18)),
            Some(Value::Integer(17))
        )
    );
    assert!(lock_active(&room, receiver, false));
    room.finish_tick(&queries, tick + 1, now + TICK_PERIOD)
        .unwrap();
    assert_eq!(
        host_delta(&room, receiver),
        (Some(Value::Float(-25.0)), None)
    );
    assert_eq!(host_delta(&room, sender), (Some(Value::Float(-25.0)), None));
    assert!(!lock_active(&room, receiver, false));
    assert_eq!(speed_scale(&room, receiver, tick + 1), 0.5);
    assert_eq!(speed_scale(&room, receiver, tick + 2), 1.0);

    send(&mut room, excluded_body, 19, tick + 1, now + TICK_PERIOD);
    room.finish_tick(&queries, tick + 2, now + 2 * TICK_PERIOD)
        .unwrap();
    assert_eq!(
        observed(&room, receiver, false),
        (
            Some(Value::Entity(excluded_sender)),
            Some(Value::Integer(19)),
            Some(Value::Integer(17))
        )
    );
    assert!(!lock_active(&room, receiver, false));
    assert_eq!(speed_scale(&room, receiver, tick + 3), 1.0);

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-room-message-v1.json"
    ))
    .unwrap();
    let generations = &fixture["native_sender_generation"];
    let stale = stage(&room, generations["stale_payload"].as_i64().unwrap());
    let previous = observed(&room, receiver, false);
    let body = room
        .world
        .entity_mut(sender_body.entity)
        .take::<BotState>()
        .unwrap();
    assert!(room.world.despawn(sender_body.entity));
    let replacement = room.world.spawn(body).id();
    assert_ne!(replacement, sender_body.entity);
    assert_eq!(
        room.actors_index_mut().by_wire.insert(sender, replacement),
        Some(sender_body.entity)
    );
    room.settle_script_request(stale, sender_body, tick + 2, now + 2 * TICK_PERIOD)
        .unwrap();
    room.finish_tick(&queries, tick + 3, now + 3 * TICK_PERIOD)
        .unwrap();
    assert_eq!(observed(&room, receiver, false), previous);

    let current = room.sample_health_body(sender).unwrap();
    let payload = generations["current_payload"].as_i64().unwrap();
    send(&mut room, current, payload, tick + 3, now + 3 * TICK_PERIOD);
    room.finish_tick(&queries, tick + 4, now + 4 * TICK_PERIOD)
        .unwrap();
    let (actual_sender, actual_payload, _) = observed(&room, receiver, false);
    assert_eq!(actual_sender, Some(Value::Entity(sender)));
    assert_eq!(actual_payload, Some(Value::Integer(payload)));
}

#[test]
fn corpse_health_is_available_after_live_target_selection_excludes_it() {
    let mut room = RoomSimulation::new(fixture_bots()).unwrap();
    let victim = room.living_enemies(0).unwrap().next().unwrap().0.entity;
    room.apply_bot_impact(
        7,
        FIXTURE_CONTEXT.tick,
        FIXTURE_CONTEXT,
        &fixture_impact(victim, 10000.0),
    )
    .unwrap()
    .unwrap();
    assert!(
        !room
            .living_enemies(0)
            .unwrap()
            .any(|(bot, _)| bot.entity == victim)
    );
    assert_eq!(room.body_healths().unwrap().get(&victim), Some(&0.0));
    room.respawn_due(
        FIXTURE_CONTEXT.tick + 1,
        FIXTURE_CONTEXT.now + BOT_RESPAWN_TIME,
    )
    .unwrap();
    assert!(!room.body_healths().unwrap().contains_key(&victim));
}
#[test]
fn scene_enemy_creation_is_atomic_and_retains_late_join_health_and_skin() {
    use crate::{
        script_enemy::{EnemySpawn, fixture},
        script_wire::Variables,
    };
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    for fail in [true, false, false] {
        let (graphs, codecs, definition, request) = fixture(fail);
        let next = room.actors_index().next_bot;
        let count = room.bodies().unwrap().len();
        let result = room.create_enemy(EnemySpawn {
            graphs,
            codecs,
            definition: &definition,
            request: &request,
            mode: 0x0230_0000_0000_019f,
            mode_variables: Arc::new(Variables::new()),
            tick: 1000,
            walk: crate::game_bots::BotWalk::default(),
            gate: None,
        });
        if fail {
            assert!(result.unwrap_err().starts_with("enemy controller startup:"));
            assert_eq!(room.actors_index().next_bot, next);
            assert_eq!(room.bodies().unwrap().len(), count);
            assert!(room.take_created().is_empty());
            continue;
        }
        let entity = result.unwrap();
        assert_eq!(entity, next);
        assert_eq!(room.actors_index().next_bot, next + 2);
        assert_eq!(room.bodies().unwrap().len(), count + 1);
        let updates = room.take_created();
        assert_eq!(updates.len(), 1);
        assert_eq!(room.initial_creates().unwrap().last().unwrap(), &updates[0]);
        let enemy = state(&room, entity).unwrap().enemy.as_ref().unwrap();
        assert_eq!(enemy.binding.controller, entity + 1);
        assert_eq!(
            enemy.scripts.controller.snapshot().unwrap().entity,
            entity + 1
        );
        assert_eq!(room.enemy_projections().unwrap().count(), count + 1);
        let hit = room
            .apply_bot_impact(1, 1000, FIXTURE_CONTEXT, &fixture_impact(entity, 500.0))
            .unwrap()
            .unwrap();
        assert!(matches!(
            hit.notices[0],
            Some(CombatNotice::Hit { killed: true, .. })
        ));
        assert!(state(&room, entity).unwrap().respawn_at.is_none());
        let late = room.initial_creates().unwrap().pop().unwrap();
        let Some(Operation::Create(create)) = late.operation else {
            panic!("late join create")
        };
        assert_eq!(create.skin.guid, 0x0b20_0000_0000_0010);
        assert_ne!(room.initial_creates().unwrap().last().unwrap(), &updates[0]);
    }
}

#[test]
fn npc_health_updates_keep_cleared_pool_slots_in_later_snapshots() {
    use crate::{
        game_clock::TICK_PERIOD,
        mover_settings::MoverCatalog,
        script_enemy::{EnemySpawn, fixture as enemy_fixture},
        script_runtime::{HEALTH_POOL, SHIELDS_POOL},
        script_wire::Variables,
        vitals::PoolKind,
        world::{ComponentValue, POOLS, pool},
    };

    #[derive(serde::Deserialize)]
    struct Input {
        spawn_tick: u32,
        shield_identifiers: [String; 2],
        shield_amounts: [f64; 2],
        ordinary_bonus_health: f64,
        drain: f64,
        follow_up_damage: f64,
    }
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/npc-cumulative-health-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(fixture["evidence"], "synthetic-rust");
    let case: Input = serde_json::from_value(fixture["input"].clone()).unwrap();
    let [first, second] = case
        .shield_identifiers
        .map(|identifier| orpheus_core::parse_guid(&identifier).unwrap());
    let [first_amount, second_amount] = case.shield_amounts;
    let first_slot = SHIELDS_POOL * POOLS + 1;
    let second_slot = first_slot + 1;
    let ordinary_slot = HEALTH_POOL * POOLS + 1;
    let mut clear_bytes = pool(0, SHIELDS_POOL as u32, 0.0, 0.0);
    clear_bytes[17] = 0;
    let clear = Some(ComponentValue::Blob20(clear_bytes));

    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let (graphs, codecs, definition, request) = enemy_fixture(false);
    let npc = room
        .create_enemy(EnemySpawn {
            graphs,
            codecs,
            definition: &definition,
            request: &request,
            mode: 0x0230_0000_0000_019f,
            mode_variables: Arc::new(Variables::new()),
            tick: case.spawn_tick,
            walk: crate::game_bots::BotWalk::default(),
            gate: None,
        })
        .unwrap();
    room.activate_combat();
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
            0x0400_0000_0050_0102,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0050_0202,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0052_0402,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0000_16be,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0000_0000_0000_0002,
            crate::mover_settings::MoverSettings::default(),
        ),
    ]);
    let queries = BotQueries::new(false, &movers, &ground, None);
    let finish = |room: &mut RoomSimulation, offset| {
        room.finish_tick(
            &queries,
            case.spawn_tick + offset,
            FIXTURE_CONTEXT.now + TICK_PERIOD * offset,
        )
        .unwrap();
    };
    let health_update = |room: &mut RoomSimulation| {
        let [update]: [EntityUpdate; 1] = room
            .take_scripted_health()
            .try_into()
            .expect("one NPC health update");
        assert_eq!(update.entity, npc);
        let Some(Operation::Update(components)) = update.operation else {
            panic!("expected NPC health update");
        };
        components.into_iter().next().expect("NPC health component")
    };

    let vitals = &mut room.state_mut(npc).unwrap().unwrap().vitals;
    let first_grant = vitals
        .add_temporary_shield(first, first_amount, false)
        .unwrap();
    vitals
        .add_temporary_shield(second, second_amount, false)
        .unwrap();
    let bonus = vitals
        .add_pool(
            PoolKind::Health,
            case.ordinary_bonus_health,
            case.ordinary_bonus_health,
        )
        .unwrap();
    finish(&mut room, 1);
    let temp_pool = |id, max, cur| {
        let mut bytes = pool(id, SHIELDS_POOL as u32, max, cur);
        bytes[17] = 0;
        ComponentValue::Blob20(bytes)
    };
    let initial = health_update(&mut room);
    assert_eq!(
        initial.fields[first_slot],
        Some(temp_pool(
            first as u32,
            first_amount as f32,
            first_amount as f32
        ))
    );
    assert!(initial.fields[ordinary_slot].is_some());

    let vitals = &mut room.state_mut(npc).unwrap().unwrap().vitals;
    assert_eq!(vitals.remove_pool(first_grant), Some(first_amount));
    assert_eq!(vitals.remove_pool(bonus), Some(case.ordinary_bonus_health));
    finish(&mut room, 2);
    let lost = health_update(&mut room);
    assert_eq!(lost.fields[first_slot], clear);
    assert_eq!(
        lost.fields[ordinary_slot],
        Some(ComponentValue::Blob20([0; 20]))
    );

    // The receiver can miss the first clear. Only the second shield changes
    // now, but this snapshot must independently clear both retired slots.
    let vitals = &mut room.state_mut(npc).unwrap().unwrap().vitals;
    assert_eq!(
        vitals.drain_temporary_shield(second, case.drain),
        second_amount - case.drain
    );
    finish(&mut room, 3);
    let replacement = health_update(&mut room);
    assert_eq!(replacement.fields[first_slot], clear);
    assert_eq!(
        replacement.fields[ordinary_slot],
        lost.fields[ordinary_slot]
    );
    assert_eq!(
        replacement.fields[second_slot],
        Some(temp_pool(
            second as u32,
            second_amount as f32,
            (second_amount - case.drain) as f32,
        ))
    );

    let context = ShotContext {
        tick: case.spawn_tick + 4,
        now: FIXTURE_CONTEXT.now + TICK_PERIOD * 4,
        ..FIXTURE_CONTEXT
    };
    room.apply_bot_impact(
        1,
        context.tick,
        context,
        &fixture_impact(npc, case.follow_up_damage),
    )
    .unwrap()
    .unwrap();
    let from_damage = health_update(&mut room);
    assert_eq!(from_damage.fields[first_slot], clear);
    assert_eq!(
        from_damage.fields[ordinary_slot],
        lost.fields[ordinary_slot]
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires the external 104319 Junkenstein NPC catalog and graph bundle"]
fn authored_zomnic_starts_both_components_before_room_publication() {
    use crate::{
        npc_catalog::NpcCatalog,
        script_enemy::EnemySpawn,
        script_init::{CreationKind, EntityCreation},
        script_wire::{Value, Variables},
    };
    let root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let codecs = crate::test_support::runtime::shared_runtime_104319().codecs();
    let catalog = NpcCatalog::load(root.join("data/junkenstein/junkenstein-npcs.json")).unwrap();
    let definition = catalog.get(0x02e0_0000_0000_0175).unwrap();
    let request = EntityCreation {
        position: [74.0, 12.6, -99.0],
        kind: CreationKind::Hero {
            hero: definition.hero,
            team: 1,
            yaw: 180.0,
            flags: [Value::Bool(false), Value::Bool(false)],
            controller: None,
            skin: None,
        },
    };
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let entity = room
        .create_enemy(EnemySpawn {
            graphs,
            codecs,
            definition,
            request: &request,
            mode: 0x0230_0000_0000_019f,
            mode_variables: Arc::new(Variables::new()),
            tick: 4200,
            walk: crate::game_bots::BotWalk::default(),
            gate: None,
        })
        .unwrap();
    assert_eq!(entity, BOT_ENTITY);
    assert_eq!(room.actors_index().next_bot, BOT_ENTITY + 2);
    assert_eq!(room.bodies().unwrap().len(), 1);
    assert_eq!(room.world.entities().len(), 1);
    assert_eq!(room.take_created().len(), 1);
    assert_eq!(room.enemy_projections().unwrap().count(), 1);
    let state = room.state_mut(entity).unwrap().unwrap();
    let enemy = state.enemy.as_mut().unwrap();
    assert_eq!(enemy.binding.body, entity);
    assert_eq!(enemy.binding.controller, entity + 1);
    assert_eq!(state.vitals.maximum(), 200.0);
    let requests = enemy.scripts.behavior_requests().collect::<Vec<_>>();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].class, "STU_600E3C59");
    assert_eq!(requests[0].priority, 10.0);
    assert_eq!(requests[0].inputs, [2.0, 2.0, 1.0, f64::from(0.2f32), 1.0]);
    assert_eq!(requests[1].class, "STU_B61E6681");
    assert_eq!(requests[1].priority, 0.0);
    assert_eq!(requests[1].inputs, [1.5, 1.0, 0.0, 0.0, 0.0]);
    assert!(
        enemy
            .scripts
            .body
            .snapshot()
            .unwrap()
            .initialization_complete()
    );
    assert!(
        enemy
            .scripts
            .controller
            .snapshot()
            .unwrap()
            .initialization_complete()
    );
}

#[test]
#[ignore = "tier:t3a-runtime: requires external 104319 encounter body definitions"]
fn boss_controller_mismatch_is_rejected_before_room_allocation() {
    use crate::{
        game_heroes::HeroCatalog,
        npc_catalog::encounter_definition,
        script_enemy::EnemySpawn,
        script_init::{CreationKind, EntityCreation},
        script_wire::{Value, Variables},
    };
    let root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let codecs = crate::test_support::runtime::shared_runtime_104319().codecs();
    let heroes = HeroCatalog::load(root.join("data/game_heroes_174.json")).unwrap();
    for index in [2, 4, 0x16, 0x40, 0x65] {
        let hero = 0x02e0_0000_0000_0000 | index;
        let definition = encounter_definition(None, &graphs, &heroes, hero).unwrap();
        for controller in [None, Some(0x0400_0000_0000_ffff)] {
            let mut room = RoomSimulation::new(Vec::new()).unwrap();
            let next = room.actors_index().next_bot;
            let request = EntityCreation {
                position: [74.0, 12.6, -99.0],
                kind: CreationKind::Hero {
                    hero,
                    team: 1,
                    yaw: 180.0,
                    flags: [Value::Bool(false), Value::Bool(false)],
                    controller,
                    skin: None,
                },
            };
            let result = room.create_enemy(EnemySpawn {
                graphs: Arc::clone(&graphs),
                codecs: Arc::clone(&codecs),
                definition: &definition,
                request: &request,
                mode: 0x0230_0000_0000_019f,
                mode_variables: Arc::new(Variables::new()),
                tick: 4200,
                walk: crate::game_bots::BotWalk::default(),
                gate: None,
            });
            assert_eq!(
                result.unwrap_err(),
                "scene enemy creation differs from its validated definition"
            );
            assert_eq!(room.actors_index().next_bot, next);
            assert_eq!(room.bodies().unwrap().len(), 0);
            assert!(room.take_created().is_empty());
        }
    }
}
