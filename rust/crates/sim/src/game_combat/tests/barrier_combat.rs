use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires the external 104319 Junkenstein NPC, graph and collision pack"]
fn authored_zomnic_attack_updates_gate_damage_and_retires_the_pair() {
    use crate::{
        game_content::{JUNKENSTEIN_MAP, JunkensteinCard},
        npc_catalog::NpcCatalog,
        script_enemy::{EnemyGate, EnemySpawn, SceneMessage},
        script_expr::to_float,
        script_init::{CreationKind, EntityCreation},
        script_snapshot_wire::View,
        script_stream::{BodyStream, DeltaKind},
        script_wire::{Value, Variables},
    };
    let root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let maps = crate::test_support::runtime::shared_runtime_104319().maps();
    let card = JunkensteinCard::from_index(0x3c).unwrap();
    let map = maps
        .game_map(
            JUNKENSTEIN_MAP,
            card.mode,
            "Junkenstein's Revenge",
            false,
            &[4, 0],
        )
        .unwrap();
    let mut scene = assets.prepare_junkenstein(map, card, 0).unwrap();
    assert!(scene.encounter_result_wire().unwrap().is_none());
    assert!(scene.encounter_outcome_wire(1).unwrap().is_none());
    let projection = scene.gate_projection().unwrap();
    let before = projection
        .encoder
        .project(projection.snapshot, View::Observer)
        .unwrap();
    let mut stream = BodyStream::new(projection.snapshot.entity);
    let baseline = projection.encoder.queue_full(&mut stream, &before).unwrap();
    assert!(!stream.ready_to_send(baseline.last));
    stream.create_arrived();
    assert!(stream.ready_to_send(baseline.last));
    stream.sent(baseline.last);
    stream.arrived(baseline.last);
    let initial_gate_damage = scene
        .gate_snapshot()
        .unwrap()
        .variables
        .get(&8569)
        .cloned()
        .unwrap_or(Value::Null);
    let gate = scene.junkenstein_gate().unwrap();
    let gate = EnemyGate {
        entity: gate.entity,
        position: gate.position,
    };
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let codecs = crate::test_support::runtime::shared_runtime_104319().codecs();
    let catalog = NpcCatalog::load(root.join("data/junkenstein/junkenstein-npcs.json")).unwrap();
    let definition = catalog.get(0x02e0_0000_0000_0175).unwrap();
    let variables = Arc::new(scene.encounter_snapshot().unwrap().variables.clone());
    let request = EntityCreation {
        position: [gate.position[0] + 1.0, gate.position[1], gate.position[2]],
        kind: CreationKind::Hero {
            hero: definition.hero,
            team: 1,
            yaw: 0.0,
            flags: [Value::Bool(false), Value::Bool(false)],
            controller: None,
            skin: None,
        },
    };
    let spawn = |scene: &mut crate::scene_assets::PreparedScene, request: &EntityCreation, tick| {
        scene
            .bot_simulation()
            .0
            .create_enemy(EnemySpawn {
                graphs: Arc::clone(&graphs),
                codecs: Arc::clone(&codecs),
                definition,
                request,
                mode: card.mode,
                mode_variables: Arc::clone(&variables),
                tick,
                walk: crate::game_bots::BotWalk::default(),
                gate: Some(gate),
            })
            .unwrap()
    };
    let entity = spawn(&mut scene, &request, 4200);
    let mut saw_dead = false;
    for tick in 4200..=4800 {
        scene.step_encounter(tick, Some(crate::game_heroes::CASSIDY));
        let (room, queries) = scene.bot_simulation();
        room.set_external_targets(Vec::new());
        room.finish_tick(
            &queries,
            tick,
            Duration::from_millis(u64::from(tick - 4200) * 16),
        )
        .unwrap();
        if let Some(state) = state(room, entity) {
            assert!(
                state.enemy.as_ref().unwrap().fault.is_none(),
                "tick {tick}: {:?}",
                state.enemy.as_ref().unwrap().fault
            );
            if state.bot.dead {
                if !saw_dead {
                    assert_eq!(state.vitals.death().unwrap().frame, tick);
                }
                saw_dead = true;
                assert!(state.respawn_at.is_none());
            }
        }
    }
    let (room, _) = scene.bot_simulation();
    assert!(
        saw_dead,
        "Zomnic did not die: gate={gate:?}, actor={:?}",
        state(room, entity).map(|state| (
            state.bot.position,
            state.vitals.total(),
            state.enemy.as_ref().map(|enemy| &enemy.fault),
        ))
    );
    assert!(state(room, entity).is_none());
    assert_eq!(room.take_retired_enemies(), [entity]);
    assert!(!room.take_scripted_health().is_empty());
    let gate = scene.gate_snapshot().unwrap();
    assert!(gate.diagnostics.is_empty(), "{:?}", gate.diagnostics);
    assert_ne!(
        gate.variables.get(&8569),
        Some(&initial_gate_damage),
        "gate damage counter did not change: {:?}",
        gate.variables
    );
    assert_eq!(gate.instances[&1].states[&19].activation, 1);
    let projection = scene.gate_projection().unwrap();
    let after = projection
        .encoder
        .project_next(projection.snapshot, &before)
        .unwrap();
    assert!(after.instance_states(1).unwrap().contains(&0));
    let hit = projection
        .encoder
        .queue_delta(
            &mut stream,
            &after,
            DeltaKind::Observer { resend: true },
            16,
        )
        .unwrap()
        .unwrap();
    stream.sent(hit.last);
    stream.arrived(hit.last);
    assert_eq!(
        scene.take_encounter_voice_requests(),
        [crate::pve_encounter::voice::VoiceRequest {
            anchor: 0x8000_0032,
            speaker: crate::world::GAME_MODE_ENTITY,
            stimulus: 0x0ee0_0000_0000_06c7,
            line: 0x0760_0000_0000_8c71,
        }]
    );
    scene.step_encounter(5400, None);
    assert!(!scene.gate_snapshot().unwrap().instances[&1].states[&19].active);
    assert!(scene.take_encounter_voice_requests().is_empty());

    let gate = scene.junkenstein_gate().unwrap().entity;
    for (tick, remaining, expected_state) in [
        (5401, 0.625, 6),
        (5402, 0.375, 7),
        (5403, 0.125, 8),
        (5404, 0.0, 8),
    ] {
        let snapshot = scene.gate_snapshot().unwrap();
        let capacity = to_float(&snapshot.resolved_bindings[&(0, 7786)]);
        assert!(capacity > 0.0);
        let consumed = to_float(&snapshot.variables[&8569]);
        scene.bot_simulation().0.queue_scene_message(SceneMessage {
            target: gate,
            message: 0x0240_0000_0000_06b2,
            parameters: Variables::from([
                (0x3ac, Value::Float(capacity * (1.0 - remaining) - consumed)),
                (0x12, Value::Entity(entity)),
            ]),
        });
        scene.step_encounter(tick, None);
        let projection = scene.gate_projection().unwrap();
        assert!(
            projection.snapshot.diagnostics.is_empty(),
            "{:?}",
            projection.snapshot.diagnostics
        );
        assert_eq!(to_float(&projection.snapshot.variables[&8571]), remaining);
        let next = projection
            .encoder
            .project_next(projection.snapshot, stream.base().unwrap().1)
            .unwrap();
        projection.encoder.full(&next).unwrap();
        let states = next.instance_states(1).unwrap();
        assert_eq!(
            states
                .into_iter()
                .filter(|raw| [0, 6, 7, 8].contains(raw))
                .collect::<Vec<_>>(),
            [expected_state],
        );
        if let Some(delta) = projection
            .encoder
            .queue_delta(&mut stream, &next, DeltaKind::Observer { resend: true }, 16)
            .unwrap()
        {
            stream.sent(delta.last);
            stream.arrived(delta.last);
        } else {
            assert_eq!(remaining, 0.0);
        }
    }
    let notices = scene.take_encounter_voice_requests();
    assert_eq!(
        notices
            .iter()
            .map(|notice| notice.stimulus)
            .collect::<Vec<_>>(),
        [0x0ee0_0000_0000_06b8, 0x0ee0_0000_0000_06b9],
    );
    let street = EntityCreation {
        position: [74.0, 12.6, -99.0],
        ..request
    };
    let survivor = spawn(&mut scene, &street, 5405);
    let (room, queries) = scene.bot_simulation();
    let source = crate::world::GAME_MODE_ENTITY;
    let caller = crate::script_init::Site {
        entity: source,
        instance: 2,
        graph: 0x0cba,
        node: Some(9),
    };
    assert!(room.queue_encounter_wave(
        caller,
        survivor + 1,
        crate::script_init::PlayScript {
            policy: 0,
            overrides: Vec::new(),
            graph: 0x0c95,
            source,
            parameters: vec![(
                0x0a40_0000_0000_03a1,
                Value::Array(vec![Value::Vector(street.position)])
            )],
            auto_retire: true,
        }
    ));
    room.finish_tick(&queries, 5405, Duration::from_millis((5405 - 4200) * 16))
        .unwrap();
    assert!(room.encounter_body_alive(survivor));
    assert!(
        state(room, survivor)
            .unwrap()
            .enemy
            .as_ref()
            .unwrap()
            .scripts
            .body
            .snapshot()
            .unwrap()
            .instances
            .values()
            .any(|instance| instance.graph == 0x0cbc)
    );
    for tick in 5405..=5900 {
        scene.step_encounter(tick, Some(crate::game_heroes::CASSIDY));
    }
    let (room, queries) = scene.bot_simulation();
    room.finish_tick(&queries, 5900, Duration::from_millis((5900 - 4200) * 16))
        .unwrap();
    if let Some(survivor) = state(room, survivor) {
        let enemy = survivor.enemy.as_ref().unwrap();
        let snapshot = enemy.scripts.body.snapshot().unwrap();
        panic!(
            "result did not retire live Zomnic: fault={:?} requested={} roots={:?}",
            enemy.fault,
            enemy.scripts.retirement_requested,
            snapshot
                .instances
                .values()
                .map(|instance| (instance.graph, instance.variables.get(&8617)))
                .collect::<Vec<_>>()
        );
    }
    assert_eq!(room.take_retired_enemies(), [survivor]);
    let mode = scene.encounter_snapshot().unwrap();
    let root = &mode.instances[&2];
    assert_eq!(root.variables[&59], Value::Integer(5));
    assert_eq!(root.states[&24].activation, 1);
    let handoff = root
        .states
        .get(&8)
        .unwrap_or_else(|| panic!("missing authored phase handoff: {:?}", mode.diagnostics));
    assert_eq!(handoff.activation, 1);
    assert_eq!(
        handoff.kind,
        crate::script_init::StateKind::PersistentSend(
            crate::pve_encounter::messages::POST_MATCH_PHASE
        ),
    );
    let phase = scene.encounter_post_match_wire().unwrap().unwrap();
    let native_result = scene.encounter_match_result().unwrap();
    assert_eq!(native_result.index, 114);
    assert_eq!(
        native_result.fields[7],
        Some(crate::world::ComponentValue::I32(1)),
        "native recap must identify the enemy winner after gate destruction"
    );
    assert!(matches!(
        native_result.fields[9],
        Some(crate::world::ComponentValue::F32(seconds)) if seconds > 0.0
    ));
    let mut wire = crate::bits::BitReader::new(phase.as_bytes());
    assert_eq!(wire.bits(2).unwrap(), 0);
    assert_eq!(wire.w_u16().unwrap(), 2);
    assert_eq!(wire.bits(2).unwrap(), 0); // existing mode root
    assert_eq!(wire.w_u16().unwrap(), 0);
    let screens = mode
        .instances
        .values()
        .find(|instance| instance.graph == 0x180a)
        .unwrap();
    assert_eq!(
        screens.states.get(&3).map(|state| state.activation),
        Some(1),
        "{:?}",
        mode.diagnostics
    );

    assert_eq!(screens.states[&21].activation, 1);
    assert!((to_float(&screens.variables[&15076]) - 41.1).abs() < 0.0001);
    let Value::Array(sequence) = &screens.variables[&16638] else {
        panic!("the post-match screen sequence must be an array");
    };
    assert_eq!(sequence.len(), 4);
    let Value::Map(summary) = &sequence[3] else {
        panic!("the fourth screen phase must have a configuration map");
    };
    assert!(summary.iter().any(|(key, value)| {
        *key == Value::Integer(16748)
            && matches!(value, Value::Array(graphs) if graphs.first() == Some(&Value::Asset(0x0580_0000_0000_0283)))
    }));

    let (&result_id, results) = mode
        .instances
        .iter()
        .find(|(_, instance)| instance.graph == 0x0cc7)
        .unwrap();
    assert_eq!(results.states[&2].activation, 1);
    assert_eq!(
        results.states[&2].kind,
        crate::script_init::StateKind::PersistentSend(
            crate::pve_encounter::messages::RESULT_SUMMARY
        ),
    );
    assert_eq!(mode.variables[&8525], Value::Integer(0));
    let payload = scene.encounter_result_wire().unwrap().unwrap();
    let mut wire = crate::bits::BitReader::new(payload.as_bytes());
    assert_eq!(wire.bits(2).unwrap(), 0);
    assert_eq!(wire.w_u16().unwrap(), result_id);
    assert_eq!(wire.bits(2).unwrap(), 2);
    assert_eq!(wire.bits(16).unwrap(), 0x0cc7);
    assert_eq!(wire.bits(2).unwrap(), 0);
    assert!(wire.bit().unwrap());
    assert_eq!((wire.w_var().unwrap(), wire.w_var().unwrap()), (2, 13));
    let outcome = scene.encounter_outcome_wire(41).unwrap().unwrap();
    let mut wire = crate::bits::BitReader::new(outcome.as_bytes());
    assert_eq!(wire.bits(2).unwrap(), 0);
    assert_eq!(wire.w_u16().unwrap(), 0);
    assert!(!wire.bit().unwrap()); // empty entity variables
    assert!(wire.bit().unwrap()); // frame action present
    assert_eq!(wire.w_u32().unwrap(), 41);
    wire.w_var().unwrap();
    assert_eq!(wire.bits(2).unwrap(), 1);
    wire.bits(8).unwrap();
    assert!(wire.bit().unwrap());
    assert_eq!(wire.w_u16().unwrap(), 2);
    assert_eq!(wire.bits(6).unwrap(), 45);
    assert_eq!(wire.bits(3).unwrap(), 0);
    let gate = scene.gate_snapshot().unwrap();
    assert_eq!(gate.instances[&1].variables[&1303], Value::Integer(3));
    let messages: Vec<_> = scene
        .bot_simulation()
        .0
        .take_defender_messages()
        .into_iter()
        .filter(|message| message.message == crate::pve_encounter::messages::ENCOUNTER_RESULT)
        .collect();
    let [result] = messages.as_slice() else {
        panic!("expected one authored match result, received {messages:?}");
    };
    assert_eq!(result.source, crate::world::GAME_MODE_ENTITY);
    assert!(!crate::script_expr::truthy(&result.parameters[&0x3ae]));
    assert_eq!(result.parameters[&0x3b5], Value::Integer(3));
    let hero = scene.heroes().find_hero("Cassidy").unwrap();
    let mut mover = scene.player_spawn_mover(hero.body, 0).unwrap();
    let pose = mover.pose();
    let mut owner = scene
        .owner_body_runtime(
            hero,
            crate::script_player::OwnerBodySpawn {
                slot: 0,
                controller: 0xa000_0100,
                entity: 0xa000_0101,
                body_filter: crate::match_scene::team_bit(0).unwrap(),
                frame: 5900,
                pose,
                eye_position: None,
                skin: 0,
                quanta: RETAIL_QUANTA,
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(owner.receive_defender_message(result.clone()).unwrap(), 1);
    let snapshot = owner.snapshot().unwrap();
    let defender = snapshot
        .instances
        .values()
        .find(|instance| instance.graph == 0x0ca5)
        .unwrap();
    assert_eq!(defender.states[&32].activation, 1);
    assert_eq!(defender.variables[&8504], Value::Integer(3));
    assert!(
        snapshot.diagnostics.is_empty(),
        "{:?}",
        snapshot.diagnostics
    );
    let encoder = owner.encoder();
    let projected = encoder.project(snapshot, View::Owner).unwrap();
    encoder.full(&projected).unwrap();
    assert_eq!(owner.cinematic_aim(), Some([pose.yaw, pose.pitch]));
    mover.set_cinematic_aim(owner.cinematic_aim());
    mover
        .step(
            scene.movement_index(),
            Command {
                frame: 5901,
                yaw: pose.yaw.wrapping_add(1200),
                pitch: pose.pitch.wrapping_sub(1200),
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert_eq!(
        [mover.pose().yaw, mover.pose().pitch],
        [pose.yaw, pose.pitch]
    );
    let mut phases = Vec::new();
    let mut previous = Vec::new();
    let mut summary_instance = None;
    let mut screen_projection = None;
    assert!(!scene.encounter_screens_complete());

    for tick in 5901..=8500 {
        scene.step_encounter(tick, Some(crate::game_heroes::CASSIDY));
        let mode = scene.encounter_snapshot().unwrap();
        let scopes: Vec<_> = mode
            .instances
            .iter()
            .filter_map(|(&id, instance)| {
                let (scope, 16) = instance.parent? else {
                    return None;
                };
                let (manager, 17) = mode.instances.get(&scope)?.parent? else {
                    return None;
                };
                (mode.instances[&manager].graph == 0x180a).then_some((id, instance.graph))
            })
            .collect();
        if let Some((id, _)) = scopes.iter().find(|(_, graph)| *graph == 0x0283) {
            assert_eq!(summary_instance.get_or_insert(*id), id);
            assert!(!scene.encounter_screens_complete());
        }
        if scopes != previous {
            let (projection, payload) = scene
                .encounter_screen_delta(screen_projection.as_ref())
                .unwrap()
                .unwrap();
            if previous.is_empty() {
                let (&manager, instance) = mode
                    .instances
                    .iter()
                    .find(|(_, instance)| {
                        instance.graph == 0x180a && instance.states.contains_key(&4)
                    })
                    .unwrap();
                assert_eq!(instance.states[&4].activation, 1);
                assert_eq!(
                    instance.states[&4].kind,
                    crate::script_init::StateKind::PersistentSend(
                        crate::pve_encounter::messages::POST_MATCH_SIGNAL
                    )
                );
                assert!(projection.instance_states(manager).unwrap().contains(&4));
                assert_eq!(
                    projection.instance_variables(manager).unwrap().get(&7525),
                    Some(&Value::Integer(1)),
                    "the client screen manager needs the resolved defeat winner"
                );
            }
            if let Some(&(banner, _)) = scopes.iter().find(|(_, graph)| *graph == 0x027f) {
                assert_eq!(
                    projection.instance_variables(banner).unwrap()[&7525],
                    Value::Integer(1)
                );
            }
            if scopes.iter().any(|&(_, graph)| graph == 0x0283) {
                assert_eq!(
                    projection.entity_variables().get(&10274),
                    Some(&Value::Bool(true)),
                    "the recap presenter needs its authored entity input"
                );
            }
            let mut wire = crate::bits::BitReader::new(payload.as_bytes());
            assert_eq!(wire.bits(2).unwrap(), 0);
            let mut seen = std::collections::BTreeMap::new();
            let mut id = 0;
            loop {
                let increment = wire.w_u16().unwrap();
                if increment == 0 {
                    break;
                }
                id += increment;
                if wire.bit().unwrap() {
                    assert!(!mode.instances.contains_key(&id));
                    seen.insert(id, None);
                } else if wire.bit().unwrap() {
                    let graph = wire.bits(16).unwrap();
                    assert_eq!(wire.bits(2).unwrap(), 0);
                    let parent = if wire.bit().unwrap() {
                        Some((
                            wire.w_var().unwrap().try_into().unwrap(),
                            wire.w_var().unwrap().try_into().unwrap(),
                        ))
                    } else {
                        None
                    };
                    assert!(!wire.bit().unwrap());
                    if scopes.iter().any(|&(scope, _)| scope == id) {
                        assert_eq!(parent, None);
                    } else {
                        assert_eq!(mode.instances[&id].parent, parent);
                        assert_ne!(
                            parent.map(|(_, raw)| raw),
                            Some(17),
                            "server list row was sent"
                        );
                    }
                    assert_eq!(u64::from(mode.instances[&id].graph), graph);
                    seen.insert(id, Some(graph));
                }
            }
            for &(id, graph) in &scopes {
                if !previous.iter().any(|&(previous, _)| previous == id) {
                    assert_eq!(seen[&id], Some(u64::from(graph)));
                }
            }
            for &(id, _) in &previous {
                if !scopes.iter().any(|&(current, _)| current == id) {
                    assert_eq!(seen[&id], None);
                }
            }
            let mut stream = crate::script_stream::Stream::new(crate::world::GAME_MODE_ENTITY);
            let initial = stream.full(scene.mode_ui()).unwrap();
            assert!(stream.arrived(initial.last));
            let chunk = stream.reliable_delta(&payload).unwrap();
            assert!(stream.data_in_flight());
            assert!(stream.arrived(chunk.last));
            assert!(!stream.data_in_flight());
            let packet =
                crate::world::frame(u32::MAX, u32::MAX, &[], &[], &[&chunk.update]).unwrap();
            assert!(
                packet.len() <= crate::world::MAX_PAYLOAD,
                "screen delta too large: {}",
                packet.len()
            );
            screen_projection = Some(projection);
            phases.push(scopes.clone());
            previous = scopes;
        }
    }
    let graphs: Vec<Vec<_>> = phases
        .iter()
        .map(|phase| {
            let mut graphs: Vec<_> = phase.iter().map(|(_, graph)| *graph).collect();
            graphs.sort_unstable();
            graphs
        })
        .collect();
    assert_eq!(
        graphs,
        [
            vec![0x027f, 0x0d94, 0x17df, 0x181e, 0x184c],
            vec![0x0281, 0x17df, 0x17e2, 0x181d, 0x184c, 0x1f93],
            vec![0x0282, 0x17df, 0x17e2, 0x1818, 0x184d],
            vec![0x0283, 0x0b46, 0x17e3, 0x17e4, 0x184d],
            vec![],
        ]
    );
    for (graph, earlier, later) in [(0x17df, 0, 1), (0x17e2, 1, 2), (0x184d, 2, 3)] {
        let id = |index: usize| {
            phases[index]
                .iter()
                .find(|(_, candidate)| *candidate == graph)
                .unwrap()
                .0
        };
        assert_eq!(id(earlier), id(later));
    }
    let summary_instance = summary_instance.expect("one authored results graph");
    assert!(scene.encounter_screens_complete());
    assert!(
        !scene
            .encounter_snapshot()
            .unwrap()
            .instances
            .contains_key(&summary_instance)
    );
}

#[test]
fn owner_splash_uses_the_same_calibrated_shape_as_other_targets() {
    use crate::{
        contact_world::ContactWorld,
        game_hitscan::HurtVolumeCatalog,
        mover_settings::{MoverCatalog, MoverSettings},
        script_player::fixture_body_factory,
        script_wire::Value,
    };
    use serde_json::{Value as Json, json};

    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/projectile-self-splash-v1.json"
    ))
    .unwrap();
    let calibrated = &fixture["calibrated_owner"];
    let input = &fixture["input"];
    let (factory, mut spawn) = fixture_body_factory();
    spawn.pose.position = serde_json::from_value(calibrated["feet"].clone()).unwrap();
    let owner = BodyId {
        entity: spawn.entity,
        generation: 1,
    };
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        spawn.pose.position,
        0,
        0x18,
    )
    .unwrap();
    let body_template = 0x0400_0000_0000_ABCD;
    let runtime = Box::new(factory.start(spawn).unwrap());
    let state = PlayerBodyState::new(
        owner,
        spawn.controller,
        spawn.slot,
        0,
        SOLDIER,
        mover,
        Some(runtime),
        spawn.frame,
        None,
    )
    .with_body_template(body_template);
    let before = state.vitals().unwrap().total();
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.spawn_player_body(state).unwrap();
    let mut launch = flight_fixture(owner, input["projectile_speed"].as_f64().unwrap());
    let ballistics = ProjectileBallistics::from_fields(
        &json!({
            "m_projectileSpeed": input["projectile_speed"],
            "m_D2D11CE9": {
                "m_8A3E3883": input["self_damage_scale"],
                "m_modifyHealth": {"m_amount": input["blast_damage"]},
                "m_0D30E40C": [{"m_radius": calibrated["radius"], "m_B399CACB": 1.0}]
            }
        }),
        |value| Ok(value.as_f64().map_or(Value::Null, Value::Float)),
    )
    .unwrap()
    .unwrap();
    launch.flight = ProjectileFlight::new(
        ballistics,
        serde_json::from_value(calibrated["launch_origin"].clone()).unwrap(),
        [-1.0, 0.0, 0.0],
        None,
    )
    .unwrap();
    let catalog = HurtVolumeCatalog::from_json(&json!({
        "version": 1, "bodies": {(format!("0x{body_template:016X}")): calibrated["hurt_profile"]}
    }).to_string()).unwrap();
    let ground = fixture_ground();
    let movers = MoverCatalog::with_entries([
        (
            body_template,
            crate::mover_settings::MoverSettings::default(),
        ),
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
    let queries = BotQueries::new(false, &movers, &ground, None).with_hurt_volumes(&catalog);
    let (outcomes, hits) = room
        .advance_projectiles(&queries, 7, owner, vec![launch], FIXTURE_CONTEXT, |_| true)
        .unwrap();
    assert_eq!(outcomes.len(), 1);
    assert!(hits.is_empty());
    let expected = fixture["expected"]["owner_damage"].as_f64().unwrap();
    assert_eq!(
        room.player_body(owner).unwrap().vitals().unwrap().total(),
        before - expected
    );
}

#[test]
fn finish_controller_termination_returns_true_and_retains_actor() {
    let (mut room, flight, wire) = finish_controller_fixture(true, false);
    assert!(room.finish_projectile_controller(
        flight,
        [1.0, 1.0, 0.0],
        true,
        false,
        FIXTURE_CONTEXT.tick
    ));
    assert!(room.deployable(wire).is_some());
}

#[test]
fn finish_controller_no_termination_receiver_does_not_queue() {
    use crate::game_combat::projectile_controllers::PROJECTILE_TERMINATED;

    for pull in [false, true] {
        let (mut room, flight, wire) = finish_controller_fixture(true, pull);
        let (mut other, _, other_wire) = finish_controller_fixture(false, false);
        let component = other.deployable_mut(other_wire).unwrap().component.take();
        room.deployable_mut(wire).unwrap().component = component;
        {
            let mut actor = room.deployable_mut(wire).unwrap();
            let owner = actor.owner;
            let result = actor.component.as_mut().unwrap().queue_frame_message_from(
                FIXTURE_CONTEXT.tick.saturating_add(1),
                owner,
                PROJECTILE_TERMINATED,
                Default::default(),
            );
            assert!(matches!(result, Ok(0)), "{result:?}");
        }
        assert!(!room.finish_projectile_controller(
            flight,
            [1.0, 1.0, 0.0],
            true,
            false,
            FIXTURE_CONTEXT.tick,
        ));
        if pull {
            assert!(
                room.deployable(wire)
                    .unwrap()
                    .pull
                    .as_ref()
                    .unwrap()
                    .requested
            );
        } else {
            assert!(room.deployable(wire).is_none());
        }
    }
}

#[test]
fn finish_controller_termination_fixture_queue_result() {
    use crate::game_combat::projectile_controllers::PROJECTILE_TERMINATED;
    use crate::script_init::RoomMessage;

    let (mut room, _, wire) = finish_controller_fixture(true, false);
    let mut actor = room.deployable_mut(wire).unwrap();
    let owner = actor.owner;
    let result = actor.component.as_mut().unwrap().queue_room_message_from(
        owner,
        RoomMessage {
            id: PROJECTILE_TERMINATED,
            parameters: Default::default(),
        },
    );
    assert!(matches!(result, Ok(0)), "{result:?}");
}

#[test]
fn finish_controller_pull_only_returns_false_and_retains_actor() {
    let (mut room, flight, wire) = finish_controller_fixture(false, true);
    let queued = room.finish_projectile_controller(
        flight,
        [1.0, 1.0, 0.0],
        true,
        false,
        FIXTURE_CONTEXT.tick,
    );
    let actor = room.deployable(wire).expect("pull actor must be retained");
    assert!(actor.pull.as_ref().unwrap().requested);
    assert!(!queued, "pull activation is not projectile termination");
}

#[test]
fn pull_only_travel_field_terminal_lifecycle_observation() {
    use crate::{
        contact_world::ContactWorld,
        mover_settings::{MoverCatalog, MoverSettings},
        script_graph::GraphStore,
    };
    use serde_json::json;

    for impact in [true, false] {
        let (mut room, flight, wire) = finish_controller_fixture(false, true);
        let bot = fixture_bots().remove(0);
        let target = bot.entity;
        let entity = room.world.spawn(BotState::new(bot, None)).id();
        let index = room.actors_index_mut();
        index.by_wire.insert(target, entity);
        index
            .entity_registry
            .register(target, entity, crate::sim_ecs::CombatActorKind::StockBot);
        let initial_health = state(&room, target).unwrap().vitals.total();
        let definition = 0x0400_0000_0000_072c_u64;
        let graphs = json!({
            "version": 1, "bodies": {}, "missing": [],
            "graphs": [{"index": 30, "items": 0, "nodes": [], "states": [], "entries": [], "remote": [], "sync_vars": [], "unknown_nodes": [], "fields": {}, "containers": {}, "header": {"m_nodesBitCount": 4, "m_statesBitCount": 4, "m_remoteSyncNodesBitCount": 4, "m_syncVarsBitCount": 4}}],
            "persistent_projectiles": {(format!("0x{definition:016X}")): {"components": [], "graphs": []}},
            "projectile_fields": {(format!("0x{definition:016X}")): {
                "kind": "travel", "duration": 0.05, "radius": 2.0,
                "entity": definition, "graph": 30, "speed": 12.0, "segments": 1,
                "spacing": 1.0, "core_scale": 0.6, "forward_gate": 0.0,
                "core_damage": 10.0, "outer_damage": 5.0
            }}
        });
        room.set_script_graphs(
            Arc::new(GraphStore::from_json(graphs.to_string().as_bytes()).unwrap()),
            1,
        );
        let owner = BodyId {
            entity: 0xa000_0101,
            generation: 1,
        };
        let contacts = Arc::new(ContactWorld::new(Vec::new()).unwrap());
        let mover = Mover::new(
            MoverSettings::default(),
            Arc::clone(&contacts),
            [0.0; 3],
            0,
            0x08,
        )
        .unwrap();
        room.spawn_player_body(PlayerBodyState::new(
            owner,
            owner.entity + 100,
            0,
            0,
            1,
            mover,
            None,
            1000,
            None,
        ))
        .unwrap();
        let mut launch = room
            .world
            .entity_mut(flight)
            .take::<AdmittedFlight>()
            .unwrap();
        room.world.despawn(flight);
        launch.flight = ProjectileFlight::new(
            ProjectileBallistics {
                speed: 100.0,
                lifetime: if impact { 1.0 } else { 0.016 },
                max_distance: None,
                sticks_on_impact: false,
                terrain_rebound: None,
                terrain_radius: 0.0,
                radius: 0.0,
                definition: Some(definition),
                direct: Some(HitDefinition {
                    tags: crate::game_hitscan::DamageTags::EMPTY,
                    amount: 10.0,
                    loadout: None,
                    critical: 1.0,
                    falloff: None,
                }),
                blast: None,
            },
            [0.0, 1.0, 0.0],
            if impact {
                [1.0, 0.0, 0.0]
            } else {
                [-1.0, 0.0, 0.0]
            },
            None,
        )
        .unwrap();
        launch.flight.script_entity = Some(wire);
        let ground = Arc::new(fixture_ground());
        let movers = Arc::new(MoverCatalog::with_entries([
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
        ]));
        room.enable_spatial_queries(false, Arc::clone(&ground), RoomSpatialNeeds::Queries);
        room.enable_movement_contacts(false, Arc::clone(&movers));
        let queries = BotQueries::new(false, &movers, &ground, Some(&contacts));
        let mut launches = vec![launch];
        let mut observations = Vec::new();
        for tick in 1000..=1006 {
            let health_before = state(&room, target).unwrap().vitals.total();
            let context = ShotContext {
                tick,
                ..FIXTURE_CONTEXT
            };
            let (outcomes, hits) = room
                .advance_projectiles(
                    &queries,
                    7,
                    owner,
                    std::mem::take(&mut launches),
                    context,
                    |_| true,
                )
                .unwrap();
            if impact && tick == 1000 {
                assert_eq!(hits.len(), 1);
                assert_eq!(hits[0].damage.target_facts.target, target);
                assert_eq!(
                    state(&room, target).unwrap().vitals.total(),
                    initial_health - 10.0
                );
                assert!(
                    room.deployable(wire)
                        .unwrap()
                        .pull
                        .as_ref()
                        .unwrap()
                        .requested
                );
            } else {
                assert!(hits.is_empty());
                assert_eq!(state(&room, target).unwrap().vitals.total(), health_before);
            }
            let before = (
                room.services().projectile_fields.len(),
                room.iter_pets().count(),
                room.deployable(wire).is_some(),
            );
            room.prepare_spatial_frame(tick).unwrap();
            room.finish_tick(&queries, tick, Duration::ZERO).unwrap();
            let after = (
                room.services().projectile_fields.len(),
                room.iter_pets().count(),
                room.deployable(wire).is_some(),
            );
            let velocity = room.deployable(wire).map(|actor| actor.projectile_velocity);
            observations.push((tick, outcomes.len(), hits.len(), before, after, velocity));
        }
        eprintln!("impact={impact}: {observations:?}");
        assert_eq!(observations.iter().map(|row| row.1).sum::<usize>(), 1);
        assert_eq!(observations[0].3, (1, 1, true));
        assert!(observations[1..4].iter().all(|row| row.3.0 == 1));
        assert!(!observations[3].4.2);
        if impact {
            assert_eq!(observations[0].5.unwrap(), [0.0; 3]);
        }
        assert_eq!(observations[4].4, (0, 0, false));
        assert!(observations[5..].iter().all(|row| row.4 == (0, 0, false)));
    }
}

#[test]
fn requested_projectile_pull_moves_only_hostile_after_delay() {
    use crate::{
        contact_world::ContactWorld,
        mover_settings::{MoverCatalog, MoverSettings},
    };

    let (mut room, flight, wire) = finish_controller_fixture(false, true);
    let owner = 0xa000_0101;
    let ally = 0xa000_0102;
    let hostile = 0xa000_0103;
    let contacts = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    for (entity, team, position) in [
        (owner, 0, [-2.0, 0.0, 0.0]),
        (ally, 0, [0.0, 0.0, -2.0]),
        (hostile, 1, [2.0, 0.0, 0.0]),
    ] {
        let mover = Mover::new(
            MoverSettings::default(),
            Arc::clone(&contacts),
            position,
            0,
            0x08,
        )
        .unwrap();
        room.spawn_player_body(PlayerBodyState::new(
            BodyId {
                entity,
                generation: 1,
            },
            entity + 100,
            0,
            team,
            1,
            mover,
            None,
            FIXTURE_CONTEXT.tick,
            None,
        ))
        .unwrap();
    }
    let ground = Arc::new(fixture_ground());
    let movers = Arc::new(MoverCatalog::with_entries([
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
    ]));
    room.enable_spatial_queries(false, Arc::clone(&ground), RoomSpatialNeeds::Queries);
    room.enable_movement_contacts(false, Arc::clone(&movers));
    let queries = BotQueries::new(false, &movers, &ground, Some(&contacts));
    room.finish_projectile_controller(flight, [0.0, 1.0, 0.0], true, false, 1000);
    assert!(
        room.deployable(wire)
            .unwrap()
            .pull
            .as_ref()
            .unwrap()
            .requested
    );
    let positions = |room: &RoomSimulation| {
        let frame = room.spatial_frame().unwrap();
        [owner, ally, hostile].map(|entity| frame.actor_pose(entity).unwrap().0)
    };
    room.prepare_spatial_frame(999).unwrap();
    let initial = positions(&room);
    room.finish_tick(&queries, 1000, Duration::ZERO).unwrap();
    let pull_state = room
        .deployable(wire)
        .expect("pull controller survived first tick")
        .pull
        .as_ref()
        .unwrap();
    assert_eq!(pull_state.since, Some(1000));
    assert!(
        pull_state.targets.contains(&hostile),
        "hostile not selected: {:?}",
        pull_state.targets
    );
    room.prepare_spatial_frame(1001).unwrap();
    assert_eq!(positions(&room), initial, "pull moved before its delay");
    room.finish_tick(&queries, 1001, crate::game_clock::TICK_PERIOD)
        .unwrap();
    let player = room
        .player_body_mut(BodyId {
            entity: hostile,
            generation: 1,
        })
        .unwrap();
    let frame = player.mover.pose().frame.unwrap_or(player.frame) + 1;
    player
        .mover
        .step(
            ground.triangles(),
            Command {
                frame,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    room.prepare_spatial_frame(1002).unwrap();
    let moved = positions(&room);
    assert_eq!(moved[0], initial[0]);
    assert_eq!(moved[1], initial[1]);
    assert!(
        moved[2][0] < initial[2][0],
        "hostile was not pulled: {initial:?} -> {moved:?}"
    );
}
