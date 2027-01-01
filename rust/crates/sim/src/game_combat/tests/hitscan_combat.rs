use super::*;

#[test]
fn combat_target_admission_applies_team_and_liveness_rules_to_bots() {
    let mut bot = fixture_bots().remove(0);
    let shooter = bot.entity + 1;
    let allied_team = bot.spawn.team;
    let hostile_team = 0;
    assert_ne!(allied_team, hostile_team);

    assert!(eligible_bot(&bot, shooter, hostile_team, false));
    assert!(!eligible_bot(&bot, shooter, allied_team, false));
    assert!(eligible_bot(&bot, shooter, allied_team, true));
    assert!(!eligible_bot(&bot, bot.entity, allied_team, true));

    bot.dead = true;
    assert!(!eligible_bot(&bot, shooter, hostile_team, false));
    assert!(!eligible_bot(&bot, shooter, hostile_team, true));
}

#[test]
fn autonomous_pet_movement_remains_separate_from_reliable_health() {
    use crate::{
        game_egress::{GameEgress, RecordSource},
        game_heroes::HeroCatalog,
        game_replication::WorldDelivery,
        match_scene::{PlayerAppearance, PlayerCard},
        scene_assets::PreparedScene,
        script_graph::GraphStore,
    };
    const BODY_GRAPH: u32 = 0x0033;
    use serde_json::{Value, json};

    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/room-pet-movement-delivery-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(fixture["evidence"], "synthetic-rust");
    let input = &fixture["input"];
    let definition = input["definition"].as_str().unwrap();
    let definition_id = orpheus_core::parse_guid(definition).unwrap();
    let max_health = input["health"].as_f64().unwrap();
    let damage = input["damage"].as_f64().unwrap();
    let spawn_tick = u32::try_from(input["spawn_tick"].as_u64().unwrap()).unwrap();
    let spawn_position: [f64; 3] = serde_json::from_value(input["position"].clone()).unwrap();
    let graphs = json!({
        "version": 1, "missing": [],
        "graphs": [{
            "index": BODY_GRAPH, "items": 0, "nodes": [], "states": [],
            "entries": [], "remote": [], "sync_vars": [], "containers": {},
            "unknown_nodes": [],
            "header": {
                "m_nodesBitCount": 1, "m_statesBitCount": 1,
                "m_remoteSyncNodesBitCount": 1, "m_syncVarsBitCount": 1
            },
            "fields": {"m_publicSchema": {"m_entries": [{
                "m_0D09D2D9": "0x0D800000000000C7",
                "m_value": {"m_value": max_health}
            }]}}
        }],
        "bodies": {(definition): {
            "name": "Synthetic moving pet", "manager": null,
            "mover_capsule": [0.75, 4.0],
            "graphs": [{"graph": BODY_GRAPH, "m_75408640": 0}], "weapons": []
        }}
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&graphs).unwrap()).unwrap());
    let mut scene = PreparedScene::fixture_for_owner_admission(HeroCatalog::default());
    let source = 0xa000_0201;
    let observer_id = 0xa000_0300;
    let card = PlayerCard::default();
    let viewer = PlayerAppearance {
        entity: observer_id,
        slot: 0,
        team: 0,
        card: &card,
    };
    let mut observer = WorldDelivery::new(observer_id);
    observer
        .start(&scene, &viewer, spawn_tick - BOT_RECORD_DELAY)
        .unwrap();
    let pet = next_pet_wire_id();
    let mode = scene.map().mode_guid;
    let room = scene.simulation_mut();
    room.enable_spatial_queries(false, Arc::new(fixture_ground()), RoomSpatialNeeds::Queries);
    room.set_script_graphs(graphs, mode);
    room.spawn_room_pet(
        source,
        1,
        pet,
        definition_id,
        None,
        spawn_position,
        0,
        None,
        None,
        spawn_tick,
    );
    let [create]: [EntityUpdate; 1] = room.take_created().try_into().unwrap();
    observer.create_bot(create);

    let pose_tick = spawn_tick + 2;
    room.prepare_spatial_frame(pose_tick).unwrap();
    room.advance_deployables(pose_tick);
    let position = room.pet(pet).unwrap().position;
    assert!(position[2] > spawn_position[2], "{position:?}");
    assert!(room.take_scripted_health().is_empty());
    assert_eq!(
        room.damage_barrier_or_deployable(
            pet,
            true,
            damage,
            observer_id,
            pose_tick,
            Duration::ZERO
        ),
        damage
    );
    let [health]: [EntityUpdate; 1] = room.take_scripted_health().try_into().unwrap();
    let vitals = room.pet(pet).unwrap().vitals.as_ref().unwrap();
    assert_eq!(vitals.total(), max_health - damage);
    assert_eq!(health.entity, pet);
    assert_eq!(
        health.operation,
        Some(Operation::Update(vec![vitals.component()]))
    );
    assert!(health.movement.is_none());
    observer.queue_health(health);
    assert!(!observer.identity_ready(pet));
    assert!(observer.movement(&scene, pose_tick).unwrap().is_empty());

    let mut egress = GameEgress::default();
    for sequence in 1..=8 {
        observer
            .send_frame(pose_tick, vec![], false, None, &mut egress, |_| {
                Ok::<_, io::Error>(sequence)
            })
            .unwrap();
        observer.acknowledge(egress.acknowledge(sequence + 1, 1), Duration::ZERO);
        if observer.identity_ready(pet) {
            break;
        }
    }
    assert!(observer.identity_ready(pet));
    assert!(observer.health_pending(pet));
    let [pose]: [EntityUpdate; 1] = observer
        .movement(&scene, pose_tick)
        .unwrap()
        .try_into()
        .unwrap();
    assert_eq!(pose.entity, pet);
    assert!(pose.operation.is_none());
    assert_eq!(pose.movement.unwrap().position, position);
    let sent = observer
        .send_frame(pose_tick, vec![pose], false, None, &mut egress, |_| {
            Ok::<_, io::Error>(9)
        })
        .unwrap();
    assert_eq!(
        sent.records,
        [RecordSource::Queued(0), RecordSource::Movement(0)]
    );
}

#[test]
fn spatial_candidates_capture_living_room_bodies_once_per_frame() {
    check_spatial_candidates_frame(false);
    check_spatial_candidates_frame(true);
}

#[test]
fn frozen_view_query_only_reports_empty_when_no_other_actor_can_match() {
    use crate::{
        contact_world::ContactWorld, mover::Mover, mover_settings::MoverSettings,
        script_init::ViewTargetQuery,
    };

    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.enable_spatial_queries(false, Arc::new(fixture_ground()), RoomSpatialNeeds::Queries);
    let query = ViewTargetQuery {
        source: 9,
        offset: [0.0; 3],
        eye_heading: None,
        eye_pitch: None,
        range: 10.0,
        aperture: 22.0,
        limit: 4,
        profile: 1,
        masks: [1, 0, 16],
        ranking: &serde_json::Value::Null,
        sight: None,
    };
    let frame = FIXTURE_CONTEXT.tick;
    let snapshot = room.capture_spatial_frame(frame).unwrap().unwrap();
    assert_eq!(snapshot.empty_view_targets(&query), None);
    for (entity, slot) in [(9, 0), (11, 1)] {
        let mover = Mover::new(
            MoverSettings::default(),
            Arc::new(ContactWorld::new(Vec::new()).unwrap()),
            [4.0, 0.0, 2.0],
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
            slot,
            0,
            1,
            mover,
            None,
            frame,
            None,
        ))
        .unwrap();
        let snapshot = room.capture_spatial_frame(frame).unwrap().unwrap();
        let expected = (slot == 0).then(Vec::new);
        assert_eq!(snapshot.empty_view_targets(&query), expected);
    }

    // Bots are also valid view targets (e.g. Mercy/Zen/Sombra/Zarya on Practice Range bots),
    // so a solo player in a room with living bots must not short-circuit to an empty result.
    let mut bot_room = RoomSimulation::new(fixture_bots()).unwrap();
    bot_room.enable_spatial_queries(false, Arc::new(fixture_ground()), RoomSpatialNeeds::Queries);
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [4.0, 0.0, 2.0],
        0,
        0x08,
    )
    .unwrap();
    bot_room
        .spawn_player_body(PlayerBodyState::new(
            BodyId {
                entity: 9,
                generation: 1,
            },
            109,
            0,
            0,
            1,
            mover,
            None,
            frame,
            None,
        ))
        .unwrap();
    let bot_snapshot = bot_room.capture_spatial_frame(frame).unwrap().unwrap();
    assert_eq!(bot_snapshot.empty_view_targets(&query), None);
}

#[test]
fn actor_bone_point_uses_the_frozen_body_skin_pose_and_generation() {
    use crate::{contact_world::ContactWorld, mover::Mover, mover_settings::MoverSettings};

    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/owner-model-hardpoints-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let guid = |v: &serde_json::Value| orpheus_core::parse_guid(v.as_str().unwrap()).unwrap();
    let definition = guid(&input["body"]);
    let bone = guid(&input["bone"]);
    let skin = guid(&input["selections"][1]);
    let local = serde_json::from_value(input["bone_local_point"].clone()).unwrap();
    let key = input["body"].as_str().unwrap();
    let bundle = serde_json::json!({
        "version":1, "missing":[], "graphs":[],
        "bodies":{(key):{"name":"Fixture","graphs":[],"weapons":[],
                         "model_hardpoints":input["model_hardpoints"]}}
    });
    let graphs =
        crate::script_graph::GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap();
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.enable_spatial_queries(
        false,
        Arc::new(fixture_ground()),
        RoomSpatialNeeds::EntityFacts,
    );
    let body = BodyId {
        entity: 71,
        generation: 1,
    };
    let contact = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let spawn = |room: &mut RoomSimulation, id: BodyId, skin| {
        let mut create = crate::world::Create::new(definition, vec![]);
        create.skin.guid = skin;
        let update = EntityUpdate {
            entity: id.entity,
            operation: Some(Operation::Create(Box::new(create))),
            ..Default::default()
        };
        let mover = Mover::new(
            MoverSettings::default(),
            Arc::clone(&contact),
            [3.0, 4.0, 5.0],
            16384,
            0x08,
        )
        .unwrap();
        room.spawn_player_body(PlayerBodyState::new(
            id,
            70,
            0,
            0,
            1,
            mover,
            None,
            10,
            Some(update),
        ))
        .unwrap();
    };
    spawn(&mut room, body, 0);
    room.prepare_spatial_frame(10).unwrap();
    let first = room.spatial_frame().unwrap();
    let target = first
        .actor_bone_point(&graphs, body.entity, bone, local)
        .unwrap();
    assert!(
        target
            .iter()
            .zip([17.0, 12.0, 1.0])
            .all(|(a, b)| (a - b).abs() < 1e-6)
    );
    let replacement = BodyId {
        generation: 2,
        ..body
    };
    spawn(&mut room, replacement, skin);
    room.prepare_spatial_frame(11).unwrap();
    let next = room.spatial_frame().unwrap();
    assert_eq!(
        next.actor_bone_point(&graphs, body.entity, bone, local),
        None
    );
    assert_eq!(
        first.actor_bone_point(&graphs, body.entity, bone, local),
        Some(target)
    );
    assert!(
        next.actor_bone_point(&graphs, body.entity, 0, local)
            .is_some()
    );
    assert!(room.retire_player_body(replacement));
    room.prepare_spatial_frame(12).unwrap();
    assert_eq!(
        room.spatial_frame()
            .unwrap()
            .actor_bone_point(&graphs, body.entity, 0, local),
        None
    );
}

#[test]
fn spatial_actor_poses_follow_room_frames_and_body_generations() {
    use crate::{contact_world::ContactWorld, mover::Mover, mover_settings::MoverSettings};

    type Pose = (Vec3, [i32; 2]);

    #[derive(serde::Deserialize)]
    struct Input {
        frame: u32,
        bot_poses: [Pose; 2],
        player_poses: [Pose; 2],
        damage: f64,
    }

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-room-actor-pose-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(fixture["case_id"], "script-room-actor-pose.synthetic.v1");
    assert_eq!(fixture["evidence"], "synthetic-rust");
    let Input {
        frame,
        bot_poses,
        player_poses,
        damage,
    } = serde_json::from_value(fixture["input"].clone()).unwrap();
    let player_eyes: [Vec3; 2] =
        serde_json::from_value(fixture["expected"]["player_eye_positions"].clone()).unwrap();

    let bot = fixture_bots().remove(0);
    let bot_wire = bot.entity;
    let mut room = RoomSimulation::new(vec![bot]).unwrap();
    let move_bot = |room: &mut RoomSimulation, (position, angles): Pose, frame| {
        let bot = room.body_mut(bot_wire).unwrap();
        bot.position = position;
        bot.apply_encounter_aim(angles, frame);
    };
    let body = BodyId {
        entity: 71,
        generation: 1,
    };
    let contact = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let spawn = |room: &mut RoomSimulation, id, (position, [yaw, _]): Pose| {
        let mover = Mover::new(
            MoverSettings {
                eye_height_override: Some(1.55),
                ..MoverSettings::default()
            },
            Arc::clone(&contact),
            position,
            yaw,
            0x08,
        )
        .unwrap();
        room.spawn_player_body(PlayerBodyState::new(
            id, 70, 0, 0, 1, mover, None, frame, None,
        ))
        .unwrap();
    };

    move_bot(&mut room, bot_poses[0], frame);
    spawn(&mut room, body, player_poses[0]);
    room.enable_spatial_queries(
        false,
        Arc::new(fixture_ground()),
        RoomSpatialNeeds::EntityFacts,
    );
    room.prepare_spatial_frame(frame).unwrap();
    let initial = Arc::clone(&room.spatial().spatial_frame.as_ref().unwrap().1);
    assert_eq!(initial.actor_pose(bot_wire), Some(bot_poses[0]));
    assert_eq!(initial.actor_eye_position(bot_wire), None);
    assert_eq!(initial.actor_pose(body.entity), Some(player_poses[0]));
    assert_eq!(
        initial.actor_eye_position(body.entity),
        Some(player_eyes[0])
    );
    let old_player = initial.script_targets[&body.entity].entity;

    move_bot(&mut room, bot_poses[1], frame);
    let replacement = BodyId {
        generation: 2,
        ..body
    };
    spawn(&mut room, replacement, player_poses[1]);
    room.prepare_spatial_frame(frame).unwrap();
    let same_frame = &room.spatial().spatial_frame.as_ref().unwrap().1;
    assert!(Arc::ptr_eq(&initial, same_frame));
    assert_eq!(same_frame.actor_pose(bot_wire), Some(bot_poses[0]));
    assert_eq!(same_frame.actor_pose(body.entity), Some(player_poses[0]));
    assert_eq!(
        same_frame.actor_eye_position(body.entity),
        Some(player_eyes[0])
    );

    room.prepare_spatial_frame(frame + 1).unwrap();
    let next = &room.spatial().spatial_frame.as_ref().unwrap().1;
    assert_eq!(next.actor_pose(bot_wire), Some(bot_poses[1]));
    assert_eq!(next.actor_pose(body.entity), Some(player_poses[1]));
    assert_eq!(next.actor_eye_position(body.entity), Some(player_eyes[1]));
    let new_player = next.script_targets[&body.entity].entity;
    assert_ne!(new_player, old_player);
    assert_eq!(
        new_player,
        room.actors_index().players_by_wire[&body.entity]
    );

    let death = Death {
        time: 0.0,
        frame: frame + 1,
        killer: 0,
    };
    let state = room.state_mut(bot_wire).unwrap().unwrap();
    assert!(state.vitals.damage(damage, death).killed);
    assert!(room.retire_player_body(replacement));
    room.prepare_spatial_frame(frame + 2).unwrap();
    let terminal = &room.spatial().spatial_frame.as_ref().unwrap().1;
    assert_eq!(terminal.actor_pose(bot_wire), None);
    assert_eq!(terminal.actor_pose(body.entity), None);
    assert_eq!(terminal.actor_eye_position(body.entity), None);
    assert!(!terminal.entity_facts().unwrap()[&bot_wire].alive);
}

#[test]
fn owner_startup_spatial_frame_excludes_the_frozen_body_on_each_replacement() {
    use crate::{
        contact_world::ContactWorld,
        game_replication::{BodyStep, OwnerBodyRuntime},
        mover::Mover,
        mover_settings::MoverSettings,
        script_init::Snapshot,
        script_snapshot_wire::SnapshotEncoder,
        vitals::Vitals,
    };
    use std::{io, sync::Mutex};

    struct FrameProbe {
        view: Arc<Mutex<Option<Arc<RoomSpatialFrame>>>>,
        vitals: Option<Vitals>,
    }
    impl OwnerBodyRuntime for FrameProbe {
        fn begin_state(
            &mut self,
            _instance: u16,
            _raw: u16,
        ) -> Result<(), crate::script_init::InitFault> {
            // This probe runtime carries no state table; a lifecycle begin is
            // a loud error rather than a silent no-op.
            Err(crate::script_init::InitFault::InvalidRoot(_instance))
        }

        fn receive_applied_damage(&mut self, _: AppliedDamage) -> io::Result<()> {
            Ok(())
        }
        fn receive_room_message(
            &mut self,
            _: u32,
            _: crate::script_init::RoomMessage,
        ) -> Result<usize, crate::script_init::InitFault> {
            Ok(0)
        }
        fn receive_host_event(
            &mut self,
            _: crate::script_init::HostEvent,
            _: crate::script_init::HostHealthContext,
        ) -> Result<usize, crate::script_init::InitFault> {
            Ok(0)
        }
        fn receive_authored_hit_feedback(
            &mut self,
            _: crate::script_init::HostEvent,
            _: &crate::script_init::HostHealthContext,
            _: f32,
        ) -> Result<usize, crate::script_init::InitFault> {
            Ok(0)
        }
        fn receive_authored_elimination_feedback(
            &mut self,
            _: Arc<HealthTargetFacts>,
        ) -> Result<usize, crate::script_init::InitFault> {
            Ok(0)
        }
        fn set_spatial_frame(&mut self, frame: Arc<RoomSpatialFrame>) {
            *self.view.lock().unwrap() = Some(frame);
        }
        fn vitals(&self) -> Option<&Vitals> {
            self.vitals.as_ref()
        }
        fn take_vitals(&mut self) -> Option<Vitals> {
            self.vitals.take()
        }
        fn snapshot(&self) -> Option<&Snapshot> {
            None
        }
        fn encoder(&self) -> SnapshotEncoder<'_> {
            panic!("spatial frame probe has no encoder")
        }
        fn advance(
            &mut self,
            _: crate::commands::Command,
            _: &Mover,
            _: BodyStep,
        ) -> io::Result<()> {
            Ok(())
        }
        fn frame_ms(&self) -> u32 {
            16
        }
    }

    type Pose = (Vec3, [i32; 2]);
    #[derive(serde::Deserialize)]
    struct Owners {
        owner: u32,
        body_wires: [u32; 3],
        other_owner: u32,
        other_body: u32,
        dead_owner: u32,
        dead_body: u32,
    }
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-room-actor-pose-v1.json"
    ))
    .unwrap();
    let input = &fixture["input"];
    let owners: Owners = serde_json::from_value(input["owner_replacement"].clone()).unwrap();
    let poses: [Pose; 2] = serde_json::from_value(input["player_poses"].clone()).unwrap();
    let eyes: [Vec3; 2] =
        serde_json::from_value(fixture["expected"]["player_eye_positions"].clone()).unwrap();
    let frame = u32::try_from(input["frame"].as_u64().unwrap()).unwrap();
    let damage = input["damage"].as_f64().unwrap();
    let contact = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let mover = |(position, [yaw, _]): Pose| {
        Mover::new(
            MoverSettings {
                eye_height_override: Some(1.55),
                ..MoverSettings::default()
            },
            Arc::clone(&contact),
            position,
            yaw,
            0x08,
        )
        .unwrap()
    };
    let state = |id, owner, pose, runtime| {
        PlayerBodyState::new(id, owner, 0, 0, 1, mover(pose), runtime, frame, None)
    };
    let body = |entity, generation| BodyId { entity, generation };
    let first = body(owners.body_wires[0], 1);
    let other = body(owners.other_body, 1);
    let dead = body(owners.dead_body, 1);

    for needs in [RoomSpatialNeeds::Queries, RoomSpatialNeeds::EntityFacts] {
        let mut room = RoomSimulation::new(Vec::new()).unwrap();
        room.enable_spatial_queries(false, Arc::new(fixture_ground()), needs);
        room.spawn_player_body(state(first, owners.owner, poses[0], None))
            .unwrap();
        room.spawn_player_body(state(other, owners.other_owner, poses[0], None))
            .unwrap();
        let mut vitals = Vitals::new(damage, 0.0, 0.0);
        assert!(
            vitals
                .damage(
                    damage,
                    Death {
                        time: 0.0,
                        frame,
                        killer: 0
                    }
                )
                .killed
        );
        let dead_probe = FrameProbe {
            view: Arc::default(),
            vitals: Some(vitals),
        };
        room.spawn_player_body(state(
            dead,
            owners.dead_owner,
            poses[0],
            Some(Box::new(dead_probe)),
        ))
        .unwrap();

        let detached = room.capture_spatial_frame(frame).unwrap().unwrap();
        assert_eq!(detached.actor_pose(first.entity), Some(poses[0]));
        assert_eq!(detached.actor_eye_position(first.entity), Some(eyes[0]));
        assert_eq!(detached.actor_eye_position(dead.entity), None);
        assert!(room.owner_startup_spatial_frame(owners.owner).is_none());
        room.prepare_spatial_frame(frame).unwrap();
        let frozen = Arc::clone(&room.spatial().spatial_frame.as_ref().unwrap().1);
        room.player_body_mut(other).unwrap().mover = mover(poses[1]);
        let current = room.capture_spatial_frame(frame).unwrap().unwrap();
        assert_eq!(current.actor_pose(other.entity), Some(poses[1]));
        assert_eq!(current.actor_eye_position(other.entity), Some(eyes[1]));

        for (generation, &wire) in (2..).zip(&owners.body_wires[1..]) {
            let startup = room.owner_startup_spatial_frame(owners.owner).unwrap();
            let received = Arc::new(Mutex::new(None));
            let probe = FrameProbe {
                view: Arc::clone(&received),
                vitals: None,
            };
            room.spawn_player_body(state(
                body(wire, generation),
                owners.owner,
                poses[1],
                Some(Box::new(probe)),
            ))
            .unwrap();
            let installed = received.lock().unwrap();
            for view in [&startup, installed.as_ref().unwrap()] {
                assert_eq!(view.candidates(), &frozen.candidates()[1..]);
                assert_eq!(view.actor_pose(other.entity), Some(poses[0]));
                assert_eq!(view.actor_eye_position(other.entity), Some(eyes[0]));
                assert!(!view.script_targets.contains_key(&first.entity));
                assert_eq!(view.actor_eye_position(first.entity), None);
                assert_eq!(view.actor_pose(wire), None);
                assert_eq!(view.actor_eye_position(wire), None);
                assert!(Arc::ptr_eq(&view.ground, &frozen.ground));
                if needs == RoomSpatialNeeds::EntityFacts {
                    let facts = view.entity_facts().unwrap();
                    assert!(!facts.contains_key(&first.entity));
                    assert!(!facts[&dead.entity].alive);
                } else {
                    assert!(view.entity_facts().is_none());
                }
            }
        }
        let dead_startup = room.owner_startup_spatial_frame(owners.dead_owner).unwrap();
        assert_eq!(dead_startup.candidates(), frozen.candidates());
        if let Some(facts) = dead_startup.entity_facts() {
            assert!(!facts.contains_key(&dead.entity));
        }
        assert!(Arc::ptr_eq(
            &room.spatial().spatial_frame.as_ref().unwrap().1,
            &frozen
        ));
        assert_eq!(frozen.actor_pose(first.entity), Some(poses[0]));
        assert_eq!(frozen.actor_eye_position(first.entity), Some(eyes[0]));
    }
}

#[test]
fn spatial_candidates_exclude_vitals_death_before_bot_reconciliation() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/room-spatial-liveness-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(fixture["evidence"], "synthetic-rust");
    let frame = u32::try_from(fixture["input"]["frame"].as_u64().unwrap()).unwrap();
    let damage = fixture["input"]["damage"].as_f64().unwrap();
    let expected = &fixture["expected"];

    let bot = fixture_bots().remove(0);
    let wire = bot.entity;
    let mut room = RoomSimulation::new(vec![bot]).unwrap();
    room.enable_spatial_queries(
        false,
        Arc::new(fixture_ground()),
        RoomSpatialNeeds::EntityFacts,
    );
    room.prepare_spatial_frame(frame).unwrap();
    let initial = Arc::clone(&room.spatial().spatial_frame.as_ref().unwrap().1);
    assert_eq!(initial.candidates()[0].entity, wire);
    assert!(initial.entity_facts().unwrap()[&wire].alive);

    let state = room.state_mut(wire).unwrap().unwrap();
    let death = Death {
        time: 0.0,
        frame,
        killer: 0,
    };
    assert!(state.vitals.damage(damage, death).killed);
    assert!(!state.bot.dead);

    room.prepare_spatial_frame(frame).unwrap();
    assert!(Arc::ptr_eq(
        &initial,
        &room.spatial().spatial_frame.as_ref().unwrap().1
    ));

    room.prepare_spatial_frame(frame + 1).unwrap();
    let next = &room.spatial().spatial_frame.as_ref().unwrap().1;
    assert_eq!(
        next.entity_facts().unwrap()[&wire].alive,
        expected["next_frame_alive"].as_bool().unwrap()
    );
    assert_eq!(
        RoomScriptRequests::default().queue_health(next, wire, -1.0),
        expected["next_frame_health_target"].as_bool().unwrap()
    );
    assert_eq!(
        next.candidates().len() as u64,
        expected["next_frame_candidates"].as_u64().unwrap()
    );
}

#[test]
fn spatial_visibility_blocks_only_hits_before_the_target() {
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.enable_spatial_queries(
        false,
        Arc::new(fixture_ground()),
        crate::script_graph::RoomSpatialNeeds::Queries,
    );
    room.prepare_spatial_frame(1).unwrap();
    let (_, spatial) = room.spatial().spatial_frame.as_ref().unwrap();
    assert!(spatial.entity_facts().is_none());
    let origin = [-2.0, 0.5, 0.25];

    assert_eq!(spatial.line_clear(origin, [0.0, 0.5, 0.25]), Some(false));
    assert_eq!(spatial.line_clear(origin, [-1.0, 0.5, 0.25]), Some(true));
    assert_eq!(spatial.line_clear(origin, [-1.5, 0.5, 0.25]), Some(true));
    assert_eq!(spatial.line_clear(origin, origin), Some(true));
    assert_eq!(spatial.line_clear(origin, [f64::NAN, 0.0, 0.0]), None);
    assert_eq!(
        spatial.line_clear([0.0; 3], [f64::from_bits(1), 0.0, 0.0]),
        Some(true)
    );
}

#[test]
fn spatial_rays_return_the_first_static_hit_and_preserve_query_availability() {
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.enable_spatial_queries(
        false,
        Arc::new(fixture_ground()),
        crate::script_graph::RoomSpatialNeeds::Queries,
    );
    let spatial = room.capture_spatial_frame(1).unwrap().unwrap();
    let origin = [-2.0, 0.5, 0.25];
    let direction = [1.0, 0.0, 0.0];
    let expected = crate::script_expr::SpatialRayHit {
        distance: 1.0,
        point: [-1.0, 0.5, 0.25],
        normal: [-1.0, 0.0, 0.0],
    };
    assert_eq!(
        spatial.ray_cast(SCRIPT_RAY_SITE, 17, origin, direction, 1.0),
        Some(Some(expected))
    );
    assert_eq!(
        spatial.ray_cast(SCRIPT_RAY_SITE, 17, origin, direction, 0.5),
        Some(None)
    );
    assert_eq!(
        spatial.ray_cast(SCRIPT_RAY_SITE, 17, origin, [-1.0, 0.0, 0.0], 2.0),
        Some(None)
    );
    assert_eq!(
        spatial.ray_cast(SCRIPT_RAY_SITE, 17, [f64::MAX, 0.0, 0.0], direction, 1.0),
        None
    );
    assert_eq!(
        spatial.ray_cast(SCRIPT_RAY_SITE, 17, origin, direction, f64::MAX),
        None
    );
    assert_eq!(
        spatial.ray_cast(SCRIPT_RAY_SITE, 17, [0.0; 3], [0.0, 0.0, 1.0], 1_000_000.0),
        None
    );
}

#[test]
fn actor_rays_sample_capsules_once_and_respect_occlusion_and_replacement() {
    use crate::{
        collision_index::{SceneTriangle, TriangleIndex},
        contact_world::ContactWorld,
        mover::Mover,
        mover_settings::{MoverCatalog, MoverSettings},
        script_expr::SpatialActorRayHit,
    };

    let mut bots = fixture_bots();
    let bot_ids = [bots[0].entity, bots[1].entity];
    for bot in &mut bots {
        bot.position = [-2.0, 0.0, 0.25];
    }
    let mut room = RoomSimulation::new(bots).unwrap();
    room.enable_spatial_queries(false, Arc::new(fixture_ground()), RoomSpatialNeeds::Queries);
    let origin = [-3.0, 0.5, 0.25];
    let direction = [1.0, 0.0, 0.0];
    let targets = [7, bot_ids[1], bot_ids[0]];
    let missing = room.capture_spatial_frame(1).unwrap().unwrap();
    assert!(missing.actor_capsules.is_none());
    assert_eq!(
        missing.actor_ray_cast(SCRIPT_RAY_SITE, 17, origin, direction, 4.0, &[]),
        None
    );

    let movers = Arc::new(
        MoverCatalog::from_json(r#"{"0x02":{"stand_height":1,"stand_radius":0.25}}"#).unwrap(),
    );
    room.enable_spatial_actor_rays(movers);
    let contacts = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let player = |generation, position| {
        let mover = Mover::new(
            MoverSettings {
                stand_height: 1.0,
                stand_radius: 0.25,
                crouch_height: 0.5,
                crouch_radius: 0.125,
                ..MoverSettings::default()
            },
            Arc::clone(&contacts),
            position,
            0,
            MOVER_CATEGORY,
        )
        .unwrap();
        PlayerBodyState::new(
            BodyId {
                entity: 7,
                generation,
            },
            8,
            0,
            0,
            1,
            mover,
            None,
            1,
            None,
        )
    };
    room.spawn_player_body(player(1, [-2.0, 0.0, 0.25]))
        .unwrap();
    room.prepare_spatial_frame(1).unwrap();
    let first = Arc::clone(&room.spatial().spatial_frame.as_ref().unwrap().1);
    let capsules = first.actor_capsules.as_ref().unwrap();
    let original_identity = first.actor_identity(7).unwrap();
    assert_eq!(original_identity, first.script_targets[&7].entity.to_bits());
    assert_eq!(first.actor_identity(99), None);
    assert_eq!(capsules.len(), 3);
    assert_eq!(capsules[&7].radius, 0.25);
    assert_eq!(capsules[&bot_ids[0]].height, 1.0);
    assert_eq!(
        first.actor_ray_cast(SCRIPT_RAY_SITE, 17, origin, direction, 0.75, &targets),
        Some(Some(SpatialActorRayHit {
            entity: 7,
            distance: 0.75,
            normal: [-1.0, 0.0, 0.0],
        }))
    );
    assert_eq!(
        first.actor_ray_cast(
            SCRIPT_RAY_SITE,
            17,
            origin,
            direction,
            4.0,
            &[bot_ids[1], bot_ids[0]]
        ),
        Some(Some(SpatialActorRayHit {
            entity: bot_ids[0].min(bot_ids[1]),
            distance: 0.75,
            normal: [-1.0, 0.0, 0.0],
        }))
    );
    assert_eq!(
        first.actor_ray_cast(SCRIPT_RAY_SITE, 17, origin, direction, 0.5, &targets),
        Some(None)
    );
    assert_eq!(
        first.actor_ray_cast(SCRIPT_RAY_SITE, 17, origin, direction, 4.0, &[]),
        Some(None)
    );
    assert_eq!(
        first.actor_ray_cast(SCRIPT_RAY_SITE, 17, origin, direction, 4.0, &[99]),
        None
    );
    assert_eq!(
        first.actor_ray_cast(
            SCRIPT_RAY_SITE,
            17,
            [-2.0, 2.0, 0.25],
            [0.0, -1.0, 0.0],
            1.0,
            &targets
        ),
        Some(Some(SpatialActorRayHit {
            entity: 7,
            distance: 1.0,
            normal: [0.0, 1.0, 0.0],
        }))
    );
    let mut incomplete = first.as_ref().clone();
    incomplete
        .actor_capsules
        .as_mut()
        .unwrap()
        .remove(&bot_ids[0]);
    assert_eq!(
        incomplete.actor_ray_cast(SCRIPT_RAY_SITE, 17, origin, direction, 4.0, &[bot_ids[0]]),
        None
    );

    room.body_mut(bot_ids[0]).unwrap().position = [-0.5, 0.0, 0.25];
    room.body_mut(bot_ids[1]).unwrap().position = [-0.75, 0.0, 0.25];
    let old_entity = first.script_targets[&7].entity;
    for generation in [2, 3] {
        room.spawn_player_body(player(generation, [5.0, 0.0, 0.25]))
            .unwrap();
        let replacement = room.owner_startup_spatial_frame(8).unwrap();
        assert_eq!(first.actor_identity(7), Some(original_identity));
        assert_eq!(replacement.actor_identity(7), None);
        assert_eq!(
            replacement.actor_identity(bot_ids[0]),
            first.actor_identity(bot_ids[0])
        );
        assert!(
            !replacement
                .actor_capsules
                .as_ref()
                .unwrap()
                .contains_key(&7)
        );
        assert_eq!(
            replacement.actor_ray_cast(SCRIPT_RAY_SITE, 17, origin, direction, 4.0, &[7]),
            None
        );
        assert_eq!(
            replacement.actor_capsules.as_ref().unwrap()[&bot_ids[0]],
            capsules[&bot_ids[0]]
        );
    }
    room.prepare_spatial_frame(1).unwrap();
    assert!(Arc::ptr_eq(
        &first,
        &room.spatial().spatial_frame.as_ref().unwrap().1
    ));
    assert_eq!(
        first.actor_ray_cast(SCRIPT_RAY_SITE, 17, origin, direction, 4.0, &[7]),
        Some(Some(SpatialActorRayHit {
            entity: 7,
            distance: 0.75,
            normal: [-1.0, 0.0, 0.0],
        }))
    );
    let standing_ground = TriangleIndex::new([SceneTriangle {
        vertices: [[3.0, 0.0, -2.0], [5.0, 0.0, 3.0], [7.0, 0.0, -2.0]],
        mask: MOVER_CATEGORY,
        surface: 0,
    }])
    .unwrap();
    let crouched = room
        .player_body_mut(BodyId {
            entity: 7,
            generation: 3,
        })
        .unwrap();
    crouched
        .mover
        .step(
            &standing_ground,
            Command {
                frame: 2,
                buttons: crate::commands::CROUCH,
                ..Command::default()
            },
            0.016,
            |_, _| {},
        )
        .unwrap();
    assert!(crouched.mover.crouched());
    room.prepare_spatial_frame(2).unwrap();
    let next = &room.spatial().spatial_frame.as_ref().unwrap().1;
    assert_eq!(next.actor_capsules.as_ref().unwrap()[&7].height, 0.5);
    assert_eq!(next.actor_capsules.as_ref().unwrap()[&7].radius, 0.125);
    assert_ne!(next.script_targets[&7].entity, old_entity);
    assert_eq!(
        next.actor_identity(7),
        Some(next.script_targets[&7].entity.to_bits())
    );
    assert_ne!(next.actor_identity(7), Some(original_identity));
    assert_eq!(first.actor_identity(7), Some(original_identity));
    assert_eq!(
        next.actor_ray_cast(
            SCRIPT_RAY_SITE,
            17,
            origin,
            direction,
            4.0,
            &[7, bot_ids[0]]
        ),
        Some(None)
    );
    assert_eq!(
        next.actor_ray_cast(SCRIPT_RAY_SITE, 17, origin, direction, 4.0, &[bot_ids[1]]),
        Some(Some(SpatialActorRayHit {
            entity: bot_ids[1],
            distance: 2.0,
            normal: [-1.0, 0.0, 0.0],
        }))
    );
}

#[test]
fn script_ray_diagnostics_preserve_capture_identity_and_distinguish_query_outcomes() {
    use crate::{game_debug::DebugScriptRay, mover_settings::MoverCatalog};

    let mut bots = fixture_bots();
    let visible = bots[0].entity;
    let hidden = bots[1].entity;
    bots[0].position = [-2.0, 0.0, 0.25];
    bots[1].position = [0.0, 0.0, 0.25];
    let mut room = RoomSimulation::new(bots).unwrap();
    room.enable_spatial_queries(false, Arc::new(fixture_ground()), RoomSpatialNeeds::Queries);
    let origin = [-3.0, 0.5, 0.25];
    let direction = [1.0, 0.0, 0.0];
    let missing = room.capture_spatial_frame(41).unwrap().unwrap();
    assert_eq!(
        missing.actor_ray_cast(SCRIPT_RAY_SITE, 42, origin, direction, 4.0, &[visible]),
        None
    );
    room.enable_spatial_actor_rays(Arc::new(
        MoverCatalog::from_json(r#"{"0x02":{"stand_height":1,"stand_radius":0.25}}"#).unwrap(),
    ));
    let spatial = room.capture_spatial_frame(41).unwrap().unwrap();
    assert_eq!(
        spatial
            .ray_cast(SCRIPT_RAY_SITE, 43, origin, direction, 4.0)
            .unwrap()
            .unwrap()
            .distance,
        2.0
    );
    assert_eq!(
        spatial
            .actor_ray_cast(SCRIPT_RAY_SITE, 44, origin, direction, 4.0, &[visible])
            .unwrap()
            .unwrap()
            .entity,
        visible
    );
    assert_eq!(
        spatial.actor_ray_cast(SCRIPT_RAY_SITE, 45, origin, direction, 4.0, &[hidden]),
        Some(None)
    );
    // A wall alone does not establish that an unchecked actor was occluded.
    assert_eq!(
        spatial.actor_ray_cast(SCRIPT_RAY_SITE, 46, origin, direction, 4.0, &[]),
        Some(None)
    );
    assert_eq!(
        spatial.ray_cast(SCRIPT_RAY_SITE, 47, origin, [-1.0, 0.0, 0.0], 0.25),
        Some(None)
    );
    let mut incomplete = spatial.as_ref().clone();
    incomplete.actor_capsules.as_mut().unwrap().remove(&visible);
    assert_eq!(
        incomplete.actor_ray_cast(SCRIPT_RAY_SITE, 48, origin, direction, 4.0, &[visible]),
        None
    );

    room.prepare_spatial_frame(49).unwrap();
    // A retained frame shares the room history, but keeps its own capture tick.
    spatial
        .ray_cast(SCRIPT_RAY_SITE, 50, origin, direction, 4.0)
        .unwrap()
        .unwrap();
    room.spatial()
        .spatial_frame
        .as_ref()
        .unwrap()
        .1
        .ray_cast(SCRIPT_RAY_SITE, 51, origin, direction, 4.0)
        .unwrap()
        .unwrap();
    let overlay = room.debug_physics().unwrap().unwrap();
    assert!(!overlay.truncated.rays);
    let expected = [
        ("script_actor", "unavailable", 42, [1.0, 0.5, 0.25], None),
        ("script_static", "world", 43, [-1.0, 0.5, 0.25], None),
        (
            "script_actor",
            "actor",
            44,
            [-2.25, 0.5, 0.25],
            Some(visible),
        ),
        ("script_actor", "world", 45, [-1.0, 0.5, 0.25], None),
        ("script_actor", "none", 46, [1.0, 0.5, 0.25], None),
        ("script_static", "none", 47, [-3.25, 0.5, 0.25], None),
        ("script_actor", "unavailable", 48, [1.0, 0.5, 0.25], None),
        ("script_static", "world", 50, [-1.0, 0.5, 0.25], None),
        ("script_static", "world", 51, [-1.0, 0.5, 0.25], None),
    ];
    assert_eq!(overlay.rays.len(), expected.len());
    for (index, (ray, (kind, hit, frame, end, target))) in
        overlay.rays.iter().zip(expected).enumerate()
    {
        assert_eq!(ray.tick, if index == expected.len() - 1 { 49 } else { 41 });
        assert_eq!(
            (ray.source, ray.kind, ray.hit, ray.end, ray.target),
            (SCRIPT_RAY_SITE.entity, kind, hit, end, target)
        );
        assert_eq!(ray.origin, origin);
        assert!(!ray.critical);
        assert_eq!(
            ray.script,
            Some(DebugScriptRay {
                graph: SCRIPT_RAY_SITE.graph,
                instance: SCRIPT_RAY_SITE.instance,
                node: SCRIPT_RAY_SITE.node,
                vm_frame: frame,
            })
        );
    }
    let encoded = serde_json::to_value(&overlay).unwrap();
    assert_eq!(encoded["rays"][0]["script"]["vm_frame"], 42);
    assert_eq!(encoded["rays"][0]["script"]["graph"], SCRIPT_RAY_SITE.graph);
    assert_eq!(encoded["rays"][8]["tick"], 49);

    // Invalid nonfinite coordinates cannot leak into a serialized debug segment.
    assert_eq!(
        spatial.ray_cast(SCRIPT_RAY_SITE, 52, [f64::NAN, 0.0, 0.0], direction, 4.0),
        None
    );
    assert_eq!(
        room.debug_physics().unwrap().unwrap().rays.len(),
        expected.len()
    );
}

#[test]
fn a_direct_hit_shows_the_bot_health_bar_to_its_attacker() {
    use crate::{contact_world::ContactWorld, mover::Mover, mover_settings::MoverSettings};

    let bots = fixture_bots();
    let bot = bots[0].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    let frame = FIXTURE_CONTEXT.tick;
    let player = BodyId {
        entity: 9,
        generation: 1,
    };
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [4.0, 0.0, 2.0],
        0,
        0x08,
    )
    .unwrap();
    room.spawn_player_body(PlayerBodyState::new(
        player, 8, 0, 0, 1, mover, None, frame, None,
    ))
    .unwrap();
    assert!(!room.is_bot_nameplate_visible(8, bot, frame));
    room.apply_bot_impact(9, frame, FIXTURE_CONTEXT, &fixture_impact(bot, 1.0))
        .unwrap()
        .unwrap();
    assert!(room.is_bot_nameplate_visible(8, bot, frame));
    assert!(!room.is_bot_nameplate_visible(7, bot, frame));
}
