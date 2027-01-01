use super::*;
use orpheus_statescript::script_graph::GraphStore;
use std::{fs, path::PathBuf};

fn object<const N: usize>(class: &str, values: [(&str, Value); N]) -> Object {
    let types = Types::get();
    let class = types.class_named(class).unwrap().hash;
    Object::new(
        class,
        values
            .into_iter()
            .map(|(field, value)| (types.field_named(class, field).unwrap().hash, value))
            .collect(),
    )
}

fn graph(nodes: Vec<Object>, entries: &[usize]) -> Asset {
    let root = object(
        "STUStatescriptGraph",
        [
            (
                "m_nodes",
                Value::Array((1..=nodes.len()).map(Value::Instance).collect()),
            ),
            (
                "m_entries",
                Value::Array(entries.iter().copied().map(Value::Instance).collect()),
            ),
        ],
    );
    Asset {
        instances: std::iter::once(root).chain(nodes).map(Some).collect(),
    }
}

fn topic(index: u64) -> u64 {
    guid_from_parts(0x025, index)
}

fn message(index: u64) -> Value {
    Value::Object(object(
        "STUConfigVarGameMessage",
        [("m_gameMessage", Value::Guid(topic(index)))],
    ))
}

fn output(target: usize) -> Value {
    let input = object(
        "STUStatescriptInputPlug",
        [("m_parentNode", Value::Instance(target))],
    );
    let link = object("STUGraphLink", [("m_inputPlug", Value::Object(input))]);
    Value::Object(object(
        "STUStatescriptOutputPlug",
        [("m_links", Value::Array(vec![Value::Object(link)]))],
    ))
}

fn tracker(client: bool, area_condition: bool) -> Asset {
    let area = object("STU_73E1C5F0", []);
    let condition = if area_condition {
        Value::Object(area.clone())
    } else {
        Value::Object(object("STUConfigVarInt", []))
    };
    let filter = object("STUConfigVarFilter", [("m_condition", condition)]);
    let mut asset = graph(
        vec![object(
            "STUStatescriptStateTrackTargets",
            [
                ("m_filter", Value::Object(filter)),
                ("m_clientOnly", Value::UInt(u64::from(client))),
            ],
        )],
        &[],
    );
    asset.instances.push(Some(area));
    asset
}

fn receiver(row: &Json) -> Asset {
    let flag = |name: &str| Value::UInt(u64::from(row[name].as_bool().unwrap_or(false)));
    let out = if row["detached"].as_bool() == Some(true) {
        Value::Null
    } else {
        output(2)
    };
    let entry = object(
        "STUStatescriptEntryGameMessage",
        [
            ("m_gameMessage", message(row["topic"].as_u64().unwrap())),
            ("m_outPlug", out),
            ("m_clientOnly", flag("client_entry")),
        ],
    );
    let branch = object(
        "STU_3387AB5D",
        [
            ("m_truePlug", output(3)),
            ("m_clientOnly", flag("client_branch")),
        ],
    );
    let effect = object(
        "STUStatescriptActionEffect",
        [
            ("m_602E1F8F", Value::Int(row["remote"].as_i64().unwrap())),
            ("m_serverOnly", flag("server_effect")),
        ],
    );
    graph(vec![entry, branch, effect], &[1])
}

fn placement_override(graph: u32, scalar: i64) -> Asset {
    let value = object("STUConfigVarInt", [("m_value", Value::Int(scalar))]);
    let entry = object(
        "STUStatescriptSchemaEntry",
        [
            ("m_0D09D2D9", Value::Guid(guid_from_parts(0x0D8, 7))),
            ("m_value", Value::Object(value)),
        ],
    );
    let binding = object(
        "STUStatescriptGraphWithOverrides",
        [
            (
                "m_graph",
                Value::Guid(guid_from_parts(0x01B, u64::from(graph))),
            ),
            ("m_1EB5A024", Value::Array(vec![Value::Object(entry)])),
        ],
    );
    let component = object(
        "STUStatescriptComponentInstanceData",
        [("m_6D10093E", Value::Array(vec![Value::Object(binding)]))],
    );
    Asset {
        instances: vec![Some(component)],
    }
}

#[test]
fn selects_area_trackers_and_only_reachable_effects_for_the_active_mode() {
    let fixture: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/area-script-placements-v1.json"
    )))
    .unwrap();
    let input = &fixture["input"];
    let expected = &fixture["expected"];
    let id = |row: &Json, name: &str| row[name].as_u64().unwrap() as u32;
    let mut graphs = BTreeMap::new();
    for (name, client, area_condition) in [
        ("tracker", false, true),
        ("client_tracker", true, true),
        ("unrelated_area_condition", false, false),
    ] {
        graphs.insert(
            id(input, name),
            placement_graph(&tracker(client, area_condition)),
        );
    }
    for row in input["receivers"].as_array().unwrap() {
        graphs.insert(id(row, "graph"), placement_graph(&receiver(row)));
    }
    let main_graph = guid_from_parts(0x01B, input["mode_graph"].as_u64().unwrap());
    let mode = Asset {
        instances: vec![Some(object(
            "STUGameMode",
            [("m_CF63B633", Value::Guid(main_graph))],
        ))],
    };
    assert_eq!(mode_main_graph(&mode), Some(main_graph));
    let nodes = input["broadcasts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            object(
                "STU_57692020",
                [
                    ("m_gameMessage", message(row[0].as_u64().unwrap())),
                    (
                        "m_clientOnly",
                        Value::UInt(u64::from(row[1].as_bool().unwrap())),
                    ),
                ],
            )
        })
        .collect();
    let topics = broadcast_topics(&graph(nodes, &[]));
    let expected_topics = expected["matching_topics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| topic(value.as_u64().unwrap()))
        .collect();
    assert_eq!(topics, expected_topics);

    let uuid: [u8; 16] = serde_json::from_value(input["area_uuid"].clone()).unwrap();
    let bounds: [f64; 10] = serde_json::from_value(input["box"].clone()).unwrap();
    let mut defs = DefCache::default();
    let entities = input["placements"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let definition = guid_from_parts(0x003, 500 + index as u64);
            let graph = id(row, "graph");
            let vars = row["definition_default"]
                .as_i64()
                .map(|value| (7, json!(value)))
                .into_iter()
                .collect();
            defs.script_bindings
                .insert(definition as u32, BTreeMap::from([(graph, vars)]));
            EntityPlaceable {
                definition,
                identifier: row["identifier"].as_u64().unwrap_or(0),
                position: [1.0, 2.0, 3.0],
                scale: [1.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                client_id: u16::from(row["client"].as_bool().unwrap_or(false)),
                order: (0, index),
                uuid: [0; 16],
                rail_start: None,
                capture_area: row["area"].as_bool().unwrap_or(false).then_some(uuid),
                rail_curve: None,
                components: row["override"]
                    .as_i64()
                    .map(|scalar| placement_override(graph, scalar))
                    .into_iter()
                    .collect(),
            }
        })
        .collect();
    let parsed = ParsedMap {
        first_entity: 50,
        entities,
        capture_areas: HashMap::from([(uuid, vec![bounds])]),
    };
    let placements = placements(&parsed, &defs).collect::<Vec<_>>();
    let ids = |rows: &[Json]| json!(rows.iter().map(|row| &row["placeable"]).collect::<Vec<_>>());
    let mut roots = BTreeSet::new();
    let selected = select_placements(&placements, &graphs, &[8], &topics, &defs, &mut roots);
    assert_eq!(ids(&selected), expected["placeables"]);
    assert_eq!(json!(roots), expected["graph_roots"]);
    assert_eq!(selected[0]["trigger_boxes"], json!([bounds]));
    assert_eq!(selected[1]["trigger_boxes"], json!([]));
    assert_eq!(
        selected[0]["script_bindings"][0]["variables"]["7"],
        expected["tracker_override"]
    );
    let mut wrong_mode_roots = BTreeSet::new();
    let wrong_mode = select_placements(
        &placements,
        &graphs,
        &[9],
        &topics,
        &defs,
        &mut wrong_mode_roots,
    );
    assert_eq!(json!(wrong_mode.len()), expected["wrong_mode_placeables"]);
    assert!(wrong_mode_roots.is_empty());
    let wrong_topic = select_placements(
        &placements,
        &graphs,
        &[8],
        &BTreeSet::from([topic(404)]),
        &defs,
        &mut BTreeSet::new(),
    );
    assert_eq!(ids(&wrong_topic), expected["wrong_topic_placeables"]);
}

#[test]
#[ignore = "tier:t3a-runtime: requires a freshly derived 104319 ORPHEUS_RUNTIME_DIR"]
fn prepared_ball_areas_include_native_goals_and_effect_receivers() {
    let dir = PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let catalog: Json = serde_json::from_slice(&fs::read(dir.join(GAME_MAPS)).unwrap()).unwrap();
    let graphs = GraphStore::load(dir.join(crate::graphs::GAME_GRAPHS)).unwrap();
    let mode = 0x0230_0000_0000_0020;
    let graph = graphs
        .graph(graphs.mode_scripts(mode).unwrap().graph.unwrap())
        .unwrap();
    let score = 0x0240_0000_0000_13d7;
    assert!(graph.nodes.iter().any(|node| {
        node.runs_on_server()
            && node.class == "STU_57692020"
            && node.literal_game_message_id() == Some(score)
    }));
    let area = graphs.graph(0x0c2c).unwrap();
    assert!(area.nodes.iter().any(|node| {
        node.runs_on_server()
            && node.class == "STUStatescriptStateTrackTargets"
            && node
                .field("m_filter.m_condition")
                .and_then(|field| field["$"].as_str())
                == Some("STU_73E1C5F0")
    }));
    for graph in [0x29ba, 0x29bc] {
        let graph = graphs.graph(graph).unwrap();
        assert!(graph.nodes.iter().any(|node| {
            node.runs_on_server()
                && node.class == "STUStatescriptEntryGameMessage"
                && node.literal_game_message_id() == Some(score)
        }));
        assert!(graph.nodes.iter().any(|node| {
            node.is_networked() && node.class == "STUStatescriptActionEffect" && node.remote >= 0
        }));
    }
    for (map, goals) in [
        ("0x08000000000006B3", [147, 166]),
        ("0x0800000000000CEB", [74, 163]),
    ] {
        let by_mode = catalog[map]["area_script_placements_by_mode"]
            .as_object()
            .unwrap();
        assert_eq!(by_mode.len(), 1, "{map}");
        let rows = by_mode[&guid_hex(mode)].as_array().unwrap();
        let bindings = |graph| {
            rows.iter().filter_map(move |row| {
                row["script_bindings"]
                    .as_array()?
                    .iter()
                    .find(|binding| binding["graph"] == graph)
                    .map(|binding| (row, &binding["variables"]))
            })
        };
        let goal_rows: Vec<_> = bindings(0x0c2c_u32).collect();
        assert_eq!(goal_rows.len(), goals.len(), "{map}");
        for ((row, vars), goal) in goal_rows.into_iter().zip(goals) {
            assert_eq!(row["placeable"], goal, "{map}");
            let boxes = row["trigger_boxes"].as_array().unwrap();
            assert_eq!(boxes.len(), 1, "{map}/{goal}");
            let bounds: [f64; 10] = serde_json::from_value(boxes[0].clone()).unwrap();
            assert!(bounds.iter().all(|coordinate| coordinate.is_finite()));
            assert!(bounds[7..].iter().all(|extent| *extent > 0.0));
            assert_eq!(vars["422"].as_f64(), Some(13.0));
            assert_eq!(vars["472"].as_f64(), Some(0.5));
        }
        for (graph, count) in [(0x29ba_u32, 2), (0x29bc, 8)] {
            let effects: Vec<_> = bindings(graph).collect();
            assert_eq!(effects.len(), count, "{map}/{graph:04X}");
            assert!(
                effects
                    .iter()
                    .all(|(row, _)| row["trigger_boxes"] == json!([]))
            );
        }
    }
}
