use super::*;
use crate::{
    game_content::MapCatalog,
    game_instance::RETAIL_QUANTA,
    pvp_mode::{MODE_ESCORT, PvpObjectiveRuntime, START_IMMEDIATELY},
    room_primitives::{ActorSample, MAP_ENTITY_BIT},
};

pub(super) fn send(world: &mut WorldDelivery, entity: u32) -> Arc<Record> {
    let ready = world
        .ready()
        .into_iter()
        .find(|ready| ready.record.update.entity == entity && ready.record.update.chunk.is_some())
        .expect("objective chunk ready");
    let record = ready.tracked();
    world.sent(&[ready.index]);
    record
}

pub(super) fn flush(world: &mut WorldDelivery) {
    let ready = world.ready();
    let records: Vec<_> = ready.iter().map(|record| record.tracked()).collect();
    let indices: Vec<_> = ready.iter().map(|record| record.index).collect();
    world.sent(&indices);
    for record in records {
        world.acknowledge(outcome(record, true), Duration::ZERO);
    }
}

pub(super) fn assert_timed_objective_hud(world: &WorldDelivery, cart: Option<u32>) {
    let mode = world.payload_mode_view.as_ref().unwrap();
    let states = mode.instance_states(1).unwrap();
    assert!(states.contains(&95) && states.contains(&160));
    assert_eq!(
        mode.instance_variables(1).unwrap()[&0x4f21],
        cart.map_or(
            crate::script_wire::Value::Float(0.0),
            crate::script_wire::Value::Entity
        )
    );
}

pub(super) fn timed_objective_contract() -> serde_json::Value {
    serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/timed-objective-registration-v1.json"
    ))
    .unwrap()
}

pub(super) fn cart_unlock_contract() -> serde_json::Value {
    serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/payload-cart-unlock-v1.json"
    ))
    .unwrap()
}

fn cart_settlement_contract() -> serde_json::Value {
    serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/payload-cart-settlement-v1.json"
    ))
    .unwrap()
}

pub(super) fn assert_timed_live_score(world: &WorldDelivery, expected: &str) {
    use crate::script_wire::Value as ScriptValue;

    let fixture = timed_objective_contract();
    let contract = &fixture["live_score"];
    let id = contract["variable"].as_u64().unwrap() as u32;
    let state = contract["stack"].as_u64().unwrap() as u16;
    let scores: Vec<i64> = serde_json::from_value(contract[expected].clone()).unwrap();
    let score = ScriptValue::Array(scores.into_iter().map(ScriptValue::Integer).collect());
    let mode = world.payload_mode_view.as_ref().unwrap();
    assert_eq!(mode.entity_variables()[&id], score);
    assert_eq!(mode.instance_variables(1).unwrap()[&id], score);
    let payload = mode.state_payload(1, state).expect("live score stack");
    assert_eq!(payload.get("top"), Some(&ScriptValue::Bool(true)));
    assert_eq!(payload.get("under"), Some(&ScriptValue::Bool(false)));
}

pub(super) fn assert_cart_progress(world: &WorldDelivery, cart: u32, expected: f64) {
    use crate::script_wire::Value as ScriptValue;

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/payload-cart-progress-v1.json"
    ))
    .unwrap();
    let fields = &fixture["expected"];
    let shared = fields["shared_progress"].as_u64().unwrap() as u32;
    let input = fields["instance_rail_sample"].as_u64().unwrap() as u32;
    let stack = fields["stack_state"].as_u64().unwrap() as u16;
    let snapshot = &world.objective_views[&cart].snapshot;
    assert_eq!(
        snapshot.entity_variables()[&shared],
        ScriptValue::Float(expected)
    );
    assert_eq!(
        snapshot.instance_variables(1).unwrap()[&input],
        ScriptValue::Float(expected)
    );
    assert!(snapshot.instance_states(1).unwrap().contains(&stack));
}

pub(super) fn assert_cart_activation(world: &WorldDelivery, cart: u32, active: bool) {
    let snapshot = &world.objective_views[&cart].snapshot;
    assert_eq!(
        snapshot.entity_variables()[&699],
        crate::script_wire::Value::Bool(active)
    );
    assert_eq!(snapshot.state_payload(1, 34).is_some(), active);
}

pub(super) fn assert_cart_forward_motion(
    world: &WorldDelivery,
    cart: u32,
    contract: &serde_json::Value,
    counter: Option<i64>,
) {
    use crate::script_wire::Value as ScriptValue;

    let snapshot = &world.objective_views[&cart].snapshot;
    let slot = |key: &str| contract[key].as_u64().unwrap() as u16;
    let direction = snapshot.state_payload(1, slot("direction_stack"));
    let animation = snapshot.state_payload(1, slot("animation"));
    let mapping = snapshot.state_payload(1, slot("mapping"));
    assert_eq!(direction.is_some(), counter.is_some());
    assert_eq!(animation.is_some(), counter.is_some());
    assert_eq!(mapping.is_some(), counter.is_some());
    if let Some(counter) = counter {
        assert_eq!(
            direction.unwrap().get("top"),
            Some(&ScriptValue::Bool(true))
        );
        assert_eq!(
            animation.unwrap().get("counter"),
            Some(&ScriptValue::Integer(counter))
        );
        assert!(mapping.unwrap().is_empty());
        let variable = contract["shared_direction"].as_u64().unwrap() as u32;
        assert_eq!(
            crate::script_expr::to_int(&snapshot.entity_variables()[&variable], -1),
            1,
        );
    }
}

pub(super) fn assert_payload_hud_progress(world: &WorldDelivery, expected: f64) {
    use crate::script_wire::Value as ScriptValue;

    let mode = world.payload_mode_view.as_ref().unwrap();
    let stack = mode
        .state_payload(1, 112)
        .expect("payload HUD progress stack");
    assert_eq!(stack.get("top"), Some(&ScriptValue::Bool(true)));
    assert_eq!(stack.get("under"), Some(&ScriptValue::Bool(false)));
    assert_eq!(
        mode.entity_variables()[&0x349c],
        ScriptValue::Float(expected)
    );
    assert!(!mode.instance_variables(1).unwrap().contains_key(&0x349c));
}

pub(super) fn assert_timed_hud_goal(world: &WorldDelivery, active_or_finished: bool) {
    use crate::script_wire::Value as ScriptValue;

    let mode = world.payload_mode_view.as_ref().unwrap();
    let expected = active_or_finished.then(|| {
        let goal = timed_objective_contract()["prepared_room"]["standard_hud_goal"]
            .as_f64()
            .unwrap();
        ScriptValue::Float(goal)
    });
    assert_eq!(
        mode.instance_variables(1).unwrap().get(&0x34f3),
        expected.as_ref()
    );
    assert!(!mode.entity_variables().contains_key(&0x34f3));
}

pub(super) fn assert_cart_refreshes(scene: &PreparedScene, expected: u64) {
    let actions = &scene.simulation().timed_objectives().unwrap().frame_actions;
    assert_eq!(actions.len() as u64, expected);
}

#[test]
#[ignore = "requires a freshly derived 104319 runtime with tracker sight masks"]
fn prepared_escort_and_hybrid_rooms_load_cart_sight_masks() {
    let dir = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = SceneAssets::load(&dir).unwrap();
    for (map, mode, name) in [
        (0x0800_0000_0000_02c3, MODE_ESCORT, "Escort"),
        (
            0x0800_0000_0000_00d4,
            crate::pvp_mode::MODE_HYBRID,
            "Hybrid",
        ),
    ] {
        let map = catalog.game_map(map, mode, name, false, &[6, 6]).unwrap();
        let scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let graphs = scene.objective_presentation().unwrap().0;
        let cart = graphs.graph(0x1225).unwrap();
        for state in [0, 2, 82, 83] {
            let profile = cart
                .state(state)
                .and_then(crate::script_graph::Node::radius_sight_profile)
                .expect("authored server tracker sight profile");
            assert_eq!(profile, 0x0690_0000_0000_0105);
            assert_eq!(graphs.static_sight_mask(profile), Some(0x1FDF));
        }
        let shared_profile = 0x0690_0000_0000_002B;
        assert_eq!(graphs.static_sight_mask(shared_profile), Some(0x1FDF));
        assert_eq!(graphs.static_ray_category(shared_profile), Some(0x18));
    }
}

#[test]
#[ignore = "requires a freshly derived 104319 runtime with ray receiver definitions"]
fn prepared_escort_room_resolves_authored_ray_receivers() {
    let dir = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = SceneAssets::load(&dir).unwrap();
    let map = catalog
        .game_map(0x0800_0000_0000_02c3, MODE_ESCORT, "Escort", false, &[6, 6])
        .unwrap();
    let scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let graphs = scene.objective_presentation().unwrap().0;
    let cart_profile = graphs
        .graph(0x1225)
        .and_then(|cart| cart.state(0))
        .and_then(crate::script_graph::Node::radius_sight_profile)
        .expect("authored cart sight profile");
    for (definition, cart, other) in [
        (0x0400_0000_0000_140d, [0, 13], [0, 13]),
        (0x0400_0000_0000_0932, [0, 0], [0, 1]),
        (0x0400_0000_0000_090b, [0, 0], [0, 1]),
    ] {
        assert_eq!(
            graphs.ray_receiver_flags(definition, cart_profile),
            Some(cart)
        );
        assert_eq!(
            graphs.ray_receiver_flags(definition, 0x0690_0000_0000_002c),
            Some(other)
        );
    }
}

#[test]
#[ignore = "requires the prepared 104319 Dorado room"]
fn prepared_payload_samples_authored_wide_and_eligible_targets() {
    use crate::script_wire::Value as ScriptValue;

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/payload-room-tracking-v1.json"
    ))
    .unwrap();
    let input = &fixture["input"];
    let expected = &fixture["expected"];
    let dir = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = SceneAssets::load(&dir).unwrap();
    let mut map = catalog
        .game_map(0x0800_0000_0000_02c3, MODE_ESCORT, "Escort", false, &[6, 6])
        .unwrap();
    map.payload_route.as_mut().unwrap().speed_scale = input["ruleset_speed"].as_f64().unwrap();
    let cart_binding = map
        .objectives
        .iter_mut()
        .find(|goal| goal.kind == "payload")
        .unwrap()
        .script_bindings
        .iter_mut()
        .find(|binding| binding.graph == 0x1225)
        .unwrap();
    cart_binding
        .variables
        .insert(7779, input["placement_speed"].clone());
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let round = scene.payload_round().unwrap();
    let cart = MAP_ENTITY_BIT | round.payload_placeable.unwrap();
    let [x, y, z] = round.pose().position;
    let attack_feet = cart_visible_feet(&assets, &scene, input["near_radius"].as_f64().unwrap());
    let defend_feet = [
        x + input["outside_authored_radius"].as_f64().unwrap(),
        y + 1.0,
        z,
    ];
    let attacker = avatar(1, 1);
    let defender = avatar(2, 1);
    for (body, team, feet, owner) in [
        (attacker, 1, attack_feet, OWNER),
        (defender, 0, defend_feet, OWNER + 1),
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
    for ms in [0, 30_000] {
        step(&mut scene, ms);
    }
    let card = PlayerCard::default();
    let join = |scene: &PreparedScene, (frame, now), owner| {
        let mut world = WorldDelivery::new(owner);
        world
            .start(
                scene,
                &PlayerAppearance {
                    entity: owner,
                    slot: 1,
                    team: 1,
                    card: &card,
                },
                frame,
            )
            .unwrap();
        for _ in 0..24 {
            world
                .queue_custom_mode_presentation(scene, frame, 1, now)
                .unwrap();
            flush(&mut world);
        }
        world
    };
    let mut observer = None;
    for (index, sample) in input["samples"].as_array().unwrap().iter().enumerate() {
        let mut runtime = synthetic_owner_with_vitals(
            attacker.entity,
            100,
            Arc::default(),
            Some(crate::vitals::Vitals::new(200.0, 0.0, 0.0)),
        );
        for (variable, name) in [
            (10414, "exclude_from_push"),
            (12346, "exclude_from_tracking"),
        ] {
            runtime
                .component
                .set_entity_variable(
                    variable,
                    ScriptValue::Bool(sample[name].as_bool().unwrap()),
                    &mut EmptyWorld,
                )
                .unwrap();
        }
        scene
            .simulation_mut()
            .player_body_mut(attacker)
            .unwrap()
            .runtime = Some(Box::new(runtime));
        let before = scene.payload_round().unwrap().mover.distance;
        let at = 75_016 + index as u64 * input["sample_interval_ms"].as_u64().unwrap();
        let (frame, now) = step(&mut scene, at);
        let round = scene.payload_round().unwrap();
        assert_eq!(
            round.mover.pushers.len() as u64,
            expected["attackers"][index].as_u64().unwrap()
        );
        assert_eq!(
            round.mover.blockers.len() as u64,
            expected["defenders"][index].as_u64().unwrap()
        );
        assert_eq!(
            round.mover.distance > before,
            expected["moving"][index].as_bool().unwrap()
        );
        let expected_speed = expected["rail_speed"][index].as_f64().unwrap();
        assert!((round.mover.speed - expected_speed).abs() < 1e-6);
        let project = |observer: &WorldDelivery| {
            let vars = observer.objective_views[&cart]
                .snapshot
                .instance_variables(1)
                .unwrap();
            for (variable, name) in [(6815, "attackers"), (573, "eligible_attackers")] {
                let expected_entities = (expected[name][index].as_u64().unwrap() != 0)
                    .then_some(ScriptValue::Entity(attacker.entity))
                    .into_iter()
                    .collect();
                assert_eq!(
                    vars[&variable],
                    ScriptValue::Array(expected_entities),
                    "{name} at sample {index}"
                );
            }
        };
        let delivery = observer.get_or_insert_with(|| join(&scene, (frame, now), OWNER));
        delivery
            .queue_custom_mode_presentation(&scene, frame, 1, now)
            .unwrap();
        project(delivery);
        if index == 1 {
            let sent = send(delivery, cart);
            delivery.acknowledge(outcome(Arc::clone(&sent), false), now);
            delivery
                .queue_custom_mode_presentation(&scene, frame, 1, now)
                .unwrap();
            let retry = send(delivery, cart);
            assert_eq!(
                Arc::ptr_eq(&sent, &retry),
                expected["retry_identical"].as_bool().unwrap()
            );
            delivery.acknowledge(outcome(retry, true), now);
        }
        if index == 2 {
            let late = join(&scene, (frame, now), OWNER + 0x100);
            project(&late);
            assert_eq!(
                round.mover.pushers.len() as u64,
                expected["late_join_attackers"].as_u64().unwrap()
            );
        }
    }
}

pub(super) fn cart_visible_feet(
    assets: &SceneAssets,
    scene: &PreparedScene,
    radius: f64,
) -> [f64; 3] {
    use crate::{
        game_hitscan::{HurtPose, TargetPose},
        mover_settings::SOLDIER_BODY,
    };

    let [x, y, z] = scene.payload_round().unwrap().pose().position;
    let center = [x, y + 2.0, z];
    let mask = assets
        .graphs()
        .static_sight_mask(0x0690_0000_0000_0105)
        .unwrap();
    let rays = scene.test_combat_rays();
    (0..8)
        .find_map(|index| {
            let angle = f64::from(index) * std::f64::consts::FRAC_PI_4;
            let feet = [x + radius * angle.cos(), y + 1.0, z + radius * angle.sin()];
            let mover = scene
                .player_spawn_mover_at(SOLDIER_BODY, 1, feet, 0)
                .unwrap();
            let (height, radius) = mover.capsule();
            HurtPose::from(TargetPose {
                feet,
                height,
                radius,
                eye: mover.eye_height(),
            })
            .nearest_surface(center, center)?
            .visible(|direction, reach| {
                rays.cast_ray(center, direction, reach, mask)
                    .map(|hit| hit.map(|hit| hit.distance))
            })
            .ok()?
            .then_some(feet)
        })
        .expect("visible player position inside the authored radius")
}

#[test]
#[ignore = "requires the prepared 104319 Dorado room"]
fn prepared_payload_heals_both_authored_attacker_lists() {
    use crate::{
        script_wire::Value as ScriptValue,
        vitals::{Death, Vitals},
    };

    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/payload-cart-healing-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let guid = |key| orpheus_core::parse_guid(input[key].as_str().unwrap()).unwrap();
    let dir = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = SceneAssets::load(&dir).unwrap();
    let map = catalog
        .game_map(guid("map"), guid("mode"), "Escort", false, &[6, 6])
        .unwrap();
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let nearby = cart_visible_feet(&assets, &scene, input["visible_radius"].as_f64().unwrap());
    let mut outside = nearby;
    outside[0] += input["outside_radius"].as_f64().unwrap();
    let primary = avatar(1, 1);
    let healing_only = avatar(2, 1);
    let defender = avatar(3, 1);
    let out_of_range = avatar(4, 1);
    let health = input["health"].as_f64().unwrap();
    let damage = input["damage"].as_f64().unwrap();
    for (slot, (body, team, feet, tagged)) in [
        (primary, 1, nearby, false),
        (healing_only, 1, nearby, true),
        (defender, 0, nearby, false),
        (out_of_range, 1, outside, false),
    ]
    .into_iter()
    .enumerate()
    {
        let owner = OWNER + 0x100 + slot as u32;
        let mut state = fixture_player_state(body, owner, slot as u8, team, feet, health, false);
        if tagged {
            let mut runtime = synthetic_owner_with_vitals(
                body.entity,
                100,
                Arc::default(),
                Some(Vitals::new(health, 0.0, 0.0)),
            );
            runtime
                .component
                .set_entity_variable(
                    expected["healing_only_tag"].as_u64().unwrap() as u32,
                    ScriptValue::Bool(true),
                    &mut EmptyWorld,
                )
                .unwrap();
            state.runtime = Some(Box::new(runtime));
        }
        scene.simulation_mut().spawn_player_body(state).unwrap();
        scene
            .simulation_mut()
            .damage_player_body_by_wire(
                body,
                damage,
                Death {
                    time: 0.0,
                    frame: FIRST_TICK,
                    killer: 0,
                },
                None,
            )
            .unwrap();
    }

    let mut tick = FIRST_TICK;
    let mut step = |scene: &mut PreparedScene, ms| {
        tick += 1;
        let now = Duration::from_millis(ms);
        scene.advance_custom_mode(now, [1, 1]).unwrap();
        let (room, queries) = scene.bot_simulation();
        room.finish_tick(&queries, tick, now).unwrap();
    };
    let state = expected["healing_state"].as_u64().unwrap() as u16;
    let starting = health - damage;
    let remaining = |scene: &PreparedScene, body| {
        scene
            .simulation()
            .player_body(body)
            .unwrap()
            .vitals()
            .unwrap()
            .total()
    };
    for ms in [0, 30_000] {
        step(&mut scene, ms);
        for body in [primary, healing_only, defender, out_of_range] {
            assert_eq!(remaining(&scene, body), starting);
        }
        let vm = scene.simulation().cart_script_snapshot().unwrap();
        assert!(
            !vm.instances[&1]
                .states
                .get(&state)
                .is_some_and(|state| state.active)
        );
    }
    let elapsed = input["elapsed_ms"].as_u64().unwrap();
    let interval = input["sample_interval_ms"].as_u64().unwrap();
    step(&mut scene, 75_000);
    // A client drains room updates each tick. Start the observed healing
    // interval after the preparation and battle-entry updates have gone out.
    scene.simulation_mut().take_scripted_health();
    for offset in (interval..=elapsed).step_by(interval as usize) {
        step(&mut scene, 75_000 + offset);
    }
    let vm = scene.simulation().cart_script_snapshot().unwrap();
    let root = &vm.instances[&1];
    assert!(root.states[&state].active);
    for (key, body) in [
        ("primary_targets", primary),
        ("healing_only_targets", healing_only),
        ("push_targets", primary),
    ] {
        let variable = expected[key].as_u64().unwrap() as u32;
        assert_eq!(
            root.variables[&variable],
            ScriptValue::Array(vec![ScriptValue::Entity(body.entity)]),
            "{key}"
        );
    }
    let healed = expected["heal_rate"].as_f64().unwrap() * elapsed as f64 / 1000.0;
    for body in [primary, healing_only] {
        assert!((remaining(&scene, body) - starting - healed).abs() < 1e-4);
    }
    for body in [defender, out_of_range] {
        assert_eq!(remaining(&scene, body), starting);
    }
    let expected_health = crate::world::health((starting + healed) as f32, health as f32, 0.0, 0.0);
    let mut recipients: Vec<_> = scene
        .simulation_mut()
        .take_scripted_health()
        .into_iter()
        .filter_map(|update| {
            let Some(Operation::Update(components)) = update.operation else {
                return None;
            };
            let health = components
                .iter()
                .find(|component| component.index == expected_health.index)?;
            assert_eq!(health.fields[0], expected_health.fields[0]);
            Some(update.entity)
        })
        .collect();
    recipients.sort_unstable();
    assert_eq!(recipients, [primary.entity, healing_only.entity]);
}

#[test]
#[ignore = "requires the prepared 104319 King's Row room"]
fn prepared_hybrid_uses_player_rail_command_after_initial_auto_drive() {
    use crate::{mover_settings::SOLDIER_BODY, pvp_mode::PvpObjectiveRuntime};

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/payload-room-tracking-v1.json"
    ))
    .unwrap();
    let case = &fixture["hybrid"];
    let guid = |key| orpheus_core::parse_guid(case[key].as_str().unwrap()).unwrap();
    let dir = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = SceneAssets::load(&dir).unwrap();
    let mut map = catalog
        .game_map(guid("map"), guid("mode"), "", false, &[6, 6])
        .unwrap();
    let route = map.payload_route.as_mut().unwrap();
    route.speed_scale = case["ruleset_speed"].as_f64().unwrap();
    let arrival_wait = case["arrival_wait_ms"].as_u64().unwrap();
    assert_eq!(route.nodes[1].wait_seconds, 0.0);
    route.waypoints.get_mut(&1).unwrap().script_bindings[0]
        .variables
        .insert(955, serde_json::json!(arrival_wait as f64 / 1000.0));
    let point = map
        .objectives
        .iter()
        .find(|row| row.kind == "point")
        .unwrap();
    let point_position = point.capture_boxes[0][4..7].try_into().unwrap();
    let capture_ms = (point.capture_seconds.unwrap() * 1000.0).ceil() as u64;
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let Some(PvpObjectiveRuntime::Hybrid(round)) = scene.simulation_mut().pvp_objective_mut()
    else {
        panic!("missing prepared Hybrid round");
    };
    round.escort.mover.curve.auto_drive_speed =
        case["compatibility_automatic_speed"].as_f64().unwrap();
    let attacker = avatar(1, 1);
    scene
        .simulation_mut()
        .spawn_player_body(fixture_player_state(
            attacker,
            OWNER,
            1,
            1,
            point_position,
            200.0,
            false,
        ))
        .unwrap();
    let mut tick = FIRST_TICK;
    let mut step = |scene: &mut PreparedScene, ms| {
        tick += 1;
        let now = Duration::from_millis(ms);
        scene.advance_custom_mode(now, [1, 1]).unwrap();
        let (room, queries) = scene.bot_simulation();
        room.finish_tick(&queries, tick, now).unwrap();
    };
    for ms in [0, 30_000, 75_000] {
        step(&mut scene, ms);
    }
    let handoff = 75_000 + capture_ms + 16;
    step(&mut scene, handoff);
    assert!(scene.payload_round().unwrap().unlocked_objective());
    let position_attacker = |scene: &mut PreparedScene, offset| {
        let [x, y, z] = scene.payload_round().unwrap().pose().position;
        let mover = scene
            .player_spawn_mover_at(SOLDIER_BODY, 1, [x + offset, y + 1.0, z], 0)
            .unwrap();
        scene
            .simulation_mut()
            .player_body_mut(attacker)
            .unwrap()
            .mover = mover;
    };
    let delay = case["unlock_delay_ms"].as_u64().unwrap();
    let duration = case["unlock_duration_ms"].as_u64().unwrap();
    let starts_driving = handoff + delay + duration;
    position_attacker(&mut scene, 100.0);
    for ms in [
        handoff + delay - 1,
        handoff + delay,
        starts_driving - 1,
        starts_driving,
    ] {
        step(&mut scene, ms);
        assert_eq!(scene.payload_round().unwrap().mover.distance, 0.0);
    }
    step(&mut scene, starts_driving + 16);
    let round = scene.payload_round().unwrap();
    assert!(round.mover.active_auto_drive);
    assert!(round.mover.pushers.is_empty());
    let expected = case["expected_automatic_speed"].as_f64().unwrap();
    assert!((round.mover.speed - expected).abs() < 1e-6);
    assert!((round.mover.distance - expected * 0.016).abs() < 1e-6);
    let mut ms = starts_driving + 16;
    while scene.payload_round().unwrap().mover.active_auto_drive {
        ms += 16;
        assert!(
            ms < starts_driving + 30_000,
            "initial automatic segment did not end"
        );
        step(&mut scene, ms);
    }
    let mover = &scene.payload_round().unwrap().mover;
    let before = mover.distance;
    assert_eq!(before, mover.auto_drive_end);
    assert!((mover.route_wait_until - (ms + arrival_wait) as f64 / 1000.0).abs() < 1e-8);
    position_attacker(&mut scene, 0.0);
    step(&mut scene, ms + 16);
    assert_eq!(scene.payload_round().unwrap().mover.distance, before);
    step(&mut scene, ms + arrival_wait + 16);
    let round = scene.payload_round().unwrap();
    let expected = case["expected_player_speed"].as_f64().unwrap();
    assert_eq!(round.mover.pushers, [attacker.entity]);
    assert!((round.mover.distance - before - expected * 0.016).abs() < 1e-6);
}

#[test]
#[ignore = "requires the prepared 104319 Dorado room"]
fn prepared_payload_defender_return_restarts_the_authored_release_wait() {
    use crate::{mover_settings::SOLDIER_BODY, script_wire::Value as ScriptValue};

    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/payload-push-block-v1.json"
    ))
    .unwrap();
    let interval = contract["input"]["sample_interval_ms"].as_u64().unwrap();
    let return_after = contract["input"]["return_after_ms"].as_u64().unwrap();
    let overshoot = contract["input"]["overshoot_ms"].as_u64().unwrap();
    let hold = contract["expected"]["release_after_ms"].as_u64().unwrap();
    let stack = contract["expected"]["block_stack_state"].as_u64().unwrap() as u16;
    let variable = contract["expected"]["block_variable"].as_u64().unwrap() as u32;
    let forward = &contract["forward"];
    let first_start = forward["start_counter"].as_i64().unwrap();
    let restart = forward["restart_counter"].as_i64().unwrap();
    let dir = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = SceneAssets::load(&dir).unwrap();
    let map = catalog
        .game_map(0x0800_0000_0000_02c3, MODE_ESCORT, "Escort", false, &[6, 6])
        .unwrap();
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let mut tick = FIRST_TICK;
    let mut step = |scene: &mut PreparedScene, ms| {
        tick += 1;
        let now = Duration::from_millis(ms);
        scene.advance_custom_mode(now, [1, 1]).unwrap();
        let (room, queries) = scene.bot_simulation();
        room.finish_tick(&queries, tick, now).unwrap();
        (tick, now)
    };
    for ms in [0, 30_000, 75_000] {
        step(&mut scene, ms);
    }

    let round = scene.payload_round().unwrap();
    let cart = MAP_ENTITY_BIT | round.payload_placeable.unwrap();
    let position = round.pose().position;
    let speed = contract["expected"]["player_speed"].as_f64().unwrap();
    let outside = [
        position[0] + round.mover.curve.push_radius + 1.0,
        position[1],
        position[2],
    ];
    let defender = BodyId {
        entity: 0xa000_0100,
        generation: 1,
    };
    for (team, entity) in [(0, defender.entity), (1, defender.entity + 1)] {
        let id = BodyId {
            entity,
            generation: 1,
        };
        let mover = scene
            .player_spawn_mover_at(SOLDIER_BODY, team, position, 0)
            .unwrap();
        scene
            .simulation_mut()
            .spawn_player_body(PlayerBodyState::new(
                id,
                u32::from(team) + 1,
                team,
                team,
                SOLDIER,
                mover,
                None,
                FIRST_TICK,
                None,
            ))
            .unwrap();
    }
    let move_defender = |scene: &mut PreparedScene, position| {
        let mover = scene
            .player_spawn_mover_at(SOLDIER_BODY, 0, position, 0)
            .unwrap();
        scene
            .simulation_mut()
            .player_body_mut(defender)
            .unwrap()
            .mover = mover;
    };
    let assert_block = |world: &WorldDelivery, blocked: bool| {
        let view = &world.objective_views[&cart].snapshot;
        assert_eq!(view.instance_states(1).unwrap().contains(&stack), blocked);
        assert_eq!(
            view.instance_variables(1).unwrap()[&variable],
            ScriptValue::Bool(blocked)
        );
    };
    let card = PlayerCard::default();
    let join = |scene: &PreparedScene, (frame, now), entity, team: u8| {
        let mut world = WorldDelivery::new(entity);
        let viewer = PlayerAppearance {
            entity,
            slot: i8::try_from(team).unwrap(),
            team,
            card: &card,
        };
        world.start(scene, &viewer, frame).unwrap();
        for _ in 0..24 {
            world
                .queue_custom_mode_presentation(scene, frame, team, now)
                .unwrap();
            flush(&mut world);
        }
        world
    };
    let occupied = 75_000 + interval;
    let first_leave = occupied + interval;
    let second_leave = first_leave + return_after + interval;
    let occupied_sample = step(&mut scene, occupied);
    let mut observer = join(&scene, occupied_sample, OWNER, 1);
    assert_block(&observer, true);
    assert_cart_forward_motion(&observer, cart, forward, None);

    move_defender(&mut scene, outside);
    step(&mut scene, first_leave);
    move_defender(&mut scene, position);
    step(&mut scene, first_leave + return_after);
    move_defender(&mut scene, outside);
    step(&mut scene, second_leave);
    step(&mut scene, first_leave + hold);
    let before_release = step(&mut scene, second_leave + hold - 1);
    assert_eq!(scene.payload_round().unwrap().mover.distance, 0.0);
    assert!(scene.payload_round().unwrap().mover.blockers.is_empty());
    assert_block(&join(&scene, before_release, OWNER + 0x100, 0), true);

    // Cross the authored deadline between samples. Only the time beyond the
    // release belongs to the player-driven rail integration.
    let (frame, now) = step(&mut scene, second_leave + hold + overshoot);
    let distance = scene.payload_round().unwrap().mover.distance;
    assert!((distance - speed * overshoot as f64 / 1000.0).abs() < 1e-8);
    observer
        .queue_custom_mode_presentation(&scene, frame, 1, now)
        .unwrap();
    assert_block(&observer, false);
    assert_cart_forward_motion(&observer, cart, forward, Some(first_start));
    let release = send(&mut observer, cart);
    observer.acknowledge(outcome(Arc::clone(&release), false), now);
    observer
        .queue_custom_mode_presentation(&scene, frame, 1, now)
        .unwrap();
    let retry = send(&mut observer, cart);
    assert!(Arc::ptr_eq(&release, &retry));
    observer.acknowledge(outcome(retry, true), now);
    let late = join(&scene, (frame, now), OWNER + 0x200, 0);
    assert_block(&late, false);
    assert_cart_forward_motion(&late, cart, forward, Some(first_start));

    let blocked_at = second_leave + hold + overshoot + interval;
    move_defender(&mut scene, position);
    let (frame, now) = step(&mut scene, blocked_at);
    observer
        .queue_custom_mode_presentation(&scene, frame, 1, now)
        .unwrap();
    flush(&mut observer);
    assert_block(&observer, true);
    assert_cart_forward_motion(&observer, cart, forward, None);

    move_defender(&mut scene, outside);
    let leave_at = blocked_at + interval;
    step(&mut scene, leave_at);
    step(&mut scene, leave_at + hold - 1);
    let before = scene.payload_round().unwrap().mover.distance;
    let (frame, now) = step(&mut scene, leave_at + hold);
    assert_eq!(scene.payload_round().unwrap().mover.distance, before);
    observer
        .queue_custom_mode_presentation(&scene, frame, 1, now)
        .unwrap();
    assert_cart_forward_motion(&observer, cart, forward, Some(restart));
}

#[test]
#[ignore = "requires the prepared 104319 runtime with authored rail waypoint bindings"]
fn prepared_payload_dwell_uses_waypoint_vm_and_replicates_the_hold() {
    use crate::{mover_settings::SOLDIER_BODY, script_wire::Value as ScriptValue};

    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/payload-waypoint-dwell-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let guid = |key: &str| orpheus_core::parse_guid(input[key].as_str().unwrap()).unwrap();
    let node = input["rail_index"].as_u64().unwrap() as usize;
    let arrival = input["arrival_ms"].as_u64().unwrap();
    let after_release = input["after_release_ms"].as_u64().unwrap();
    let stack = expected["stack_state"].as_u64().unwrap() as u16;
    let variable = expected["hold_variable"].as_u64().unwrap() as u32;
    let hold_value = ScriptValue::Integer(expected["hold_value"].as_i64().unwrap());
    let speed = expected["player_speed"].as_f64().unwrap();
    let dir = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = SceneAssets::load(&dir).unwrap();
    let map = catalog
        .game_map(guid("map"), guid("mode"), "", false, &[6, 6])
        .unwrap();
    for wait in input["wait_ms"].as_array().unwrap() {
        let wait = wait.as_u64().unwrap();
        let mut map = map.clone();
        let route = map.payload_route.as_mut().unwrap();
        route.nodes[node].wait_seconds = input["legacy_wait_seconds"].as_f64().unwrap();
        let binding = route
            .waypoints
            .get_mut(&node)
            .unwrap()
            .script_bindings
            .iter_mut()
            .find(|binding| u64::from(binding.graph) == input["waypoint_graph"].as_u64().unwrap())
            .unwrap();
        binding.variables.insert(
            input["wait_variable"].as_u64().unwrap() as u32,
            serde_json::json!(wait as f64 / 1000.0),
        );
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let mut tick = FIRST_TICK;
        let mut step = |scene: &mut PreparedScene, ms| {
            tick += 1;
            let now = Duration::from_millis(ms);
            scene.advance_custom_mode(now, [1, 1]).unwrap();
            let (room, queries) = scene.bot_simulation();
            room.finish_tick(&queries, tick, now).unwrap();
            (tick, now)
        };
        for ms in [0, 30_000] {
            step(&mut scene, ms);
        }
        let before = step(&mut scene, arrival - 16);
        let Some(PvpObjectiveRuntime::Escort(round)) = scene.simulation_mut().pvp_objective_mut()
        else {
            panic!("missing prepared Escort round");
        };
        let cart = MAP_ENTITY_BIT | round.payload_placeable.unwrap();
        let marker = round.mover.track.node_distances[node];
        round.mover.distance = marker - 0.01;
        round.mover.next_route_event = node;
        let [x, y, z] = round.pose().position;
        let attacker = BodyId {
            entity: 0xa000_0100,
            generation: 1,
        };
        let mover = scene
            .player_spawn_mover_at(SOLDIER_BODY, 1, [x, y + 1.0, z], 0)
            .unwrap();
        scene
            .simulation_mut()
            .spawn_player_body(PlayerBodyState::new(
                attacker, 1, 1, 1, SOLDIER, mover, None, FIRST_TICK, None,
            ))
            .unwrap();
        let assert_hold = |world: &WorldDelivery, active: bool| {
            let snapshot = &world.objective_views[&cart].snapshot;
            assert_eq!(snapshot.state_payload(1, stack).is_some(), active);
            assert_eq!(
                snapshot.instance_variables(1).unwrap().get(&variable),
                active.then_some(&hold_value)
            );
        };
        let card = PlayerCard::default();
        let enqueue = |world: &mut WorldDelivery, scene: &PreparedScene, (frame, now), team| {
            world
                .queue_custom_mode_presentation(scene, frame, team, now)
                .unwrap();
        };
        let join = |scene: &PreparedScene, (frame, now), entity, team: u8| {
            let mut world = WorldDelivery::new(entity);
            world
                .start(
                    scene,
                    &PlayerAppearance {
                        entity,
                        slot: i8::try_from(team).unwrap(),
                        team,
                        card: &card,
                    },
                    frame,
                )
                .unwrap();
            for _ in 0..24 {
                enqueue(&mut world, scene, (frame, now), team);
                flush(&mut world);
            }
            world
        };
        let mut observer = join(&scene, before, OWNER, 1);
        let snapshot = &observer.objective_views[&cart].snapshot;
        let graph = assets.graphs().graph(snapshot.instances[&1].graph).unwrap();
        let hold_node = graph.state(usize::from(stack)).unwrap();
        let remote = expected["remote_slot"].as_u64().unwrap() as usize;
        assert_eq!(graph.remote_nodes[remote], Some(hold_node.pos));
        assert_hold(&observer, false);

        let reached = step(&mut scene, arrival);
        let round = scene.payload_round().unwrap();
        assert_eq!(
            round.stage,
            expected["committed_section"].as_u64().unwrap() as usize
        );
        assert_eq!(round.mover.rollback_floor, marker);
        if wait == 0 {
            assert!(round.mover.distance > marker);
            let late = join(&scene, reached, OWNER + 0x100, 0);
            assert_hold(&late, false);
            continue;
        }

        assert_eq!(round.mover.distance, marker);
        assert_eq!(
            round.mover.route_wait_until,
            Duration::from_millis(arrival + wait).as_secs_f64()
        );
        enqueue(&mut observer, &scene, reached, 1);
        assert_hold(&observer, true);
        let held = send(&mut observer, cart);
        observer.acknowledge(outcome(Arc::clone(&held), false), reached.1);
        enqueue(&mut observer, &scene, reached, 1);
        let retry = send(&mut observer, cart);
        assert!(Arc::ptr_eq(&held, &retry));
        observer.acknowledge(outcome(retry, true), reached.1);
        flush(&mut observer);
        let before_release = step(&mut scene, arrival + wait - 1);
        assert_eq!(scene.payload_round().unwrap().mover.distance, marker);
        let mut late = join(&scene, before_release, OWNER + 0x100, 0);
        assert_hold(&late, true);

        let released = step(&mut scene, arrival + wait + after_release);
        let distance = scene.payload_round().unwrap().mover.distance;
        assert!((distance - marker - speed * after_release as f64 / 1000.0).abs() < 1e-8);
        for (world, team) in [(&mut observer, 1), (&mut late, 0)] {
            enqueue(world, &scene, released, team);
            assert_hold(world, false);
            let delta = send(world, cart);
            world.acknowledge(outcome(Arc::clone(&delta), false), released.1);
            enqueue(world, &scene, released, team);
            let retry = send(world, cart);
            assert!(Arc::ptr_eq(&delta, &retry));
            world.acknowledge(outcome(retry, true), released.1);
        }
    }
}

pub(super) fn assert_checkpoint_baselines(
    world: &WorldDelivery,
    scene: &PreparedScene,
    mode: &str,
) {
    use crate::script_wire::{self, Value as ScriptValue, Variables};

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/payload-checkpoint-baseline-v1.json"
    ))
    .unwrap();
    let expected = &fixture["expected"];
    let kind = orpheus_core::parse_guid(expected["objective_kind"].as_str().unwrap()).unwrap();
    let round = scene.payload_round().unwrap();
    let cart = MAP_ENTITY_BIT | round.payload_placeable.unwrap();
    let fields = expected[mode].as_array().unwrap();
    assert_eq!(round.checkpoints.len(), fields.len());
    if mode == "hybrid" {
        assert_eq!(
            round.stage_seconds,
            serde_json::from_value::<Vec<f64>>(expected["hybrid_round_seconds"].clone()).unwrap()
        );
    }
    for ((_, placeable), row) in round.checkpoints.iter().zip(fields) {
        let entity = MAP_ENTITY_BIT | placeable;
        let checkpoint = &world.objective_views[&entity];
        let expected = Variables::from([
            (0x2931, ScriptValue::Asset(kind)),
            (0x2934, ScriptValue::Integer(row[0].as_i64().unwrap())),
            (0x2938, ScriptValue::Float(row[1].as_f64().unwrap())),
            (0x088e, ScriptValue::Entity(cart)),
        ]);
        assert_eq!(checkpoint.snapshot.entity_variables(), &expected);
        if checkpoint.stream.delivered() == 0 {
            let actual = world
                .ready()
                .into_iter()
                .filter(|ready| ready.record.update.entity == entity)
                .find_map(|ready| ready.record.update.chunk.as_ref())
                .expect("checkpoint full frame ready after placement acknowledgement");
            let payload = script_wire::remote_full(&[], &expected).unwrap();
            assert_eq!(actual, &script_wire::chunk(&payload, 0, 1).unwrap());
        }
    }
}

#[test]
#[ignore = "requires the prepared 104319 Escort maps, scripts and collision"]
fn prepared_payload_uses_authored_routes_and_acknowledged_objective_frames() {
    use crate::script_wire::Value as ScriptValue;
    use std::collections::{BTreeMap, BTreeSet};

    let door_fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/route-gate-door-v1.json"
    ))
    .unwrap();
    let doors_by_map: BTreeMap<String, Vec<u32>> =
        serde_json::from_value(door_fixture["escort_baseline_doors"].clone()).unwrap();
    let fixture = timed_objective_contract();
    let unlock = cart_unlock_contract();
    let settlement = cart_settlement_contract();
    let refreshes = fixture["prepared_room"]["escort_startup_refreshes"]
        .as_u64()
        .unwrap();
    let case: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/escort-assembly-seat-pose-v1.json"
    ))
    .unwrap();
    let headings = &case["expected"]["setup_heading"];
    let setup_heading = |team: &str| {
        ScriptValue::Asset(orpheus_core::parse_guid(headings[team].as_str().unwrap()).unwrap())
    };
    let attack_member = case["expected"]["round_context_attack_member"]
        .as_i64()
        .unwrap();
    let seat_fields = &case["expected"]["live_seat"];
    let dir = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = SceneAssets::load(&dir).unwrap();
    let mut count = 0;
    let mut slopes = 0;
    for listing in catalog.map_catalog() {
        let Some(map) = catalog.game_map(listing.guid, MODE_ESCORT, "Escort", false, &[6, 6])
        else {
            continue;
        };
        let Some(route) = &map.payload_route else {
            continue;
        };
        assert!(route.nodes.len() > route.stage_seconds.len() + 1);
        assert_eq!(route.stage_seconds, [240.0, 150.0, 90.0]);
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        assert_cart_refreshes(&scene, refreshes);
        let round = scene.payload_round().unwrap();
        let cart = MAP_ENTITY_BIT | round.payload_placeable.unwrap();
        let checkpoint = MAP_ENTITY_BIT | round.checkpoints[0].1;
        let goals: Vec<_> = round
            .checkpoints
            .iter()
            .map(|&(_, placeable)| ScriptValue::Entity(MAP_ENTITY_BIT | placeable))
            .collect();
        assert_eq!(
            scene
                .simulation()
                .timed_objectives()
                .map(|view| view.goals.as_slice()),
            Some(goals.as_slice())
        );
        let goals = ScriptValue::Array(goals);
        let contacts = scene.simulation().payload_contact_world().unwrap();
        assert!(contacts.layer_start() > 0);
        assert!(contacts.shape(contacts.layer_start() as u32).is_some());
        let card = PlayerCard::default();
        let mut world = WorldDelivery::new(OWNER);
        let mut tick = FIRST_TICK;
        let mut advance = |world: &mut WorldDelivery, scene: &PreparedScene, now| {
            tick += 1;
            world
                .queue_custom_mode_presentation(scene, tick, 1, Duration::from_secs(now))
                .unwrap();
        };
        let viewer = PlayerAppearance {
            entity: OWNER,
            slot: 0,
            team: 1,
            card: &card,
        };
        world.start(&scene, &viewer, FIRST_TICK).unwrap();
        advance(&mut world, &scene, 0);
        assert!(world.objective_views.is_empty());
        flush(&mut world);
        advance(&mut world, &scene, 0);
        let map_guid = format!("0x{:016X}", listing.guid);
        let doors = doors_by_map
            .get(&map_guid)
            .unwrap_or_else(|| panic!("missing Escort door baseline for {map_guid}"));
        let expected_baselines: BTreeSet<_> = round
            .checkpoints
            .iter()
            .map(|&(_, placeable)| MAP_ENTITY_BIT | placeable)
            .chain(
                scene
                    .simulation()
                    .placed_pickup_snapshots()
                    .map(|snapshot| snapshot.entity),
            )
            .chain(doors.iter().map(|&placeable| MAP_ENTITY_BIT | placeable))
            .collect();
        let actual_baselines = world
            .objective_views
            .keys()
            .copied()
            .collect::<BTreeSet<_>>();
        assert_eq!(
            actual_baselines, expected_baselines,
            "Escort baseline {map_guid}"
        );
        for &placeable in doors {
            let entity = MAP_ENTITY_BIT | placeable;
            assert!(
                world.identity_ready(entity),
                "unacknowledged door {entity:#x}"
            );
        }
        assert_eq!(world.mode.latest_data(), 0);
        assert_checkpoint_baselines(&world, &scene, "escort");
        let first = send(&mut world, checkpoint);
        world.acknowledge(outcome(Arc::clone(&first), false), Duration::ZERO);
        advance(&mut world, &scene, 0);
        assert_eq!(world.mode.latest_data(), 0);
        let retry = send(&mut world, checkpoint);
        assert!(Arc::ptr_eq(&first, &retry));
        world.acknowledge(outcome(retry, true), Duration::ZERO);
        flush(&mut world);
        advance(&mut world, &scene, 0);
        assert_eq!(world.mode.latest_data(), 1);
        assert_timed_objective_hud(&world, Some(cart));
        assert_timed_live_score(&world, "initial");
        assert_payload_hud_progress(&world, 0.0);
        assert_timed_hud_goal(&world, false);
        assert_eq!(
            world.payload_mode_view.as_ref().unwrap().entity_variables()[&0x3058],
            goals
        );
        assert_eq!(
            world
                .payload_mode_view
                .as_ref()
                .unwrap()
                .instance_variables(1)
                .unwrap()[&0x2937],
            ScriptValue::Entity(checkpoint)
        );
        assert!(!world.objective_views.contains_key(&cart));
        flush(&mut world);
        advance(&mut world, &scene, 0);
        assert_eq!(world.objective_views[&cart].stream.latest_data(), 1);
        assert_cart_activation(&world, cart, false);
        assert_cart_progress(&world, cart, 0.0);
        let snapshot = &world.objective_views[&cart].snapshot;
        let lock_state = unlock["states"]["locked"].as_u64().unwrap() as u16;
        let duration = unlock["variables"]["duration"].as_u64().unwrap() as u32;
        assert_eq!(
            snapshot.state_payload(1, lock_state).is_some(),
            unlock["standard_escort"]["locked"].as_bool().unwrap()
        );
        assert_eq!(
            snapshot.instance_variables(1).unwrap()[&duration],
            ScriptValue::Float(unlock["standard_escort"]["duration_ms"].as_f64().unwrap() / 1000.0)
        );
        flush(&mut world);
        world.present(&scene, FIRST_TICK).unwrap();
        flush(&mut world);
        scene.advance_custom_mode(Duration::ZERO, [0, 1]).unwrap();
        advance(&mut world, &scene, 0);
        flush(&mut world);
        assert_eq!(world.custom_mode_view.unwrap().0, MatchPhase::Assemble);
        let mut reopen = pick_hero(OWNER, 0);
        let hex = case["input"]["reopen_pick_parameters"].as_str().unwrap();
        reopen.fields.insert(
            0x80,
            Value::Blob(
                (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                    .collect(),
            ),
        );
        let first_hero = 0x02e0_0000_0000_006e;
        let replacement = 0x02e0_0000_0000_0002;
        for (message, confirmed) in [
            (pick_hero(OWNER, first_hero), Some(first_hero)),
            (reopen, None),
            (pick_hero(OWNER, replacement), Some(replacement)),
        ] {
            world.queue_game_message(FIRST_TICK + 16, Duration::ZERO, message);
            world
                .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 16)
                .unwrap();
            assert!(world.active_body_id().is_none());
            assert!(world.select_open);
            assert_eq!(
                world.assembly_choice.filter(|_| world.assembly_confirmed),
                confirmed
            );
            flush(&mut world);
        }
        scene
            .advance_custom_mode(Duration::from_secs(30), [0, 1])
            .unwrap();
        advance(&mut world, &scene, 30);
        world
            .advance_assembly_selection(
                &mut scene,
                &viewer,
                FIRST_TICK + 16,
                RETAIL_QUANTA,
                Duration::from_secs(30),
            )
            .unwrap();
        assert!(world.active_body_id().is_none());
        flush(&mut world);
        assert_eq!(world.custom_mode_view.unwrap().0, MatchPhase::Setup);
        world
            .advance_assembly_selection(
                &mut scene,
                &viewer,
                FIRST_TICK + 17,
                RETAIL_QUANTA,
                Duration::from_secs(30),
            )
            .unwrap();
        assert_eq!(
            world.body.expect("setup releases the selected hero").hero,
            replacement
        );
        flush(&mut world);
        let vars = world.payload_mode_view.as_ref().unwrap().entity_variables();
        assert_eq!(vars[&0x0783], setup_heading("attack"));
        let ScriptValue::Map(context) = &vars[&0x59dc] else {
            panic!("missing round context")
        };
        assert!(context.contains(&(ScriptValue::Integer(attack_member), ScriptValue::Integer(1))));
        let (graphs, _) = scene.payload_presentation().unwrap();
        let defend = crate::pvp_mode::presentation::mode(
            graphs,
            scene.map(),
            scene.payload_round().unwrap(),
            MatchPhase::Setup,
            crate::pvp_mode::presentation::ObjectiveClock {
                now: 30.0,
                remaining: crate::pvp_mode::hud_clock_seconds(
                    scene.payload_round().unwrap().deadline - 30.0,
                ),
            },
            0,
            scene.simulation().timed_objectives().unwrap(),
        )
        .unwrap();
        assert_eq!(defend.entity_variables()[&0x0783], setup_heading("defense"));
        let Some(PvpObjectiveRuntime::Escort(round)) = scene.simulation_mut().pvp_objective_mut()
        else {
            panic!()
        };
        round.advance(75.0, &[]);
        scene
            .advance_custom_mode(Duration::from_secs(75), [0, 1])
            .unwrap();
        scene
            .simulation_mut()
            .sync_timed_objective(FIRST_TICK + 75 * 8, Duration::from_secs(75))
            .unwrap();
        advance(&mut world, &scene, 75);
        assert_eq!(world.custom_mode_view.unwrap().0, MatchPhase::Setup);
        assert_cart_activation(&world, cart, true);
        let activation = send(&mut world, cart);
        world.acknowledge(outcome(Arc::clone(&activation), false), Duration::ZERO);
        advance(&mut world, &scene, 75);
        assert_eq!(world.custom_mode_view.unwrap().0, MatchPhase::Setup);
        let activation_retry = send(&mut world, cart);
        assert!(Arc::ptr_eq(&activation, &activation_retry));
        world.acknowledge(outcome(activation_retry, true), Duration::ZERO);
        flush(&mut world);
        advance(&mut world, &scene, 75);
        assert_eq!(world.custom_mode_view.unwrap().0, MatchPhase::Active);
        flush(&mut world);
        advance(&mut world, &scene, 75);
        assert!(world.payload_progress_bound);
        flush(&mut world);
        let Some(PvpObjectiveRuntime::Escort(round)) = scene.simulation_mut().pvp_objective_mut()
        else {
            panic!()
        };
        let position = round.mover.pose().position;
        round.advance(
            76.0,
            &[ActorSample {
                entity: 177,
                team: 1,
                position,
                alive: true,
            }],
        );
        assert!(round.mover.distance >= 1.39);
        let progress = round.mover.distance / round.mover.track.total_length;
        assert_ne!(progress, round.stage_progress().1);
        scene
            .simulation_mut()
            .sync_timed_objective(FIRST_TICK + 76 * 8, Duration::from_secs(76))
            .unwrap();
        advance(&mut world, &scene, 76);
        assert_cart_progress(&world, cart, progress);
        assert_payload_hud_progress(&world, progress);
        assert!(
            world
                .ready()
                .iter()
                .any(|record| record.record.update.entity == cart
                    && record.record.update.movement.is_some())
        );
        let cart_delta = send(&mut world, cart);
        world.acknowledge(outcome(Arc::clone(&cart_delta), false), Duration::ZERO);
        advance(&mut world, &scene, 76);
        let cart_retry = send(&mut world, cart);
        assert!(Arc::ptr_eq(&cart_delta, &cart_retry));
        world.acknowledge(outcome(cart_retry, true), Duration::ZERO);
        let progress_delta = send(&mut world, GAME_MODE_ENTITY);
        world.acknowledge(outcome(Arc::clone(&progress_delta), false), Duration::ZERO);
        advance(&mut world, &scene, 76);
        let progress_retry = send(&mut world, GAME_MODE_ENTITY);
        assert!(Arc::ptr_eq(&progress_delta, &progress_retry));
        world.acknowledge(outcome(progress_retry, true), Duration::ZERO);
        flush(&mut world);
        let mut elapsed = 76.0;
        if listing.guid == 0x0800_0000_0000_02c3 {
            let Some(PvpObjectiveRuntime::Escort(round)) =
                scene.simulation_mut().pvp_objective_mut()
            else {
                panic!()
            };
            elapsed = round.mover.last_attacker + round.mover.curve.rollback_delay + 1.0;
            round.advance(elapsed, &[]);
            let retreated = round.mover.distance / round.mover.track.total_length;
            assert!(retreated < progress);
            scene
                .simulation_mut()
                .sync_timed_objective(
                    FIRST_TICK + (elapsed * 8.0) as u32,
                    Duration::from_secs_f64(elapsed),
                )
                .unwrap();
            advance(&mut world, &scene, elapsed as u64);
            assert_cart_progress(&world, cart, retreated);
            assert_payload_hud_progress(&world, retreated);
            flush(&mut world);
        }
        let mut checked_slope = false;
        while scene.payload_round().unwrap().stage == 0 && elapsed < 314.0 {
            elapsed += 0.125;
            let Some(PvpObjectiveRuntime::Escort(round)) =
                scene.simulation_mut().pvp_objective_mut()
            else {
                panic!()
            };
            let position = round.pose().position;
            round.advance(
                elapsed,
                &[ActorSample {
                    entity: 177,
                    team: 1,
                    position,
                    alive: true,
                }],
            );
            let pitch = i32::from(round.pose().pitch);
            scene
                .simulation_mut()
                .sync_timed_objective(
                    FIRST_TICK + (elapsed * 8.0) as u32,
                    Duration::from_secs_f64(elapsed),
                )
                .unwrap();
            if !checked_slope && pitch != 0 {
                advance(&mut world, &scene, elapsed as u64);
                let movement = world
                    .ready()
                    .iter()
                    .find(|record| {
                        record.record.update.entity == cart
                            && record.record.update.movement.is_some()
                    })
                    .and_then(|record| record.record.update.movement)
                    .expect("the cart sends a pose when the track changes pitch");
                assert_eq!((movement.pitch, movement.body_pitch), (0, pitch));
                flush(&mut world);
                checked_slope = true;
                slopes += 1;
            }
        }
        assert_eq!(scene.payload_round().unwrap().stage, 1, "{}", listing.name);
        let next =
            ScriptValue::Entity(MAP_ENTITY_BIT | scene.payload_round().unwrap().checkpoints[1].1);
        assert_eq!(scene.simulation().timed_objectives().unwrap().current, next);
        let at = Duration::from_secs_f64(elapsed);
        advance(&mut world, &scene, at.as_secs());
        assert!(!world.payload_mode_view.as_ref().unwrap().has_graph(0x224e));
        assert_eq!(
            world
                .payload_mode_view
                .as_ref()
                .unwrap()
                .instance_variables(1)
                .unwrap()[&0x2937],
            next
        );
        let delta = send(&mut world, GAME_MODE_ENTITY);
        assert_timed_objective_hud(&world, Some(cart));
        assert_timed_live_score(&world, "first_completion");
        assert_cart_refreshes(&scene, refreshes);
        world.acknowledge(outcome(Arc::clone(&delta), false), Duration::ZERO);
        advance(&mut world, &scene, at.as_secs());
        let retry = send(&mut world, GAME_MODE_ENTITY);
        assert!(Arc::ptr_eq(&delta, &retry));
        world.acknowledge(outcome(retry, true), Duration::ZERO);
        flush(&mut world);

        let mut late = WorldDelivery::new(OWNER + 0x100);
        late.start(
            &scene,
            &PlayerAppearance {
                entity: OWNER + 0x100,
                slot: 1,
                team: 0,
                card: &card,
            },
            FIRST_TICK,
        )
        .unwrap();
        flush(&mut late);
        for frame in 0..3 {
            late.queue_custom_mode_presentation(&scene, FIRST_TICK + frame, 0, at)
                .unwrap();
            flush(&mut late);
        }
        assert_checkpoint_baselines(&late, &scene, "escort");
        assert_timed_objective_hud(&late, Some(cart));
        assert_timed_live_score(&late, "first_completion");
        assert_eq!(
            u64::from(
                late.payload_mode_view
                    .as_ref()
                    .unwrap()
                    .acknowledged_callout()
            ),
            refreshes
        );
        let mode = late.payload_mode_view.as_ref().unwrap().entity_variables();
        assert_eq!(mode[&0x3058], goals);
        assert_eq!(mode[&0x2934], crate::script_wire::Value::Integer(1));
        assert_eq!(
            late.payload_mode_view
                .as_ref()
                .unwrap()
                .instance_variables(1)
                .unwrap()[&0x2937],
            next
        );
        assert_eq!(
            mode[&0x0783],
            crate::script_wire::Value::Asset(0x0de0_0000_0000_00f7)
        );
        let cart_values = |viewer: &WorldDelivery| {
            viewer.objective_views[&cart]
                .snapshot
                .instance_variables(1)
                .unwrap()[&0x1d9e]
                .clone()
        };
        let expected = cart_values(&late);
        assert_eq!(cart_values(&world), expected);
        let rail = &scene.payload_round().unwrap().mover;
        let progress = rail.distance / rail.track.total_length;
        assert_cart_activation(&late, cart, true);
        assert_cart_progress(&world, cart, progress);
        assert_cart_progress(&late, cart, progress);
        assert_payload_hud_progress(&world, progress);
        assert_payload_hud_progress(&late, progress);
        assert_timed_hud_goal(&world, true);
        assert_timed_hud_goal(&late, true);

        world.change_viewer_team(0, scene.simulation_mut());
        let player_seat = |slot, clear| {
            crate::match_scene::player_seat_update(OWNER, 0, slot, false, clear).unwrap()
        };
        world.queue_player_seat(player_seat(0, true), None);
        world.queue_player_seat(player_seat(1, false), None);
        world
            .queue_custom_mode_presentation(&scene, FIRST_TICK + 9, 0, at)
            .unwrap();
        assert_eq!(cart_values(&world), expected);
        let ready = world
            .ready()
            .into_iter()
            .find(|record| matches!(record.record.delivery, Delivery::PlayerSeat { .. }))
            .unwrap();
        let seat = ready.tracked();
        let Some(Operation::Update(components)) = &seat.update.operation else {
            panic!()
        };
        let expected_indices = [
            seat_fields["team_component"].as_u64().unwrap(),
            seat_fields["seat_component"].as_u64().unwrap(),
            seat_fields["reset_components"][0].as_u64().unwrap(),
            seat_fields["reset_components"][1].as_u64().unwrap(),
        ];
        assert_eq!(
            components
                .iter()
                .map(|component| u64::from(component.index))
                .collect::<Vec<_>>(),
            expected_indices
        );
        world.sent(&[ready.index]);
        world.acknowledge(outcome(seat, true), at);
        world
            .queue_custom_mode_presentation(&scene, FIRST_TICK + 10, 0, at)
            .unwrap();
        let refresh = send(&mut world, cart);
        assert_eq!(
            cart_values(&world),
            crate::script_wire::Value::Array(Vec::new())
        );
        world
            .queue_custom_mode_presentation(&scene, FIRST_TICK + 11, 0, at)
            .unwrap();
        assert_eq!(
            cart_values(&world),
            crate::script_wire::Value::Array(Vec::new())
        );
        assert_eq!(cart_values(&late), expected);
        world.acknowledge(outcome(refresh, true), at);
        world
            .queue_custom_mode_presentation(&scene, FIRST_TICK + 12, 0, at)
            .unwrap();
        assert_eq!(cart_values(&world), expected);

        let finish = Duration::from_secs_f64(elapsed + 1.0);
        let Some(PvpObjectiveRuntime::Escort(round)) = scene.simulation_mut().pvp_objective_mut()
        else {
            panic!("missing prepared Escort round")
        };
        round.deadline = finish.as_secs_f64();
        round.advance(finish.as_secs_f64(), &[]);
        let finish_frame = FIRST_TICK + ((elapsed + 1.0) * 8.0) as u32;
        scene
            .simulation_mut()
            .sync_timed_objective(finish_frame, finish)
            .unwrap();
        scene.advance_custom_mode(finish, [0, 1]).unwrap();
        late.queue_custom_mode_presentation(&scene, finish_frame, 0, finish)
            .unwrap();
        assert_cart_activation(&late, cart, false);
        let snapshot = &late.objective_views[&cart].snapshot;
        let timeout = &settlement["defending_timeout"];
        assert_eq!(
            snapshot.instance_variables(1).unwrap()
                [&(settlement["latch"].as_u64().unwrap() as u32)],
            ScriptValue::Bool(timeout["settled"].as_bool().unwrap())
        );
        assert_eq!(
            snapshot
                .state_payload(1, settlement["animation"].as_u64().unwrap() as u16)
                .is_some(),
            timeout["animation_active"].as_bool().unwrap()
        );
        let withdrawal = send(&mut late, cart);
        late.acknowledge(outcome(Arc::clone(&withdrawal), false), finish);
        late.queue_custom_mode_presentation(&scene, finish_frame, 0, finish)
            .unwrap();
        let withdrawal_retry = send(&mut late, cart);
        assert!(Arc::ptr_eq(&withdrawal, &withdrawal_retry));
        late.acknowledge(outcome(withdrawal_retry, true), finish);
        count += 1;
    }
    assert_eq!(count, 6);
    assert!(slopes > 0);
}

#[test]
#[ignore = "requires the prepared 104319 payload placement and native graph catalog"]
fn prepared_payload_settlement_replicates_the_authored_animation() {
    use crate::script_wire::Value as ScriptValue;

    let case = cart_settlement_contract();
    let state = case["animation"].as_u64().unwrap() as u16;
    let latch = case["latch"].as_u64().unwrap() as u32;
    let remote = case["remote"].as_u64().unwrap() as usize;
    let completed = &case["arrival"];
    let dir = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = SceneAssets::load(&dir).unwrap();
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
#[ignore = "requires the prepared 104319 payload placement and native body graphs"]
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
    let dir = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = SceneAssets::load(&dir).unwrap();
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

fn start_payload_settlement_room(scene: &mut PreparedScene) -> (u32, Duration) {
    use crate::pvp_rules::ASSEMBLY_TIME;

    step_payload_settlement_room(scene, FIRST_TICK + 1, Duration::ZERO);
    step_payload_settlement_room(scene, FIRST_TICK + 2, ASSEMBLY_TIME);
    let round = scene.payload_round().unwrap();
    assert_eq!(round.phase, MatchPhase::Setup);
    let active_time = Duration::from_secs_f64(round.deadline);
    let active_frame = FIRST_TICK + 3;
    step_payload_settlement_room(scene, active_frame, active_time);
    assert_eq!(scene.payload_round().unwrap().phase, MatchPhase::Active);
    (active_frame, active_time)
}

#[test]
#[ignore = "requires the prepared 104319 payload placement and native body graphs"]
fn prepared_payload_advance_notifies_only_eligible_attacker_bodies() {
    use crate::{script_player::OwnerBodySpawn, script_wire::Value as ScriptValue};

    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/payload-body-advance-v1.json"
    ))
    .unwrap();
    let guid =
        |value: &serde_json::Value| orpheus_core::parse_guid(value.as_str().unwrap()).unwrap();
    let sender = &contract["sender"];
    let receiver = &contract["receiver"];
    let wait = receiver["wait_state"].as_u64().unwrap() as u16;
    let eligible = sender["eligible_attackers_variable"].as_u64().unwrap() as u32;
    let runtime = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let assets = SceneAssets::load(&runtime).unwrap();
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

fn step_payload_settlement_room(scene: &mut PreparedScene, frame: u32, now: Duration) {
    scene.advance_custom_mode(now, [1, 1]).unwrap();
    let (room, queries) = scene.bot_simulation();
    room.finish_tick(&queries, frame, now).unwrap();
}
