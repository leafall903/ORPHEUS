use super::*;

fn door_contract() -> Json {
    serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/assembly-room-door-bindings-v1.json"
    ))
    .unwrap()
}

fn door_override(graph: u32, row: &Json) -> Asset {
    fn object<const N: usize>(name: &str, fields: [(&str, Value); N]) -> Object {
        let types = Types::get();
        let class = types.class_named(name).unwrap().hash;
        Object::new(
            class,
            fields
                .into_iter()
                .map(|(key, value)| (types.field_named(class, key).unwrap().hash, value))
                .collect(),
        )
    }

    let variable = guid_from_parts(0x0D8, row["variable"].as_u64().unwrap());
    let value = Value::UInt(u64::from(row["value"].as_bool().unwrap()));
    let scalar = object("STUConfigVarBool", [("m_value", value)]);
    let entry = object(
        "STUStatescriptSchemaEntry",
        [
            ("m_0D09D2D9", Value::Guid(variable)),
            ("m_value", Value::Object(scalar)),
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
fn ordinary_room_doors_merge_placement_overrides_once() {
    let contract = door_contract();
    let input = &contract["input"];
    let definition = guid_from_parts(0x003, input["definition"].as_u64().unwrap());
    let graph = input["graph"].as_u64().unwrap() as u32;
    let mut defs = DefCache::default();
    let defaults = serde_json::from_value(input["defaults"].clone()).unwrap();
    defs.script_bindings
        .insert(definition as u32, BTreeMap::from([(graph, defaults)]));
    let parsed = ParsedMap {
        first_entity: input["first_entity"].as_u64().unwrap() as u32,
        entities: [vec![], vec![door_override(graph, &input["override"])]]
            .into_iter()
            .enumerate()
            .map(|(index, components)| EntityPlaceable {
                definition,
                identifier: 0,
                position: [0.0; 3],
                scale: [1.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                client_id: 0,
                order: (0, index),
                uuid: [0; 16],
                rail_start: None,
                capture_area: None,
                rail_curve: None,
                components,
            })
            .collect(),
        capture_areas: HashMap::new(),
    };
    let mut rooms = input["rooms"].clone();
    for _ in 0..2 {
        attach_missing_door_scripts(rooms.as_array_mut().unwrap(), &parsed, &defs).unwrap();
        assert_eq!(rooms, contract["expected"]["rooms"]);
    }
    for id in input["invalid_placeables"].as_array().unwrap() {
        let mut bad = [json!({"kind": "door", "placeable": id})];
        assert!(attach_missing_door_scripts(&mut bad, &parsed, &defs).is_err());
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires a freshly derived 104319 ORPHEUS_RUNTIME_DIR"]
fn prepared_assembly_doors_have_a_unique_authored_reset_receiver() {
    use orpheus_statescript::script_graph::GraphStore;
    let contract = door_contract();
    let case = &contract["prepared_replay"];
    let runtime = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let catalog: Json =
        serde_json::from_slice(&std::fs::read(runtime.join(GAME_MAPS)).unwrap()).unwrap();
    let graphs = GraphStore::load(runtime.join(crate::graphs::GAME_GRAPHS)).unwrap();
    let topic =
        u64::from_str_radix(case["reset"].as_str().unwrap().trim_start_matches("0x"), 16).unwrap();
    let map = &catalog[case["map"].as_str().unwrap()];
    let rooms = map[case["collection"].as_str().unwrap()]
        .as_array()
        .unwrap();
    let mut ids = Vec::new();
    for door in rooms.iter().filter(|row| row["kind"] == "door") {
        ids.push(door["placeable"].as_u64().unwrap());
        let mut receivers = 0;
        for binding in door["script_bindings"].as_array().unwrap() {
            assert!(binding["variables"].is_object());
            let graph = graphs
                .graph(binding["graph"].as_u64().unwrap() as u32)
                .unwrap();
            receivers += graph
                .entries
                .iter()
                .flatten()
                .filter(|&&pos| {
                    let entry = graph.node(pos).unwrap();
                    entry.runs_on_server()
                        && entry.class == "STUStatescriptEntryGameMessage"
                        && entry.literal_game_message_id() == Some(topic)
                })
                .count();
        }
        assert_eq!(receivers, 1, "{door}");
    }
    ids.sort_unstable();
    assert_eq!(json!(ids), case["placeables"]);
}

#[test]
fn mirrored_tagged_placements_keep_definition_rotation_and_mode_scope() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/tagged-placement-pose-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let mode = input["mode"].as_u64().unwrap() as u32;
    let other = input["other_mode"].as_u64().unwrap() as u32;
    let header = MapHeader {
        map: 1,
        modes: vec![mode, other],
        path: "Synthetic".into(),
        state: None,
        display_name: Some("Synthetic".into()),
    };
    let modes = BTreeMap::from([
        (mode, vec![input["allowed_identifier"].as_u64().unwrap()]),
        (other, Vec::new()),
    ]);
    let mut defs = DefCache::default();
    for row in input["placements"].as_array().unwrap() {
        let definition = row["definition"].as_u64().unwrap() as u32;
        defs.target_tags.insert(definition, vec![17]);
    }
    let parsed = ParsedMap {
        first_entity: 50,
        entities: input["placements"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(index, row)| EntityPlaceable {
                definition: row["definition"].as_u64().unwrap(),
                identifier: row["identifier"].as_u64().unwrap(),
                position: [1.0, 2.0, 3.0],
                scale: [1.0; 3],
                rotation: serde_json::from_value(row["rotation"].clone()).unwrap(),
                client_id: u16::from(row["client"].as_bool().unwrap_or(false)),
                order: (0, index),
                uuid: [0; 16],
                rail_start: None,
                capture_area: None,
                rail_curve: None,
                components: Vec::new(),
            })
            .collect(),
        capture_areas: HashMap::new(),
    };
    let map = build_map_entry(&header, &parsed, &defs, &modes, None, None).unwrap();
    assert_eq!(
        map["tagged_placement_positions"],
        contract["expected"]["rows"]
    );
    assert_eq!(map["mirrored"], json!([50, 51, 52]));
    assert_eq!(map["placeables"], json!([]));
}
