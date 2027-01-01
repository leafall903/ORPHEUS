use super::*;
use crate::script_init::WorldSpatial as _;
use crate::{
    collision_cache::{CollisionCache, Mesh, Triangle},
    game_clock::FIRST_TICK,
    game_replication::BodyId,
    pvp_mode::{MODE_ASSAULT, START_IMMEDIATELY},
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
fn placed_radius_tracks_visible_actors_from_the_room_frame() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-placed-radius-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let ground = Arc::new(collision_with_wall(&input["wall"]));
    let positions: Vec<[f64; 3]> =
        serde_json::from_value(input["first_actor_positions"].clone()).unwrap();

    for (visible, expected) in [(true, "with_sight"), (false, "without_sight")] {
        let expected: Vec<Vec<usize>> =
            serde_json::from_value(contract["expected"][expected].clone()).unwrap();
        assert_eq!(positions.len(), expected.len());

        let bots = fixture_bots();
        let wires: Vec<u32> = bots.iter().map(|bot| bot.entity).collect();
        let mut room = RoomSimulation::new(bots).unwrap();
        room.enable_spatial_queries(false, Arc::clone(&ground), RoomSpatialNeeds::Queries);
        let first = room.actors_index().by_wire[&wires[0]];
        let graphs = tracker_graph(input["radius"].as_u64().unwrap(), visible);
        let wire = MAP_ENTITY_BIT | 12;
        let subject = room
            .world
            .spawn(RoomPublicationSubject {
                wire,
                position: Some(serde_json::from_value(input["pivot"].clone()).unwrap()),
            })
            .id();
        room.world
            .insert_resource(ScriptEnvResource::new(Arc::clone(&graphs), 0));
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
        let variables = &vm.snapshot().unwrap().instances[&1].variables;
        assert!(!variables.contains_key(&10) && !variables.contains_key(&11));

        let site = Site {
            entity: wire,
            instance: 1,
            graph: 1,
            node: Some(1),
        };
        for (frame, (position, expected)) in (1..).step_by(2).zip(positions.iter().zip(expected)) {
            room.world.get_mut::<BotState>(first).unwrap().bot.position = *position;
            let spatial = room.capture_spatial_frame(frame).unwrap().unwrap();
            let mut env = room.world.resource_mut::<ScriptEnvResource>();
            env.frame = frame;
            env.spatial_frame = Some(spatial);
            let mut host = RoomScriptWorld::new(&mut room.world, subject);
            let start_ms = u64::from(frame) * FRAME_MS;
            let next_ms = start_ms + FRAME_MS;
            assert_eq!(host.placed_radius_sample(site, start_ms - 1), Some(false));
            assert_eq!(host.placed_radius_sample(site, start_ms), Some(true));
            assert_eq!(host.placed_radius_sample(site, next_ms - 1), Some(true));
            assert_eq!(host.placed_radius_sample(site, next_ms), Some(false));
            vm.advance_frame(frame, &mut host).unwrap();
            let expected: Vec<_> = expected
                .into_iter()
                .map(|index| Value::Entity(wires[index]))
                .collect();
            assert_targets(&vm, expected.clone());
            // The next VM frame has no new spatial capture. Its stale sample
            // cannot change the measured list or trigger a new entry.
            vm.advance_frame(
                frame + 1,
                &mut RoomScriptWorld::new(&mut room.world, subject),
            )
            .unwrap();
            assert_targets(&vm, expected);
        }
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires the 104319 route notification graph"]
fn prepared_route_notification_tracker_applies_authored_actor_masks() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-placed-radius-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let binding = &contract["authored_notification_tracker"];
    let graph_id = orpheus_core::parse_guid(binding["graph"].as_str().unwrap()).unwrap() as u32;
    let radius = binding["radius_variable"].as_u64().unwrap() as u32;
    let targets = binding["targets_variable"].as_u64().unwrap() as u32;
    let count = binding["count_variable"].as_u64().unwrap() as u32;
    let _directory = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let graph = graphs.graph(graph_id).unwrap();

    let teams: [u8; 2] = serde_json::from_value(binding["actor_teams"].clone()).unwrap();
    let positions: [[f64; 3]; 2] =
        serde_json::from_value(binding["actor_positions"].clone()).unwrap();
    let bots = fixture_bots_at(teams.into_iter().zip(positions));
    let wires: Vec<u32> = bots.iter().map(|bot| bot.entity).collect();
    let mut room = RoomSimulation::new(bots).unwrap();
    room.enable_spatial_queries(
        false,
        Arc::new(collision_with_wall(&input["wall"])),
        RoomSpatialNeeds::Queries,
    );
    let wire = MAP_ENTITY_BIT | 12;
    let subject = room
        .world
        .spawn(RoomPublicationSubject {
            wire,
            position: Some(serde_json::from_value(input["pivot"].clone()).unwrap()),
        })
        .id();
    let frame = 1;
    let sample = room.capture_spatial_frame(frame).unwrap().unwrap();
    let mut env = ScriptEnvResource::new(Arc::clone(&graphs), 0);
    env.frame = frame;
    env.spatial_frame = Some(sample);
    room.world.insert_resource(env);

    for case in binding["cases"].as_array().unwrap() {
        let state = case["state"].as_u64().unwrap() as u16;
        let tracker = graph.state(usize::from(state)).unwrap();
        assert_eq!(
            tracker.field("m_filter.m_1E14CCA8").and_then(Json::as_u64),
            case["required_mask"].as_u64()
        );
        let mut root = Root::scoped(
            1,
            graph.index,
            Arc::new([tracker.pos].into_iter().collect()),
        );
        root.variables
            .insert(radius, Value::Integer(input["radius"].as_i64().unwrap()));
        let mut host = RoomScriptWorld::new(&mut room.world, subject);
        let mut vm = Component::start(
            Arc::clone(&graphs),
            wire,
            Variables::new(),
            vec![root],
            frame,
            &mut host,
            MAX_INIT_WORK,
        )
        .unwrap();
        vm.set_host_state_active(1, state, true, &mut host).unwrap();
        vm.run_now(&mut host).unwrap();
        let snapshot = vm.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{:?}",
            snapshot.diagnostics
        );
        let expected = case["actors"].as_array().unwrap();
        let variables = &snapshot.instances[&1].variables;
        let observed = match &variables[&targets] {
            Value::Array(values) => values,
            value => panic!("expected a target list, got {value:?}"),
        };
        assert_eq!(observed.len(), expected.len());
        for actor in expected {
            assert!(observed.contains(&Value::Entity(wires[actor.as_u64().unwrap() as usize])));
        }
        assert_eq!(variables[&count], Value::Integer(expected.len() as i64));
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires a derived 104319 Paris collision scene"]
fn prepared_paris_placement_tracks_the_attacker_at_spawn() {
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let maps = crate::test_support::runtime::shared_runtime_104319().maps();
    let map = maps
        .game_map(
            0x0800_0000_0000_0891,
            MODE_ASSAULT,
            "Assault",
            false,
            &[6, 6],
        )
        .unwrap();
    let (spawn, _) = map.spawn_point(1, 1).unwrap();
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let body_template = scene.heroes().get(SOLDIER).unwrap().body;
    let body = BodyId {
        entity: 0xA000_0201,
        generation: 1,
    };
    let mover = scene
        .player_spawn_mover_at(body_template, 1, spawn, 0)
        .unwrap();
    scene
        .simulation_mut()
        .spawn_player_body(PlayerBodyState::new(
            body,
            0xA000_0200,
            0,
            1,
            SOLDIER,
            mover,
            None,
            FIRST_TICK,
            None,
        ))
        .unwrap();
    let wire = MAP_ENTITY_BIT | 569;
    // The test supplies the measured pivot until voice bindings are derived.
    let subject = scene
        .simulation_mut()
        .world
        .spawn(RoomPublicationSubject {
            wire,
            position: Some([27.405363, 12.003187, -80.611595]),
        })
        .id();
    let mut vm = Component::start(
        tracker_graph(5, true),
        wire,
        Variables::new(),
        vec![Root::new(1, 1)],
        0,
        &mut RoomScriptWorld::new(&mut scene.simulation_mut().world, subject),
        MAX_INIT_WORK,
    )
    .unwrap();

    for (offset, x, targets) in [
        (2, 20.0, vec![]),
        (3, 0.0, vec![Value::Entity(body.entity)]),
    ] {
        let [sx, sy, sz] = spawn;
        let mover = scene
            .player_spawn_mover_at(body_template, 1, [sx + x, sy, sz], 0)
            .unwrap();
        let room = scene.simulation_mut();
        room.player_body_mut(body).unwrap().mover = mover;
        let frame = FIRST_TICK + offset;
        let spatial = room.capture_spatial_frame(frame).unwrap().unwrap();
        let mut env = room.world.resource_mut::<ScriptEnvResource>();
        env.frame = frame;
        env.spatial_frame = Some(spatial);
        vm.advance_frame(frame, &mut RoomScriptWorld::new(&mut room.world, subject))
            .unwrap();
        assert_targets(&vm, targets);
    }
}

fn assert_targets(vm: &Component, targets: Vec<Value>) {
    let snapshot = vm.snapshot().unwrap();
    assert!(
        snapshot.diagnostics.is_empty(),
        "{:?}",
        snapshot.diagnostics
    );
    let instance = snapshot.instances.values().next().unwrap();
    assert_eq!(
        instance.variables.get(&11),
        Some(&Value::Integer(targets.len() as i64))
    );
    assert_eq!(instance.variables.get(&10), Some(&Value::Array(targets)));
}

fn tracker_graph(radius: u64, visible: bool) -> Arc<GraphStore> {
    let bundle = tracker_bundle(radius, visible);
    Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap())
}

pub(super) fn tracker_bundle(radius: u64, visible: bool) -> Json {
    json!({
        "version": 1, "bodies": {}, "missing": [],
        "graphs": [{
            "index": 1, "items": 2, "states": [1], "entries": [0], "remote": [],
            "sync_vars": [], "containers": {}, "unknown_nodes": [], "fields": {},
            "header": {
                "m_nodesBitCount": 2, "m_statesBitCount": 2,
                "m_remoteSyncNodesBitCount": 1, "m_syncVarsBitCount": 1
            },
            "nodes": [
                {"pos": 0, "rid": 0, "uid": 0, "remote": -1, "class": "STUStatescriptEntry",
                 "client_only": false, "server_only": false,
                 "fields": {"m_outPlug": {"$": "Plug", "links": [[1, "m_beginPlug"]]}}},
                {"pos": 1, "rid": 1, "uid": 1, "state": 0, "remote": -1,
                 "client_only": false, "server_only": false,
                 "class": "STUStatescriptStateTrackTargets", "fields": {
                     "m_2BBEEAB8": 1, "m_DD792FF0": 4, "m_08285CD6": 1, "m_0297060F": 1,
                     "m_32AFE9AA": u8::from(visible),
                     "m_8DCA77B6": {"$": "STU_B5A0CAF0"},
                     "m_radius": {"$": "STUConfigVarInt", "m_value": radius},
                     "m_filter": {"$": "STUConfigVarFilter", "m_84065FD1": 1},
                     "m_8A2905A0": {"$": "STUConfigVarDynamic", "m_identifier": 10},
                     "m_1B89EA79": {"$": "STUConfigVarDynamic", "m_identifier": 11}
                 }}
            ]
        }]
    })
}

fn collision_with_wall(vertices: &Json) -> CollisionScene {
    let cache = CollisionCache {
        header: serde_json::from_value(json!({
            "meshes": [[3, 1]], "hulls": 0, "models": 0, "placements": 0, "identifiers": []
        }))
        .unwrap(),
        meshes: vec![Mesh {
            vertices: serde_json::from_value(vertices.clone()).unwrap(),
            triangles: vec![Triangle {
                corners: [0, 2, 1],
                wings: [-1; 3],
                mask: MOVER_CATEGORY,
                surface: 0,
            }],
        }],
        hulls: Vec::new(),
        models: Vec::new(),
        placements: Vec::new(),
    };
    CollisionScene::movement_probe(&cache, &Default::default()).unwrap()
}
