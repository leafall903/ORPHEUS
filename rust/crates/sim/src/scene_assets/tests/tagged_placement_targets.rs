use std::collections::BTreeSet;

use super::*;
use crate::{
    game_content::TaggedPlacementPosition,
    pvp_mode::START_IMMEDIATELY,
    room_primitives::MAP_ENTITY_BIT,
    room_script_world::{
        RoomScriptWorld,
        components::{RoomPublicationSubject, RoomTaggedPlacements, ScriptEnvResource},
    },
    script_expr::{Scope, Variable},
    script_graph::asset_guid,
    script_init::{Component, MAX_INIT_WORK, RoomMessage, RoomPublication, Root},
    script_wire::{Value, Variables},
    world::GAME_MODE_ENTITY,
};
use serde_json::{Value as Json, json};

fn fixture() -> Json {
    serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-tagged-placement-radius-v1.json"
    ))
    .unwrap()
}

#[test]
fn tagged_placement_tracker_uses_authored_radius_and_room_index() {
    let fixture = fixture();
    let input = &fixture["input"];
    let placements: Vec<TaggedPlacementPosition> =
        serde_json::from_value(input["placements"].clone()).unwrap();
    let owner = MAP_ENTITY_BIT | input["owner_placeable"].as_u64().unwrap() as u32;
    let output = Variable {
        scope: Scope::Instance,
        id: input["output"].as_u64().unwrap() as u32,
    };
    let owner_id = json!({"$": "STU_B5A0CAF0"});
    let nodes = json!([
        {"pos":0,"rid":0,"uid":0,"remote":-1,"state":null,"server_only":false,"client_only":false,
         "class":"STUStatescriptEntry","fields":{"m_outPlug":{"$":"Plug","links":[[1,"m_beginPlug"]]}}},
        {"pos":1,"rid":1,"uid":1,"remote":-1,"state":0,"server_only":false,"client_only":false,
         "class":"STUStatescriptStateTrackTargets","fields":{
            "m_2BBEEAB8":1,"m_DD792FF0":3,"m_08285CD6":1,"m_8DCA77B6":owner_id,
            "m_radius":{"$":"STUConfigVarInt","m_value":input["radius"]},
            "m_8A2905A0":{"$":"STUConfigVarDynamic","m_identifier":output.id,"m_60DB8F99":0},
            "m_filter":{"$":"STUConfigVarFilter","m_9C7BD8B8":{
                "$":"STU_357DABBB","m_7D7C86A1":input["tag"]}},
            "m_84E5DE4E":{"$":"STU_7658FFA9","m_position":owner_id,
                "m_2AFC083F":{"$":"STUConfigVarInt","m_value":input["limit"]},
                "m_ABC68B33":{"$":"STUConfigVarInt","m_value":0}}
         }}
    ]);
    let graph = json!({"version":1,"bodies":{},"missing":[],"graphs":[{
        "index":13,"items":2,"entries":[0],"states":[1],"remote":[],"sync_vars":[],
        "containers":{},"unknown_nodes":[],"fields":{},
        "header":{
            "m_nodesBitCount":2,"m_statesBitCount":2,
            "m_remoteSyncNodesBitCount":2,"m_syncVarsBitCount":2
        },
        "nodes":nodes
    }]});
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&graph).unwrap()).unwrap());
    let mut world = bevy_ecs::world::World::new();
    world.insert_resource(ScriptEnvResource::new(Arc::clone(&graphs), 0));
    world.insert_resource(RoomTaggedPlacements::new(&placements));
    for (center, expected) in [
        ("center", "placeables"),
        ("empty_center", "empty_placeables"),
    ] {
        let subject = world
            .spawn(RoomPublicationSubject {
                wire: owner,
                position: Some(serde_json::from_value(input[center].clone()).unwrap()),
            })
            .id();
        let mut host = RoomScriptWorld::new(&mut world, subject);
        let vm = Component::start(
            Arc::clone(&graphs),
            owner,
            Variables::new(),
            vec![Root::new(1, 13)],
            0,
            &mut host,
            MAX_INIT_WORK,
        )
        .unwrap();
        let snapshot = vm.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{:?}",
            snapshot.diagnostics
        );
        let placeables: Vec<u32> =
            serde_json::from_value(fixture["expected"][expected].clone()).unwrap();
        let ids = placeables
            .into_iter()
            .map(|id| Value::Entity(MAP_ENTITY_BIT | id))
            .collect();
        assert_eq!(vm.resolved_variable(1, output), Some(Value::Array(ids)));
        world.despawn(subject);
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires a derived 104319 runtime with tagged placement positions"]
fn prepared_capture_points_publish_only_their_authored_outline_recipients() {
    let fixture = fixture();
    let contract = &fixture["prepared_room"];
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let graph_id = contract["graph"].as_u64().unwrap() as u32;
    let tracker = contract["tracker_state"].as_u64().unwrap() as u16;
    let publisher = contract["publisher_state"].as_u64().unwrap() as u16;
    let subscription = contract["subscription_state"].as_u64().unwrap() as u16;
    let provider = asset_guid(&contract["provider"]).unwrap();
    let topic = asset_guid(&contract["message"]).unwrap();
    let graph = assets.graphs.graph(graph_id).unwrap();
    let nodes = Arc::new(BTreeSet::from([
        graph.state(usize::from(subscription)).unwrap().pos,
        graph.state(usize::from(tracker)).unwrap().pos,
        graph.state(usize::from(publisher)).unwrap().pos,
    ]));
    for case in contract["maps"].as_array().unwrap() {
        let map = catalog
            .game_map(
                asset_guid(&case["map"]).unwrap(),
                asset_guid(&case["mode"]).unwrap(),
                "Test",
                false,
                &[6, 6],
            )
            .unwrap();
        let points = map.objectives.clone();
        let mode_graph = assets
            .graphs
            .mode_scripts(map.mode_guid)
            .unwrap()
            .graph
            .unwrap();
        let mode_graph = assets.graphs.graph(mode_graph).unwrap();
        let setup = &contract["mode_setup"];
        let mode_state = setup["publisher_state"].as_u64().unwrap() as u16;
        let mode_node = mode_graph.state(usize::from(mode_state)).unwrap();
        assert_eq!(mode_node.literal_game_message_id(), Some(provider));
        let target_variable = setup["point_variable"].as_u64().unwrap() as u32;
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let world = &mut scene.simulation_mut().world;
        let expected: Vec<[u32; 2]> =
            serde_json::from_value(case["point_outline"].clone()).unwrap();
        for [point, outline] in expected {
            let placement = points
                .iter()
                .find(|row| row.placeable == Some(point))
                .unwrap();
            assert!(
                placement
                    .script_bindings
                    .iter()
                    .any(|binding| binding.graph == graph_id)
            );
            let owner = MAP_ENTITY_BIT | point;
            let mode_subject = world
                .spawn(RoomPublicationSubject {
                    wire: GAME_MODE_ENTITY,
                    position: None,
                })
                .id();
            let mode_publications = {
                let mut host = RoomScriptWorld::new(world, mode_subject);
                let mut root = Root::scoped(
                    1,
                    mode_graph.index,
                    Arc::new(BTreeSet::from([mode_node.pos])),
                );
                root.variables.extend(Variables::from([
                    (target_variable, Value::Entity(owner)),
                    (7901, Value::Integer(0)),
                    (12129, Value::Null),
                    (12384, Value::Null),
                    (12391, Value::Float(0.0)),
                ]));
                let mut mode = Component::start(
                    Arc::clone(&assets.graphs),
                    GAME_MODE_ENTITY,
                    Variables::new(),
                    vec![root],
                    0,
                    &mut host,
                    MAX_INIT_WORK,
                )
                .unwrap();
                mode.set_host_state_active(1, mode_state, true, &mut host)
                    .unwrap();
                let publications = mode.room_publications(&mut host).unwrap();
                assert!(mode.snapshot().unwrap().diagnostics.is_empty());
                publications
            };
            world.despawn(mode_subject);
            let [mode_publication] = mode_publications.as_slice() else {
                panic!("expected only the authored setup publication: {mode_publications:?}");
            };
            assert_eq!(mode_publication.source.entity, GAME_MODE_ENTITY);
            assert_eq!(mode_publication.recipients.as_deref(), Some(&[owner][..]));
            assert_eq!(mode_publication.message.id, provider);
            let repeated_slot = setup["repeated_slot"].as_u64().unwrap() as u32;
            assert_eq!(
                mode_publication.message.parameters.get(&repeated_slot),
                Some(&Value::Float(setup["repeated_value"].as_f64().unwrap()))
            );
            assert_eq!(
                mode_publication.message.parameters.len() as u64,
                setup["distinct_slots"].as_u64().unwrap()
            );
            let subject = world
                .spawn(RoomPublicationSubject {
                    wire: owner,
                    position: Some(placement.position),
                })
                .id();
            let mut host = RoomScriptWorld::new(world, subject);
            let mut root = Root::scoped(1, graph_id, Arc::clone(&nodes));
            root.variables.extend(Variables::from([
                (9847, Value::Bool(false)),
                (9850, Value::Float(0.0)),
                (9878, Value::Integer(1)),
            ]));
            let mut vm = Component::start(
                Arc::clone(&assets.graphs),
                owner,
                Variables::new(),
                vec![root],
                0,
                &mut host,
                MAX_INIT_WORK,
            )
            .unwrap();
            vm.set_host_state_active(1, subscription, true, &mut host)
                .unwrap();
            let mut activation = RoomPublication {
                source: Site {
                    entity: GAME_MODE_ENTITY,
                    graph: 0,
                    instance: 1,
                    node: None,
                },
                started_ms: 0,
                recipients: Some(vec![MAP_ENTITY_BIT | outline]),
                message: RoomMessage {
                    id: provider,
                    parameters: Variables::from([(0x440, Value::Bool(false))]),
                },
            };
            vm.reconcile_room_publications(std::slice::from_ref(&activation), &mut host)
                .unwrap();
            assert!(vm.room_publications(&mut host).unwrap().is_empty());
            activation.recipients = Some(vec![owner]);
            vm.reconcile_room_publications(&[activation], &mut host)
                .unwrap();
            let publications = vm.room_publications(&mut host).unwrap();
            assert_eq!(publications.len(), 1);
            let publication = &publications[0];
            assert_eq!(publication.source.entity, owner);
            assert_eq!(publication.message.id, topic);
            assert_eq!(
                publication.recipients.as_deref(),
                Some(&[MAP_ENTITY_BIT | outline][..])
            );
            assert_eq!(
                publication.message.parameters.get(&0x440),
                Some(&Value::Bool(false))
            );
            vm.reconcile_room_publications(&[], &mut host).unwrap();
            assert!(vm.room_publications(&mut host).unwrap().is_empty());
            vm.reconcile_room_publications(&mode_publications, &mut host)
                .unwrap();
            let publications = vm.room_publications(&mut host).unwrap();
            let [publication] = publications.as_slice() else {
                panic!("expected an outline publication after authored setup");
            };
            assert_eq!(publication.source.entity, owner);
            assert_eq!(publication.message.id, topic);
            assert_eq!(
                publication.recipients.as_deref(),
                Some(&[MAP_ENTITY_BIT | outline][..])
            );
            assert_eq!(
                publication.message.parameters.get(&0x440),
                Some(&Value::Bool(true))
            );
            vm.reconcile_room_publications(&[], &mut host).unwrap();
            assert!(vm.room_publications(&mut host).unwrap().is_empty());
            assert!(vm.snapshot().unwrap().diagnostics.is_empty());
            world.despawn(subject);
        }
    }
}
