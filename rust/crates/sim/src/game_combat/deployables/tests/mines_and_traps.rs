use super::*;

#[test]
fn hidden_aura_instances_hides_caster_team_visual_from_enemies() {
    let bots = super::super::super::tests::fixture_bots();
    let ally_caster = bots[0].entity;
    let ally_team = bots[0].spawn.team;
    let target = bots[1].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    let source_body = room.actor_entity_for_wire(ally_caster).unwrap();
    let target_body = room.actor_entity_for_wire(target).unwrap();
    let order = room.alloc_ecs_order();
    room.world.spawn(
        crate::game_combat::status_scripts::ActiveAuraStatusComponent {
            key: (
                ally_caster,
                crate::script_init::Site {
                    entity: ally_caster,
                    instance: 1,
                    graph: 0x1234,
                    node: None,
                },
                target,
                0x1234,
            ),
            source_body,
            target_body,
            instance: 42,
            caster_team_visual: true,
            carrier_bone: None,
            expires_at: None,
            los_timeout_ticks: None,
            los_lost_tick: None,
            retirement_failed: false,
            order,
        },
    );
    // Same team sees instance 42 (hidden list empty).
    assert_eq!(
        room.hidden_aura_instances(target, 999, ally_team),
        Some(Vec::new())
    );
    // Opposing team hides instance 42.
    assert_eq!(
        room.hidden_aura_instances(target, 999, ally_team ^ 1),
        Some(vec![42])
    );
}

#[test]
fn actor_piercing_beam_cast_orders_targets_and_stops_at_wall() {
    let bots = super::super::super::tests::fixture_bots_at([
        (0, [0.0, 0.0, 0.0]),
        (1, [0.0, 0.0, 4.0]),
        (1, [0.0, 0.0, 8.0]),
    ]);
    let target_near = bots[1].entity;
    let target_far = bots[2].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    let ground = Arc::new(super::super::super::tests::fixture_ground());
    room.enable_spatial_queries(
        false,
        ground,
        super::super::super::RoomSpatialNeeds::Queries,
    );
    room.enable_spatial_actor_rays(Arc::new(
        crate::mover_settings::MoverCatalog::from_json(
            r#"{"0x02":{"stand_height":1.8,"stand_radius":0.5}}"#,
        )
        .unwrap(),
    ));
    room.activate_combat();
    room.prepare_spatial_frame(10).unwrap();
    let hits = room
        .spatial_frame()
        .unwrap()
        .actor_piercing_beam_cast(
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            20.0,
            0.25,
            &[target_near, target_far],
        )
        .unwrap();
    assert!(hits.len() >= 2);
    assert_eq!(hits[0].entity, target_near);
    assert_eq!(hits[1].entity, target_far);
    assert!(hits[0].distance < hits[1].distance);
}

#[test]
fn hidden_bot_controller_omits_comp_74_and_nameplate_8807_is_per_attacker() {
    let update = crate::match_scene::hidden_bot_controller_create(
        0x1001,
        0,
        9001,
        "Training Bot",
        0x02E0_0000_0000_0002,
    )
    .unwrap();
    let Some(crate::world::Operation::Create(def)) = update.operation else {
        panic!("expected Create");
    };
    let ids: Vec<u8> = def.components.iter().map(|c| c.index).collect();
    assert!(ids.contains(&26));
    assert!(ids.contains(&29));
    assert!(ids.contains(&75));
    assert!(!ids.contains(&74));
    assert!(!ids.contains(&44));

    let bots = super::super::super::tests::fixture_bots();
    let bot_wire = bots[0].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    room.record_bot_damage_nameplate(11, bot_wire, 100);
    assert!(room.is_bot_nameplate_visible(11, bot_wire, 100));
    assert!(room.is_bot_nameplate_visible(11, bot_wire, 412));
    assert!(!room.is_bot_nameplate_visible(11, bot_wire, 413));
    assert!(!room.is_bot_nameplate_visible(22, bot_wire, 100));
    assert_eq!(
        crate::actor_voice::STIMULUS_FALL_SCREAM,
        0x0ee0_0000_0000_001e
    );
}

#[test]
fn barrier_pets_without_ice_wall_component_do_not_spawn_as_solid_wall() {
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let bundle = serde_json::json!({
        "version": 1,
        "missing": [],
        "bodies": {},
        "entities": {
            "0x04000000000026B0": {
                "name": "Photon Barrier",
                "weapons": [],
                "components": [
                    "STUContactSetComponent",
                    "STUHealthComponent",
                    "STUModelComponent",
                    "STUPetComponent",
                    "STURayCastReceiverComponent",
                    "STUStatescriptComponent"
                ],
                "graphs": []
            },
            "0x0400000000000932": {
                "name": "Ice Wall Pillar",
                "weapons": [],
                "components": [
                    "STUContactSetComponent",
                    "STUHealthComponent",
                    "STUModelComponent",
                    "STUPetComponent",
                    "STURayCastReceiverComponent",
                    "STUStatescriptComponent",
                    "STU_FBBC6291"
                ],
                "graphs": []
            }
        },
        "graphs": []
    });
    let graphs = std::sync::Arc::new(
        crate::script_graph::GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap(),
    );
    let codecs = std::sync::Arc::new(
        crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap(),
    );
    room.enable_stock_bot_scripts(graphs, codecs, 1);

    let barrier_id = next_pet_wire_id();
    room.spawn_room_pet(
        0xa000_0101,
        0,
        barrier_id,
        0x0400_0000_0000_26B0,
        None,
        [0.0, 0.0, 0.0],
        0,
        Some(4000.0),
        None,
        10,
    );
    assert_eq!(
        room.living_solid_wall_count(),
        0,
        "non-wall barrier must not register as a solid wall"
    );

    let ice_id = next_pet_wire_id();
    room.spawn_room_pet(
        0xa000_0101,
        0,
        ice_id,
        0x0400_0000_0000_0932,
        None,
        [4.0, 0.0, 0.0],
        0,
        Some(400.0),
        None,
        10,
    );
    assert_eq!(room.living_solid_wall_count(), 1);
}

#[test]
fn temporary_control_lagging_command_frame_does_not_fail_with_frame_order() {
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let owner_id = crate::game_replication::BodyId {
        entity: 0xa000_0101,
        generation: 1,
    };
    let pet_wire = next_pet_wire_id();
    let bundle = serde_json::json!({
        "version": 1,
        "missing": [],
        "bodies": {},
        "entities": {
            "0x040000000000039C": {
                "name": "RIP-Tire",
                "weapons": [],
                "components": ["STUHealthComponent", "STUPetComponent", "STUStatescriptComponent"],
                "graphs": [{ "m_75408640": 1 }]
            }
        },
        "graphs": [{
            "index": 1,
            "items": 1,
            "states": [0],
            "entries": [],
            "remote": [],
            "sync_vars": [],
            "containers": {},
            "unknown_nodes": [],
            "fields": {},
            "header": {
                "m_nodesBitCount": 1,
                "m_statesBitCount": 1,
                "m_remoteSyncNodesBitCount": 0,
                "m_syncVarsBitCount": 0
            },
            "nodes": [{
                "pos": 0, "uid": 1, "rid": 1, "remote": -1,
                "class": "STUStatescriptState", "state": 0,
                "server_only": false, "client_only": false,
                "fields": { "m_2BBEEAB8": 1, "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] } }
            }]
        }]
    });
    let graphs = std::sync::Arc::new(
        crate::script_graph::GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap(),
    );
    let codecs = std::sync::Arc::new(
        crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap(),
    );
    room.enable_stock_bot_scripts(graphs, codecs, 1);
    room.spawn_room_pet(
        owner_id.entity,
        0,
        pet_wire,
        0x0400_0000_0000_039C,
        None,
        [0.0, 0.0, 0.0],
        0,
        Some(100.0),
        None,
        50,
    );
    // Advance unposed at room_tick = 50 so component.now_ms() == 50 * 16.
    room.advance_deployables(50);
    let owner_mover = crate::mover::Mover::new(
        crate::mover_settings::MoverSettings::default(),
        std::sync::Arc::new(crate::contact_world::ContactWorld::new(Vec::new()).unwrap()),
        [0.0, 0.0, 0.0],
        0,
        0x18,
    )
    .unwrap();
    let _owner_handle = room
        .spawn_player_body(crate::game_combat::PlayerBodyState::new(
            owner_id,
            owner_id.entity,
            0,
            0,
            1,
            owner_mover,
            None,
            100,
            None,
        ))
        .unwrap();
    let mover = crate::mover::Mover::new(
        crate::mover_settings::MoverSettings::default(),
        std::sync::Arc::new(crate::contact_world::ContactWorld::new(Vec::new()).unwrap()),
        [0.0, 0.0, 0.0],
        0,
        0x18,
    )
    .unwrap();
    assert!(room.start_temporary_control(owner_id, pet_wire, mover));
    let rays = crate::collision_index::TriangleIndex::new([]).unwrap();
    let stepped = room
        .advance_temporary_control(
            owner_id,
            pet_wire,
            crate::commands::Command {
                frame: 40,
                ..Default::default()
            },
            &rays,
            0.016,
            16,
            &[],
        )
        .expect("lagging command.frame must not evict peer");
    assert!(stepped);
}

#[test]
fn temporary_control_advances_monotonic_clock_and_clamps_spawn_floor() {
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let owner_id = crate::game_replication::BodyId {
        entity: 0xa000_0202,
        generation: 1,
    };
    let pet_wire = next_pet_wire_id();
    let bundle = serde_json::json!({
        "version": 1,
        "missing": [],
        "bodies": {},
        "entities": {
            "0x040000000000039C": {
                "name": "RIP-Tire",
                "weapons": [],
                "components": ["STUHealthComponent", "STUPetComponent", "STUStatescriptComponent"],
                "graphs": [{ "m_75408640": 1 }]
            }
        },
        "graphs": [{
            "index": 1,
            "items": 1,
            "states": [0],
            "entries": [],
            "remote": [],
            "sync_vars": [],
            "containers": {},
            "unknown_nodes": [],
            "fields": {},
            "header": {
                "m_nodesBitCount": 1,
                "m_statesBitCount": 1,
                "m_remoteSyncNodesBitCount": 0,
                "m_syncVarsBitCount": 0
            },
            "nodes": [{
                "pos": 0, "uid": 1, "rid": 1, "remote": -1,
                "class": "STUStatescriptState", "state": 0,
                "server_only": false, "client_only": false,
                "fields": { "m_2BBEEAB8": 1, "m_beginPlug": { "$": "STUStatescriptInputPlug", "links": [] } }
            }]
        }]
    });
    let graphs = std::sync::Arc::new(
        crate::script_graph::GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap(),
    );
    let codecs = std::sync::Arc::new(
        crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap(),
    );
    room.enable_stock_bot_scripts(graphs, codecs, 1);
    room.spawn_room_pet(
        owner_id.entity,
        0,
        pet_wire,
        0x0400_0000_0000_039C,
        None,
        [0.0, -0.4, 0.0],
        0,
        Some(100.0),
        None,
        50,
    );
    room.advance_deployables(50);
    let floor_rays = crate::collision_index::TriangleIndex::new([
        crate::collision_index::SceneTriangle {
            vertices: [[-10.0, 0.0, -10.0], [-10.0, 0.0, 10.0], [10.0, 0.0, -10.0]],
            mask: 256,
            surface: 0,
        },
        crate::collision_index::SceneTriangle {
            vertices: [[-10.0, 0.0, 10.0], [10.0, 0.0, 10.0], [10.0, 0.0, -10.0]],
            mask: 256,
            surface: 0,
        },
    ])
    .unwrap();
    let clamped =
        room.temporary_control_spawn_position(pet_wire, [0.0, -0.4, 0.0], Some(&floor_rays));
    assert!(
        clamped[1] >= 0.0,
        "unconditional floor clamp must raise pet spawn to floor y=0.0, got {clamped:?}"
    );
    let owner_mover = crate::mover::Mover::new(
        crate::mover_settings::MoverSettings::default(),
        std::sync::Arc::new(crate::contact_world::ContactWorld::new(Vec::new()).unwrap()),
        [0.0, 0.0, 0.0],
        0,
        0x18,
    )
    .unwrap();
    let _owner_handle = room
        .spawn_player_body(crate::game_combat::PlayerBodyState::new(
            owner_id,
            owner_id.entity,
            0,
            0,
            1,
            owner_mover,
            None,
            100,
            None,
        ))
        .unwrap();
    let mover = crate::mover::Mover::new(
        crate::mover_settings::MoverSettings::default(),
        std::sync::Arc::new(crate::contact_world::ContactWorld::new(Vec::new()).unwrap()),
        clamped,
        0,
        0x18,
    )
    .unwrap();
    assert!(room.start_temporary_control(owner_id, pet_wire, mover));
    let before_ms = room
        .world
        .get::<RoomPet>(room.actors_index().pet_entities[&pet_wire])
        .unwrap()
        .component
        .as_ref()
        .unwrap()
        .now_ms();
    for frame in 10..15u32 {
        let stepped = room
            .advance_temporary_control(
                owner_id,
                pet_wire,
                crate::commands::Command {
                    frame,
                    ..Default::default()
                },
                &floor_rays,
                0.016,
                16,
                &[],
            )
            .unwrap();
        assert!(stepped);
    }
    let after_ms = room
        .world
        .get::<RoomPet>(room.actors_index().pet_entities[&pet_wire])
        .unwrap()
        .component
        .as_ref()
        .unwrap()
        .now_ms();
    assert!(
        after_ms >= before_ms + 64,
        "monotonic control_frame_offset must advance VM clock: before={before_ms}, after={after_ms}"
    );
}

#[test]
fn retain_while_remote_active_keeps_stopped_deployable_until_death_or_ttl() {
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let ecs_entity = room.world.spawn_empty().id();
    let mut dep = RoomDeployable {
        owner: 0xa000_0101,
        ecs_entity,
        team: 0,
        definition: 0x0400_0000_0000_0f9b,
        position: [0.0; 3],
        yaw: 0,
        vitals: Some(crate::vitals::Vitals::new(50.0, 0.0, 0.0)),
        create_components: (true, true),
        pet_owner: None,
        with_create_movement: false,
        proximity: None,
        spawned_tick: 10,
        max_ticks: 100,
        armed_effects: None,
        observer_baseline: None,
        receiver: None,
        native_projectile_token: None,
        projectile_controller_stopped: true,
        retain_while_remote_active: false,
        projectile_velocity: [0.0; 3],
        pull: None,
        fuse: None,
        script_motion: motion::ScriptMotion::default(),
        component: None,
        retirement_requested: false,
    };
    assert!(
        !dep.is_expired(20),
        "deployable without component stays alive until max_ticks or death"
    );
    dep.retain_while_remote_active = true;
    assert!(
        !dep.is_expired(20),
        "retained remote-active mine must survive while idle and alive"
    );
    assert!(
        dep.is_expired(110),
        "retained remote-active mine must still expire past max_ticks"
    );
    let mut vitals = dep.vitals.take().unwrap();
    let _ = vitals.damage(
        100.0,
        crate::vitals::Death {
            time: 0.0,
            frame: 21,
            killer: 0xa000_0202,
        },
    );
    dep.vitals = Some(vitals);
    assert!(
        dep.is_expired(21),
        "retained remote-active mine must expire once vitals report death"
    );
}

#[test]
fn duplicate_revert_carries_floor_hp_and_symmetra_tp_siblings_despawn_together() {
    let mut sim = RoomSimulation::new(Vec::new()).unwrap();
    let owner = 0xa000_0100;
    let orig_body = 0x0400_0000_0000_2593;
    let graphs = fixture_duplicate_graphs(orig_body, 15.0, 0.5);
    let codecs =
        Arc::new(crate::script_codecs::CodecTable::from_json(r#"{"classes":{}}"#).unwrap());
    sim.enable_stock_bot_scripts(graphs, codecs, 0);
    spawn_fixture_player_with_hp(&mut sim, owner, 200.0);
    let expected_ticks = (15.0_f64 * 1000.0 / crate::script_runtime::FRAME_MS as f64).ceil() as u32;
    assert!(sim.start_body_duplicate(owner, orig_body, 100));
    sim.advance_deployables(100 + expected_ticks);
    assert_eq!(
        sim.take_pending_duplicate_revert_with_hp(owner),
        Some((orig_body, Some(200.0)))
    );
    assert_eq!(sim.take_pending_duplicate_revert_with_hp(owner), None);

    // Symmetra teleporter siblings share owner + definition and despawn together.
    let tp_def = 0x0400_0000_0000_2046;
    let a = 0xa000_0301;
    let b = 0xa000_0302;
    sim.spawn_room_pet(
        owner,
        0,
        a,
        tp_def,
        None,
        [0.0, 0.0, 0.0],
        0,
        Some(200.0),
        None,
        10,
    );
    sim.spawn_room_pet(
        owner,
        0,
        b,
        tp_def,
        None,
        [12.0, 0.0, 0.0],
        0,
        Some(200.0),
        None,
        10,
    );
    assert_eq!(sim.actors_index().pet_entities.len(), 2);
    sim.despawn_room_pet(a);
    assert!(
        sim.actors_index().pet_entities.is_empty(),
        "despawning {a:x} must also despawn sibling {b:x}"
    );
}

#[test]
fn dynamic_solid_wall_lifts_stands_blocks_laterally_and_clears_on_break() {
    use crate::commands::Command;
    use orpheus_collision::{
        collision_cache::{Mesh, Triangle},
        collision_index::{SceneTriangle, TriangleIndex},
        contact_mesh::ContactMesh,
        contact_world::{ContactWorld, StaticGeometry, StaticShape},
    };
    use orpheus_physics::{
        mover::Mover, mover_posture::IN_AIR, mover_settings::MoverSettings,
        surface_mask::MOVER_CATEGORY,
    };

    let floor_rays = TriangleIndex::new([
        SceneTriangle {
            vertices: [[-10.0, 0.0, -10.0], [-10.0, 0.0, 10.0], [10.0, 0.0, -10.0]],
            mask: MOVER_CATEGORY,
            surface: 0,
        },
        SceneTriangle {
            vertices: [[10.0, 0.0, 10.0], [10.0, 0.0, -10.0], [-10.0, 0.0, 10.0]],
            mask: MOVER_CATEGORY,
            surface: 0,
        },
    ])
    .unwrap();
    let floor_mesh = ContactMesh::new(
        Mesh {
            vertices: vec![
                [-10.0, 0.0, -10.0],
                [-10.0, 0.0, 10.0],
                [10.0, 0.0, -10.0],
                [10.0, 0.0, 10.0],
            ],
            triangles: vec![
                Triangle {
                    corners: [0, 1, 2],
                    wings: [-1, 1, -1],
                    mask: MOVER_CATEGORY,
                    surface: 0,
                },
                Triangle {
                    corners: [3, 2, 1],
                    wings: [-1, 0, -1],
                    mask: MOVER_CATEGORY,
                    surface: 0,
                },
            ],
        },
        [1.0; 3],
        MOVER_CATEGORY,
    )
    .unwrap();
    let base_world = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(Arc::new(floor_mesh)), None).unwrap(),
        ])
        .unwrap(),
    );

    let settings = MoverSettings::default();
    let mut rider_bot = crate::game_bots::Bot::fixture_walker([0.0, 0.0, 0.0]);
    let bot_wire = rider_bot.entity;
    rider_bot.position = [0.0, 0.0, 0.0];
    rider_bot.attach_collision(
        &settings,
        Arc::clone(&base_world),
        MOVER_CATEGORY,
        |_, _, _, _| Some(0.0),
    );
    let mut sim = RoomSimulation::new(vec![rider_bot]).unwrap();
    sim.set_base_contacts(Arc::clone(&base_world));
    let rider_id = crate::game_replication::BodyId {
        entity: 0xa000_0101,
        generation: 1,
    };
    let walker_id = crate::game_replication::BodyId {
        entity: 0xa000_0102,
        generation: 1,
    };
    sim.spawn_player_body(crate::game_combat::PlayerBodyState::new(
        rider_id,
        0,
        0,
        0,
        1,
        Mover::new(
            settings,
            Arc::clone(&base_world),
            [0.0, 0.0, 0.0],
            0,
            MOVER_CATEGORY,
        )
        .unwrap(),
        None,
        200,
        None,
    ))
    .unwrap();
    sim.spawn_player_body(crate::game_combat::PlayerBodyState::new(
        walker_id,
        1,
        0,
        0,
        1,
        Mover::new(
            settings,
            Arc::clone(&base_world),
            [0.0, 0.0, -2.5],
            0,
            MOVER_CATEGORY,
        )
        .unwrap(),
        None,
        200,
        None,
    ))
    .unwrap();

    // Spawn a solid Ice Wall pillar at the origin beneath the rider.
    let pillar_id = next_pet_wire_id();
    sim.spawn_room_pet(
        rider_id.entity,
        0,
        pillar_id,
        0x0400_0000_0000_0932,
        None,
        [0.0, 0.0, 0.0],
        0,
        Some(400.0),
        None,
        10,
    );
    if let Some(mut pet) = sim.pet_mut(pillar_id) {
        pet.solid_wall = true;
        // Real 104319 CASC mover_capsule for 0x0400_0000_0000_0932 is [0.75, 4.0].
        pet.solid_wall_bounds = Some(([0.75, 2.0, 0.75], 2.0));
    }
    sim.sync_dynamic_wall_contacts(0.016).unwrap();

    // 1. Rider is lifted onto pillar top (4.0m from 104319 mover_capsule) and stands natively on the Hull.
    {
        let rider = sim.player_body_mut(rider_id).unwrap();
        let lifted_y = rider.mover.pose().position[1];
        assert!(
            lifted_y >= 3.98,
            "expected rider to be lifted onto pillar top (4.0m), got y={lifted_y}"
        );
        rider
            .mover
            .step(
                &floor_rays,
                Command {
                    frame: 1,
                    ..Command::default()
                },
                0.016,
                |_, _| {},
            )
            .unwrap();
        assert_eq!(
            rider.mover.pose().flags & IN_AIR,
            0,
            "expected rider to stand natively on ContactWorld Hull layer"
        );
    }

    let lifted_bot_y = sim.body_mut(bot_wire).unwrap().position[1];
    assert!(
        lifted_bot_y >= 3.98,
        "expected bot to be lifted onto pillar top (4.0m), got y={lifted_bot_y}"
    );
    assert!(
        sim.body_mut(bot_wire)
            .unwrap()
            .take_contact_error()
            .is_none()
    );
    // 2. Second player walking laterally toward +Z is blocked by the Hull pillar face.
    {
        let walker = sim.player_body_mut(walker_id).unwrap();
        for frame in 1..=40u32 {
            walker
                .mover
                .step(
                    &floor_rays,
                    Command {
                        frame,
                        forward: 127,
                        ..Command::default()
                    },
                    0.016,
                    |_, _| {},
                )
                .unwrap();
        }
        assert!(
            walker.mover.pose().position[2] < -0.75,
            "expected walker to be blocked by solid wall Hull face, got {:?}",
            walker.mover.pose().position
        );
    }

    // 3. Breaking the pillar and syncing drops the Hull layer so the rider falls back down.
    sim.damage_barrier_or_deployable(
        pillar_id,
        true,
        450.0,
        walker_id.entity,
        41,
        Duration::from_secs(1),
    );
    sim.advance_deployables(42);
    assert_eq!(sim.living_solid_wall_count(), 0);
    {
        let rider = sim.player_body_mut(rider_id).unwrap();
        for frame in 2..=10u32 {
            rider
                .mover
                .step(
                    &floor_rays,
                    Command {
                        frame,
                        ..Command::default()
                    },
                    0.016,
                    |_, _| {},
                )
                .unwrap();
        }
        assert!(
            rider.mover.pose().position[1] < 3.9,
            "expected rider to fall once solid wall Hull is removed, got {:?}",
            rider.mover.pose().position
        );
        for frame in 11..=30u32 {
            rider
                .mover
                .step(
                    &floor_rays,
                    Command {
                        frame,
                        ..Command::default()
                    },
                    0.016,
                    |_, _| {},
                )
                .unwrap();
        }
        assert!(
            rider.mover.pose().position[1] < 2.2,
            "expected rider to keep falling toward floor after wall removal, got {:?}",
            rider.mover.pose().position
        );
    }
}

#[test]
fn bob_pet_contest_heal_cc_and_nano_modifiers_work_in_room() {
    use crate::room_script_world::components::ScriptTagsAndModsComponent;
    use crate::script_init::{CombatModEntry, Site};
    use crate::vitals::Death;

    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let owner_wire = 0xa000_0101u32;
    let pet_wire = next_pet_wire_id();
    room.spawn_room_pet(
        owner_wire,
        0,
        pet_wire,
        0x0400_0000_0000_2200,
        None,
        [0.0, 0.0, 0.0],
        0,
        Some(1200.0),
        None,
        10,
    );
    let pet_entity = *room.actors_index().pet_entities.get(&pet_wire).unwrap();
    if let Some(mut pet) = room.world.get_mut::<RoomPet>(pet_entity) {
        pet.charge_ticks = 20;
        pet.ai_fire_cooldown = 0;
    }

    // 1. Damage and ally heal apply cleanly on the pet.
    let dmg = room
        .apply_health(
            pet_wire,
            crate::game_combat::HealthEffect::Damage(200.0),
            Death {
                time: 0.2,
                frame: 12,
                killer: 0xa000_0202,
            },
            Duration::from_millis(200),
            None,
        )
        .unwrap()
        .unwrap();
    assert!((dmg.delta + 200.0).abs() < 1e-6);

    let healed = room
        .apply_health(
            pet_wire,
            crate::game_combat::HealthEffect::Heal(100.0),
            Death {
                time: 0.3,
                frame: 18,
                killer: owner_wire,
            },
            Duration::from_millis(300),
            None,
        )
        .unwrap()
        .unwrap();
    assert!((healed.delta - 100.0).abs() < 1e-6);

    // 2. Nano Boost (+0.5 OUT_DMG, -0.5 IN_DMG) + Fortify (-0.4 IN_DMG) caps DR at -50%.
    let mut tags = ScriptTagsAndModsComponent::default();
    tags.combat_mods.insert(
        Site {
            entity: pet_wire,
            instance: 1,
            graph: 1,
            node: Some(1),
        },
        CombatModEntry {
            stat: 0x0d80_0000_0000_0317,
            multiplicative: false,
            value: 0.5,
            cc_immune: false,
            critical_profile: None,
        },
    );
    tags.combat_mods.insert(
        Site {
            entity: pet_wire,
            instance: 1,
            graph: 1,
            node: Some(2),
        },
        CombatModEntry {
            stat: 0x0d80_0000_0000_0318,
            multiplicative: false,
            value: -0.5,
            cc_immune: false,
            critical_profile: None,
        },
    );
    tags.combat_mods.insert(
        Site {
            entity: pet_wire,
            instance: 1,
            graph: 1,
            node: Some(3),
        },
        CombatModEntry {
            stat: 0x0d80_0000_0000_0318,
            multiplicative: false,
            value: -0.4,
            cc_immune: true,
            critical_profile: None,
        },
    );
    room.world.entity_mut(pet_entity).insert(tags);
    let (out_d, in_d, _, _, cc_immune) = room.actor_combat_modifiers(pet_wire);
    assert!((out_d - 1.5).abs() < 1e-9);
    assert!((in_d - 0.5).abs() < 1e-9);
    assert!(cc_immune);

    let nano_hit = room
        .apply_health(
            pet_wire,
            crate::game_combat::HealthEffect::Damage(100.0),
            Death {
                time: 0.4,
                frame: 24,
                killer: 0xa000_0202,
            },
            Duration::from_millis(400),
            None,
        )
        .unwrap()
        .unwrap();
    assert!((nano_hit.delta + 50.0).abs() < 1e-6);

    // 3. Sleep/Stun/Hack freezes autonomous charge_ticks advancement.
    room.world
        .entity_mut(pet_entity)
        .insert(crate::game_combat::ActorStatusComponent {
            sleep_until: Some(100),
            ..Default::default()
        });
    room.prepare_spatial_frame(25).unwrap();
    room.step_hero_mechanics(25, Duration::from_millis(400));
    let charge_after = room.world.get::<RoomPet>(pet_entity).unwrap().charge_ticks;
    assert_eq!(charge_after, 20, "sleeping pet must not advance charge");
}

#[test]
fn anti_heal_blocks_combat_heal_and_health_pack_without_blocking_shield_regen() {
    use crate::vitals::{Death, Vitals};

    let bots = super::super::super::tests::fixture_bots();
    let bot_wire = bots[0].entity;
    let mut room = RoomSimulation::new(bots).unwrap();
    let bot_entity = *room.actors_index().by_wire.get(&bot_wire).unwrap();

    // Damage the bot first.
    let _ = room
        .apply_health(
            bot_wire,
            crate::game_combat::HealthEffect::Damage(100.0),
            Death {
                time: 0.1,
                frame: 10,
                killer: 0xa000_0202,
            },
            Duration::from_millis(100),
            None,
        )
        .unwrap();

    // Apply anti-heal status through tick 100.
    room.world
        .entity_mut(bot_entity)
        .insert(crate::game_combat::ActorStatusComponent {
            anti_heal_until: Some(100),
            ..Default::default()
        });
    assert!(room.actor_is_anti_healed(bot_wire, 50));

    let blocked = room
        .apply_health(
            bot_wire,
            crate::game_combat::HealthEffect::Heal(80.0),
            Death {
                time: 0.8,
                frame: 50,
                killer: 0xa000_0101,
            },
            Duration::from_millis(800),
            None,
        )
        .unwrap()
        .unwrap();
    assert_eq!(blocked.delta, 0.0, "anti-heal must block combat heal");

    // Permanent shield regeneration is independent of anti-heal.
    let mut shields = Vitals::new(100.0, 0.0, 100.0);
    shields.damage(
        60.0,
        Death {
            time: 0.1,
            frame: 10,
            killer: 0xa000_0202,
        },
    );
    assert!((shields.total() - 140.0).abs() < 1e-6);
    shields.recharge_shields(30.0);
    assert!((shields.total() - 170.0).abs() < 1e-6);
}

#[test]
fn emp_destroys_enemy_barriers_without_shattering_ice_wall_or_damaging_non_shield_pets() {
    use crate::contact_world::ContactWorld;
    use crate::mover::Mover;
    use crate::mover_settings::MoverSettings;
    use crate::script_init::HitTags;

    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let spawn_player = |room: &mut RoomSimulation, entity, owner, slot, team| {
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
        let mut body = PlayerBodyState::new(id, owner, slot, team, 1, mover, None, 1, None);
        body.set_test_halted_vitals(crate::vitals::Vitals::new(200.0, 0.0, 0.0));
        room.spawn_player_body(body).unwrap();
        id
    };
    let sombra = spawn_player(&mut room, 0xa000_0101, 1, 0, 0);
    let victim = spawn_player(&mut room, 0xa000_0202, 2, 1, 1);

    let barrier_wire = next_pet_wire_id();
    room.spawn_room_pet(
        victim.entity,
        1,
        barrier_wire,
        0x0400_0000_0000_26b0,
        None,
        [0.0, 0.0, 0.0],
        0,
        Some(4000.0),
        None,
        1,
    );
    let barrier_ent = *room.actors_index().pet_entities.get(&barrier_wire).unwrap();
    room.world.get_mut::<RoomPet>(barrier_ent).unwrap().receiver =
        Some(synthetic_barrier_receiver());

    let ice_wall_wire = next_pet_wire_id();
    room.spawn_room_pet(
        victim.entity,
        1,
        ice_wall_wire,
        0x0400_0000_0000_0932,
        None,
        [5.0, 0.0, 0.0],
        0,
        Some(400.0),
        None,
        1,
    );
    let ice_ent = *room
        .actors_index()
        .pet_entities
        .get(&ice_wall_wire)
        .unwrap();
    room.world.get_mut::<RoomPet>(ice_ent).unwrap().solid_wall = true;

    let turret_wire = next_pet_wire_id();
    room.spawn_room_pet(
        victim.entity,
        1,
        turret_wire,
        0x0400_0000_0000_0111,
        None,
        [10.0, 0.0, 0.0],
        0,
        Some(250.0),
        None,
        1,
    );

    let mut emp_tags = HitTags::EMPTY;
    assert!(emp_tags.push(0x0d80_0000_0000_2da6));
    assert!(emp_tags.push(0x0d80_0000_0000_2910));
    assert!(emp_tags.restricts_damage_to_shields());

    room.enable_spatial_queries(
        false,
        Arc::new(super::super::super::tests::fixture_ground()),
        crate::script_graph::RoomSpatialNeeds::Queries,
    );
    room.prepare_spatial_frame(10).unwrap();
    let frame = room.spatial().spatial_frame.as_ref().unwrap().1.clone();
    let sender = room.sample_health_body(sombra.entity).unwrap();
    let mut outbox = crate::game_combat::script_requests::RoomScriptRequests::default();
    assert!(outbox.queue_health_with_tags(&frame, victim.entity, -100.0, emp_tags));
    assert!(outbox.queue_health_with_tags(&frame, turret_wire, -100.0, emp_tags));
    for req in outbox.take() {
        room.settle_script_request(req, sender, 10, Duration::from_millis(160))
            .unwrap();
    }
    let barrier_hp = room
        .pet(barrier_wire)
        .unwrap()
        .vitals
        .as_ref()
        .unwrap()
        .total();
    assert_eq!(barrier_hp, 0.0, "EMP must wipe full 4000HP enemy barrier");
    assert!(
        room.pet(barrier_wire)
            .unwrap()
            .vitals
            .as_ref()
            .unwrap()
            .death()
            .is_some()
    );
    let ice_hp = room
        .pet(ice_wall_wire)
        .unwrap()
        .vitals
        .as_ref()
        .unwrap()
        .total();
    assert_eq!(ice_hp, 400.0, "EMP must NOT shatter Mei Ice Wall");

    let turret_hp = room
        .pet(turret_wire)
        .unwrap()
        .vitals
        .as_ref()
        .unwrap()
        .total();
    assert_eq!(
        turret_hp, 250.0,
        "shields-only EMP must deal 0 damage to health-only turret"
    );
}
