use super::{
    payload::{flush, send},
    *,
};
use crate::{
    game_content::PRACTICE_RANGE_MODE,
    pvp_mode::{MODE_CONTROL, START_IMMEDIATELY},
    vitals::Death,
};

macro_rules! prepared_room {
    ($name:ident, $map:expr, $mode:expr, $team:expr) => {
        #[test]
        #[ignore = "tier:t3a-runtime: requires the generated 104319 spawn room placement bindings"]
        fn $name() {
            assert_treatment_and_picker_qualification($map, $mode, $team);
        }
    };
}

prepared_room!(
    practice_range,
    crate::game_content::PRACTICE_RANGE_MAP,
    PRACTICE_RANGE_MODE,
    0
);
prepared_room!(nepal_control, 0x0800_0000_0000_04B7, MODE_CONTROL, 0);
prepared_room!(
    hanamura_assault,
    0x0800_0000_0000_0165,
    crate::pvp_mode::MODE_ASSAULT,
    1
);
prepared_room!(
    kings_row_hybrid,
    0x0800_0000_0000_00D4,
    crate::pvp_mode::MODE_HYBRID,
    1
);
prepared_room!(
    dorado_escort,
    0x0800_0000_0000_02C3,
    crate::pvp_mode::MODE_ESCORT,
    1
);

fn assert_treatment_and_picker_qualification(map: u64, mode: u64, team: u8) {
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/spawn-room-membership-v1.json"
    ))
    .unwrap();
    let fixture = &contract["input"];
    let step = Duration::from_millis(fixture["step_ms"].as_u64().unwrap());
    let ticks = fixture["sample_ticks"].as_u64().unwrap();
    let expected = contract["expected"]["healing_per_second"].as_f64().unwrap()
        * step.as_secs_f64()
        * ticks as f64;
    let row = format!("{map:016X} / {mode:016X}");
    let map = catalog
        .game_map(map, mode, "Spawn room", false, &[6, 6])
        .unwrap();
    assert!(!map.spawn_room_script_placements.is_empty(), "{row}");
    let mut scene = if mode == PRACTICE_RANGE_MODE {
        assets.prepare(map).unwrap()
    } else {
        assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap()
    };
    assert!(
        scene
            .simulation()
            .world
            .contains_resource::<crate::room_membership::RoomMembership>(),
        "{row}"
    );
    let mut tick = FIRST_TICK;
    let mut now = Duration::ZERO;
    let mut settle = |scene: &mut PreparedScene, now| {
        tick += 1;
        if mode != PRACTICE_RANGE_MODE {
            scene.advance_custom_mode(now, [1, 1]).unwrap();
        }
        let (sim, queries) = scene.bot_simulation();
        sim.finish_tick(&queries, tick, now).unwrap();
        tick
    };
    if mode != PRACTICE_RANGE_MODE {
        for secs in [0, 30, 60, 90] {
            now = Duration::from_secs(secs);
            settle(&mut scene, now);
        }
    }
    let hero = scene.heroes().get(SOLDIER).unwrap().clone();
    let card = PlayerCard::default();
    let viewer = |entity, slot, team| PlayerAppearance {
        entity,
        slot,
        team,
        card: &card,
    };
    let present = |world: &mut WorldDelivery, scene: &PreparedScene, frame, team, now| {
        world.present(scene, frame).unwrap();
        world
            .queue_custom_mode_presentation(scene, frame, team, now)
            .unwrap();
    };
    let join = |scene: &mut PreparedScene, viewer: PlayerAppearance<'_>, now| {
        let mut world = WorldDelivery::new(viewer.entity);
        world.start(scene, &viewer, FIRST_TICK).unwrap();
        world.created.insert(viewer.entity);
        for _ in 0..24 {
            present(&mut world, scene, FIRST_TICK, viewer.team, now);
            flush(&mut world);
        }
        world
            .switch(
                scene,
                &viewer,
                FIRST_TICK + 1,
                RETAIL_QUANTA,
                viewer.entity | 1,
                (&hero, SkinTheme::default()),
            )
            .unwrap();
        for _ in 0..12 {
            present(&mut world, scene, FIRST_TICK + 1, viewer.team, now);
            flush(&mut world);
        }
        world
    };
    let mut owner = join(&mut scene, viewer(OWNER, 0, team), now);
    let body = owner.active_body_id().unwrap();
    let pose = scene.simulation().player_body(body).unwrap().mover.pose();
    let move_body = |scene: &mut PreparedScene, id, team, position| {
        let mover = scene
            .player_spawn_mover_at(hero.body, team, position, pose.yaw)
            .unwrap();
        scene.simulation_mut().player_body_mut(id).unwrap().mover = mover;
    };
    if mode == MODE_CONTROL {
        let enemy = join(&mut scene, viewer(OWNER + 0x100, 1, 1 - team), now);
        let id = enemy.active_body_id().unwrap();
        move_body(&mut scene, id, 1 - team, pose.position);
        now += step;
        settle(&mut scene, now);
        assert!(!scene.player_in_spawn_room(id.entity), "enemy in {row}");
    }
    now += step;
    let frame = settle(&mut scene, now);
    assert!(
        scene.player_in_spawn_room(body.entity),
        "friendly spawn in {row} at {:?}: {:?}",
        pose.position,
        scene
            .simulation()
            .world
            .resource::<crate::room_membership::RoomMembership>()
            .mode_trace()
    );
    for _ in 0..4 {
        present(&mut owner, &scene, frame, team, now);
        flush(&mut owner);
    }
    assert!(!owner.controller_select_locked, "{row}");
    scene
        .simulation_mut()
        .damage_player_body_by_wire(
            body,
            fixture["damage"].as_f64().unwrap(),
            Death {
                time: now.as_secs_f64(),
                frame,
                killer: 0,
            },
            None,
        )
        .unwrap();
    let health = |scene: &PreparedScene| {
        scene
            .simulation()
            .player_body(body)
            .unwrap()
            .vitals()
            .unwrap()
            .total()
    };
    let wounded = health(&scene);
    let samples: Vec<_> = (0..ticks)
        .map(|_| {
            now += step;
            settle(&mut scene, now);
            health(&scene)
        })
        .collect();
    assert!(
        (health(&scene) - wounded - expected).abs() < 0.01,
        "{row}: wounded={wounded}, samples={samples:?}, expected gain={expected}",
    );

    let mut outside = pose.position;
    outside[1] += fixture["outside_vertical_offset"].as_f64().unwrap();
    move_body(&mut scene, body, team, outside);
    now += step;
    let frame = settle(&mut scene, now);
    assert!(!scene.player_in_spawn_room(body.entity), "outside {row}");
    for _ in 0..4 {
        present(&mut owner, &scene, frame, team, now);
        if owner.controller_select_locked {
            break;
        }
        flush(&mut owner);
    }
    assert!(owner.controller_select_locked, "{row}");
    let lock = send(&mut owner, OWNER);
    owner.acknowledge(outcome(Arc::clone(&lock), false), now);
    assert!(Arc::ptr_eq(&lock, &send(&mut owner, OWNER)), "{row}");
    owner.acknowledge(outcome(lock, true), now);
    let departed = health(&scene);
    for _ in 0..ticks {
        now += step;
        settle(&mut scene, now);
    }
    assert_eq!(health(&scene), departed, "outside {row}");
    move_body(&mut scene, body, team, pose.position);
    now += step;
    let frame = settle(&mut scene, now);
    assert!(scene.player_in_spawn_room(body.entity), "re-entry {row}");
    for _ in 0..4 {
        present(&mut owner, &scene, frame, team, now);
        flush(&mut owner);
    }
    assert!(!owner.controller_select_locked, "re-entry {row}");
    for _ in 0..ticks {
        now += step;
        settle(&mut scene, now);
    }
    assert!(
        (health(&scene) - departed - expected).abs() < 0.01,
        "re-entry heal {row}"
    );

    if mode == MODE_CONTROL {
        let late = join(&mut scene, viewer(OWNER + 0x200, 2, team), now);
        let late_body = late.active_body_id().unwrap();
        now += step;
        settle(&mut scene, now);
        assert!(
            scene.player_in_spawn_room(late_body.entity),
            "late join {row}"
        );

        let Some(crate::pvp_mode::PvpObjectiveRuntime::Control(round)) =
            scene.simulation_mut().pvp_objective_mut()
        else {
            panic!("expected Control room")
        };
        let old_stage = round.stage();
        round.next_round(now.as_secs_f64());
        assert_ne!(round.stage(), old_stage);
        now += step;
        settle(&mut scene, now);
        assert!(!scene.player_in_spawn_room(body.entity), "old submap {row}");
        assert!(
            !scene.player_in_spawn_room(late_body.entity),
            "late body on old submap {row}"
        );
        let after_rotation = health(&scene);
        for _ in 0..ticks {
            now += step;
            settle(&mut scene, now);
        }
        assert_eq!(health(&scene), after_rotation, "old submap healing {row}");
    }
    eprintln!("{row}: healing, departure, picker delta retry and re-entry passed");
}

#[test]
#[ignore = "tier:t3a-runtime: requires local 104319 runtime via ORPHEUS_RUNTIME_DIR"]
fn practice_range_spawn_room_prompt_and_allow_select_across_both_modes() {
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let card = PlayerCard::default();
    let viewer = PlayerAppearance {
        entity: OWNER,
        slot: 0,
        team: 0,
        card: &card,
    };
    for mode in [PRACTICE_RANGE_MODE, 0x0230_0000_0000_005A] {
        let map = catalog
            .game_map(
                crate::game_content::PRACTICE_RANGE_MAP,
                mode,
                "Practice Range",
                false,
                &[6, 6],
            )
            .unwrap();
        let mut scene = assets.prepare(map).unwrap();
        let hero = scene.heroes().get(SOLDIER).unwrap().clone();
        let mut world = WorldDelivery::new(OWNER);
        world.start(&scene, &viewer, FIRST_TICK).unwrap();
        world.created.insert(OWNER);
        world.created.insert(GAME_MODE_ENTITY);
        for _ in 0..8 {
            world.present(&scene, FIRST_TICK).unwrap();
            world
                .queue_custom_mode_presentation(&scene, FIRST_TICK, 0, Duration::ZERO)
                .unwrap();
            flush(&mut world);
        }
        let mut tick = FIRST_TICK + 1;
        let mut now = Duration::from_millis(16);
        world
            .switch(
                &mut scene,
                &viewer,
                tick,
                RETAIL_QUANTA,
                OWNER | 1,
                (&hero, SkinTheme::default()),
            )
            .unwrap();
        let body = world.active_body_id().unwrap();
        world.created.insert(body.entity);
        let spawn_pose = scene.simulation().player_body(body).unwrap().mover.pose();

        // Immediately upon spawn inside the spawn room, RoomMembership must qualify
        // the body so ALLOW_SELECT (8419) stays true and the owner body projects the
        // spawn-room hero-change prompt state (0x0C8E -> STU_BD02E168).
        assert!(
            scene.player_in_spawn_room(body.entity),
            "mode {mode:016X}: player must qualify immediately at spawn"
        );
        for _ in 0..6 {
            world.present(&scene, tick).unwrap();
            world
                .queue_custom_mode_presentation(&scene, tick, 0, now)
                .unwrap();
            world.prepare_body_updates(scene.simulation_mut());
            flush(&mut world);
        }
        assert!(
            world.controller_allow_select,
            "mode {mode:016X}: ALLOW_SELECT must be true in spawn room"
        );
        assert!(
            !world.controller_select_locked,
            "mode {mode:016X}: select lock must be false in spawn room"
        );
        assert!(
            world.owner_script_fault.is_none(),
            "mode {mode:016X}: unexpected owner script fault: {:?}",
            world.owner_script_fault.as_ref().map(|f| &f.error)
        );
        fn body_snap(
            world: &WorldDelivery,
        ) -> Option<&crate::script_snapshot_wire::ProjectedSnapshot> {
            world.body_script.as_ref().and_then(|s| {
                s.stream
                    .latest_snapshot()
                    .or_else(|| s.stream.base().map(|(_, b)| b))
            })
        }
        assert!(
            body_snap(&world).is_some_and(|snap| snap.has_instance(200)),
            "mode {mode:016X}: owner body must mount spawn-room prompt overlay (instance 200)"
        );

        // Step outside the spawn room -> ALLOW_SELECT flips false, select lock true,
        // and the owner-body prompt overlay unmounts.
        let mut outside = spawn_pose.position;
        outside[1] += 15.0;
        let mover = scene
            .player_spawn_mover_at(hero.body, 0, outside, spawn_pose.yaw)
            .unwrap();
        scene.simulation_mut().player_body_mut(body).unwrap().mover = mover;
        tick += 20;
        now += Duration::from_millis(320);
        if let Some(script) = world.body_script.as_mut() {
            script.frame = tick;
        }
        let (sim, queries) = scene.bot_simulation();
        sim.finish_tick(&queries, tick, now).unwrap();
        assert!(
            !scene.player_in_spawn_room(body.entity),
            "mode {mode:016X}: outside spawn room must not qualify"
        );
        for _ in 0..6 {
            world.present(&scene, tick).unwrap();
            world
                .queue_custom_mode_presentation(&scene, tick, 0, now)
                .unwrap();
            world.prepare_body_updates(scene.simulation_mut());
            flush(&mut world);
        }
        assert!(
            !world.controller_allow_select,
            "mode {mode:016X}: ALLOW_SELECT must be false outside spawn room"
        );
        assert!(
            world.controller_select_locked,
            "mode {mode:016X}: select lock must be true outside spawn room"
        );
        assert!(
            body_snap(&world).is_some_and(|snap| !snap.has_instance(200)),
            "mode {mode:016X}: spawn-room prompt overlay must unmount outside spawn room"
        );

        // Walk back into the spawn room -> ALLOW_SELECT restores true and prompt remounts.
        let mover = scene
            .player_spawn_mover_at(hero.body, 0, spawn_pose.position, spawn_pose.yaw)
            .unwrap();
        scene.simulation_mut().player_body_mut(body).unwrap().mover = mover;
        tick += 20;
        now += Duration::from_millis(320);
        if let Some(script) = world.body_script.as_mut() {
            script.frame = tick;
        }
        let (sim, queries) = scene.bot_simulation();
        sim.finish_tick(&queries, tick, now).unwrap();
        assert!(
            scene.player_in_spawn_room(body.entity),
            "mode {mode:016X}: re-entering spawn room must re-qualify"
        );
        for _ in 0..6 {
            world.present(&scene, tick).unwrap();
            world
                .queue_custom_mode_presentation(&scene, tick, 0, now)
                .unwrap();
            world.prepare_body_updates(scene.simulation_mut());
            flush(&mut world);
        }
        assert!(
            world.controller_allow_select,
            "mode {mode:016X}: ALLOW_SELECT must return true on re-entry"
        );
        assert!(
            !world.controller_select_locked,
            "mode {mode:016X}: select lock must clear on re-entry"
        );
        assert!(
            body_snap(&world).is_some_and(|snap| snap.has_instance(200)),
            "mode {mode:016X}: spawn-room prompt overlay must remount on re-entry"
        );
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires local 104319 runtime via ORPHEUS_RUNTIME_DIR"]
fn practice_range_target_console_prompt_picker_and_hero_swap_end_to_end() {
    use crate::game_messages::Message;
    use crate::game_parameters::{CLIENT_GAME_MESSAGE, OPEN_TARGET_HERO, PICK_TARGET_HERO};
    use crate::jam_codec::Value as JamValue;

    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let map = catalog
        .game_map(
            crate::game_content::PRACTICE_RANGE_MAP,
            PRACTICE_RANGE_MODE,
            "Practice Range",
            false,
            &[1, 0],
        )
        .unwrap();
    let console = map
        .hero_target_console
        .expect("Practice Range must derive hero_target_console");
    let console_entity = crate::room_primitives::MAP_ENTITY_BIT | console.placeable;

    let map_for_seats = map.clone();
    let mut scene = assets.prepare(map).unwrap();
    scene.simulation_mut().seat_bots(&map_for_seats, 1);
    let hero = scene.heroes().get(SOLDIER).unwrap().clone();
    let initial_target_hero = scene
        .simulation()
        .practice_target_hero()
        .expect("Practice Range target bot hero");
    let chosen_hero = scene
        .heroes()
        .heroes()
        .find(|candidate| candidate.guid != initial_target_hero)
        .expect("alternate hero in catalog")
        .guid;

    let card = PlayerCard::default();
    let viewer = PlayerAppearance {
        entity: OWNER,
        slot: 0,
        team: 0,
        card: &card,
    };
    let mut world = WorldDelivery::new(OWNER);
    world.start(&scene, &viewer, FIRST_TICK).unwrap();
    world.created.insert(OWNER);
    world.created.insert(GAME_MODE_ENTITY);
    world.created.insert(console_entity);
    world
        .created
        .insert(crate::room_primitives::MAP_ENTITY_BIT | 586);
    for bot in scene.simulation().seated_bots() {
        world.created.insert(bot.body);
    }

    let mut tick = FIRST_TICK;
    let mut now = Duration::ZERO;
    for _ in 0..8 {
        world.present(&scene, tick).unwrap();
        world
            .queue_custom_mode_presentation(&scene, tick, 0, now)
            .unwrap();
        world.present_bot_controllers(&scene).unwrap();
        flush(&mut world);
    }
    tick += 1;
    now += Duration::from_millis(16);
    world
        .switch(
            &mut scene,
            &viewer,
            tick,
            RETAIL_QUANTA,
            OWNER | 1,
            (&hero, SkinTheme::default()),
        )
        .unwrap();
    let body = world.active_body_id().unwrap();
    world.created.insert(body.entity);
    let initial_bot = scene
        .simulation()
        .seated_bots()
        .into_iter()
        .find(|bot| bot.hero == initial_target_hero)
        .expect("practice target bot")
        .body;
    world.created.insert(initial_bot);

    // Move player next to target console (placeable 267).
    let near_pos = [
        console.position[0] + 0.8,
        console.position[1],
        console.position[2],
    ];
    let mover = scene
        .player_spawn_mover_at(hero.body, 0, near_pos, 0)
        .unwrap();
    scene.simulation_mut().player_body_mut(body).unwrap().mover = mover;
    tick += 1;
    now += Duration::from_millis(16);
    let (sim, queries) = scene.bot_simulation();
    sim.finish_tick(&queries, tick, now).unwrap();

    for _ in 0..6 {
        world.present(&scene, tick).unwrap();
        world
            .queue_custom_mode_presentation(&scene, tick, 0, now)
            .unwrap();
        world.prepare_body_updates(scene.simulation_mut());
        world.present_bot_controllers(&scene).unwrap();
        flush(&mut world);
    }
    assert!(world.near_practice_console(&scene));
    let (graphs, _) = scene.practice_presentation().unwrap();
    let (_, console_states) = crate::pvp_mode::presentation::target_console_states(graphs).unwrap();
    assert!(
        world.owner_script_fault.is_none(),
        "unexpected owner script fault: {:?}",
        world.owner_script_fault.as_ref().map(|f| &f.error)
    );
    let near_snap = world
        .body_script
        .as_ref()
        .and_then(|s| {
            s.stream
                .latest_snapshot()
                .or_else(|| s.stream.base().map(|(_, b)| b))
        })
        .expect("owner body snapshot near console");
    assert!(
        near_snap.has_instance(201),
        "owner body near console must mount target-console prompt overlay (instance 201)"
    );
    assert!(
        near_snap
            .state_payload(201, console_states.prompt_ux)
            .is_some(),
        "prompt UX state must be active while near console with picker closed"
    );
    assert!(
        near_snap
            .state_payload(201, console_states.suppress_h)
            .is_some(),
        "H-suppress state must be active while near console"
    );
    assert_eq!(
        world.controller_target_console,
        Some((0, initial_target_hero)),
        "controller target console must stay closed (picker_body == 0) until opened"
    );
    assert!(
        world.objective_views.contains_key(&console_entity),
        "console 267 must have an active objective presentation view"
    );

    // Send OpenTargetHero (0x0240000000000832) -> picker opens and controller
    // target_console updates with picker_body == body.entity.
    let make_msg = |entity: u32, guid: u64, params: Vec<u8>| Message {
        id: CLIENT_GAME_MESSAGE,
        fields: BTreeMap::from([
            (
                0x78,
                JamValue::Struct(BTreeMap::from([(0, JamValue::Unsigned(u64::from(entity)))])),
            ),
            (0x80, JamValue::Blob(params)),
            (0xa8, JamValue::Unsigned(guid)),
            (0xb0, JamValue::Signed(1)),
        ]),
    };
    tick += 1;
    now += Duration::from_millis(16);
    world
        .game_message(
            &mut scene,
            &viewer,
            tick,
            now,
            RETAIL_QUANTA,
            &make_msg(console_entity, OPEN_TARGET_HERO, Vec::new()),
        )
        .unwrap();
    for _ in 0..6 {
        world.present(&scene, tick).unwrap();
        world
            .queue_custom_mode_presentation(&scene, tick, 0, now)
            .unwrap();
        world.prepare_body_updates(scene.simulation_mut());
        flush(&mut world);
    }
    assert!(world.practice_target_picker_open);
    assert_eq!(
        world.controller_target_console,
        Some((body.entity, initial_target_hero)),
        "opening picker must sync picker_body onto controller target console"
    );
    let console_view = &world.objective_views[&console_entity].snapshot;
    assert_eq!(
        console_view.entity_variable(25456),
        Some(&crate::script_wire::Value::Entity(body.entity)),
        "console 267 must replicate picker_body != 0 while open"
    );

    // Send PickTargetHero (0x0240000000001213) with confirmed = true and chosen hero GUID.
    let mut pick_params = vec![0u8; 4];
    pick_params.extend_from_slice(&chosen_hero.to_le_bytes());
    pick_params.extend_from_slice(&[1, 1]); // typed bool = true (bool_before_entities)
    pick_params.extend_from_slice(&[0u8; 8]); // entity tail
    tick += 1;
    now += Duration::from_millis(16);
    world
        .game_message(
            &mut scene,
            &viewer,
            tick,
            now,
            RETAIL_QUANTA,
            &make_msg(OWNER, PICK_TARGET_HERO, pick_params),
        )
        .unwrap();
    assert!(!world.practice_target_picker_open);
    assert_eq!(
        scene.simulation().practice_target_hero(),
        Some(chosen_hero),
        "PickTargetHero must switch the target bot to the chosen hero"
    );
    let retired = scene.simulation_mut().take_retired_enemies();
    let created = scene.simulation_mut().take_created();
    assert!(
        retired.contains(&initial_bot),
        "old target bot entity must be retired"
    );
    assert_eq!(created.len(), 1, "new target bot entity must be created");
    let new_bot = created[0].entity;
    assert_ne!(new_bot, initial_bot);
    world.retire_enemy(initial_bot);
    world.create_bot(created[0].clone());
    world.created.insert(new_bot);

    for _ in 0..6 {
        world.present(&scene, tick).unwrap();
        world
            .queue_custom_mode_presentation(&scene, tick, 0, now)
            .unwrap();
        world.prepare_body_updates(scene.simulation_mut());
        world.present_bot_controllers(&scene).unwrap();
        flush(&mut world);
    }
    assert_eq!(
        world.controller_target_console,
        Some((0, chosen_hero)),
        "after picking hero, controller must close picker and update var 940"
    );
    let console_view = &world.objective_views[&console_entity].snapshot;
    assert_eq!(
        console_view.entity_variable(25456),
        Some(&crate::script_wire::Value::Entity(0))
    );
    assert_eq!(
        console_view.entity_variable(940),
        Some(&crate::script_wire::Value::Asset(chosen_hero))
    );
    assert!(
        world
            .bot_controllers
            .values()
            .any(|state| state.possessed == Some(new_bot)),
        "target bot controller must update Component 123 possession to the swapped hero body"
    );
}
