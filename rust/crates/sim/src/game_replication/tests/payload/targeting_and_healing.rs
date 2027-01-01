use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires a freshly derived 104319 runtime with tracker sight masks"]
fn prepared_escort_and_hybrid_rooms_load_cart_sight_masks() {
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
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
        // Authentic 104319 static ray flags (m_1E5EEC85 | m_breakable = 0x1080 = 4224).
        assert_eq!(graphs.static_ray_category(shared_profile), Some(0x1080));
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires a freshly derived 104319 runtime with ray receiver definitions"]
fn prepared_escort_room_resolves_authored_ray_receivers() {
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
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
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Dorado room"]
fn prepared_payload_samples_authored_wide_and_eligible_targets() {
    use crate::script_wire::Value as ScriptValue;

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/payload-room-tracking-v1.json"
    ))
    .unwrap();
    let input = &fixture["input"];
    let expected = &fixture["expected"];
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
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

pub(in crate::game_replication::tests) fn cart_visible_feet(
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
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Dorado room"]
fn prepared_payload_heals_both_authored_attacker_lists() {
    use crate::{
        script_wire::Value as ScriptValue,
        vitals::{Death, Vitals},
    };

    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/payload-cart-healing-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let guid = |key| orpheus_core::parse_guid(input[key].as_str().unwrap()).unwrap();
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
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
