use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires the external 104319 Junkenstein Boss graphs and codecs"]
fn authored_roadhog_wave_runs_its_intro_and_both_weapon_modes() {
    use crate::{
        game_content::{JUNKENSTEIN_MAP, JUNKENSTEIN_REVENGE, JunkensteinCard, MapCatalog},
        game_heroes::HeroCatalog,
        npc_catalog::encounter_definition,
        script_enemy::EnemySpawn,
        script_init::{CreationKind, EntityCreation, PlayScript, Site, StateKind},
        script_snapshot_wire::{SnapshotEncoder, View},
        script_wire::{Value, Variables},
    };

    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let codecs = crate::test_support::runtime::shared_runtime_104319().codecs();
    let heroes = HeroCatalog::load(runtime.join("data/game_heroes_174.json")).unwrap();
    let hero = 0x02e0_0000_0000_0040;
    let definition = encounter_definition(None, &graphs, &heroes, hero).unwrap();
    let request = EntityCreation {
        position: [74.0, 12.6, -99.0],
        kind: CreationKind::Hero {
            hero,
            team: 1,
            yaw: 180.0,
            flags: [Value::Bool(false), Value::Bool(false)],
            controller: Some(graphs.enemy_pair(hero).unwrap().controller),
            skin: None,
        },
    };
    let card = JunkensteinCard::from_index(0x3c).unwrap();
    let map = MapCatalog::load(runtime.join("data/game_maps_174.json"))
        .unwrap()
        .game_map(
            JUNKENSTEIN_MAP,
            card.mode,
            "Junkenstein's Revenge",
            false,
            &[4, 0],
        )
        .unwrap();
    let mut scene = crate::scene_assets::SceneAssets::load(&runtime)
        .unwrap()
        .prepare_junkenstein(map, card, 0)
        .unwrap();
    scene.step_encounter(4200, None);
    let mode_variables = Arc::new(Variables::from([
        (9948, Value::Integer(0)),
        (6751, Value::Asset(card.difficulty)),
    ]));
    let (room, _) = scene.bot_simulation();
    let entity = room
        .create_enemy(EnemySpawn {
            graphs: Arc::clone(&graphs),
            codecs: Arc::clone(&codecs),
            definition: &definition,
            request: &request,
            mode: JUNKENSTEIN_REVENGE,
            mode_variables: mode_variables.clone(),
            tick: 4200,
            walk: crate::game_bots::BotWalk::default(),
            gate: None,
        })
        .unwrap();
    assert_eq!(room.take_created().len(), 1);
    assert_eq!(room.encounter_possessor(entity), Some(entity + 1));
    let enemy = room
        .state_mut(entity)
        .unwrap()
        .unwrap()
        .enemy
        .as_ref()
        .unwrap();
    let controller = enemy.scripts.controller.snapshot().unwrap();
    for graph in [0x0bc6, 0x0bc8] {
        assert!(
            controller
                .instances
                .values()
                .any(|instance| instance.graph == graph)
        );
    }
    assert!(
        controller.initialization_complete(),
        "{:?}",
        controller.diagnostics
    );
    let body = enemy.scripts.body.snapshot().unwrap();
    let encoder = SnapshotEncoder::new(&enemy.graphs, &enemy.codecs);
    encoder
        .full(&encoder.project(body, View::Observer).unwrap())
        .unwrap();
    assert_eq!(enemy.scripts.outgoing_damage(10.0, &[]), 10.0);

    room.set_mode_variables(mode_variables);
    let caller = Site {
        entity: crate::world::GAME_MODE_ENTITY,
        instance: 1,
        graph: 0x0cba,
        node: Some(9),
    };
    let queue_wave = |room: &mut RoomSimulation, entity: u32| {
        assert!(room.queue_encounter_wave(
            caller,
            entity + 1,
            PlayScript {
                policy: 0,
                overrides: Vec::new(),
                graph: 0x0c95,
                source: caller.entity,
                parameters: vec![(
                    0x0a40_0000_0000_03a1,
                    Value::Array(vec![Value::Vector(request.position)]),
                )],
                auto_retire: true,
            }
        ));
    };
    queue_wave(room, entity);

    let mut intro_id = None;
    let mut cameras = 0;
    let mut anims = 0;
    let mut ended = false;
    let mut voices = Vec::new();
    for frame in 4201..=5200 {
        scene.step_encounter(frame, None);
        let (room, queries) = scene.bot_simulation();
        room.set_external_targets(Vec::new());
        room.finish_tick(
            &queries,
            frame,
            Duration::from_millis(u64::from(frame) * 16),
        )
        .unwrap();
        let enemy = room
            .state_mut(entity)
            .unwrap()
            .unwrap()
            .enemy
            .as_ref()
            .unwrap();
        assert!(enemy.fault.is_none(), "frame {frame}: {:?}", enemy.fault);
        assert_eq!(enemy.scripts.outgoing_damage(10.0, &[]), 8.0);
        assert_eq!(
            enemy
                .scripts
                .outgoing_damage(10.0, &[0x0d80_0000_0000_3fce]),
            10.0,
        );
        let body = enemy.scripts.body.snapshot().unwrap();
        let wave = body.instances.values().find(|i| i.graph == 0x0cbc).unwrap();
        assert_eq!(
            wave.states[&60].kind,
            StateKind::OutgoingDamageFilter { registered: true }
        );
        for (&id, intro) in body.instances.iter().filter(|(_, i)| i.graph == 0x0ce0) {
            assert_eq!(*intro_id.get_or_insert(id), id);
            if let Some(animation) = intro.states.get(&7) {
                anims = anims.max(animation.activation);
            }
            if let Some(camera) = intro.states.get(&14) {
                if camera.active && cameras == 0 {
                    let encoder = SnapshotEncoder::new(&enemy.graphs, &enemy.codecs);
                    encoder
                        .full(&encoder.project(body, View::Observer).unwrap())
                        .unwrap();
                }
                cameras = cameras.max(camera.activation);
            }
            ended |= intro
                .states
                .get(&3)
                .is_some_and(|wait| wait.activation == 1 && !wait.active);
        }
        voices.extend(room.take_encounter_voice_requests());
    }
    assert_eq!((anims, cameras, ended), (1, 1, true));
    let cues: Vec<_> = voices
        .iter()
        .filter(|voice| voice.anchor == entity)
        .map(|voice| (voice.speaker, voice.stimulus))
        .collect();
    assert_eq!(
        cues,
        [
            (crate::world::GAME_MODE_ENTITY, 0x0ee0_0000_0000_06b6),
            (entity, 0x0ee0_0000_0000_06bd),
            (crate::world::GAME_MODE_ENTITY, 0x0ee0_0000_0000_06da),
        ]
    );

    let defender = crate::script_enemy::EnemyTarget {
        hero: None,
        filter_flags: None,
        tags: Default::default(),
        health: None,
        velocity: None,
        script_state: Default::default(),
        entity: 0xa000_0101,
        team: 0,
        pose: TargetPose {
            feet: [74.0, 12.6, -97.0],
            height: 1.8,
            radius: 0.35,
            eye: 1.55,
        },
        alive: true,
    };
    let mut empty_magazine = false;
    let mut fired_after_reload = false;
    let mut hit = None;
    let mut last_frame = 5200;
    for frame in 5201..=6300 {
        last_frame = frame;
        scene.step_encounter(frame, None);
        let (room, queries) = scene.bot_simulation();
        room.set_external_targets(vec![defender.clone()]);
        room.finish_tick(
            &queries,
            frame,
            Duration::from_millis(u64::from(frame) * 16),
        )
        .unwrap();
        let damage = room
            .take_external_enemy_damage()
            .into_iter()
            .find(|damage| damage.source == entity && damage.target == defender.entity);
        let enemy = room
            .state_mut(entity)
            .unwrap()
            .unwrap()
            .enemy
            .as_ref()
            .unwrap();
        assert!(enemy.fault.is_none(), "frame {frame}: {:?}", enemy.fault);
        let body = enemy.scripts.body.snapshot().unwrap();
        let weapon = body.instances.values().find(|i| i.graph == 0x01c6).unwrap();
        let shots = weapon.states.get(&9).map_or(0, |volley| volley.activation);
        empty_magazine |= weapon.variables[&53] == Value::Integer(0);
        if let Some(damage) = damage {
            if hit.is_none() {
                assert_eq!(shots, 1);
                assert_eq!(weapon.variables[&53], Value::Integer(4));
                let encoder = SnapshotEncoder::new(&enemy.graphs, &enemy.codecs);
                encoder
                    .full(&encoder.project(body, View::Observer).unwrap())
                    .unwrap();
            }
            hit = Some(damage.amount);
            if shots > 5 {
                fired_after_reload = empty_magazine && weapon.variables[&53] == Value::Integer(4);
                break;
            }
        }
    }
    let damage = hit.expect("Roadhog hits the nearby defender with the authored shotgun");
    assert!((damage - 1.44).abs() < 1e-6, "damage {damage}");
    assert!(fired_after_reload);

    let mut run_secondary = |distance: f64, direct: bool| {
        for _ in 0..85 {
            last_frame += 1;
            scene.step_encounter(last_frame, None);
            let (room, queries) = scene.bot_simulation();
            room.set_external_targets(Vec::new());
            room.finish_tick(
                &queries,
                last_frame,
                Duration::from_millis(u64::from(last_frame) * 16),
            )
            .unwrap();
            room.take_external_enemy_damage();
        }
        let mut defender = defender.clone();
        defender.pose.feet[2] = request.position[2] + distance;
        for _ in 0..300 {
            last_frame += 1;
            scene.step_encounter(last_frame, None);
            let (room, queries) = scene.bot_simulation();
            room.set_external_targets(vec![defender.clone()]);
            room.finish_tick(
                &queries,
                last_frame,
                Duration::from_millis(u64::from(last_frame) * 16),
            )
            .unwrap();
            let damage = room.take_external_enemy_damage();
            let split_in_flight = room.enemy_projectile_entities_ordered().len() > 1;
            let enemy = room
                .state_mut(entity)
                .unwrap()
                .unwrap()
                .enemy
                .as_ref()
                .unwrap();
            assert!(
                enemy.fault.is_none(),
                "frame {last_frame}: {:?}",
                enemy.fault
            );
            if let Some(hit) = damage
                .into_iter()
                .find(|hit| hit.source == entity && hit.target == defender.entity)
            {
                assert_eq!(split_in_flight, !direct);
                return hit.amount;
            }
        }
        panic!("Roadhog did not hit the defender at {distance} metres");
    };
    assert!((run_secondary(8.9, true) - 8.0).abs() < 1e-6);
    assert!((run_secondary(12.0, false) - 1.44).abs() < 1e-6);

    let (room, _) = scene.bot_simulation();
    let first_body = room.state_mut(entity).unwrap().unwrap();
    let enemy = first_body.enemy.as_mut().unwrap();
    enemy
        .scripts
        .teardown(&enemy.graphs, &enemy.binding, &mut first_body.vitals)
        .unwrap();
    assert_eq!(enemy.scripts.outgoing_damage(10.0, &[]), 10.0);

    let (original, queries) = scene.bot_simulation();
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.set_spawn_anchors(Arc::clone(original.spawn_anchors().unwrap()));
    let repeated = room
        .create_enemy(EnemySpawn {
            graphs,
            codecs,
            definition: &definition,
            request: &request,
            mode: JUNKENSTEIN_REVENGE,
            mode_variables: Arc::new(Variables::from([
                (9948, Value::Integer(0)),
                (6751, Value::Asset(card.difficulty)),
                (8521, Value::Bool(true)),
                (8566, Value::Bool(true)),
            ])),
            tick: 7000,
            walk: crate::game_bots::BotWalk::default(),
            gate: None,
        })
        .unwrap();
    queue_wave(&mut room, repeated);
    room.set_external_targets(vec![defender.clone()]);
    let mut hit = false;
    for frame in 7001..=7200 {
        room.finish_tick(
            &queries,
            frame,
            Duration::from_millis(u64::from(frame) * 16),
        )
        .unwrap();
        assert!(room.take_boss_intro_starts().is_empty());
        let enemy = state(&room, repeated).unwrap().enemy.as_ref().unwrap();
        assert!(enemy.fault.is_none(), "frame {frame}: {:?}", enemy.fault);
        assert!(
            !enemy
                .scripts
                .body
                .snapshot()
                .unwrap()
                .instances
                .values()
                .any(|instance| instance.graph == 0x0ce0)
        );
        if room.take_external_enemy_damage().iter().any(|impact| {
            impact.source == repeated && impact.target == defender.entity && impact.amount > 0.0
        }) {
            hit = true;
            break;
        }
    }
    assert!(hit, "returning Roadhog did not shoot the defender");
}

#[test]
#[ignore = "tier:t3a-runtime: requires the external 104319 Junkenstein Boss graphs and codecs"]
fn authored_reaper_publishes_an_observer_baseline_and_receives_wave_setup() {
    use crate::{
        game_content::{JUNKENSTEIN_MAP, JUNKENSTEIN_REVENGE, JunkensteinCard, MapCatalog},
        game_heroes::HeroCatalog,
        npc_catalog::encounter_definition,
        script_enemy::EnemySpawn,
        script_init::{CreationKind, EntityCreation},
        script_wire::{Value, Variables},
    };
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let codecs = crate::test_support::runtime::shared_runtime_104319().codecs();
    let heroes = HeroCatalog::load(runtime.join("data/game_heroes_174.json")).unwrap();
    let hero = 0x02e0_0000_0000_0002;
    let definition = encounter_definition(None, &graphs, &heroes, hero).unwrap();
    let request = EntityCreation {
        position: crate::pve_encounter::navigation::balcony_anchor_position(),
        kind: CreationKind::Hero {
            hero,
            team: 1,
            yaw: 180.0,
            flags: [Value::Bool(false), Value::Bool(false)],
            controller: Some(graphs.enemy_pair(hero).unwrap().controller),
            skin: None,
        },
    };
    let map = MapCatalog::load(runtime.join("data/game_maps_174.json"))
        .unwrap()
        .game_map(
            JUNKENSTEIN_MAP,
            JUNKENSTEIN_REVENGE,
            "Junkenstein's Revenge",
            false,
            &[4, 0],
        )
        .unwrap();
    let mut scene = crate::scene_assets::SceneAssets::load(&runtime)
        .unwrap()
        .prepare_junkenstein(map, JunkensteinCard::from_index(0x3c).unwrap(), 0)
        .unwrap();
    scene.step_encounter(4200, None);
    let (room, _) = scene.bot_simulation();
    let entity = room
        .create_enemy(EnemySpawn {
            graphs,
            codecs,
            definition: &definition,
            request: &request,
            mode: JUNKENSTEIN_REVENGE,
            mode_variables: Arc::new(Variables::new()),
            tick: 4200,
            walk: crate::game_bots::BotWalk::default(),
            gate: None,
        })
        .unwrap();
    assert_eq!(entity, BOT_ENTITY);
    assert_eq!(room.take_created().len(), 1);
    assert_eq!(room.enemy_projections().unwrap().count(), 1);
    let state = room.state_mut(entity).unwrap().unwrap();
    let enemy = state.enemy.as_mut().unwrap();
    assert_eq!(enemy.binding.controller, entity + 1);
    assert!(
        enemy
            .scripts
            .controller
            .snapshot()
            .unwrap()
            .initialization_complete()
    );
    assert_eq!(
        enemy.scripts.controller_display_name(),
        Some(0x0de0_0000_0000_7106)
    );
    let defender = 0xa000_0101;
    enemy.scripts.set_defenders(Arc::from([defender]));
    for frame in 4201..=4262 {
        enemy
            .scripts
            .advance(&enemy.graphs, &enemy.binding, &mut state.vitals, frame)
            .unwrap_or_else(|error| panic!("Reaper stopped at frame {frame}: {error}"));
    }
    let sightings = enemy.scripts.take_sightings();
    assert_eq!(sightings.len(), 1);
    let sighting = &sightings[0];
    assert_eq!(
        (sighting.source.entity, sighting.target),
        (entity, defender)
    );
    assert_eq!(sighting.parameters[&0x8d], Value::Integer(1));
    assert_eq!(sighting.parameters[&0x5c], Value::Entity(entity));
    assert!(enemy.scripts.take_sightings().is_empty());
    let controller = enemy.binding.controller;
    room.set_mode_variables(Arc::new(Variables::from([
        (9948, Value::Integer(0)),
        (
            6751,
            Value::Asset(JunkensteinCard::from_index(0x3c).unwrap().difficulty),
        ),
    ])));
    assert_eq!(room.encounter_possessor(entity), Some(controller));
    let caller = crate::script_init::Site {
        entity: crate::world::GAME_MODE_ENTITY,
        instance: 1,
        graph: 0x0cba,
        node: Some(9),
    };
    let request = || crate::script_init::PlayScript {
        policy: 0,
        overrides: Vec::new(),
        graph: 0x0c95,
        source: caller.entity,
        parameters: vec![(
            0x0a40_0000_0000_03a1,
            Value::Array(vec![Value::Vector([74.0, 12.6, -99.0])]),
        )],
        auto_retire: true,
    };
    assert!(!room.queue_encounter_wave(caller, entity, request()));
    assert!(room.queue_encounter_wave(caller, controller, request()));
    let state = room.state_mut(entity).unwrap().unwrap();
    let enemy = state.enemy.as_mut().unwrap();
    enemy
        .scripts
        .advance(&enemy.graphs, &enemy.binding, &mut state.vitals, 4263)
        .unwrap();
    assert_eq!(state.vitals.maximum(), 1000.0);
    let direction = enemy
        .scripts
        .facing_direction()
        .expect("authored facing record");
    assert!(direction[0].abs() < 1e-6);
    assert_eq!(direction[2], -1.0);
    state.bot.yaw = 0.0;
    state.bot.apply_encounter_facing(direction, 4263);
    assert_eq!(state.bot.movement(4263).yaw, -32768);
    let body = enemy.scripts.body.snapshot().unwrap();
    let wave_body = body
        .instances
        .values()
        .find(|instance| instance.graph == 0x0cbc)
        .unwrap();
    assert!(wave_body.states[&52].active);
    assert_eq!(
        wave_body.states[&52].kind,
        crate::script_init::StateKind::SameTeamContact { registered: true }
    );
    assert_eq!(
        body.instances
            .values()
            .filter(|instance| instance.graph == 0x0ce0)
            .count(),
        1
    );
    assert!(
        body.instances
            .values()
            .any(|instance| instance.graph == 0x0cbc)
    );
    let controller = enemy.scripts.controller.snapshot().unwrap();
    let anchors = enemy.binding.spawn_anchors.as_ref().unwrap();
    let &[target] = anchors.targets(0x0d60_0000_0000_0321).unwrap() else {
        panic!("expected one authored controller target");
    };
    let wave = controller
        .instances
        .values()
        .find(|instance| instance.graph == 0x0c95)
        .unwrap();
    assert_eq!(
        wave.variables[&536],
        Value::Array(vec![Value::Entity(target)])
    );
    let approach = controller
        .instances
        .values()
        .find(|instance| instance.graph == 0x0ce2)
        .unwrap();
    assert_eq!(
        approach.variables[&431],
        Value::Vector([84.9754638671875, 12.68067741394043, -79.8869400024414])
    );
    assert_eq!(approach.variables[&501], Value::Float(10.78968620300293));
    for snapshot in [body, controller] {
        assert!(
            !snapshot.diagnostics.iter().any(|diagnostic| {
                matches!(
                    diagnostic.issue,
                    crate::script_init::Issue::UnsupportedField("PlayScript target component")
                )
            }),
            "{:?}",
            snapshot.diagnostics
        );
    }
    let mode = scene.encounter_snapshot().unwrap();
    assert_ne!(mode.variables.get(&8520), Some(&Value::Bool(true)));
    let diagnostics = mode.diagnostics.len();
    scene.step_encounter(4264, None);
    let mode = scene.encounter_snapshot().unwrap();
    assert_eq!(
        mode.diagnostics.len(),
        diagnostics,
        "{:?}",
        mode.diagnostics
    );
    assert_eq!(mode.variables[&8520], Value::Bool(true));
    assert!(scene.bot_simulation().0.take_boss_intro_starts().is_empty());
    let (room, _) = scene.bot_simulation();
    let state = room.state_mut(entity).unwrap().unwrap();
    let enemy = state.enemy.as_mut().unwrap();
    for frame in 4264..=4356 {
        enemy
            .scripts
            .advance(&enemy.graphs, &enemy.binding, &mut state.vitals, frame)
            .unwrap_or_else(|error| panic!("Reaper at {frame}: {error}"));
    }
    let body = enemy.scripts.body.snapshot().unwrap();
    let intro = body
        .instances
        .values()
        .find(|instance| instance.graph == 0x0ce0)
        .unwrap();
    // The half-second wait must follow 0CE0:76 to the one-second wait.
    assert!(!intro.states[&23].active);
    assert!(intro.states[&15].active);
    assert_eq!(intro.states[&15].activation, 1);
    let encoder = crate::script_snapshot_wire::SnapshotEncoder::new(&enemy.graphs, &enemy.codecs);
    let observer = encoder
        .project(body, crate::script_snapshot_wire::View::Observer)
        .unwrap();
    encoder.full(&observer).unwrap();
    assert!(enemy.scripts.take_voice_requests().is_empty());
    for frame in 4357..=4570 {
        enemy
            .scripts
            .advance(&enemy.graphs, &enemy.binding, &mut state.vitals, frame)
            .unwrap_or_else(|error| panic!("Reaper at {frame}: {error}"));
    }
    let body = enemy.scripts.body.snapshot().unwrap();
    let intro = body
        .instances
        .values()
        .find(|instance| instance.graph == 0x0ce0)
        .unwrap();
    assert_eq!(intro.states[&39].activation, 1);
    assert!(!intro.states[&39].active);
    assert_eq!(
        room.take_encounter_voice_requests(),
        [crate::pve_encounter::voice::VoiceRequest {
            anchor: entity,
            speaker: crate::world::GAME_MODE_ENTITY,
            stimulus: 0x0ee0_0000_0000_06b5,
            line: 0x0760_0000_0000_8cb1,
        }]
    );
    assert!(room.take_encounter_voice_requests().is_empty());
    let state = room.state_mut(entity).unwrap().unwrap();
    let enemy = state.enemy.as_mut().unwrap();
    for frame in 4571..=4763 {
        enemy
            .scripts
            .advance(&enemy.graphs, &enemy.binding, &mut state.vitals, frame)
            .unwrap_or_else(|error| panic!("Reaper at {frame}: {error}"));
    }
    let snapshot = enemy.scripts.body.snapshot().unwrap();
    let (&intro_id, intro) = snapshot
        .instances
        .iter()
        .find(|(_, instance)| instance.graph == 0x0ce0)
        .unwrap();
    for (raw, message) in [
        (8, crate::pve_encounter::messages::BOSS_PAUSE),
        (14, crate::pve_encounter::messages::BOSS_CAMERA),
    ] {
        let state = &intro.states[&raw];
        assert!(state.active);
        assert_eq!(state.activation, 1);
        assert_eq!(
            state.kind,
            crate::script_init::StateKind::PersistentSend(message)
        );
    }
    assert_eq!(intro.variables[&8695], Value::Asset(0x0880_0000_0000_0010));
    assert_eq!(
        intro.states[&2].kind,
        crate::script_init::StateKind::CinematicTimeScale {
            boundary_frame: 4764
        }
    );
    let encoder = crate::script_snapshot_wire::SnapshotEncoder::new(&enemy.graphs, &enemy.codecs);
    encoder
        .full(
            &encoder
                .project(snapshot, crate::script_snapshot_wire::View::Observer)
                .unwrap(),
        )
        .unwrap();
    for frame in 4764..=4820 {
        enemy
            .scripts
            .advance(&enemy.graphs, &enemy.binding, &mut state.vitals, frame)
            .unwrap_or_else(|error| panic!("Reaper at {frame}: {error}"));
    }
    let snapshot = enemy.scripts.body.snapshot().unwrap();
    let intro = &snapshot.instances[&intro_id];
    assert_eq!(intro.states[&14].activation, 1);
    assert!(!intro.states[&14].active);
    assert!(!intro.states[&2].active);
    assert!(matches!(
        intro.states[&2].kind,
        crate::script_init::StateKind::CinematicTimeScale { boundary_frame }
            if boundary_frame > 4764 && boundary_frame <= 4821
    ));
    assert_eq!(enemy.scripts.cinematic_aim(), None);
    assert_eq!(enemy.scripts.facing_direction(), None);
    assert_eq!(
        room.take_encounter_voice_requests(),
        [crate::pve_encounter::voice::VoiceRequest {
            anchor: entity,
            speaker: entity,
            stimulus: 0x0ee0_0000_0000_06bd,
            line: 0x0760_0000_0000_8a2b,
        }]
    );
    assert_eq!(
        room.take_defender_messages(),
        [
            crate::pve_encounter::messages::RESET_HIGHLIGHTS,
            crate::pve_encounter::messages::BOSS_INTRO_ENDED,
            crate::pve_encounter::messages::RESET_HIGHLIGHTS,
        ]
        .map(|message| DefenderMessage {
            target: None,
            source: entity,
            message,
            parameters: crate::script_wire::Variables::new(),
        })
    );

    let (room, queries) = scene.bot_simulation();
    let step = |room: &mut RoomSimulation, tick| {
        room.finish_tick(&queries, tick, Duration::from_millis(u64::from(tick) * 16))
            .unwrap();
    };
    room.set_external_targets(Vec::new());
    step(room, 4821);
    room.set_external_targets(vec![crate::script_enemy::EnemyTarget {
        hero: None,
        filter_flags: None,
        tags: Default::default(),
        health: None,
        velocity: None,
        script_state: Default::default(),
        entity: defender,
        team: 0,
        pose: TargetPose {
            feet: [87.0, 12.6, -64.0],
            height: 1.8,
            radius: 0.35,
            eye: 1.55,
        },
        alive: true,
    }]);
    room.set_mode_boss_pause(true);
    step(room, 4822);
    let state = room.state_mut(entity).unwrap().unwrap();
    assert_eq!(
        state.bot.position,
        crate::pve_encounter::navigation::balcony_anchor_position()
    );
    assert!(matches!(
        state.enemy.as_ref().unwrap().reaper_exit,
        Some(ReaperExit::Waiting)
    ));
    room.set_mode_boss_pause(false);
    let mut airborne = false;
    let mut landing = None;
    for tick in 4823..=5023 {
        step(room, tick);
        let state = room.state_mut(entity).unwrap().unwrap();
        let enemy = state.enemy.as_ref().unwrap();
        assert!(enemy.fault.is_none(), "{tick}: {:?}", enemy.fault);
        airborne |= state.bot.movement(tick).flags & crate::mover_posture::IN_AIR != 0;
        if enemy.reaper_exit.is_none() {
            landing = Some((tick, state.bot.position));
            break;
        }
    }
    let (landed, position) = landing.expect("Reaper lands on the street");
    assert!(airborne);
    assert!(
        position[1] < crate::pve_encounter::navigation::balcony_anchor_position()[1] - 3.0,
        "{position:?}"
    );
    let defender_position = [87.0, 12.6, -64.0];
    let mut in_range = None;
    for tick in landed + 1..=landed + 900 {
        step(room, tick);
        let state = room.state_mut(entity).unwrap().unwrap();
        let range = norm(std::array::from_fn(|axis| {
            state.bot.position[axis] - defender_position[axis]
        }));
        if range <= 20.0 && state.bot.velocity == [0.0; 3] {
            in_range = Some((tick, state.bot.position));
            break;
        }
    }
    let (arrived, in_range) = in_range.expect("Reaper pursues to a visible firing position");
    assert_ne!(in_range, position);
    let fire_state = |room: &mut RoomSimulation| {
        let state = room.state_mut(entity).unwrap().unwrap();
        let enemy = state.enemy.as_ref().unwrap();
        assert!(enemy.fault.is_none(), "{:?}", enemy.fault);
        let snapshot = enemy.scripts.body.snapshot().unwrap();
        let weapon = snapshot
            .instances
            .values()
            .find(|i| i.graph == 0x0019)
            .unwrap();
        (
            weapon.states.get(&6).map_or(0, |volley| volley.activation),
            enemy.scripts.body.command_buttons(),
        )
    };
    assert_eq!(fire_state(room), (1, 1));
    let impacts = room.take_external_enemy_damage();
    assert!(
        !impacts.is_empty(),
        "the authored volley must hit the visible defender"
    );
    assert!(impacts.iter().all(|hit| hit.source == entity
        && hit.target == defender
        && (0.524..=1.75).contains(&hit.amount)));
    {
        let enemy = room
            .state_mut(entity)
            .unwrap()
            .unwrap()
            .enemy
            .as_ref()
            .unwrap();
        let body = enemy.scripts.body.snapshot().unwrap();
        let (&weapon_id, weapon) = body
            .instances
            .iter()
            .find(|(_, i)| i.graph == 0x0019)
            .unwrap();
        assert_eq!(weapon.variables[&198], Value::Integer(8));
        assert_eq!(weapon.variables[&53], Value::Integer(7));
        let encoder =
            crate::script_snapshot_wire::SnapshotEncoder::new(&enemy.graphs, &enemy.codecs);
        let observer = encoder
            .project(body, crate::script_snapshot_wire::View::Observer)
            .unwrap();
        assert_eq!(
            observer
                .volley_identity(weapon_id, 6)
                .map(|(counter, _)| counter),
            Some(1)
        );
        encoder.full(&observer).unwrap();
    }
    let pose = room
        .state_mut(entity)
        .unwrap()
        .unwrap()
        .bot
        .movement(arrived);
    let direction = crate::game_hitscan::aim_direction(&Command {
        yaw: pose.yaw,
        pitch: pose.pitch,
        ..Command::default()
    });
    let delta: [f64; 3] = std::array::from_fn(|axis| defender_position[axis] - in_range[axis]);
    let range = norm(delta);
    assert!(
        delta
            .into_iter()
            .zip(direction)
            .map(|(offset, axis)| offset * axis)
            .sum::<f64>()
            > range * 0.99
    );
    let mut eye = in_range;
    eye[1] += 1.55;
    assert_eq!(queries.hitscan_wall(eye, direction, range).unwrap(), None);
    for tick in arrived + 1..=arrived + 5 {
        step(room, tick);
        let state = room.state_mut(entity).unwrap().unwrap();
        assert_eq!(state.bot.position, in_range);
    }
    let relocated = [89.0, 12.6, -64.0];
    room.set_external_targets(vec![crate::script_enemy::EnemyTarget {
        hero: None,
        filter_flags: None,
        tags: Default::default(),
        health: None,
        velocity: None,
        script_state: Default::default(),
        entity: defender,
        team: 0,
        pose: TargetPose {
            feet: relocated,
            height: 1.8,
            radius: 0.35,
            eye: 1.55,
        },
        alive: true,
    }]);
    room.set_mode_boss_pause(true);
    step(room, arrived + 6);
    assert_eq!(
        room.state_mut(entity).unwrap().unwrap().bot.position,
        in_range
    );
    assert_eq!(fire_state(room), (1, 0));
    room.set_mode_boss_pause(false);
    let resumed = (arrived + 7..=arrived + 300)
        .find(|&tick| {
            step(room, tick);
            let bot = &room.state_mut(entity).unwrap().unwrap().bot;
            bot.position != in_range || bot.movement(tick).yaw != pose.yaw
        })
        .expect("Reaper updates its pursuit after the defender moves");
    room.set_external_targets(vec![crate::script_enemy::EnemyTarget {
        hero: None,
        filter_flags: None,
        tags: Default::default(),
        health: None,
        velocity: None,
        script_state: Default::default(),
        entity: defender,
        team: 0,
        pose: TargetPose {
            feet: relocated,
            height: 1.8,
            radius: 0.35,
            eye: 1.55,
        },
        alive: false,
    }]);
    step(room, resumed + 1);
    assert_eq!(
        room.state_mut(entity).unwrap().unwrap().bot.velocity,
        [0.0; 3]
    );
    assert_eq!(fire_state(room).1, 0);

    room.set_external_targets(vec![crate::script_enemy::EnemyTarget {
        hero: None,
        filter_flags: None,
        tags: Default::default(),
        health: None,
        velocity: None,
        script_state: Default::default(),
        entity: defender,
        team: 0,
        pose: TargetPose {
            feet: defender_position,
            height: 1.8,
            radius: 0.35,
            eye: 1.55,
        },
        alive: true,
    }]);
    let mut fired_after_intro_retired = false;
    let mut last_volley = fire_state(room).0;
    let mut empty_magazine = false;
    let mut reloaded_after_empty = false;
    for tick in resumed + 2..=resumed + 750 {
        step(room, tick);
        let (volley, _) = fire_state(room);
        let enemy = room
            .state_mut(entity)
            .unwrap()
            .unwrap()
            .enemy
            .as_ref()
            .unwrap();
        if !enemy.scripts.boss_intro_finished() && volley > last_volley {
            fired_after_intro_retired = true;
        }
        let weapon = enemy
            .scripts
            .body
            .snapshot()
            .unwrap()
            .instances
            .values()
            .find(|instance| instance.graph == 0x0019)
            .unwrap();
        empty_magazine |= weapon.variables[&53] == Value::Integer(0);
        last_volley = volley;
        if volley > 8 {
            reloaded_after_empty = empty_magazine && weapon.variables[&53] == Value::Integer(7);
            break;
        }
    }
    assert!(
        fired_after_intro_retired,
        "Reaper keeps firing after the intro graph is retired"
    );
    assert!(
        reloaded_after_empty,
        "Reaper fires again after exhausting the initial eight rounds"
    );
}
