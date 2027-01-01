use orpheus_statescript::script_graph::GraphStore;

use super::*;
use crate::graphs::GAME_GRAPHS;

fn entity_definition(input: &Json, case: &Json) -> Asset {
    let mut model = Object::new(
        0x1918_35F9,
        vec![(0x2D12_4BE2, Value::Guid(input["model"].as_u64().unwrap()))],
    );
    if case["rigid"] != "absent" {
        model.fields.push((
            RIGID_BODY_CONFIG,
            Value::Object(Object::new(0x3E03_052C, Vec::new())),
        ));
        if case["rigid"] != "defaulted" {
            model.stored += 1;
        }
    }

    let second_model = match case["second_model"].as_str() {
        Some("decorative") => Some(Object::new(0x1918_35F9, Vec::new())),
        Some("rigid") => Some(model.clone()),
        _ => None,
    };
    let mut components = vec![(0x1918_35F9, Some(1))];
    if case["contact"] != false {
        components.push((0x5054_972D, Some(2)));
    }
    if case["script"] != false {
        components.push((0xFD02_4F42, Some(3)));
    }
    if second_model.is_some() {
        components.push((0x1918_35F9, Some(4)));
    }
    Asset {
        instances: vec![
            Some(Object::new(
                0x73BB_2F3A,
                vec![(0x8AF8_F4F5, Value::Map(components))],
            )),
            Some(model),
            Some(Object::new(
                0x5054_972D,
                vec![(
                    0x0A84_537A,
                    Value::Guid(input["contact_set"].as_u64().unwrap()),
                )],
            )),
            Some(Object::new(0xFD02_4F42, Vec::new())),
            second_model,
        ],
    }
}

fn vector(value: &Json) -> Vec<f32> {
    serde_json::from_value(value.clone()).unwrap()
}

fn model_definition(input: &Json, case: &Json) -> Asset {
    let hardpoint = |field: &str, parent| {
        Some(Object::new(
            0xBE9D_DFDF,
            vec![
                (0xEDF0_511C, Value::UInt(input[field].as_u64().unwrap())),
                (0xFF59_2924, Value::UInt(parent)),
                (0x7DC1_550F, Value::Floats(vector(&input["root_position"]))),
            ],
        ))
    };
    let mut wrapper_fields = vec![
        (0xB7C8_314A, Value::Instance(2)),
        (0x9B04_24EB, Value::Instance(3)),
    ];
    if let Some(node) = case["node"].as_i64() {
        wrapper_fields.push((0x30F9_25F4, Value::Int(node)));
    }
    if let Some(motion) = case["motion"].as_u64() {
        wrapper_fields.push((0x89AA_BA94, Value::UInt(motion)));
    }
    let radius = case["radius"]
        .as_f64()
        .unwrap_or_else(|| input["radius"].as_f64().unwrap());
    let holder = if case["invalid_holder"] == true {
        f64::NAN
    } else {
        input["holder_override"].as_f64().unwrap()
    };
    Asset {
        instances: vec![
            Some(Object::new(
                0x871B_D3D0,
                vec![
                    (
                        0xCB4D_298D,
                        Value::Array(vec![
                            Value::Instance(1);
                            case["shape_count"].as_u64().unwrap_or(1) as usize
                        ]),
                    ),
                    (
                        0xC45F_5F6F,
                        Value::Array(vec![Value::Instance(4), Value::Instance(5)]),
                    ),
                ],
            )),
            Some(Object::new(0x2DD9_6D6D, wrapper_fields)),
            Some(Object::new(
                if case["capsule"] == true {
                    0x4C8D_9F5E
                } else {
                    0x4614_D0E5
                },
                vec![
                    (0xA8D1_2F28, Value::Floats(vector(&input["center"]))),
                    (0xED61_D926, Value::Float(radius)),
                ],
            )),
            Some(Object::new(
                0x897B_ADC9,
                vec![(0x7ACA_B593, Value::Float(holder))],
            )),
            hardpoint("root_hardpoint", 0),
            hardpoint("parented_hardpoint", 32),
        ],
    }
}

#[test]
fn authored_rigid_sphere_contract_reaches_graph_store() {
    let fixture: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/script-rigid-sphere-definition-v1.json"
    )))
    .unwrap();
    let input = &fixture["input"];
    for case in fixture["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let mut model_reads = 0;
        let result = entity_rigid_sphere(&entity_definition(input, case), |guid| {
            model_reads += 1;
            assert_eq!(guid, input["model"].as_u64().unwrap(), "{name}");
            Ok((case["missing_model"] != true).then(|| model_definition(input, case)))
        });
        assert_eq!(model_reads, case["model_reads"].as_u64().unwrap(), "{name}");
        if case["result"] == "error" {
            assert!(result.is_err(), "{name}");
            continue;
        }
        let mut row = json!({"name": "synthetic entity", "graphs": [], "weapons": []});
        if let Some(sphere) = result.unwrap() {
            row["rigid_sphere"] = sphere;
        }
        let bundle = json!({
            "version": 1,
            "graphs": [],
            "bodies": {},
            "entities": {"0x0400000000009101": row},
            "missing": [],
        });
        let store = GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap();
        let body = store.entity_body(0x0400_0000_0000_9101).unwrap();
        if case["result"] == "absent" {
            assert!(body.rigid_sphere.is_none(), "{name}");
            continue;
        }
        let shape = body.rigid_sphere.as_ref().unwrap();
        assert_eq!(shape.model, input["model"].as_u64().unwrap(), "{name}");
        let contact_set = input["contact_set"]
            .as_u64()
            .filter(|_| case["contact"] != false);
        assert_eq!(shape.contact_set, contact_set, "{name}");
        assert_eq!(
            u64::from(shape.collision_mask),
            fixture["expected_mask"].as_u64().unwrap(),
            "{name}"
        );
        assert_eq!(
            shape.center,
            serde_json::from_value::<[f64; 3]>(input["center"].clone()).unwrap()
        );
        assert_eq!(shape.radius, input["radius"].as_f64().unwrap(), "{name}");
        assert_eq!(
            shape.holder["7acab593"],
            input["holder_override"].as_f64().unwrap()
        );
        assert_eq!(shape.holder["6cc45e85"], 1.0, "{name}");
        assert_eq!(
            shape.root_hardpoints,
            BTreeMap::from([(
                input["root_hardpoint"].as_u64().unwrap(),
                serde_json::from_value(input["root_position"].clone()).unwrap(),
            )]),
            "{name}"
        );
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires a freshly derived 104319 StateScript runtime pack"]
fn prepared_rigid_sphere_catalog_has_both_retail_definitions() {
    let root = std::path::PathBuf::from(
        std::env::var_os("ORPHEUS_RUNTIME_DIR").expect("select a freshly derived 104319 pack"),
    );
    let store = GraphStore::load(root.join(GAME_GRAPHS)).unwrap();
    for (definition, model) in [
        (0x0400_0000_0000_15DE, 0x0D00_0000_0000_3618),
        (0x0400_0000_0000_3B45, 0x0D00_0000_0000_EED2),
    ] {
        let body = store.entity_body(definition).unwrap();
        assert!(
            body.graphs
                .iter()
                .any(|binding| binding.graph == Some(0x0C43))
        );
        let shape = body.rigid_sphere.as_ref().unwrap();
        assert_eq!(shape.model, model);
        assert_eq!(shape.contact_set, Some(0x0120_0000_0000_0587));
        assert_eq!(shape.collision_mask, 5604);
        assert!((shape.radius - 0.987_393_319_606_781).abs() < 1e-8);
        for (axis, expected) in shape
            .center
            .into_iter()
            .zip([-0.0002153647, -0.0000824940, 0.0])
        {
            assert!((axis - expected).abs() < 1e-9);
        }
        for (key, expected) in [
            ("3115dc66", 0.600_000_024),
            ("7acab593", 0.150_000_006),
            ("f1c1f010", 0.300_000_012),
            ("ba0d381d", 0.02),
            ("7cba482f", 2.5),
            ("99277e66", 0.0),
            ("6cc45e85", 125.0),
            ("cc99a0e8", 125.0),
        ] {
            assert!((shape.holder[key] - expected).abs() < 1e-8, "{key}");
        }
        assert_eq!(shape.root_hardpoints.len(), 11);
        let [x, y, z] = shape.root_hardpoints[&0x0DC0_0000_0000_0004];
        assert_eq!([x, z], [0.0, 0.0]);
        assert!((y - (-0.001_416_117)).abs() < 1e-9);
    }
}
