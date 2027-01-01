use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires local 104319 runtime via ORPHEUS_RUNTIME_DIR"]
fn retail_104319_practice_range_barriers_health_packs_target_and_breakables() {
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::scene_assets::SceneAssets::load(&runtime).unwrap();
    let maps = crate::test_support::runtime::shared_runtime_104319().maps();
    let map = maps
        .game_map(
            crate::game_content::PRACTICE_RANGE_MAP,
            crate::game_content::PRACTICE_RANGE_MODE,
            "Practice Range",
            false,
            &[1, 0],
        )
        .unwrap();
    assert!(!map.practice_barriers.is_empty());
    assert_eq!(map.practice_health_packs.len(), 4);
    assert!(map.hero_target_spawn.is_some());

    let mut scene = assets.prepare(map).unwrap();
    assert!(scene.test_combat_rays().has_breakables());

    let (graphs, codecs) = scene.practice_presentation().unwrap();
    let encoder = crate::script_snapshot_wire::SnapshotEncoder::new(graphs, codecs);
    for snapshot in scene.simulation().placed_pickup_snapshots() {
        let projected = encoder
            .project(snapshot, crate::script_snapshot_wire::View::Observer)
            .unwrap();
        assert!(encoder.full(&projected).unwrap().bit_len() > 0);
    }
    let console =
        crate::pvp_mode::presentation::practice_target_console(graphs, 267, None, 0, false)
            .unwrap();
    assert!(encoder.full(&console).unwrap().bit_len() > 0);
    let pedestal = crate::pvp_mode::presentation::practice_target_pedestal(graphs, 586).unwrap();
    assert!(encoder.full(&pedestal).unwrap().bit_len() > 0);
    for entry in scene.practice_barriers() {
        let snap = if entry.kind == crate::room_primitives::BarrierKind::Door {
            crate::pvp_mode::presentation::door(
                graphs,
                entry,
                &crate::room_primitives::DoorState {
                    pose: crate::room_primitives::DoorPose::Open,
                    states: std::collections::BTreeSet::new(),
                    starts_at: 0.0,
                    ends_at: 0.0,
                    timed: false,
                    debris_played: false,
                },
                0.0,
            )
            .unwrap()
        } else {
            crate::pvp_mode::presentation::room_visual(graphs, entry, 0).unwrap()
        };
        assert!(encoder.full(&snap).unwrap().bit_len() > 0);
    }

    let sim = scene.simulation_mut();
    let target_pos = sim
        .services()
        .practice_target_bot
        .as_ref()
        .unwrap()
        .position;
    let initial_entity = sim.services().practice_target_bot.as_ref().unwrap().entity;
    sim.try_cycle_practice_target_bot(target_pos, 100);
    let next_entity = sim.services().practice_target_bot.as_ref().unwrap().entity;
    assert_ne!(initial_entity, next_entity);
    assert!(!sim.take_created().is_empty());
}

#[cfg(feature = "lua-mods")]
#[test]
fn workshop_and_lua_super_mods_coexist_without_conflict() {
    use crate::{
        contact_world::ContactWorld,
        game_heroes::HeroCatalog,
        mod_script::ModHost,
        mover_settings::{MoverCatalog, MoverSettings},
        vitals::Vitals,
    };
    use orpheus_workshop::{WorkshopValue, parse_workshop};
    use std::sync::Mutex;

    // 1. Load Layer 2 OW1 Workshop script + Layer 3 multi-mod Lua Super-Mod stack simultaneously.
    let workshop_src = include_str!("../../../../../../assets/workshop/parkour_and_arena.ow");
    let workshop_program = parse_workshop(workshop_src).expect("parse parkour_and_arena.ow");

    let custom_skins_src = include_str!("../../../../../../assets/mods/custom_skins.lua");
    let one_key_ult_src = include_str!("../../../../../../assets/mods/one_key_ultimate.lua");
    let mod_host = Arc::new(Mutex::new(
        ModHost::from_sources(&[
            ("custom_skins.lua", custom_skins_src),
            ("one_key_ultimate.lua", one_key_ult_src),
        ])
        .expect("load 2-mod ABI v3 stack"),
    ));
    assert_eq!(mod_host.lock().unwrap().len(), 2);

    let heroes = Arc::new(
        HeroCatalog::from_json(
            r#"{
                "0x02E000000000006E": {"name":"Soldier: 76", "class":"Damage", "body":"0x04000000000003CF"}
            }"#,
        )
        .unwrap(),
    );
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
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
    room.set_workshop_heroes(Arc::clone(&heroes));
    room.attach_workshop_program(workshop_program);
    room.set_mod_world_assets(Arc::clone(&heroes), Arc::clone(&ground));
    room.set_player_names(HashMap::from([(1, String::from("SuperModder"))]));
    room.attach_mod_host(
        Arc::clone(&mod_host),
        0x0800_0000_0000_0688,
        0x0230_0000_0000_0012,
    );
    assert_eq!(room.mod_stack_status().len(), 2);

    let body = BodyId {
        entity: 0xa000_0100,
        generation: 1,
    };
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [0.0, 0.0, 0.0],
        0,
        0x08,
    )
    .unwrap();
    let mut player_state = PlayerBodyState::new(body, 1, 0, 0, SOLDIER, mover, None, 1, None);
    let mut vitals = Vitals::new(200.0, 0.0, 0.0);
    vitals.damage(
        50.0,
        Death {
            time: 0.0,
            frame: 0,
            killer: 0,
        },
    );
    player_state.set_test_halted_vitals(vitals);
    room.spawn_player_body(player_state).unwrap();

    // 2. Layer 2 OW1 Workshop: holding Jump (0x0040) while grounded increments TotalBoosts & JumpCount.
    room.player_body_mut(body).unwrap().last_buttons = 0x0040;
    room.finish_tick(&queries, 1, Duration::from_millis(16))
        .unwrap();
    let vm = room.workshop_vm().expect("workshop vm active");
    assert_eq!(
        vm.global_var("TotalBoosts"),
        Some(&WorkshopValue::Number(1.0)),
        "Layer 2 OW1 Workshop Ongoing rule must increment Global.TotalBoosts"
    );
    assert_eq!(
        vm.player_var(1, "JumpCount"),
        Some(&WorkshopValue::Number(1.0)),
        "Layer 2 OW1 Workshop Ongoing rule must increment Event Player.JumpCount"
    );
    assert!(
        room.workshop_messages()
            .iter()
            .any(|m| m.contains("OW1 Workshop Arena Ready"))
    );

    // 3. Layer 2 OW1 Workshop Player Dealt Damage rule heals attacker (+25% lifesteal).
    let hp_before = room.player_body(body).unwrap().vitals().unwrap().total();
    room.workshop_dispatch_damage(Some(1), 2, 40.0, 2);
    let hp_after = room.player_body(body).unwrap().vitals().unwrap().total();
    assert!(
        (hp_after - hp_before - 10.0).abs() < 1e-3,
        "Layer 2 Workshop lifesteal must heal +10 HP on 40 damage (before={hp_before}, after={hp_after})"
    );

    // 4. Layer 3 Lua Super-Mod #1 (custom_skins.lua): chat !skin + !gold on -> SkinOverride, !clearskin -> cleared.
    let replies = room.mod_dispatch_chat_from(
        Some(1),
        "SuperModder",
        "!skin 0x0A50000000000999",
        3,
        Duration::from_millis(48),
    );
    assert!(replies.iter().any(|r| r.contains("0x0A50000000000999")));
    let _ = room.mod_dispatch_chat_from(
        Some(1),
        "SuperModder",
        "!gold on",
        4,
        Duration::from_millis(64),
    );
    let ovr = room
        .mod_skin_override(1)
        .expect("custom_skins.lua must set ModSkinOverride");
    assert_eq!(ovr.skin_guid, Some(0x0A50_0000_0000_0999));
    assert_eq!(ovr.golden, Some(true));
    assert!(room.take_mod_skin_update(1).is_some());

    let _ = room.mod_dispatch_chat_from(
        Some(1),
        "SuperModder",
        "!clearskin",
        5,
        Duration::from_millis(80),
    );
    assert_eq!(room.mod_skin_override(1), None);
    assert_eq!(room.take_mod_skin_update(1), Some(None));

    // 5. Layer 3 Lua Super-Mod #2 (one_key_ultimate.lua): pressing Interact (0x1000) fires TriggerUltimate!
    room.player_body_mut(body).unwrap().pending_pressed_buttons =
        crate::room_primitives::INTERACT_BUTTON_BIT;
    room.finish_tick(&queries, 6, Duration::from_millis(96))
        .unwrap();
    let injected = room.take_mod_injected_buttons(1);
    assert_eq!(
        injected & 0x0020,
        0x0020,
        "one_key_ultimate.lua must inject 0x0020 ultimate activation edge on Interact press"
    );
    assert!(
        room.mod_broadcast_log()
            .iter()
            .any(|msg| msg.contains("One-Key Ultimate")),
        "one_key_ultimate.lua must announce ultimate activation"
    );

    // 6. Verify Layer 2 Workshop variables remain completely uncorrupted after Layer 3 Super-Mods ran.
    let vm_after = room.workshop_vm().expect("workshop vm still active");
    assert_eq!(
        vm_after.global_var("TotalBoosts"),
        Some(&WorkshopValue::Number(1.0))
    );
    assert_eq!(
        vm_after.player_var(1, "JumpCount"),
        Some(&WorkshopValue::Number(1.0))
    );
}

#[test]
fn pet_and_deployable_spatial_targets_expose_absent_instead_of_unavailable_script_state() {
    use crate::{
        collision_cache::{CollisionCache, Mesh, Triangle},
        collision_scene::CollisionScene,
        game_combat::deployables::RoomPet,
        game_projectiles::ImpactSpawn,
        script_entity_state::EntityScriptState,
        script_graph::RoomSpatialNeeds,
        script_wire::Value,
        vitals::Vitals,
    };

    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let cache = CollisionCache {
        header: serde_json::from_str(
            r#"{"meshes":[[3,1]],"hulls":0,"models":0,"placements":0,"identifiers":[]}"#,
        )
        .unwrap(),
        meshes: vec![Mesh {
            vertices: vec![[-1.0, 0.0, 0.0], [-1.0, 2.0, 0.0], [-1.0, 0.0, 1.0]],
            triangles: vec![Triangle {
                corners: [0, 1, 2],
                wings: [-1; 3],
                mask: 0x18,
                surface: 0,
            }],
        }],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    };
    let ground = CollisionScene::movement_probe(&cache, &Default::default()).unwrap();
    room.enable_spatial_queries(false, Arc::new(ground), RoomSpatialNeeds::Queries);
    let pet_wire = 0xD000_0001;
    let pet_ecs = room.world.spawn_empty().id();
    room.insert_pet_entity(
        pet_wire,
        RoomPet {
            authored_owner: None,
            owner_component: false,
            actor_flags: 0,
            hidden_by_script: false,
            owner: 0xA000_0001,
            ecs_entity: pet_ecs,
            team: 0,
            definition: 0x0400_0000_0000_1234,
            attach: None,
            local_offset: None,
            position: [0.0, 0.0, 0.0],
            velocity: [0.0; 3],
            yaw: 0,
            pitch: 0,
            vitals: Some(Vitals::new(100.0, 0.0, 0.0)),
            create_components: (false, false),
            with_create_movement: false,
            published_movement: false,
            stage_pose_reveal_frame: None,
            solid_wall: false,
            solid_wall_bounds: None,
            parent_pet: None,
            ai_fire_cooldown: 0,
            charge_ticks: 0,
            autonomous_kind: None,
            is_barrier: false,
            receiver: None,
            control_mover: None,
            control_frame_offset: None,
            relative_model_pose: None,
            spawn_model_pose: None,
            component: None,
            retirement_requested: false,
        },
    );
    let impact = ImpactSpawn {
        definition: 0x0400_0000_0000_5678,
        on_spawn_graph: None,
    };
    room.spawn_impact_deployable(0xA000_0001, 0, impact, [2.0, 0.0, 0.0], 0, 1);
    room.prepare_spatial_frame(1).unwrap();
    let frame = room.spatial_frame().expect("captured spatial frame");
    let states: Vec<_> = frame.actor_script_states().collect();
    assert_eq!(
        states.len(),
        2,
        "expected both pet and deployable in spatial targets"
    );
    for (wire, script_state) in states {
        assert!(
            matches!(script_state, EntityScriptState::Absent),
            "entity {wire:08X} without a script component must expose Absent, got {script_state:?}"
        );
        assert_eq!(script_state.read(28981), Some(Value::Null));
        assert_eq!(script_state.read(6442), Some(Value::Null));
    }
}

#[test]
fn temporary_control_waits_for_pet_create_and_baseline_ack_before_switching_component_44() {
    use crate::{
        game_egress::GameEgress,
        game_replication::WorldDelivery,
        match_scene::{PlayerAppearance, PlayerCard},
        world::SkinTheme,
    };
    use std::time::Duration;

    let ControlFixture {
        mut scene,
        source,
        pet,
        controller,
        create,
        ..
    } = control_fixture();
    scene.fixture_set_movers(crate::mover_settings::MoverCatalog::with_entries([
        (
            crate::mover_settings::SOLDIER_BODY,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_00aa_0172,
            crate::mover_settings::MoverSettings::default(),
        ),
    ]));
    let card = PlayerCard::default();
    let viewer = PlayerAppearance {
        entity: controller,
        slot: 0,
        team: 0,
        card: &card,
    };
    let mut observer = WorldDelivery::new(controller);
    observer.start(&scene, &viewer, 10).unwrap();
    observer.created.insert(source.entity);
    observer.create_bot(create);
    observer.body = Some(crate::game_replication::Body {
        id: source,
        hero: crate::game_heroes::SOLDIER,
        skin: SkinTheme::default(),
    });

    let mut egress = GameEgress::default();
    let mut sequence = 0_u32;
    let mut flush = |world: &mut WorldDelivery, tick: u32| {
        for _ in 0..8 {
            sequence += 1;
            let sent = world
                .send_frame(tick, vec![], false, None, &mut egress, |_| {
                    Ok::<_, std::io::Error>(sequence)
                })
                .unwrap();
            if sent.records.is_empty() {
                break;
            }
            world.acknowledge(egress.acknowledge(sequence + 1, 1), Duration::ZERO);
        }
    };
    flush(&mut observer, 10);
    observer.created.remove(&pet);

    // 1. Before pet OP_CREATE is acknowledged, Component 44 must NOT switch to the pet.
    observer.queue_commands(11, &[temporary_control_forward(11)]);
    observer
        .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
        .unwrap();
    assert!(
        control_possession_targets(&observer).is_empty(),
        "must not possess pet before OP_CREATE is ACKed"
    );

    // 2. Once OP_CREATE is ACKed, if an un-ACKed scene_views stream exists for the pet,
    // Component 44 must wait until its baseline is ACKed.
    observer.created.insert(pet);
    observer
        .scene_views
        .insert(pet, crate::script_stream::BodyStream::new(pet));
    observer.queue_commands(12, &[temporary_control_forward(12)]);
    observer
        .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
        .unwrap();
    assert!(
        control_possession_targets(&observer).is_empty(),
        "must wait for pet baseline ACK before switching Component 44"
    );

    // 3. Once the pet's scene_views baseline is ACKed, Component 44 switches to the pet.
    observer.scene_views.remove(&pet);
    observer.queue_commands(13, &[temporary_control_forward(13)]);
    observer
        .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
        .unwrap();
    assert_eq!(control_possession_targets(&observer), vec![pet]);
}

#[test]
fn temporary_control_cycle_parks_owner_steers_pet_and_returns_possession() {
    use crate::{
        game_egress::GameEgress,
        game_replication::WorldDelivery,
        match_scene::{PlayerAppearance, PlayerCard},
        world::SkinTheme,
    };
    use std::{borrow::Borrow, time::Duration};

    let ControlFixture {
        mut scene,
        source,
        pet,
        lease,
        controller,
        create,
    } = control_fixture();
    scene.fixture_set_movers(crate::mover_settings::MoverCatalog::with_entries([
        (
            crate::mover_settings::SOLDIER_BODY,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_00aa_0172,
            crate::mover_settings::MoverSettings::default(),
        ),
    ]));
    let card = PlayerCard::default();
    let viewer = PlayerAppearance {
        entity: controller,
        slot: 0,
        team: 0,
        card: &card,
    };
    let mut observer = WorldDelivery::new(controller);
    observer.start(&scene, &viewer, 10).unwrap();
    observer.created.insert(source.entity);
    observer.create_bot(create);
    observer.body = Some(crate::game_replication::Body {
        id: source,
        hero: crate::game_heroes::SOLDIER,
        skin: SkinTheme::default(),
    });

    let mut egress = GameEgress::default();
    let mut sequence = 0_u32;
    let mut flush = |world: &mut WorldDelivery, tick: u32| {
        for _ in 0..8 {
            sequence += 1;
            let sent = world
                .send_frame(tick, vec![], false, None, &mut egress, |_| {
                    Ok::<_, std::io::Error>(sequence)
                })
                .unwrap();
            if sent.records.is_empty() {
                break;
            }
            world.acknowledge(egress.acknowledge(sequence + 1, 1), Duration::ZERO);
        }
    };
    flush(&mut observer, 10);
    observer.created.insert(pet);

    // The lease comes from the injected owner runtime, not an authored VM state.
    assert_eq!(
        scene
            .simulation_mut()
            .temporary_control_request(source)
            .map(|l| l.target),
        Some(pet)
    );
    assert!(scene.simulation().controllable_pet(source, pet).is_some());
    assert!(control_possession_targets(&observer).is_empty());

    observer.queue_commands(11, &[temporary_control_forward(11)]);
    assert_eq!(
        observer
            .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
            .unwrap(),
        (1, false)
    );
    assert_eq!(
        control_possession_targets(&observer),
        vec![pet],
        "refresh must possess the leased pet"
    );
    assert!(scene.simulation().player_body(source).is_some());
    assert!(
        observer.ready().iter().all(|ready| {
            let update: &crate::world::EntityUpdate =
                <crate::game_replication::Ready<'_> as Borrow<crate::world::EntityUpdate>>::borrow(
                    ready,
                );
            !(update.entity == source.entity
                && matches!(update.operation, Some(crate::world::Operation::Destroy)))
        }),
        "the parked owner body must not be destroyed"
    );
    let possession = control_possession_record(&observer, pet).expect("possession record");
    observer.acknowledge(
        crate::game_egress::DeliveryReport {
            requeued_reliable: 0,
            owner_correction: None,
            packets: vec![crate::game_egress::PacketDelivery {
                sequence: 1,
                arrived: true,
                records: vec![possession],
            }],
        },
        Duration::ZERO,
    );

    let initial = scene.simulation().player_body(source).unwrap().mover.pose();
    let before_pet = scene.simulation().pet(pet).unwrap().position;
    let mut last_frame = 12;
    for frame in 12..=55 {
        last_frame = frame;
        observer.queue_commands(frame, &[temporary_control_forward(frame)]);
        observer
            .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
            .unwrap();
    }
    assert_eq!(
        scene.simulation().temporary_control_command_frame(pet),
        Some(last_frame),
        "pet mover must hold the commanded frame"
    );
    let after_pet = scene.simulation().pet(pet).unwrap().position;
    let moved =
        ((after_pet[0] - before_pet[0]).powi(2) + (after_pet[2] - before_pet[2]).powi(2)).sqrt();
    assert!(
        moved >= 3.0,
        "pet should advance at least 3m, got {moved} ({before_pet:?} -> {after_pet:?})"
    );
    let parked = scene.simulation().player_body(source).unwrap();
    let parked_pose = parked.mover.pose().position;
    assert_eq!(
        (parked_pose[0], parked_pose[2]),
        (initial.position[0], initial.position[2]),
        "parked owner must not travel horizontally while the pet is controlled"
    );
    assert_eq!(parked.pending_pressed_buttons, 0);
    assert_eq!(parked.last_buttons, 0);

    assert!(
        scene
            .simulation()
            .temporary_control_projection(pet)
            .is_some(),
        "controlled pet must expose a script projection"
    );
    let before_script = control_script_record_count(&observer, pet);
    observer.present_scene_scripts(&scene, last_frame).unwrap();
    assert!(
        control_script_record_count(&observer, pet) > before_script,
        "acknowledged lease must emit a TemporaryControlScript record"
    );
    flush(&mut observer, last_frame);

    *lease.lock().unwrap() = None;
    observer.queue_commands(
        last_frame + 1,
        &[crate::commands::Command {
            buttons: crate::commands::FIRE,
            ..temporary_control_forward(last_frame + 1)
        }],
    );
    observer
        .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
        .unwrap();
    assert_eq!(
        scene.simulation().temporary_control_command_frame(pet),
        None,
        "clearing the lease must clear the pet control mover"
    );
    assert_eq!(
        control_possession_targets(&observer),
        vec![source.entity],
        "possession must return to the original body"
    );
    flush(&mut observer, last_frame + 1);
    let parked = scene.simulation().player_body(source).unwrap();
    assert_ne!(parked.pending_pressed_buttons & crate::commands::FIRE, 0);
}

#[test]
fn pet_inflicted_elimination_attributes_to_the_original_owner_body() {
    use crate::{
        contact_world::ContactWorld, game_combat::script_requests::RoomScriptRequests,
        game_combat_messages::CombatNotice, mover::Mover, mover_settings::MoverSettings,
    };
    use std::time::Duration;

    let ControlFixture {
        mut scene,
        source,
        pet,
        controller,
        ..
    } = control_fixture();
    let (factory, mut target_spawn) = crate::script_player::fixture_body_factory();
    target_spawn.entity = source.entity.wrapping_add(0x100);
    target_spawn.controller = controller.wrapping_add(0x100);
    let target = crate::game_replication::BodyId {
        entity: target_spawn.entity,
        generation: 1,
    };
    let target_mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [1.0, 0.0, 2.0],
        0,
        0x18,
    )
    .unwrap();
    scene
        .simulation_mut()
        .spawn_player_body(PlayerBodyState::new(
            target,
            target_spawn.controller,
            1,
            1,
            crate::game_heroes::SOLDIER,
            target_mover,
            Some(Box::new(factory.start(target_spawn).unwrap())),
            10,
            None,
        ))
        .unwrap();
    scene.simulation_mut().prepare_spatial_frame(11).unwrap();
    let frame = scene.simulation().spatial_frame().unwrap();

    assert_eq!(
        scene.simulation().resolve_player_owner(pet),
        Some((controller, source.entity)),
        "a pet wire resolves to its original owner body"
    );
    let loadout = 0x1234_5678_u64;
    let target_health = scene
        .simulation()
        .player_body(target)
        .unwrap()
        .runtime
        .as_ref()
        .unwrap()
        .vitals()
        .unwrap()
        .total();
    let mut requests = RoomScriptRequests::default();
    assert!(requests.queue_contact_damage_with_instigator(
        &frame,
        11,
        Some(source.entity),
        target_health,
        Some(loadout),
        crate::script_init::HitTags::EMPTY,
        &[(target.entity, None)],
    ));
    // The `settle_test_script_requests` lane samples only legacy bot/player
    // wires; settle the pet request with its explicit ECS identity instead.
    let pet_source = SampledBody {
        wire: pet,
        entity: scene.simulation().actors_index().pet_entities[&pet],
    };
    let mut taken = requests.take();
    assert_eq!(taken.len(), 1);
    let request = taken.pop().unwrap();
    scene
        .simulation_mut()
        .settle_script_request(request, pet_source, 11, Duration::ZERO)
        .unwrap();
    assert_eq!(
        scene
            .simulation()
            .player_body(target)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap()
            .vitals()
            .unwrap()
            .total(),
        0.0
    );
    let cues = scene.simulation_mut().take_player_cues();
    let elimination: Vec<_> = cues
        .iter()
        .filter_map(|cue| match cue.notice {
            CombatNotice::Elimination {
                killer,
                victim,
                loadout: cue_loadout,
                ..
            } if victim == target.entity => Some((killer, cue_loadout)),
            _ => None,
        })
        .collect();
    assert!(
        elimination.contains(&(source.entity, loadout)),
        "elimination must name the owner body and keep its loadout: {elimination:?}"
    );
    assert!(
        elimination.iter().all(|(killer, _)| *killer != pet),
        "the pet wire must never be the attributed killer"
    );
}

#[test]
fn retire_projectiles_cleans_up_the_pulled_scripted_controller_actor() {
    // Scripted projectile controller with an unrequested pull, wired to a
    // live flight, exactly as start_projectile_controller leaves the room.
    let (mut room, flight, wire) = finish_controller_fixture(false, true);
    room.world.entity_mut(flight).insert(FlightOwnerComponent {
        connection: 7,
        owner: BodyId {
            entity: 0xa000_0101,
            generation: 1,
        },
        sequence: 0,
    });

    // Reclaiming the connection's flights despawns the flight itself.
    room.retire_projectiles(7);
    assert!(room.player_flight_entities_by_connection(7).is_none());
    assert!(room.world.get::<AdmittedFlight>(flight).is_none());

    assert!(room.deployable(wire).is_none());
    assert!(room.events().retired_enemies.contains(&wire));
}

#[test]
fn clear_projectiles_cleans_up_the_pulled_scripted_controller_actor() {
    // Scripted projectile controller with an unrequested pull, wired to a
    // live flight tagged with its owning connection.
    let (mut room, flight, wire) = finish_controller_fixture(false, true);
    room.world.entity_mut(flight).insert(FlightOwnerComponent {
        connection: 7,
        owner: BodyId {
            entity: 0xa000_0101,
            generation: 1,
        },
        sequence: 0,
    });

    // Clearing every projectile despawns the flight and retires its actor.
    room.clear_projectiles();
    assert!(room.world.get::<FlightOwnerComponent>(flight).is_none());
    assert!(room.world.get::<AdmittedFlight>(flight).is_none());

    assert!(room.deployable(wire).is_none());
    assert!(room.events().retired_enemies.contains(&wire));
}

#[test]
fn retire_projectiles_leaves_other_connections_flights_untouched() {
    // Two scripted-controller flights on distinct connections share one room.
    let (mut room, flight, wire) = finish_controller_fixture(false, true);
    room.world.entity_mut(flight).insert(FlightOwnerComponent {
        connection: 7,
        owner: BodyId {
            entity: 0xa000_0101,
            generation: 1,
        },
        sequence: 0,
    });
    let (other_flight, other_wire) = attach_pulled_controller_flight(&mut room, 8, 0xa000_0102, 0);

    // Reclaiming connection 7's flights must not touch connection 8's.
    room.retire_projectiles(7);
    assert!(room.player_flight_entities_by_connection(7).is_none());
    assert!(room.world.get::<AdmittedFlight>(flight).is_none());
    assert!(room.deployable(wire).is_none());
    assert!(room.events().retired_enemies.contains(&wire));

    assert!(room.player_flight_entities_by_connection(8).is_some());
    assert!(room.world.get::<AdmittedFlight>(other_flight).is_some());
    assert!(room.deployable(other_wire).is_some());
    assert!(!room.events().retired_enemies.contains(&other_wire));
}

#[test]
fn absorption_matrix_intercepts_enemy_ray_and_records_damage_blocked() {
    let room = RoomSimulation::new(Vec::new()).unwrap();
    let volumes = vec![(
        0xa000_0002_u32,
        1_u8,
        [0.0, 1.5, 0.0],
        [0.0, 0.0, -1.0],
        10.0,
        2.0,
    )];
    // Enemy shot (team 0) heading toward team 1's matrix hits within 10m range.
    let hit = RoomSimulation::probe_absorption_matrix_volumes(
        &volumes,
        0xa000_0001,
        Some(0),
        false,
        [0.0, 1.5, -12.0],
        [0.0, 0.0, 1.0],
        20.0,
    );
    assert!(hit.is_some());
    let (defender, dist) = hit.unwrap();
    assert_eq!(defender, 0xa000_0002);
    assert!((dist - 2.0).abs() < 1e-6);

    // Friendly shot (team 1) passes through unimpeded.
    let friendly = RoomSimulation::probe_absorption_matrix_volumes(
        &volumes,
        0xa000_0003,
        Some(1),
        false,
        [0.0, 1.5, -12.0],
        [0.0, 0.0, 1.0],
        20.0,
    );
    assert!(friendly.is_none());
    drop(room);
}

#[test]
fn rip_tire_native_camera_contract_decodes() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/rip-tire-native-camera-v1.json"
    ))
    .unwrap();
    assert_eq!(fixture["case_id"], "rip-tire.native-camera-inputs.v1");
    assert!(fixture["synthetic_checkpoint"].is_object());
}

#[test]
fn recall_rewind_interpolates_trail_across_ticks_and_restores_hp() {
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    let ecs = room
        .world
        .spawn((
            crate::room_script_world::components::ScriptPoseComponent {
                recall_history: std::collections::VecDeque::from([
                    (1, [0.0, 0.0, 0.0], 150.0),
                    (10, [5.0, 0.0, 0.0], 120.0),
                    (20, [10.0, 0.0, 0.0], 50.0),
                ]),
                recall_rewind: Some(crate::room_script_world::components::RecallRewindState {
                    trail: vec![
                        (20, [10.0, 0.0, 0.0]),
                        (10, [5.0, 0.0, 0.0]),
                        (1, [0.0, 0.0, 0.0]),
                    ],
                    target_hp: 150.0,
                    elapsed_ticks: 0,
                    total_ticks: 4,
                    entry_ticks: 0,
                    exit_ticks: 0,
                }),
                ..Default::default()
            },
            crate::room_script_world::components::ScriptVitalsComponent {
                vitals: crate::vitals::Vitals::with_current_health(150.0, 0.0, 0.0, 50.0),
                death_source: None,
            },
            crate::room_script_world::components::ScriptMotionOutboxComponent::default(),
        ))
        .id();

    // Tick 1: halfway toward first waypoint, not finished yet.
    assert!(
        crate::room_script_world::RoomScriptWorld::step_recall_rewind_on_entity(
            &mut room.world,
            ecs,
            21
        )
    );
    let pose = room
        .world
        .get::<crate::room_script_world::components::ScriptPoseComponent>(ecs)
        .unwrap();
    assert!(pose.recall_rewind.is_some());
    assert!(
        (room
            .world
            .get::<crate::room_script_world::components::ScriptVitalsComponent>(ecs)
            .unwrap()
            .vitals
            .total()
            - 50.0)
            .abs()
            < 1e-6
    );

    // Finish remaining 3 ticks (total 4).
    for f in 22..=24 {
        assert!(
            crate::room_script_world::RoomScriptWorld::step_recall_rewind_on_entity(
                &mut room.world,
                ecs,
                f
            )
        );
    }
    let pose = room
        .world
        .get::<crate::room_script_world::components::ScriptPoseComponent>(ecs)
        .unwrap();
    assert!(pose.recall_rewind.is_none());
    assert!(
        (room
            .world
            .get::<crate::room_script_world::components::ScriptVitalsComponent>(ecs)
            .unwrap()
            .vitals
            .total()
            - 150.0)
            .abs()
            < 1e-6
    );
}

#[test]
fn selectable_target_respawn_preserves_pools_seat_and_single_identity_on_reselect() {
    let case: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/selectable-target-respawn-v1.json"
    ))
    .unwrap();
    let input = &case["input"];
    let pools = crate::game_pools::HealthPools {
        health: input["health"].as_f64().unwrap(),
        armour: input["armour"].as_f64().unwrap(),
        shields: input["shields"].as_f64().unwrap(),
    };
    let pos = [1.0, 0.0, 0.0];
    let slot = case["expected"]["slot"].as_u64().unwrap() as u8;
    let mut bot = Bot::practice_target(
        BOT_ENTITY,
        1,
        2,
        "First".into(),
        pools.total(),
        pos,
        0.0,
        Default::default(),
        0,
    );
    bot.slot = Some(slot);
    let mut sim = RoomSimulation::new(vec![bot]).unwrap();
    sim.set_practice_target_bot(
        BOT_ENTITY,
        pos,
        0.0,
        vec![
            (1, 2, "First".into(), pools),
            (3, 4, "Second".into(), pools),
        ],
    );
    assert!(sim.set_practice_target_hero(3, 1));
    let old = sim.services().practice_target_bot.as_ref().unwrap().entity;
    let state = sim.state_mut(old).unwrap().unwrap();
    state.bot.dead = true;
    state.respawn_at = Some(Duration::ZERO);
    let replacement = sim.respawn_due(100, Duration::ZERO).unwrap().remove(0);
    let fresh = replacement.created.entity;
    assert_eq!(
        sim.services().practice_target_bot.as_ref().unwrap().entity,
        fresh
    );
    assert_eq!(
        sim.state_mut(fresh).unwrap().unwrap().vitals.component(),
        pools.vitals().component()
    );
    assert_eq!(
        replacement.created,
        bot_create(sim.body_mut(fresh).unwrap(), Some(&pools.vitals())).unwrap()
    );
    assert!(sim.set_practice_target_hero(1, 200));
    assert!(!sim.tracks_scene_entity(fresh));
    let bots: Vec<_> = sim.bodies().unwrap().collect();
    assert_eq!(
        bots.len(),
        case["expected"]["active_targets"].as_u64().unwrap() as usize
    );
    assert_eq!(bots[0].slot, Some(slot));
    assert_eq!(bots[0].spawn.hero, 1);
}

#[test]
#[ignore = "tier:t3a-runtime: requires the private 104319 hero catalog and range"]
fn prepared_selectable_target_catalog_health_delivery() {
    use crate::game_combat::health::HealthEffect;
    use crate::game_content::{MapCatalog, PRACTICE_RANGE_MAP, PRACTICE_RANGE_MODE};
    use crate::script_snapshot_wire::View;
    let path = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let map = MapCatalog::load(path.join("data/game_maps_174.json"))
        .unwrap()
        .game_map(
            PRACTICE_RANGE_MAP,
            PRACTICE_RANGE_MODE,
            "Practice Range",
            false,
            &[1, 0],
        )
        .unwrap();
    let mut scene = assets.prepare(map.clone()).unwrap();
    let sim = scene.simulation_mut();
    sim.seat_bots(&map, 1);
    let heroes = sim
        .services()
        .practice_target_bot
        .as_ref()
        .unwrap()
        .heroes
        .clone();
    let attacker = sim
        .bodies()
        .unwrap()
        .find(|b| b.spawn.team == 0)
        .unwrap()
        .entity;
    assert!(!heroes.is_empty());
    let mut failures = Vec::new();
    for (i, (hero, _, name, pools)) in heroes.iter().enumerate() {
        let tick = 2000 + i as u32 * 120;
        assert!(sim.set_practice_target_hero(*hero, tick));
        let wire = sim.services().practice_target_bot.as_ref().unwrap().entity;
        assert_eq!(sim.body_healths().unwrap()[&wire], pools.total());
        sim.prepare_spatial_frame(tick).unwrap();
        let state = sim.state_mut(wire).unwrap().unwrap();
        let script = state.stock_script.as_mut().unwrap();
        for frame in 1..=100 {
            script.advance(tick + frame, &state.bot);
        }
        sim.settle_health(
            wire,
            HealthEffect::Damage(10.0),
            Death {
                time: 0.0,
                frame: tick,
                killer: attacker,
            },
            Duration::ZERO,
        )
        .unwrap();
        let state = sim.state_mut(wire).unwrap().unwrap();
        let script = state.stock_script.as_mut().unwrap();
        script.advance(tick + 101, &state.bot);
        let hp = sim.body_healths().unwrap()[&wire];
        let view = sim
            .enemy_projections()
            .unwrap()
            .find(|p| p.snapshot.entity == wire)
            .and_then(|p| p.encoder.project(p.snapshot, View::Observer).ok());
        let matched = view.as_ref().is_some_and(|v| {
            v.has_practice_nameplate()
                && v.entity_variables().get(&crate::script_init::HUD_HEALTH)
                    == Some(&crate::script_wire::Value::Float(hp))
        });
        eprintln!(
            "catalog {name} {} -> {hp} match={matched} {:?}",
            pools.total(),
            view.as_ref().map(|v| (
                v.has_practice_nameplate(),
                v.entity_variables().get(&crate::script_init::HUD_HEALTH)
            ))
        );
        sim.settle_health(
            wire,
            HealthEffect::Damage(hp + 100.0),
            Death {
                time: 0.0,
                frame: tick + 102,
                killer: attacker,
            },
            Duration::ZERO,
        )
        .unwrap();
        let state = sim.state_mut(wire).unwrap().unwrap();
        let script = state.stock_script.as_mut().unwrap();
        script.advance(tick + 103, &state.bot);
        assert!(state.bot.dead, "expected fatal damage: {name}");
        assert!(
            script.projection().is_some(),
            "lost projection on death: {name}"
        );
        if !matched || hp >= pools.total() {
            failures.push(name);
        }
    }
    assert!(failures.is_empty(), "failed targets {failures:?}");
    eprintln!("checked {} selectable targets", heroes.len());
}
