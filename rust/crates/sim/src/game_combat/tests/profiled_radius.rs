use super::{placed_radius::tracker_bundle, *};
use crate::script_init::WorldSpatial as _;
use crate::{
    collision_cache::{CollisionCache, Mesh, Placement, Shape, Triangle},
    collision_scene::BreakableState,
    game_clock::FIRST_TICK,
    pvp_mode::{FIRST_ATTACKING_TEAM, FIRST_DEFENDING_TEAM, MODE_ESCORT, START_IMMEDIATELY},
    room_primitives::MAP_ENTITY_BIT,
    room_script_world::{
        RoomScriptWorld,
        components::{RoomPublicationSubject, ScriptEnvResource},
    },
    script_graph::GraphStore,
    script_init::{Component, MAX_INIT_WORK, Root, Site},
    script_runtime::FRAME_MS,
    script_wire::{Value, Variables},
};
use serde_json::{Value as Json, json};

#[test]
#[ignore = "tier:t3a-runtime: requires a derived 104319 Dorado room and cart sight profile"]
fn prepared_escort_cart_tracker_queries_the_room_frame() {
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let maps = crate::test_support::runtime::shared_runtime_104319().maps();
    let map = maps
        .game_map(0x0800_0000_0000_02c3, MODE_ESCORT, "Escort", false, &[6, 6])
        .unwrap();
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let round = scene.payload_round().unwrap();
    let wire = MAP_ENTITY_BIT | round.payload_placeable.unwrap();
    let pivot = round.pose().position;
    let [x, y, z] = pivot;
    let center = [x, y + 2.0, z];
    let graphs = Arc::clone(
        &scene
            .simulation()
            .world
            .resource::<ScriptEnvResource>()
            .graphs,
    );
    let cart = graphs.graph(0x1225).unwrap();
    let tracker = cart.state(83).unwrap();
    let profile = tracker.radius_sight_profile().unwrap();
    let mask = graphs.static_sight_mask(profile).unwrap();
    let radius = 7.0;
    let mut root = Root::scoped(1, cart.index, Arc::new([tracker.pos].into_iter().collect()));
    root.variables.insert(2272, Value::Float(radius));

    let body_template = scene.heroes().get(SOLDIER).unwrap().body;
    let rays = scene.test_combat_rays();
    let feet = (0..8)
        .find_map(|index| {
            let angle = f64::from(index) * std::f64::consts::FRAC_PI_4;
            let feet = [x + 4.0 * angle.cos(), y + 1.0, z + 4.0 * angle.sin()];
            let mover = scene
                .player_spawn_mover_at(body_template, 1, feet, 0)
                .unwrap();
            let (height, radius) = mover.capsule();
            let pose = TargetPose {
                feet: mover.pose().position,
                height,
                radius,
                eye: mover.eye_height(),
            };
            HurtPose::from(pose)
                .nearest_surface(center, center)?
                .visible(|direction, reach| {
                    rays.cast_ray(center, direction, reach, mask)
                        .map(|hit| hit.map(|hit| hit.distance))
                })
                .ok()?
                .then_some(feet)
        })
        .expect("visible point in the authored ball");
    let mut bodies = Vec::new();
    // State 83 is the attacking tracker when the initial defending team attacks.
    for (team, entity, owner) in [
        (FIRST_DEFENDING_TEAM, 0xa000_0101, 0xa000_0100),
        (FIRST_ATTACKING_TEAM, 0xa000_0201, 0xa000_0200),
    ] {
        let id = BodyId {
            entity,
            generation: 1,
        };
        let mover = scene
            .player_spawn_mover_at(body_template, team, feet, 0)
            .unwrap();
        scene
            .simulation_mut()
            .spawn_player_body(PlayerBodyState::new(
                id, owner, 0, team, SOLDIER, mover, None, FIRST_TICK, None,
            ))
            .unwrap();
        bodies.push(id);
    }

    let room = scene.simulation_mut();
    let subject = room
        .world
        .spawn(RoomPublicationSubject {
            wire,
            position: Some(pivot),
        })
        .id();
    let spatial = room.capture_spatial_frame(FIRST_TICK).unwrap().unwrap();
    let visible: Vec<_> = spatial
        .profiled_radius_targets(&graphs, wire, center, radius, profile)
        .expect("authored cart sight query")
        .into_iter()
        .map(|target| target.entity)
        .collect();
    assert_eq!(visible, [bodies[0].entity, bodies[1].entity]);
    room.world.resource_mut::<ScriptEnvResource>().spatial_frame = Some(spatial);
    let mut host = RoomScriptWorld::new(&mut room.world, subject);
    let mut vm = Component::start(
        graphs,
        wire,
        Variables::new(),
        vec![root],
        FIRST_TICK,
        &mut host,
        MAX_INIT_WORK,
    )
    .unwrap();
    vm.set_host_state_active(1, 83, true, &mut host).unwrap();
    vm.run_now(&mut host).unwrap();
    let snapshot = vm.snapshot().unwrap();
    assert!(
        snapshot.diagnostics.is_empty(),
        "{:?}",
        snapshot.diagnostics
    );
    assert_eq!(
        snapshot.instances[&1].variables[&6815],
        Value::Array(vec![Value::Entity(bodies[0].entity)])
    );
}

const PROFILE: &str = "0x06900000000000AA";
const OTHER_PROFILE: u64 = 0x0690_0000_0000_00ab;
const DEFAULT_RECEIVER_BODY: u64 = 0x0400_0000_0000_0042;
const OVERRIDE_RECEIVER_BODY: u64 = 0x0400_0000_0000_0043;

#[test]
fn placed_profiled_tracker_reads_frozen_static_and_dynamic_sight() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-room-profiled-sight-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let (radius, placement) = (
        input["radius"].as_u64().unwrap(),
        input["breakable_placement"].as_u64().unwrap() as usize,
    );
    let ground = profiled_sight_scene(input, placement);
    let breakables = Arc::new(BreakableState::new());
    let bots = fixture_bots();
    let wires: Vec<u32> = bots.iter().map(|bot| bot.entity).collect();
    let mut room = RoomSimulation::new(bots).unwrap();
    for (wire, position) in wires.iter().zip(input["positions"].as_array().unwrap()) {
        let entity = room.actors_index().by_wire[wire];
        room.world.get_mut::<BotState>(entity).unwrap().bot.position =
            serde_json::from_value(position.clone()).unwrap();
    }
    room.enable_spatial_queries(false, Arc::new(ground), RoomSpatialNeeds::Queries);
    room.set_breakables(Arc::clone(&breakables));
    let wire = MAP_ENTITY_BIT | 12;
    let subject = room
        .world
        .spawn(RoomPublicationSubject {
            wire,
            position: Some([0.0; 3]),
        })
        .id();
    let graphs = profiled_tracker_graph(radius);
    room.world
        .insert_resource(ScriptEnvResource::new(Arc::clone(&graphs), 0));
    let site = Site {
        entity: wire,
        instance: 1,
        graph: 1,
        node: Some(1),
    };
    let mut vm = Component::start(
        graphs,
        wire,
        Variables::new(),
        vec![Root::new(1, 1)],
        0,
        &mut RoomScriptWorld::new(&mut room.world, subject),
        MAX_INIT_WORK,
    )
    .unwrap();
    let capture = |room: &mut RoomSimulation, tick| {
        let frame = room.capture_spatial_frame(tick).unwrap().unwrap();
        room.world.resource_mut::<ScriptEnvResource>().spatial_frame = Some(frame);
    };
    let frame_start = |tick: u32| u64::from(tick) * FRAME_MS;
    let check = |room: &mut RoomSimulation, vm: &mut Component, tick, case: &str| {
        vm.advance_clock(
            frame_start(tick),
            &mut RoomScriptWorld::new(&mut room.world, subject),
        )
        .unwrap();
        let snapshot = vm.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{:?}",
            snapshot.diagnostics
        );
        let expected = contract["expected"][case]
            .as_array()
            .unwrap()
            .iter()
            .map(|index| Value::Entity(wires[index.as_u64().unwrap() as usize]))
            .collect();
        assert_eq!(
            snapshot.instances[&1].variables[&10],
            Value::Array(expected),
            "{case}"
        );
    };
    capture(&mut room, 1);
    breakables.mark_broken(placement);
    check(&mut room, &mut vm, 1, "intact_at_capture");
    // The alternate authored mask misses the same panel.
    let alternate = RoomScriptWorld::new(&mut room.world, subject)
        .profiled_radius_targets(
            site,
            frame_start(1),
            [0.0, 2.0, 0.0],
            radius as f64,
            OTHER_PROFILE,
        )
        .unwrap();
    assert_eq!(
        alternate
            .into_iter()
            .map(|target| target.entity)
            .collect::<Vec<_>>(),
        [wires[0]]
    );
    capture(&mut room, 2);
    check(&mut room, &mut vm, 2, "broken");
    let pet = next_pet_wire_id();
    let position = serde_json::from_value(input["receiver_position"].clone()).unwrap();
    room.spawn_room_pet(
        91,
        1,
        pet,
        DEFAULT_RECEIVER_BODY,
        None,
        position,
        0,
        Some(100.0),
        None,
        3,
    );
    assert!(room.pet(pet).is_some());
    check(&mut room, &mut vm, 3, "missing_sample");
    capture(&mut room, 4);
    room.despawn_room_pet(pet);
    check(&mut room, &mut vm, 4, "receiver_alive_at_capture");
    let pet = next_pet_wire_id();
    room.spawn_room_pet(
        91,
        1,
        pet,
        OVERRIDE_RECEIVER_BODY,
        None,
        position,
        0,
        Some(100.0),
        None,
        5,
    );
    assert!(room.pet(pet).is_some());
    capture(&mut room, 5);
    check(&mut room, &mut vm, 5, "explicit_empty_override");
}

fn profiled_tracker_graph(radius: u64) -> Arc<GraphStore> {
    let mut bundle = tracker_bundle(radius, true);
    let fields = &mut bundle["graphs"][0]["nodes"][1]["fields"];
    let full_angle = json!({"$": "STUConfigVarFloat", "m_value": 360.0});
    for key in ["m_E46A19A3", "m_A30B383E", "m_D45E22FA"] {
        fields[key] = full_angle.clone();
    }
    fields["m_DD792FF0"] = json!(1);
    fields["m_D59188D5"] = json!({
        "$": "STU_919FD47C", "m_configVars": [{"$": "STU_B5A0CAF0"}],
        "m_expression": {"m_D99EF254": [0.0, 2.0], "m_opcodes": [14,0,6,0,6,1,6,0,58,23,0]}
    });
    fields["m_3D667CE3"] = json!({
        "$": "STUConfigVarFilter", "m_C1903771": {"$": "STU_20DB8AB5", "m_C1903771": PROFILE}
    });
    bundle["static_sight_masks"] = json!({
        (PROFILE): MOVER_CATEGORY, "0x06900000000000AB": 0x0200
    });
    bundle["ray_receiver_catalog"] = json!({
        "bindings": {
            (format!("0x{DEFAULT_RECEIVER_BODY:016X}")): "0x0E900000000000D0",
            (format!("0x{OVERRIDE_RECEIVER_BODY:016X}")): "0x0E900000000000D1"
        },
        "receivers": {
            "0x0E900000000000D0": {"default": [0, 13], "overrides": {}},
            "0x0E900000000000D1": {"default": [0, 13], "overrides": {(PROFILE): [0, 0]}}
        }
    });
    Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap())
}

fn profiled_sight_scene(input: &Json, placement: usize) -> CollisionScene {
    let cache = CollisionCache {
        header: serde_json::from_value(json!({
            "meshes": [], "hulls": 0, "models": 1, "placements": 1, "identifiers": [],
            "breakable_model_shapes": {"0": [0]}, "breakable_placement_ids": {"0": placement}
        }))
        .unwrap(),
        meshes: vec![],
        hulls: vec![],
        models: vec![vec![Shape::Mesh {
            mask: MOVER_CATEGORY,
            mesh: Mesh {
                vertices: serde_json::from_value(input["wall_vertices"].clone()).unwrap(),
                triangles: vec![Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: MOVER_CATEGORY,
                    surface: 0,
                }],
            },
        }]],
        placements: vec![Placement {
            model: 0,
            group: 0,
            translation: [0.0; 3],
            scale: [1.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
        }],
    };
    CollisionScene::movement_probe(&cache, &Default::default()).unwrap()
}
