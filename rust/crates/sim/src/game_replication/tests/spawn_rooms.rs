use super::{
    payload::{flush, send},
    *,
};
use crate::{
    game_content::{MapCatalog, PRACTICE_RANGE_MODE},
    pvp_mode::{MODE_CONTROL, START_IMMEDIATELY},
    vitals::Death,
};

macro_rules! prepared_room {
    ($name:ident, $map:expr, $mode:expr, $team:expr) => {
        #[test]
        #[ignore = "requires the generated 104319 spawn room placement bindings"]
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
    let runtime = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let assets = SceneAssets::load(&runtime).unwrap();
    let catalog = MapCatalog::load(runtime.join("data/game_maps_174.json")).unwrap();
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
