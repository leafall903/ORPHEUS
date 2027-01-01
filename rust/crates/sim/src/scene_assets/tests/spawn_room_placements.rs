use super::*;
use crate::script_init::WorldSpatial as _;
use crate::{
    game_content::{AreaScriptPlacement, MapCatalog, PRACTICE_RANGE_MAP},
    pvp_mode::{MODE_ASSAULT, MODE_CONTROL, MODE_ESCORT, MODE_HYBRID, START_IMMEDIATELY},
    room_primitives::{MAP_ENTITY_BIT, ObbTrigger},
    room_script_world::{
        RoomScriptWorld,
        components::{PlacementAreas, RoomPublicationSubject, RoomSpawnTags, ScriptEnvResource},
    },
    script_expr::{EvalError, Scope, Variable},
    script_init::{Component, Issue, MAX_INIT_WORK, Root, Site},
    script_wire::{Value, Variables},
    world::GAME_MODE_ENTITY,
};
use serde_json::{Value as Json, json};

#[test]
fn placed_spawn_tags_follow_mode_and_leave_area_queries_scoped() {
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/room-spawn-placement-tags-v1.json"
    ))
    .unwrap();
    let input = &fixture["input"];
    let expected = &fixture["expected"];
    let catalog = MapCatalog::from_json(&input["map_catalog"].to_string()).unwrap();
    let tag = input["tag"].as_u64().unwrap();
    let areas: Vec<AreaScriptPlacement> = serde_json::from_value(input["areas"].clone()).unwrap();
    let wires = |json: &Json| {
        serde_json::from_value::<Vec<u32>>(json.clone())
            .unwrap()
            .into_iter()
            .map(|id| MAP_ENTITY_BIT | id)
            .collect::<Vec<_>>()
    };
    for (mode, collection) in expected["mode_collections"].as_object().unwrap() {
        let mode = u64::from_str_radix(mode, 16).unwrap();
        let map = catalog.game_map(0x80, mode, "", false, &[]).unwrap();
        let mut world = bevy_ecs::world::World::new();
        world.insert_resource(PlacementAreas::new(&areas));
        world.insert_resource(RoomSpawnTags::new(&map.spawn_placements));
        let subject = world
            .spawn(RoomPublicationSubject {
                wire: GAME_MODE_ENTITY,
                position: None,
            })
            .id();
        let host = RoomScriptWorld::new(&mut world, subject);
        let site = Site {
            entity: GAME_MODE_ENTITY,
            instance: 1,
            graph: 1,
            node: None,
        };
        assert_eq!(
            host.tagged_placements(site, tag),
            Some(wires(&expected["area_targets"]).as_slice())
        );
        assert_eq!(
            host.tagged_collection_placements(site, tag),
            Some(wires(collection))
        );
        assert_eq!(
            host.tagged_collection_placements(site, tag + 1),
            Some(vec![])
        );
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires a derived 104319 runtime with objective room assets"]
fn prepared_objective_rooms_supply_tags_to_authored_respawn_selector() {
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    for (map, mode, starts) in [
        (0x0800_0000_0000_04B7, MODE_CONTROL, [2839, 1011]),
        (0x0800_0000_0000_02C3, MODE_ESCORT, [1124, 2486]),
    ] {
        let map = catalog.game_map(map, mode, "Test", false, &[6, 6]).unwrap();
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let ecs = &mut scene.simulation_mut().world;
        let subject = ecs
            .spawn(RoomPublicationSubject {
                wire: GAME_MODE_ENTITY,
                position: None,
            })
            .id();
        let mut host = RoomScriptWorld::new(ecs, subject);
        let mut root = Root::new(1, 0x0C8F);
        if mode == MODE_ESCORT {
            root.variables
                .insert(11016, Value::Asset(0x0D60_0000_0000_042C));
        }
        let mut component = Component::start(
            Arc::clone(&assets.graphs),
            GAME_MODE_ENTITY,
            Variables::from([(
                8364,
                Value::Array(vec![
                    Value::Asset(0x0D60_0000_0000_0310),
                    Value::Asset(0x0D60_0000_0000_0341),
                ]),
            )]),
            vec![root],
            0,
            &mut host,
            MAX_INIT_WORK,
        )
        .unwrap();
        component.run_now(&mut host).unwrap();
        assert_eq!(
            component.resolved_variable(
                1,
                Variable {
                    scope: Scope::Entity,
                    id: 32774
                }
            ),
            Some(Value::Array(
                starts
                    .into_iter()
                    .map(|start| Value::Array(
                        (start..start + 6)
                            .map(|placement| Value::Entity(MAP_ENTITY_BIT | placement))
                            .collect()
                    ))
                    .collect()
            ))
        );
        assert!(
            component.snapshot().unwrap().diagnostics.is_empty(),
            "{:?}",
            component.snapshot().unwrap().diagnostics
        );
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires a derived 104319 runtime with spawn-room AREA bindings"]
fn prepared_rooms_load_authored_spawn_room_placements() {
    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    for (map, mode) in [
        (PRACTICE_RANGE_MAP, PRACTICE_RANGE_MODE),
        (0x0800_0000_0000_04B7, MODE_CONTROL),
        (0x0800_0000_0000_0165, MODE_ASSAULT),
        (0x0800_0000_0000_00D4, MODE_HYBRID),
        (0x0800_0000_0000_02C3, MODE_ESCORT),
    ] {
        let map = catalog.game_map(map, mode, "Test", false, &[6, 6]).unwrap();
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let placements = &scene.map().spawn_room_script_placements;
        assert!(!placements.is_empty(), "{}: {mode:016X}", scene.map().name);
        let unique: BTreeSet<_> = placements.iter().map(|row| row.placeable).collect();
        assert_eq!(unique.len(), placements.len());
        for row in placements {
            assert!(row.position.iter().all(|coordinate| coordinate.is_finite()));
            assert!(!row.trigger_boxes.is_empty());
            assert_eq!(row.script_bindings.len(), 1);
            assert_eq!(row.script_bindings[0].graph, 0x0D62);
            assert!(
                assets
                    .graphs()
                    .graph(row.script_bindings[0].graph)
                    .is_some()
            );
        }
        let centers: Vec<_> = placements
            .iter()
            .map(|row| {
                (
                    MAP_ENTITY_BIT | row.placeable,
                    ObbTrigger::from_raw(row.trigger_boxes[0]).center,
                )
            })
            .collect();
        let world = &mut scene.simulation_mut().world;
        let subject = world.spawn_empty().id();
        let host = RoomScriptWorld::new(world, subject);
        for (area, center) in centers {
            assert_eq!(host.point_in_placement_area(area, center), Some(true));
            assert_eq!(
                host.point_in_placement_area(area, [100_000.0; 3]),
                Some(false)
            );
        }
    }
}

#[test]
fn placement_area_operand_uses_room_geometry() {
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-placement-area-v1.json"
    ))
    .unwrap();
    let input = &fixture["input"];
    let samples = input["samples"].as_array().unwrap();
    let expected = fixture["expected"].as_array().unwrap();
    assert_eq!(samples.len(), expected.len());
    let placements: Vec<AreaScriptPlacement> =
        serde_json::from_value(input["placements"].clone()).unwrap();

    let mut world = bevy_ecs::world::World::new();
    world.insert_resource(PlacementAreas::new(&placements));
    let subject = world.spawn_empty().id();
    for (sample, expected) in samples.iter().zip(expected) {
        let [x, y, z]: [f64; 3] = serde_json::from_value(sample["point"].clone()).unwrap();
        let area =
            MAP_ENTITY_BIT | serde_json::from_value::<u32>(sample["placeable"].clone()).unwrap();
        let bundle = json!({
            "version": 1, "bodies": {}, "missing": [],
            "graphs": [{
                "index": 1, "items": 2, "states": [], "entries": [0], "remote": [],
                "sync_vars": [], "containers": {}, "unknown_nodes": [], "fields": {},
                "header": {
                    "m_nodesBitCount": 4, "m_statesBitCount": 4,
                    "m_remoteSyncNodesBitCount": 4, "m_syncVarsBitCount": 4
                },
                "nodes": [
                    {"pos": 0, "rid": 0, "uid": 0, "remote": -1, "class": "STUStatescriptEntry",
                     "client_only": false, "server_only": false,
                     "fields": {"m_outPlug": {"$": "Plug", "links": [[1, "m_inPlug"]]}}},
                    {"pos": 1, "rid": 1, "uid": 1, "remote": -1,
                     "client_only": false, "server_only": false,
                     "class": "STUStatescriptActionSetVar", "fields": {
                         "m_ADEB6E05": true,
                         "m_out_Var": {"$": "STUConfigVarDynamic", "m_identifier": 60, "m_60DB8F99": true},
                         "m_value": {
                             "$": "STU_73E1C5F0",
                             "m_entity": {"$": "STU_B5A0CAF0"},
                             "m_A8D12F28": {
                                 "$": "STUConfigVarVec3",
                                 "m_value": {"$": "teVec3", "X": x, "Y": y, "Z": z}
                             }
                         }
                     }}
                ]
            }]
        });
        let graphs =
            Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
        world.insert_resource(ScriptEnvResource::new(Arc::clone(&graphs), 0));
        let component = Component::start(
            graphs,
            area,
            Variables::new(),
            vec![Root::new(1, 1)],
            0,
            &mut RoomScriptWorld::new(&mut world, subject),
            MAX_INIT_WORK,
        )
        .unwrap();
        let snapshot = component.snapshot().unwrap();
        match expected.as_bool() {
            Some(inside) => {
                assert_eq!(snapshot.variables.get(&60), Some(&Value::Bool(inside)));
                assert!(
                    snapshot.diagnostics.is_empty(),
                    "{:?}",
                    snapshot.diagnostics
                );
            }
            None => {
                assert!(!snapshot.variables.contains_key(&60));
                assert!(snapshot.diagnostics.iter().any(|entry| matches!(
                    &entry.issue,
                    Issue::Expression(EvalError::UnsupportedConfig(class)) if class == "STU_73E1C5F0"
                )));
            }
        }
    }
}
