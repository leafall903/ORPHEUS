use super::objective_hud::{HUD_PROGRESS_IDENTIFIER, POINT_REFERENCE};
use super::*;
use crate::game_content::CaptureCourse;
use serde_json::{Value as Json, json};

#[test]
#[ignore = "tier:t3a-runtime: requires the 104319 timed point placements and mode graphs"]
fn prepared_timed_points_initialize_from_the_authored_mode_reset() {
    use crate::pvp_mode::START_IMMEDIATELY;

    let _runtime = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/timed-objective-registration-v1.json"
    ))
    .unwrap();
    let reset = &contract["prepared_point_reset"];
    let id = |key| reset[key].as_u64().unwrap() as u32;
    let progress = Value::Float(reset["hud_progress"].as_f64().unwrap());
    let peak = Value::Integer(reset["peak"].as_i64().unwrap());
    let owner = Value::Integer(reset["owner"].as_i64().unwrap());
    for case in reset["cases"].as_array().unwrap() {
        let guid = |key| orpheus_core::parse_guid(case[key].as_str().unwrap()).unwrap();
        let map = catalog
            .game_map(guid("map"), guid("mode"), "", false, &[6, 6])
            .unwrap();
        let points: Vec<_> = map
            .objectives
            .iter()
            .filter(|row| row.kind == "point" && !row.capture_boxes.is_empty())
            .map(|row| MAP_ENTITY_BIT | row.placeable.unwrap())
            .collect();
        assert_eq!(points.len() as u64, case["point_count"].as_u64().unwrap());
        let scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let room = scene.simulation();
        let placements = room.world.resource::<RoomPlacementScriptVariables>();
        for entity in points {
            let values = &placements.0[&entity];
            assert_eq!(values.get(&id("shared_progress")), Some(&progress));
            assert_eq!(values.get(&id("shared_peak")), Some(&peak));
            assert_eq!(values.get(&id("shared_owner")), Some(&owner));
        }
        assert_eq!(room.timed_objectives().unwrap().hud.progress, progress);
    }
}

#[test]
fn placed_objectives_register_the_sender_at_the_authored_section() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/timed-objective-registration-v1.json"
    ))
    .unwrap();
    let mut map = GameMap::practice_range();
    map.mode_guid = 0x0230_0000_0000_00f1;
    let placements = contract["input"]["placements_in_mount_order"]
        .as_array()
        .unwrap();
    for row in placements {
        map.objectives.push(
            serde_json::from_value(json!({
                "kind": "point",
                "placeable": row["placeable"],
                "objective": row["section"],
                "initialization_script": {"graph": 14, "variables": {
                    "10548": {"$": "STUConfigVarInt", "m_value": row["section"]}
                }},
                "script_bindings": [{"graph": row["presenter"], "variables": {}}]
            }))
            .unwrap(),
        );
    }

    let expected: Vec<u32> = serde_json::from_value(
        contract["expected"]["registered_placeables_in_section_order"].clone(),
    )
    .unwrap();
    let goals: Vec<_> = expected
        .into_iter()
        .map(|placeable| Value::Entity(MAP_ENTITY_BIT | placeable))
        .collect();
    let graphs = registration_graphs(map.mode_guid);
    let round = PvpObjectiveRuntime::from_game_map(&map).unwrap();
    let mut room = EcsWorld::new();
    mount(&mut room, &graphs, &map, Some(&round)).unwrap();
    assert!(!room.contains_resource::<ObjectiveRegistration>());

    map.capture_course = Some(CaptureCourse {
        barrier_scripts: BTreeMap::new(),
        barriers: Vec::new(),
        later_spawns: Vec::new(),
        room_models: BTreeMap::new(),
        speed_scale: 1.0,
        control: None,
    });
    mount(&mut room, &graphs, &map, Some(&round)).unwrap();
    let view = &room.resource::<ObjectiveRegistration>().view;
    assert_eq!(view.goals, goals);
    assert_eq!(view.current, goals[0]);
    assert!(view.body_phase.is_none());
    assert!(view.round_ended.is_none());
    assert!(view.spawn_candidates.is_none());
    assert_eq!(view.hud.progress, Value::Float(0.0));
    assert_eq!(view.score, Value::Array(vec![Value::Integer(0); 2]));
    assert!(
        view.score_stack
            .as_ref()
            .is_some_and(|stack| stack.top && !stack.under)
    );
    let presenters = &room
        .resource::<ObjectiveRegistration>()
        .capture_point_graphs;
    for row in placements {
        let entity = MAP_ENTITY_BIT | row["placeable"].as_u64().unwrap() as u32;
        assert_eq!(
            presenters[&entity],
            row["presenter"].as_u64().unwrap() as u32
        );
    }
    let vm = room
        .resource::<ObjectiveRegistration>()
        .mode
        .snapshot()
        .unwrap();
    let presence = &vm.instances[&MODE_ROOT_INSTANCE].states[&3];
    assert!(presence.active);
    assert_eq!(presence.kind, StateKind::BooleanSwitch(false));
    let sections: Vec<usize> =
        serde_json::from_value(contract["input"]["section_changes"].clone()).unwrap();
    let selected: Vec<u32> =
        serde_json::from_value(contract["expected"]["current_placeables"].clone()).unwrap();
    let no_cart = Value::Float(
        contract["expected"]["active_cart_when_no_checkpoint_is_selected"]
            .as_f64()
            .unwrap(),
    );
    let progress: Vec<f64> =
        serde_json::from_value(contract["input"]["point_progress"].clone()).unwrap();
    assert_eq!(sections.len(), selected.len());
    assert_eq!(sections.len(), progress.len());
    for (offset, ((section, placeable), progress)) in
        sections.into_iter().zip(selected).zip(progress).enumerate()
    {
        let entity = MAP_ENTITY_BIT | placeable;
        update_objective(
            &mut room,
            ObjectiveInput {
                section,
                phase: MatchPhase::Active,
                winner: None,
                attacking_team: super::super::FIRST_ATTACKING_TEAM,
                completed: usize::from(offset >= 2),
                point: Some((entity, progress)),
                battle_clock: Some(0.0),
            },
            2 + offset as u32,
            None,
            None,
        )
        .unwrap();
        let view = &room.resource::<ObjectiveRegistration>().view;
        assert_eq!(view.current, Value::Entity(entity));
        assert!(view.body_phase.is_none());
        assert_eq!(view.hud.progress, Value::Float(progress));
        let expected = Value::Array(vec![
            Value::Integer(0),
            Value::Integer(i64::from(offset >= 2)),
        ]);
        let registration = room.resource::<ObjectiveRegistration>();
        assert_eq!(view.score, expected);
        assert_eq!(
            registration
                .mode
                .resolved_variable(MODE_ROOT_INSTANCE, LIVE_SCORE),
            Some(expected)
        );
        assert!(view.hud.stack.top && !view.hud.stack.under);
        assert!(view.stacks.iter().all(|stack| stack.top && !stack.under));
        assert_eq!(view.cart, no_cart);
        assert_eq!(view.section, Value::Integer(section as i64));
        assert_eq!(
            view.frame_actions.len() as u64,
            contract["expected"]["capture_only_refreshes"]
                .as_u64()
                .unwrap()
        );
    }
    assert!(!room.contains_resource::<RoomStartupScripts>());
    assert!(room.contains_resource::<RoomPlacementScriptVariables>());

    // The projected course must require actual registration from every placement.
    map.objectives[0].initialization_script = None;
    let mut room = EcsWorld::new();
    assert!(mount(&mut room, &graphs, &map, Some(&round)).is_err());
    assert!(!room.contains_resource::<ObjectiveRegistration>());
    assert!(!room.contains_resource::<RoomStartupScripts>());
    assert!(!room.contains_resource::<RoomPlacementScriptVariables>());
}

fn registration_graphs(mode: u64) -> Arc<GraphStore> {
    let dynamic = |id: u32, shared: bool| json!({"$": "STUConfigVarDynamic", "m_identifier": id, "m_60DB8F99": shared});
    let message = json!({
        "$": "STUConfigVarGameMessage", "m_gameMessage": format!("{REGISTRATION:#018X}")
    });
    let parameter = "0x0A4000000000045E";
    let node = |pos, class, fields| {
        json!({
            "pos": pos, "rid": pos, "uid": pos, "remote": -1, "class": class,
            "client_only": false, "server_only": false, "fields": fields
        })
    };
    let next = json!({"$": "STUStatescriptOutputPlug", "links": [[1, "m_inPlug"]]});
    let graph = |index, nodes: Vec<Json>| {
        json!({
            "index": index, "items": 2, "states": [], "entries": [0], "remote": [],
            "sync_vars": [], "containers": {}, "unknown_nodes": [], "fields": {},
            "header": {
                "m_nodesBitCount": 4, "m_statesBitCount": 4,
                "m_remoteSyncNodesBitCount": 4, "m_syncVarsBitCount": 4
            },
            "nodes": nodes
        })
    };
    let placement = graph(
        14,
        vec![
            node(0, "STUStatescriptEntry", json!({"m_outPlug": next})),
            node(
                1,
                "STUStatescriptActionSendGameMessage",
                json!({
                    "m_gameMessage": message,
                    "m_targets": {"$": "STU_A3DEF368", "m_EE729DCB": 0},
                    "m_params": [{
                        "$": "STU_814D595E", "m_B5051BCE": parameter, "m_value": dynamic(SECTION, false)
                    }]
                }),
            ),
        ],
    );
    let mut receiver = graph(
        22,
        vec![
            node(
                0,
                "STUStatescriptEntryGameMessage",
                json!({
                    "m_gameMessage": message,
                    "m_outPlug": next,
                    "m_B60ABDA4": dynamic(40, false),
                    "m_params": [{
                        "$": "STU_EF930FD7", "m_B5051BCE": parameter, "m_out_Var": dynamic(39, false)
                    }]
                }),
            ),
            node(
                1,
                "STUStatescriptActionSetVar",
                json!({
                    "m_ADEB6E05": true,
                    "m_out_Var": dynamic(REGISTERED_OBJECTIVES, true),
                    "m_value": dynamic(40, false),
                    "m_index": dynamic(39, false)
                }),
            ),
        ],
    );
    let mut selector = node(
        2,
        "STUStatescriptStateStack",
        json!({
            "m_2BBEEAB8": 1,
            "m_out_Var": dynamic(CURRENT_OBJECTIVE.id, false),
            "m_value": {
                "$": "STU_919FD47C",
                "m_expression": {
                    "$": "STUConfigVarExpressionData",
                    "m_dynamicVars": [dynamic(REGISTERED_OBJECTIVES, true), dynamic(SECTION, true)],
                    "m_opcodes": [8, 0, 8, 1, 17, 0]
                }
            }
        }),
    );
    let mut cart = node(
        3,
        "STUStatescriptStateStack",
        json!({
            "m_2BBEEAB8": 1,
            "m_out_Var": dynamic(ACTIVE_CART.id, false),
            "m_value": {"$": "STUConfigVarFloat", "m_value": 0.0},
            "m_subgraphPlug": {
                "$": "STU_904BFCEC", "links": [[4, "m_beginPlug"], [5, "m_beginPlug"]],
                "m_FF3DAF1E": [2, 3]
            }
        }),
    );
    let mut publisher = node(
        4,
        "STU_CD46AF93",
        json!({
            "m_2BBEEAB8": 1, "m_DC897C87":1, "m_598E32D5":0, "m_0582B0E4":0,
            "m_values": [{
                "$": "STUStatescriptForCodeValue",
                "m_identifier": format!("{HUD_CART:#018X}"),
                "m_value": dynamic(ACTIVE_CART.id, false)
            }]
        }),
    );
    for (state, node) in [&mut selector, &mut cart, &mut publisher]
        .into_iter()
        .enumerate()
    {
        node["state"] = json!(state);
        node["remote"] = json!(state);
    }
    let mut presence = node(
        5,
        "STUStatescriptStateBooleanSwitch",
        json!({
            "m_2BBEEAB8": 1,
            "m_condition": {"$": "STU_E72F6348", "m_entity": dynamic(ACTIVE_CART.id, false)},
            "m_onTruePlug": {"$": "STUStatescriptOutputPlug", "links": [[6, "m_inPlug"]]}
        }),
    );
    presence["state"] = json!(3);
    let mut refresh = node(6, "STU_B49F8723", json!({"m_ADEB6E05": 1}));
    refresh["remote"] = json!(3);
    let hud_output = 61;
    let entry = node(
        7,
        "STUStatescriptEntry",
        json!({"m_outPlug": {
            "$": "STUStatescriptOutputPlug",
            "links": [[8, "m_beginPlug"], [9, "m_beginPlug"]]
        }}),
    );
    let mut progress = node(
        8,
        "STUStatescriptStateStack",
        json!({
            "m_2BBEEAB8": 1,
            "m_out_Var": dynamic(hud_output, true),
            "m_value": {
                "$": "STU_919FD47C",
                "m_expression": {
                    "$": "STUConfigVarExpressionData",
                    "m_dynamicVars": [dynamic(POINT_REFERENCE.id, false), dynamic(POINT_PROGRESS, false)],
                    "m_opcodes": [8, 0, 7, 1, 15, 0]
                }
            }
        }),
    );
    progress["state"] = json!(4);
    progress["remote"] = json!(4);
    let mut hud = node(
        9,
        "STU_6A926B21",
        json!({
            "m_2BBEEAB8": 1,
            "m_DC897C87": 1,
            "m_values": [{
                "$": "STUStatescriptForCodeValue",
                "m_identifier": format!("{HUD_PROGRESS_IDENTIFIER:#018X}"),
                "m_value": dynamic(hud_output, true)
            }]
        }),
    );
    hud["state"] = json!(5);
    let score_entry = node(
        10,
        "STUStatescriptEntry",
        json!({
            "m_outPlug": {
                "$": "STUStatescriptOutputPlug",
                "links": [[11, "m_beginPlug"]]
            }
        }),
    );
    let mut score_stack = node(
        11,
        "STUStatescriptStateStack",
        json!({
            "m_2BBEEAB8": 1,
            "m_out_Var": dynamic(LIVE_SCORE.id, true),
            "m_value": dynamic(LIVE_SCORE_INPUT.id, false)
        }),
    );
    score_stack["state"] = json!(6);
    score_stack["remote"] = json!(5);

    // Capture rooms also bind the mode's opening guidance and its nested receiver.
    let guidance = json!({
        "$": "STUConfigVarGameMessage", "m_gameMessage": "0x0240000000000120"
    });
    let guidance_parameter = "0x0A40000000000055";
    let open = |position| {
        json!({
            "m_outPlug": {"$": "STUStatescriptOutputPlug", "links": [[position, "m_beginPlug"]]}
        })
    };
    let attachment = |pos, state, asset: &str| {
        let mut nested = node(
            pos,
            "STU_37D754C8",
            json!({
                "m_2BBEEAB8": 1,
                "m_36F7B64C": {"m_36F7B64C": {"m_C974E369": {"m_graph": asset}}}
            }),
        );
        nested["state"] = json!(state);
        nested
    };
    let mut guidance_switch = node(
        14,
        "STU_DEBD057B",
        json!({
            "m_2BBEEAB8": 1,
            "m_262AE982": 0,
            "m_F0F0720B": 1,
            "m_05706D1C": [{"$": "STU_ACACAD83", "links": [[15, "m_inPlug"]]}]
        }),
    );
    guidance_switch["state"] = json!(8);
    receiver["items"] = json!(16);
    receiver["entries"] = json!([0, 7, 10, 12]);
    receiver["states"] = json!([2, 3, 4, 5, 8, 9, 11, 13, 14]);
    receiver["remote"] = json!([2, 3, 4, 6, 8, 11]);
    receiver["sync_vars"] = json!([[LIVE_SCORE.id, 0, 1], [LIVE_SCORE.id, 1, 1]]);
    receiver["nodes"].as_array_mut().unwrap().extend([
        selector,
        cart,
        publisher,
        presence,
        refresh,
        entry,
        progress,
        hud,
        score_entry,
        score_stack,
        node(12, "STUStatescriptEntry", open(13)),
        attachment(13, 7, "0x058000000000005C"),
        guidance_switch,
        node(
            15,
            "STU_57692020",
            json!({
                "m_ADEB6E05": 1,
                "m_gameMessage": guidance,
                "m_params": [{"$": "STU_814D595E", "m_B5051BCE": guidance_parameter,
                    "m_value": dynamic(SECTION, true)}]
            }),
        ),
    ]);
    let mut common = graph(
        92,
        vec![
            node(0, "STUStatescriptEntry", open(1)),
            attachment(1, 0, "0x058000000000005D"),
        ],
    );
    common["states"] = json!([1]);

    let mut guidance_entry = open(1);
    guidance_entry["m_gameMessage"] = guidance;
    guidance_entry["m_params"] = json!([{
        "$": "STU_EF930FD7", "m_B5051BCE": guidance_parameter, "m_out_Var": dynamic(2054, false)
    }]);
    let mut wait = node(
        1,
        "STUStatescriptStateWait",
        json!({
            "m_2BBEEAB8": 1,
            "m_timeout": {"$": "STUConfigVarFloat", "m_value": 0.1},
            "m_onFinishedPlug": {"$": "STUStatescriptOutputPlug", "links": [[2, "m_beginPlug"]]}
        }),
    );
    wait["state"] = json!(0);
    let mut pulse = node(2, "STU_B9898052", json!({"m_2BBEEAB8": 1}));
    pulse["state"] = json!(1);
    pulse["remote"] = json!(0);
    let mut announcer = graph(
        93,
        vec![
            node(0, "STUStatescriptEntryGameMessage", guidance_entry),
            wait,
            pulse,
        ],
    );
    announcer["items"] = json!(3);
    announcer["states"] = json!([1, 2]);
    announcer["remote"] = json!([2]);

    let [presenter_a, presenter_b] = [90, 91].map(|index| {
        let mut presenter = graph(index, Vec::new());
        presenter["items"] = json!(0);
        presenter["entries"] = json!([]);
        presenter["sync_vars"] = json!([[9867, 0, 1], [12129, 0, 1], [16245, 0, 1]]);
        presenter
    });
    let bundle = json!({
        "version": 1, "missing": [], "bodies": {},
        "graphs": [placement, receiver, presenter_a, presenter_b, common, announcer],
        "mode_scripts": {(format!("{mode:#018X}")): {
            "graph": "0x0580000000000016", "pve": false, "scripted_loading": false, "teams": {}
        }}
    });
    Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap())
}
