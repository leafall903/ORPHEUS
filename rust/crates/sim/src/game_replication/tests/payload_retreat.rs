use super::{
    payload::{cart_visible_feet, flush, send},
    *,
};
use crate::{
    game_content::MapCatalog, pvp_mode::START_IMMEDIATELY, room_primitives::MAP_ENTITY_BIT,
    script_wire::Value as ScriptValue,
};

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 Escort rail, placement scripts and player bodies"]
fn prepared_payload_retreat_notifies_both_teams_at_the_authored_deadline() {
    use crate::{game_instance::RETAIL_QUANTA, script_player::OwnerBodySpawn};

    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/payload-body-retreat-v1.json"
    ))
    .unwrap();
    let sender = &contract["sender"];
    let receiver = &contract["receiver"];
    let guid =
        |value: &serde_json::Value| orpheus_core::parse_guid(value.as_str().unwrap()).unwrap();
    let wait = receiver["wait_state"].as_u64().unwrap() as u16;
    let delay = sender["wait_ms"].as_u64().unwrap();
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let map = MapCatalog::load(runtime.join("data/game_maps_174.json"))
        .unwrap()
        .game_map(
            guid(&contract["map"]),
            guid(&contract["mode"]),
            "Escort",
            false,
            &[6, 6],
        )
        .unwrap();
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let hero = assets.heroes().get(SOLDIER).unwrap();
    let near = cart_visible_feet(&assets, &scene, 2.0);
    let far = [near[0] + 60.0, near[1], near[2]];
    let mut bodies = Vec::new();
    for (slot, team, feet) in [(0, 1, near), (1, 0, far)] {
        let controller = crate::world::player_entity(usize::from(slot));
        let id = BodyId {
            entity: controller | 1,
            generation: 1,
        };
        let mover = scene
            .player_spawn_mover_at(hero.body, team, feet, 0)
            .unwrap();
        let runtime = scene
            .owner_body_runtime(
                hero,
                OwnerBodySpawn {
                    controller,
                    entity: id.entity,
                    body_filter: crate::match_scene::HERO_BIT | team_bit(team).unwrap(),
                    slot,
                    frame: FIRST_TICK,
                    pose: mover.pose(),
                    eye_position: None,
                    quanta: RETAIL_QUANTA,
                    skin: 0,
                },
            )
            .unwrap();
        assert!(runtime.is_some());
        scene
            .simulation_mut()
            .spawn_player_body(PlayerBodyState::new(
                id, controller, slot, team, SOLDIER, mover, runtime, FIRST_TICK, None,
            ))
            .unwrap();
        bodies.push(id);
    }

    let mut tick = FIRST_TICK;
    let mut step = |scene: &mut PreparedScene, ms| {
        tick += 1;
        let now = Duration::from_millis(ms);
        for &id in &bodies {
            let body = scene.simulation_mut().player_body_mut(id).unwrap();
            body.runtime
                .as_mut()
                .unwrap()
                .advance(
                    Command {
                        frame: tick,
                        ..Command::default()
                    },
                    &body.mover,
                    BodyStep::UnposedTimer,
                )
                .unwrap();
        }
        scene.advance_custom_mode(now, [1, 1]).unwrap();
        let (room, queries) = scene.bot_simulation();
        room.finish_tick(&queries, tick, now).unwrap();
        tick
    };
    let move_attacker = |scene: &mut PreparedScene, feet| {
        scene
            .simulation_mut()
            .player_body_mut(bodies[0])
            .unwrap()
            .mover = mover_at(feet);
    };
    let receiver_start = |scene: &PreparedScene, id| {
        let vm = scene
            .simulation()
            .player_body(id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap()
            .snapshot()
            .unwrap();
        let instance = vm
            .instances
            .values()
            .find(|instance| {
                instance.graph == guid(&receiver["graph"]) as u32 && instance.is_server_only()
            })
            .unwrap();
        instance.states.get(&wait).map(|state| state.start_ms)
    };
    let cart_deadline = |scene: &PreparedScene| {
        let vm = scene.simulation().cart_script_snapshot().unwrap();
        assert!(vm.diagnostics.is_empty(), "{:?}", vm.diagnostics);
        let cart = &vm.instances[&1];
        assert_eq!(cart.graph, guid(&sender["graph"]) as u32);
        let retreat = sender["retreat_state"].as_u64().unwrap() as u16;
        if cart.states.get(&retreat).is_none_or(|state| !state.active) {
            return None;
        }
        vm.pending_timers
            .get(&1)?
            .iter()
            .find(|timer| u64::from(timer.raw_state) == sender["wait_state"].as_u64().unwrap())
            .map(|timer| timer.due_ms)
    };
    let assert_receivers = |scene: &PreparedScene, expected| {
        for &id in &bodies {
            assert_eq!(receiver_start(scene, id), expected);
        }
    };
    for ms in [0, 30_000, 75_000, 77_000] {
        step(&mut scene, ms);
    }
    assert!(scene.payload_round().unwrap().mover.distance > 2.0);

    let departure = 77_100;
    let unattended_ms = 10_000;
    move_attacker(&mut scene, far);
    step(&mut scene, departure);
    let retreat = departure + unattended_ms;
    step(&mut scene, retreat);
    assert_eq!(cart_deadline(&scene), Some(retreat + delay));
    let position = cart_visible_feet(&assets, &scene, 2.0);
    move_attacker(&mut scene, position);
    step(&mut scene, retreat + delay - 1);
    assert_eq!(cart_deadline(&scene), None);
    step(&mut scene, retreat + delay);
    assert_receivers(&scene, None);

    let departure = retreat + delay + 16;
    move_attacker(&mut scene, far);
    step(&mut scene, departure);
    let retreat = departure + unattended_ms;
    step(&mut scene, retreat);
    let deadline = retreat + delay;
    assert_eq!(cart_deadline(&scene), Some(deadline));
    step(&mut scene, deadline - 1);
    assert_receivers(&scene, None);
    step(&mut scene, deadline);
    assert_receivers(&scene, None);
    let delivered = step(&mut scene, deadline + 16);
    let receiver_frame = Some(u64::from(delivered) * 16);
    assert_receivers(&scene, receiver_frame);
    step(&mut scene, deadline + 32);
    assert_receivers(&scene, receiver_frame);
}

#[test]
#[ignore = "tier:t3a-runtime: requires 104319 Escort rail and placement scripts"]
fn prepared_payload_integrates_authored_unattended_rail() {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/payload-unattended-rail-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let guid =
        |value: &serde_json::Value| orpheus_core::parse_guid(value.as_str().unwrap()).unwrap();
    let runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let mut map = MapCatalog::load(runtime.join("data/game_maps_174.json"))
        .unwrap()
        .game_map(
            guid(&input["map"]),
            guid(&input["mode"]),
            "Escort",
            false,
            &[6, 6],
        )
        .unwrap();
    map.payload_route.as_mut().unwrap().speed_scale = input["ruleset_speed"].as_f64().unwrap();
    let payload = map
        .objectives
        .iter_mut()
        .find(|row| row.kind == "payload")
        .unwrap();
    payload.speed_multiplier = input["placement_push_speed"].as_f64();
    payload
        .script_bindings
        .iter_mut()
        .find(|binding| u64::from(binding.graph) == input["cart_graph"].as_u64().unwrap())
        .unwrap()
        .variables
        .insert(
            input["placement_speed_variable"].as_u64().unwrap() as u32,
            input["placement_push_speed"].clone(),
        );
    let waits = [
        expected["default_ms"].as_u64().unwrap(),
        input["override_ms"].as_u64().unwrap(),
    ];
    let wait_state = expected["wait_state"].as_u64().unwrap() as u16;
    let hold = expected["hold_state"].as_u64().unwrap() as u16;
    let retreat = expected["retreat_state"].as_u64().unwrap() as u16;
    let speed = expected["retreat_metres_per_second"].as_f64().unwrap();
    let after_expiry = input["elapsed_after_expiry_ms"].as_u64().unwrap();
    let card = PlayerCard::default();
    let viewer = |entity, team| PlayerAppearance {
        entity,
        slot: team,
        team: team as u8,
        card: &card,
    };

    for (use_override, delay) in [false, true].into_iter().zip(waits) {
        let mut map = map.clone();
        if use_override {
            let binding = map
                .objectives
                .iter_mut()
                .find(|row| row.kind == "payload")
                .unwrap()
                .script_bindings
                .iter_mut()
                .find(|binding| u64::from(binding.graph) == input["cart_graph"].as_u64().unwrap())
                .unwrap();
            binding.variables.insert(
                input["delay_variable"].as_u64().unwrap() as u32,
                serde_json::json!(Duration::from_millis(delay).as_secs_f64()),
            );
        }
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let round = scene.payload_round().unwrap();
        let cart = MAP_ENTITY_BIT | round.payload_placeable.unwrap();
        let [x, y, z] = round.pose().position;
        let far = [x + 60.0, y, z];
        let attacker = avatar(2, 1);
        let defender = avatar(3, 1);
        for (body, owner, team, feet) in [
            (attacker, OWNER, 1, [x, y + 1.0, z]),
            (defender, OWNER + 1, 0, far),
        ] {
            scene
                .simulation_mut()
                .spawn_player_body(fixture_player_state(
                    body, owner, team, team, feet, 200.0, false,
                ))
                .unwrap();
        }
        let mut tick = FIRST_TICK;
        let mut step = |scene: &mut PreparedScene, ms| {
            tick += 1;
            let now = Duration::from_millis(ms);
            scene.advance_custom_mode(now, [1, 1]).unwrap();
            let (room, queries) = scene.bot_simulation();
            room.finish_tick(&queries, tick, now).unwrap();
            (tick, now)
        };
        let move_body = |scene: &mut PreparedScene, body, feet| {
            scene.simulation_mut().player_body_mut(body).unwrap().mover = mover_at(feet);
        };
        let check = |scene: &PreparedScene, held, reversing, due| {
            let vm = scene.simulation().cart_script_snapshot().unwrap();
            assert!(vm.diagnostics.is_empty(), "{:?}", vm.diagnostics);
            let active = |raw| vm.instances[&1].states.get(&raw).is_some_and(|s| s.active);
            assert_eq!(active(hold), held, "at {} ms", vm.now_ms);
            assert_eq!(active(retreat), reversing, "at {} ms", vm.now_ms);
            assert_eq!(
                vm.pending_timers
                    .get(&1)
                    .and_then(|timers| timers.iter().find(|timer| timer.raw_state == wait_state))
                    .map(|timer| timer.due_ms),
                due
            );
            scene.payload_round().unwrap().mover.distance
        };
        for ms in [0, 30_000, 75_000, 77_000] {
            step(&mut scene, ms);
        }
        let pushed = check(&scene, false, false, None);
        assert!(pushed > 2.0);
        let [x, y, z] = scene.payload_round().unwrap().pose().position;
        let near = [x, y + 1.0, z];
        move_body(&mut scene, defender, near);
        move_body(&mut scene, attacker, far);
        let departure = 77_100;
        step(&mut scene, departure);
        assert_eq!(check(&scene, true, false, Some(departure + delay)), pushed);
        assert_eq!(
            scene.payload_round().unwrap().mover.blockers,
            [defender.entity]
        );

        move_body(&mut scene, attacker, near);
        step(&mut scene, departure + delay - 1);
        assert_eq!(check(&scene, false, false, None), pushed);
        move_body(&mut scene, attacker, far);
        let held = step(&mut scene, departure + delay);
        let expires = departure + 2 * delay;
        assert_eq!(check(&scene, true, false, Some(expires)), pushed);

        let enqueue = |world: &mut WorldDelivery, scene: &PreparedScene, team, (frame, now)| {
            world
                .queue_custom_mode_presentation(scene, frame, team, now)
                .unwrap();
        };
        let join = |scene: &PreparedScene, player: PlayerAppearance<'_>, stamp: (u32, Duration)| {
            let mut world = WorldDelivery::new(player.entity);
            world.start(scene, &player, stamp.0).unwrap();
            for _ in 0..24 {
                enqueue(&mut world, scene, player.team, stamp);
                flush(&mut world);
            }
            assert_ne!(world.objective_views[&cart].stream.delivered(), 0);
            world
        };
        let mut observer = join(&scene, viewer(OWNER, 1), held);
        step(&mut scene, expires - 1);
        assert_eq!(check(&scene, true, false, Some(expires)), pushed);
        if use_override {
            step(&mut scene, expires);
            assert_eq!(check(&scene, false, true, None), pushed);
        }
        let at = step(&mut scene, expires + after_expiry);
        let retreated = check(&scene, false, true, None);
        assert!(
            (pushed - retreated - Duration::from_millis(after_expiry).as_secs_f64() * speed).abs()
                < 1e-6
        );
        enqueue(&mut observer, &scene, 1, at);
        let delta = send(&mut observer, cart);
        observer.acknowledge(outcome(Arc::clone(&delta), false), at.1);
        let retry = send(&mut observer, cart);
        assert!(Arc::ptr_eq(&delta, &retry));
        observer.acknowledge(outcome(retry, true), at.1);
        let late = join(&scene, viewer(OWNER + 1, 0), at);
        for world in [&observer, &late] {
            assert_eq!(
                world.objective_views[&cart].snapshot.entity_variables()[&479],
                ScriptValue::Float(retreated)
            );
        }

        if use_override {
            move_body(&mut scene, attacker, near);
            step(&mut scene, expires + after_expiry + 16);
            assert_eq!(check(&scene, false, false, None), retreated);
        } else {
            let floor_at = expires + after_expiry + 20_000;
            step(&mut scene, floor_at);
            assert_eq!(check(&scene, false, true, None), 0.0);
            step(&mut scene, floor_at + 16);
            let round = scene.payload_round().unwrap();
            assert_eq!(round.mover.distance, 0.0);
            assert_eq!(round.mover.direction, 0);
        }
    }
}
