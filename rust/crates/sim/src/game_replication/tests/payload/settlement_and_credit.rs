use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 payload placement and native graph catalog"]
fn prepared_payload_settlement_replicates_the_authored_animation() {
    use crate::script_wire::Value as ScriptValue;

    let case = cart_settlement_contract();
    let state = case["animation"].as_u64().unwrap() as u16;
    let latch = case["latch"].as_u64().unwrap() as u32;
    let remote = case["remote"].as_u64().unwrap() as usize;
    let completed = &case["arrival"];
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let map = catalog
        .game_map(
            orpheus_core::parse_guid(case["map"].as_str().unwrap()).unwrap(),
            MODE_ESCORT,
            "Escort",
            false,
            &[6, 6],
        )
        .unwrap();
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let (active_frame, active_time) = start_payload_settlement_room(&mut scene);
    let round = scene.payload_round().unwrap();
    let cart = MAP_ENTITY_BIT | round.payload_placeable.unwrap();
    let card = PlayerCard::default();
    let join = |scene: &PreparedScene, frame, now, owner, team| {
        let mut world = WorldDelivery::new(owner);
        world
            .start(
                scene,
                &PlayerAppearance {
                    entity: owner,
                    slot: team as i8,
                    team,
                    card: &card,
                },
                frame,
            )
            .unwrap();
        for _ in 0..24 {
            world
                .queue_custom_mode_presentation(scene, frame, team, now)
                .unwrap();
            flush(&mut world);
        }
        world
    };
    let mut observer = join(&scene, active_frame, active_time, OWNER, 1);
    let prior = &observer.objective_views[&cart].snapshot;
    let graph = assets.graphs().graph(prior.instances[&1].graph).unwrap();
    assert_eq!(
        graph.remote_nodes[remote],
        Some(graph.state(usize::from(state)).unwrap().pos)
    );
    assert_eq!(
        prior.instance_variables(1).unwrap()[&latch],
        ScriptValue::Bool(false)
    );
    assert!(prior.state_payload(1, state).is_none());

    // Place the compatibility mover just before the terminal marker. Its
    // existing route integration reports completion to the mounted mode VM.
    let finish = active_time + Duration::from_secs(1);
    let PvpObjectiveRuntime::Escort(round) = scene.simulation_mut().pvp_objective_mut().unwrap()
    else {
        panic!("expected Escort")
    };
    round.stage = round.checkpoints.len() - 1;
    round.mover.distance = round.checkpoints[round.stage].0 - 0.01;
    round.mover.next_route_event = round.mover.track.nodes.len() - 1;
    let position = round.pose().position;
    round.advance(
        finish.as_secs_f64(),
        &[ActorSample {
            entity: 177,
            team: 1,
            position,
            alive: true,
        }],
    );
    assert_eq!(round.phase, MatchPhase::Complete);
    assert_eq!(round.winner, Some(1));
    let frame = active_frame + 1;
    scene
        .simulation_mut()
        .sync_timed_objective(frame, finish)
        .unwrap();

    let assert_animation = |world: &WorldDelivery, offset| {
        let snapshot = &world.objective_views[&cart].snapshot;
        assert_eq!(
            snapshot.instance_variables(1).unwrap()[&latch],
            ScriptValue::Bool(true)
        );
        let animation = snapshot.state_payload(1, state).unwrap();
        assert_eq!(
            animation["counter"],
            ScriptValue::Integer(completed["counter"].as_i64().unwrap())
        );
        assert_eq!(animation["time"], ScriptValue::Integer(offset));
    };
    observer
        .queue_custom_mode_presentation(&scene, frame, 1, finish)
        .unwrap();
    assert_animation(&observer, 0);
    let delta = send(&mut observer, cart);
    observer.acknowledge(outcome(Arc::clone(&delta), false), finish);
    observer
        .queue_custom_mode_presentation(&scene, frame + 1, 1, finish)
        .unwrap();
    let retry = send(&mut observer, cart);
    assert!(Arc::ptr_eq(&delta, &retry));
    observer.acknowledge(outcome(retry, true), finish);

    let late_ms = completed["late_offset_ms"].as_u64().unwrap();
    let late_time = finish + Duration::from_millis(late_ms);
    scene
        .simulation_mut()
        .sync_timed_objective(frame + 2, late_time)
        .unwrap();
    let late = join(&scene, frame + 2, late_time, OWNER + 1, 0);
    assert_animation(&late, i64::try_from(late_ms).unwrap());
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 payload placement and native body graphs"]
fn prepared_payload_completion_delivers_credit_to_tracked_bodies() {
    use crate::{script_player::OwnerBodySpawn, script_wire::Value as ScriptValue};

    let contract = cart_settlement_contract();
    let credit = &contract["completion_credit"];
    let guid =
        |value: &serde_json::Value| orpheus_core::parse_guid(value.as_str().unwrap()).unwrap();
    let graph = guid(&credit["body_graph"]) as u32;
    let points = credit["points_variable"].as_u64().unwrap() as u32;
    let description = credit["description_variable"].as_u64().unwrap() as u32;
    let unlisted_distance = credit["unlisted_distance_metres"].as_f64().unwrap();
    let award = (
        Some(credit["points"].as_f64().unwrap()),
        Some(ScriptValue::Asset(guid(&credit["description"]))),
    );
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let map = catalog
        .game_map(
            guid(&contract["map"]),
            MODE_ESCORT,
            "Escort",
            false,
            &[6, 6],
        )
        .unwrap();
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let (active_frame, active_time) = start_payload_settlement_room(&mut scene);
    let PvpObjectiveRuntime::Escort(round) = scene.simulation_mut().pvp_objective_mut().unwrap()
    else {
        panic!("expected Escort");
    };
    round.stage = round.checkpoints.len() - 1;
    round.mover.distance = round.checkpoints[round.stage].0 - 0.01;
    round.mover.next_route_event = round.mover.track.nodes.len() - 1;
    let [x, y, z] = round.pose().position;
    let hero = assets.heroes().get(SOLDIER).unwrap();
    let finish_frame = active_frame + 1;
    let spawn = |scene: &mut PreparedScene, slot: u8, team, offset, frame| {
        let controller = crate::world::player_entity(usize::from(slot));
        let id = BodyId {
            entity: controller | 1,
            generation: 1,
        };
        let mover = scene
            .player_spawn_mover_at(hero.body, team, [x + offset, y + 1.0, z], 0)
            .unwrap();
        let runtime = scene
            .owner_body_runtime(
                hero,
                OwnerBodySpawn {
                    controller,
                    entity: id.entity,
                    body_filter: crate::match_scene::HERO_BIT | team_bit(team).unwrap(),
                    slot,
                    frame,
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
                id, controller, slot, team, SOLDIER, mover, runtime, frame, None,
            ))
            .unwrap();
        id
    };
    let tracked = spawn(&mut scene, 0, 1, 0.0, finish_frame);
    let unlisted = spawn(&mut scene, 1, 1, unlisted_distance, finish_frame);
    let defender = spawn(&mut scene, 2, 0, unlisted_distance, finish_frame);
    let read = |scene: &PreparedScene, id| {
        let snapshot = scene
            .simulation()
            .player_body(id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap()
            .snapshot()
            .unwrap();
        let vars = &snapshot
            .instances
            .values()
            .find(|instance| instance.graph == graph)
            .expect("mounted player body credit graph")
            .variables;
        let points = match vars.get(&points) {
            Some(ScriptValue::Float(value)) => Some(*value),
            Some(ScriptValue::Integer(value)) => Some(*value as f64),
            _ => None,
        };
        (points, vars.get(&description).cloned())
    };
    let advance_body = |scene: &mut PreparedScene, id, frame| {
        let body = scene.simulation_mut().player_body_mut(id).unwrap();
        body.runtime
            .as_mut()
            .unwrap()
            .advance(
                Command {
                    frame,
                    ..Command::default()
                },
                &body.mover,
                BodyStep::UnposedTimer,
            )
            .unwrap();
    };
    let tracked_before = read(&scene, tracked);
    let unlisted_before = read(&scene, unlisted);
    let defender_before = read(&scene, defender);
    assert_ne!(tracked_before, award);
    assert_ne!(unlisted_before, award);
    assert_ne!(defender_before, award);
    let finish = active_time + Duration::from_secs(1);
    step_payload_settlement_room(&mut scene, finish_frame, finish);
    let round = scene.payload_round().unwrap();
    assert_eq!(round.phase, MatchPhase::Complete);
    assert_eq!(round.winner, Some(1));
    assert_eq!(read(&scene, tracked), tracked_before);
    let late = spawn(&mut scene, 3, 1, 0.0, finish_frame);
    let late_before = read(&scene, late);
    assert_ne!(late_before, award);

    step_payload_settlement_room(
        &mut scene,
        finish_frame + 1,
        finish + Duration::from_millis(16),
    );
    for (id, expected) in [
        (tracked, award),
        (unlisted, unlisted_before),
        (defender, defender_before),
        (late, late_before),
    ] {
        advance_body(&mut scene, id, finish_frame + 1);
        assert_eq!(read(&scene, id), expected, "body {id:?}");
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 payload placement and native body graphs"]
fn prepared_payload_advance_notifies_only_eligible_attacker_bodies() {
    use crate::{script_player::OwnerBodySpawn, script_wire::Value as ScriptValue};

    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/payload-body-advance-v1.json"
    ))
    .unwrap();
    let guid =
        |value: &serde_json::Value| orpheus_core::parse_guid(value.as_str().unwrap()).unwrap();
    let sender = &contract["sender"];
    let receiver = &contract["receiver"];
    let wait = receiver["wait_state"].as_u64().unwrap() as u16;
    let eligible = sender["eligible_attackers_variable"].as_u64().unwrap() as u32;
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
    let (active_frame, active_time) = start_payload_settlement_room(&mut scene);
    let hero = assets.heroes().get(SOLDIER).unwrap();
    let near = cart_visible_feet(&assets, &scene, 2.0);
    let far = [
        near[0] + contract["out_of_range_metres"].as_f64().unwrap(),
        near[1],
        near[2],
    ];
    let spawn = |scene: &mut PreparedScene, frame, slot: u8, team, feet| {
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
                    frame,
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
                id, controller, slot, team, SOLDIER, mover, runtime, frame, None,
            ))
            .unwrap();
        id
    };
    let step = |scene: &mut PreparedScene, elapsed_frames: u32| {
        step_payload_settlement_room(
            scene,
            active_frame + elapsed_frames,
            active_time + Duration::from_millis(u64::from(elapsed_frames) * 16),
        );
    };
    let advance_body = |scene: &mut PreparedScene, id, frame| {
        let body = scene.simulation_mut().player_body_mut(id).unwrap();
        body.runtime
            .as_mut()
            .unwrap()
            .advance(
                Command {
                    frame,
                    ..Command::default()
                },
                &body.mover,
                BodyStep::UnposedTimer,
            )
            .unwrap();
    };
    let wait_start = |scene: &PreparedScene, id| {
        let snapshot = scene
            .simulation()
            .player_body(id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap()
            .snapshot()
            .unwrap();
        let (_, listener) = snapshot
            .instances
            .iter()
            .find(|(_, instance)| instance.graph == guid(&receiver["graph"]) as u32)
            .expect("mounted mode body listener");
        assert!(listener.is_server_only());
        listener.states.get(&wait).map(|state| state.start_ms)
    };
    let qualified = spawn(&mut scene, active_frame + 1, 0, 1, near);
    let distant = spawn(&mut scene, active_frame + 1, 1, 1, far);
    let defender = spawn(&mut scene, active_frame + 1, 2, 0, far);
    step(&mut scene, 1);
    let cart = scene.simulation().cart_script_snapshot().unwrap();
    let root = &cart.instances[&1];
    assert_eq!(root.graph, guid(&sender["graph"]) as u32);
    assert!(root.states[&(sender["rail_state"].as_u64().unwrap() as u16)].active);
    assert_eq!(
        root.variables.get(&eligible),
        Some(&ScriptValue::Array(vec![ScriptValue::Entity(
            qualified.entity
        )]))
    );
    assert!(cart.diagnostics.is_empty(), "{:?}", cart.diagnostics);
    assert_eq!(wait_start(&scene, qualified), None);

    for body in [qualified, distant, defender] {
        advance_body(&mut scene, body, active_frame + 2);
    }
    let first_wait = wait_start(&scene, qualified).expect("advance received on the next VM frame");
    assert_eq!(first_wait, u64::from(active_frame + 2) * 16);
    assert_eq!(wait_start(&scene, distant), None);
    assert_eq!(wait_start(&scene, defender), None);

    let new_feet = cart_visible_feet(&assets, &scene, 1.0);
    let late = spawn(&mut scene, active_frame + 2, 3, 1, new_feet);
    step(&mut scene, 2);
    let cart = scene.simulation().cart_script_snapshot().unwrap();
    assert!(matches!(
        cart.instances[&1].variables.get(&eligible),
        Some(ScriptValue::Array(recipients)) if recipients.contains(&ScriptValue::Entity(late.entity))
    ));
    for body in [qualified, late] {
        advance_body(&mut scene, body, active_frame + 3);
    }
    assert_eq!(wait_start(&scene, qualified), Some(first_wait));
    assert_eq!(wait_start(&scene, late), None);
}
