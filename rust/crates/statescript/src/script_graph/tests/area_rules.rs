use super::*;

#[test]
fn mode_seed_preserves_scope_precedence_and_unknown_sources() {
    let contract: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-area-mode-rules-v1.json"
    ))
    .unwrap();
    let input = &contract["input"];
    let mode_key = input["mode"].as_str().unwrap();
    let preset_key = input["preset"].as_str().unwrap();
    let mode = asset_guid(&input["mode"]).unwrap();
    let preset = asset_guid(&input["preset"]).unwrap();
    let mut bundle = fixture();
    bundle["graphs"][0]["unknown_nodes"] = json!([]);
    bundle["graphs"][0]["nodes"][0]["fields"]["nested"] = input["operands"].clone();
    bundle["mode_scripts"] = json!({(mode_key): input["script"]});
    bundle["mode_variables"] = json!({(mode_key): input["variables"]});
    bundle["preset_mode_variables"] = json!({(mode_key): {(preset_key): input["overrides"]}});
    bundle["mode_rulesets"] = json!([{"mode": mode_key, "rules": input["rules"]}]);
    let load = |data: &Value| GraphStore::from_json(&serde_json::to_vec(data).unwrap()).unwrap();
    let graphs = load(&bundle);
    for (selected, name) in [(0, "base"), (preset, "preset")] {
        let expected: Variables = contract["expected"][name]
            .as_object()
            .unwrap()
            .iter()
            .map(|(key, value)| {
                (
                    key.parse::<u32>().unwrap(),
                    ScriptValue::from(store::mode_value(value).unwrap()),
                )
            })
            .collect();
        assert_eq!(graphs.area_mode_variables(mode, selected), Some(expected));
    }
    assert_eq!(graphs.area_mode_variables(mode, preset + 1), None);
    assert_eq!(graphs.area_mode_variables(mode + 1, 0), None);
    for field in ["mode_rulesets", "mode_variables", "mode_scripts"] {
        let mut missing = bundle.clone();
        missing.as_object_mut().unwrap().remove(field);
        assert_eq!(load(&missing).area_mode_variables(mode, 0), None, "{field}");
    }
    for (path, replacement) in [
        ("/graphs/0/unknown_nodes", json!([8])),
        ("/graphs/0/nodes/0/fields/nested/0/m_EE729DCB", json!(1)),
        ("/graphs/0/nodes/0/fields/nested/1/m_identifier", json!(-1)),
    ] {
        let mut invalid = bundle.clone();
        *invalid.pointer_mut(path).unwrap() = replacement;
        assert_eq!(load(&invalid).area_mode_variables(mode, 0), None, "{path}");
    }
    bundle["mode_variables"][mode_key] = json!({});
    bundle["mode_rulesets"][0]["rules"] = json!([]);
    bundle["preset_mode_variables"][mode_key][preset_key] = json!({});
    let empty = load(&bundle);
    for selected in [0, preset] {
        assert_eq!(
            empty.area_mode_variables(mode, selected),
            Some(Variables::new())
        );
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 graph bundle"]
fn prepared_area_rules_match_declared_mode_and_preset_inputs() {
    use ScriptValue::{Asset, Bool, Integer};
    let root = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let graphs = GraphStore::load(root.join("data/game_graphs_174.json.gz")).unwrap();
    let mode = 0x0230_0000_0000_0020;
    let base = Variables::from([
        (9539, Bool(true)),
        (9672, Asset(0x0D80_0000_0000_25CA)),
        (11024, Integer(240)),
        (11028, Bool(false)),
        (11029, Integer(3)),
        (11063, Bool(true)),
        (29232, Integer(5)),
        (29254, Integer(0)),
        (29255, Integer(1)),
        (29318, Integer(1)),
        (29713, Integer(1)),
        (29717, Integer(0)),
        (31448, Integer(3)),
    ]);
    for preset in [
        0,
        0x0FD0_0000_0000_0070,
        0x0FD0_0000_0000_0072,
        0x0FD0_0000_0000_007A,
    ] {
        let actual = graphs.area_mode_variables(mode, preset).unwrap();
        assert_eq!(actual, base, "preset {preset:X}");
        assert!(!actual.contains_key(&2548));
    }
    let mut weighted = base;
    weighted.extend([
        (11063, Bool(false)),
        (29232, Integer(10)),
        (29255, Integer(2)),
        (29318, Integer(2)),
        (29713, Integer(4)),
        (29717, Integer(40)),
        (31448, Integer(3)),
    ]);
    assert_eq!(
        graphs.area_mode_variables(mode, 0x0FD0_0000_0000_0106),
        Some(weighted)
    );
}
