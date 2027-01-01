use super::*;
use crate::{
    game_content::{PRACTICE_RANGE_MAP, PRACTICE_RANGE_MODE},
    pvp_mode::{MODE_HYBRID, START_IMMEDIATELY},
    room_primitives::MAP_ENTITY_BIT,
    script_init::StateKind,
    vitals::Death,
};

fn pickup_snapshot(scene: &PreparedScene, entity: u32) -> &Snapshot {
    let snapshot = scene
        .simulation()
        .placed_pickup_snapshots()
        .find(|snapshot| snapshot.entity == entity)
        .unwrap();
    assert!(
        snapshot.initialization_complete(),
        "{:?}",
        snapshot.diagnostics
    );
    snapshot
}

fn assert_action(scene: &PreparedScene, entity: u32, expected_remote: i32) {
    let snapshot = pickup_snapshot(scene, entity);
    let action = &snapshot.frame_actions.back().unwrap().callout;
    let (graphs, _) = scene.practice_presentation().unwrap();
    let graph = graphs
        .graph(snapshot.instances[&action.instance].graph)
        .unwrap();
    assert_eq!(graph.node(action.position).unwrap().remote, expected_remote);
}

fn step(scene: &mut PreparedScene, tick: u32, ms: u64) {
    let (room, queries) = scene.bot_simulation();
    room.finish_tick(&queries, tick, Duration::from_millis(ms))
        .unwrap();
}

#[test]
#[ignore = "tier:t3a-runtime: requires a derived 104319 runtime with health-pack placement bindings"]
fn prepared_rooms_pick_up_the_authored_placement() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/health-pack-pickup-v1.json"
    ))
    .unwrap();
    let number = |name| contract["expected"][name].as_u64().unwrap();
    let step_ms = contract["input"]["step_ms"].as_u64().unwrap();
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    for (map, mode, wanted, count, entry, hacked) in [
        (
            PRACTICE_RANGE_MAP,
            PRACTICE_RANGE_MODE,
            188,
            4,
            0x0217,
            false,
        ),
        (
            PRACTICE_RANGE_MAP,
            PRACTICE_RANGE_MODE,
            185,
            4,
            0x0216,
            false,
        ),
        (
            PRACTICE_RANGE_MAP,
            PRACTICE_RANGE_MODE,
            188,
            4,
            0x0217,
            true,
        ),
        (0x0800_0000_0000_00D4, MODE_HYBRID, 450, 15, 0x0217, false),
    ] {
        let placements = catalog.health_pack_placements(map).unwrap();
        assert_eq!(placements.len(), count);
        let pack = placements
            .iter()
            .find(|pack| pack.spec.placeable == Some(wanted))
            .unwrap();
        assert_eq!(pack.scripts[0].graph, entry);
        let entity = MAP_ENTITY_BIT | wanted;
        let (mut scene, team) = if mode == PRACTICE_RANGE_MODE {
            // Exercise the same minimal map descriptor used by the direct lobby route.
            (assets.prepare(GameMap::practice_range()).unwrap(), 0)
        } else {
            let descriptor = catalog
                .game_map(map, mode, "Health pack", false, &[6, 6])
                .unwrap();
            (
                assets
                    .prepare_custom(descriptor, 0, START_IMMEDIATELY)
                    .unwrap(),
                1,
            )
        };
        assert_eq!(scene.simulation().placed_pickup_snapshots().count(), count);
        assert!(placements.iter().all(|pack| {
            scene
                .map()
                .placeables
                .contains(&pack.spec.placeable.unwrap())
        }));
        let hero_id = if pack.spec.mega {
            0x02E0_0000_0000_0007
        } else {
            SOLDIER
        };
        let hero = scene.heroes().get(hero_id).unwrap().clone();
        let card = PlayerCard::default();
        let viewer = PlayerAppearance {
            entity: OWNER,
            slot: 0,
            team,
            card: &card,
        };
        let mut delivery = WorldDelivery::new(OWNER);
        delivery.start(&scene, &viewer, FIRST_TICK).unwrap();
        delivery
            .queue_custom_mode_presentation(&scene, FIRST_TICK, team, Duration::ZERO)
            .unwrap();
        assert!(!delivery.objective_views.contains_key(&entity));
        super::payload::flush(&mut delivery);
        delivery
            .queue_custom_mode_presentation(&scene, FIRST_TICK, team, Duration::ZERO)
            .unwrap();
        assert_eq!(delivery.objective_views[&entity].stream.latest_data(), 1);
        super::payload::flush(&mut delivery);

        let tick = FIRST_TICK + 1;
        delivery
            .switch(
                &mut scene,
                &viewer,
                tick,
                RETAIL_QUANTA,
                OWNER | 1,
                (&hero, SkinTheme::default()),
            )
            .unwrap();
        let body = delivery.active_body_id().unwrap();
        let place = |scene: &mut PreparedScene, dy| {
            let [x, y, z] = pack.spec.position;
            let mover = scene
                .player_spawn_mover_at(hero.body, team, [x, y + dy, z], 0)
                .unwrap();
            scene.simulation_mut().player_body_mut(body).unwrap().mover = mover;
        };
        place(&mut scene, 0.0);
        let health = |scene: &PreparedScene| {
            scene
                .simulation()
                .player_body(body)
                .unwrap()
                .vitals()
                .unwrap()
                .total()
        };
        let full = health(&scene);
        step(&mut scene, tick + 1, step_ms);
        assert_eq!(health(&scene), full);
        assert!(pickup_snapshot(&scene, entity).frame_actions.is_empty());

        let damage = if pack.spec.mega {
            "large_pack_damage"
        } else {
            "small_pack_damage"
        };
        scene
            .simulation_mut()
            .damage_player_body_by_wire(
                body,
                contract["input"][damage].as_f64().unwrap(),
                Death {
                    time: 0.0,
                    frame: tick,
                    killer: 0,
                },
                None,
            )
            .unwrap();
        let wounded = health(&scene);
        let heal = number(if pack.spec.mega {
            "large_heal"
        } else {
            "small_heal"
        }) as f64;
        assert!(full - wounded >= heal);
        let mut pickup_ms = 2 * step_ms;
        if hacked {
            let hack_ticks = (45.0 / crate::game_clock::TICK_PERIOD.as_secs_f64()).ceil() as u32;
            assert!(!scene.simulation_mut().hack_health_pack(
                [50000.0; 3],
                [0.0, 0.0, 1.0],
                15.0,
                hack_ticks,
                body.entity,
                team,
                tick
            ));
            // Pack behind caster must NOT be hacked.
            let behind_pos = [
                pack.spec.position[0],
                pack.spec.position[1],
                pack.spec.position[2] - 2.0,
            ];
            assert!(!scene.simulation_mut().hack_health_pack(
                behind_pos,
                [0.0, 0.0, -1.0],
                15.0,
                hack_ticks,
                body.entity,
                team,
                tick
            ));
            assert!(scene.simulation_mut().hack_health_pack(
                pack.spec.position,
                [0.0, 0.0, 1.0],
                15.0,
                hack_ticks,
                body.entity,
                1 - team,
                tick
            ));
            step(&mut scene, tick + 2, pickup_ms);
            assert_eq!(health(&scene), wounded);
            assert!(scene.simulation_mut().hack_health_pack(
                pack.spec.position,
                [0.0, 0.0, 1.0],
                15.0,
                hack_ticks,
                body.entity,
                team,
                tick + 2
            ));
            pickup_ms += step_ms;
        }
        let pickup_tick = tick + (pickup_ms / step_ms) as u32;
        step(&mut scene, pickup_tick, pickup_ms);
        assert_eq!(health(&scene), wounded + heal, "{map:016X} / {mode:016X}");
        assert_action(&scene, entity, number("pickup_remote_action") as i32);
        for snapshot in scene.simulation().placed_pickup_snapshots() {
            let cooling = snapshot.instances.values().any(|instance| {
                instance
                    .states
                    .values()
                    .any(|state| state.active && state.kind == StateKind::ChaseVar)
            });
            assert_eq!(cooling, snapshot.entity == entity);
        }

        let when = Duration::from_millis(pickup_ms);
        delivery
            .queue_custom_mode_presentation(&scene, pickup_tick, team, when)
            .unwrap();
        let initial_delta = super::payload::send(&mut delivery, entity);
        delivery.acknowledge(outcome(Arc::clone(&initial_delta), false), when);
        let retry = super::payload::send(&mut delivery, entity);
        assert!(Arc::ptr_eq(&initial_delta, &retry));
        delivery.acknowledge(outcome(retry, true), when);
        let sent = delivery.objective_views[&entity].stream.delivered();
        assert!(sent > 1);

        let late_viewer = PlayerAppearance {
            entity: OWNER + 0x10000,
            slot: 1,
            team,
            card: &card,
        };
        let mut late = WorldDelivery::new(late_viewer.entity);
        late.start(&scene, &late_viewer, pickup_tick).unwrap();
        super::payload::flush(&mut late);
        late.queue_custom_mode_presentation(&scene, pickup_tick, team, when)
            .unwrap();
        assert_eq!(late.objective_views[&entity].stream.latest_data(), 1);
        super::payload::flush(&mut late);
        late.queue_custom_mode_presentation(&scene, pickup_tick, team, when)
            .unwrap();
        assert_eq!(late.objective_views[&entity].stream.latest_data(), 1);

        let cooldown_ms = number(if hacked {
            "hacked_small_cooldown_ms"
        } else if pack.spec.mega {
            "large_cooldown_ms"
        } else {
            "small_cooldown_ms"
        });
        let still_cooling = pickup_ms + cooldown_ms - 4 * step_ms;
        step(
            &mut scene,
            tick + (still_cooling / step_ms) as u32,
            still_cooling,
        );
        assert_eq!(health(&scene), wounded + heal);
        assert_action(&scene, entity, number("pickup_remote_action") as i32);
        place(&mut scene, 5.0);
        let recovered = pickup_ms + cooldown_ms + 4 * step_ms;
        step(&mut scene, tick + (recovered / step_ms) as u32, recovered);
        assert_action(&scene, entity, number("available_remote_action") as i32);
        place(&mut scene, 0.0);
        step(
            &mut scene,
            tick + (recovered / step_ms) as u32 + 1,
            recovered + step_ms,
        );
        assert_eq!(health(&scene), (wounded + 2.0 * heal).min(full));
        assert_action(&scene, entity, number("pickup_remote_action") as i32);
    }
}
