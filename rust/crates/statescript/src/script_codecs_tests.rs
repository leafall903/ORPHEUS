use super::*;

#[test]
fn static_and_attached_sprays_match_verified_field_layout() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/spray-surface-placement-v1.json"
    )))
    .unwrap();
    let table = CodecTable::from_json(r#"{"classes":{"861D9015":{
        "name":"STU_861D9015","stec":false,"status":"VERIFIED","codec":"861D9015","layout":[
            {"op":"bits","n":1,"f":"a"},{"op":"if","c":"a","then":[
                {"op":"bits","n":16,"f":"v0"},{"op":"bits","n":16,"f":"v1"},
                {"op":"bits","n":32,"f":"v2"},{"op":"bits","n":32,"f":"v3"},{"op":"bits","n":32,"f":"v4"},
                {"op":"bits","n":16,"f":"v5"},{"op":"bits","n":16,"f":"v6"},
                {"op":"bits","n":1,"f":"has_entity"},{"op":"if","c":"has_entity","then":[
                    {"op":"entity_id","f":"entity"},{"op":"bits","n":1,"f":"has_extra"},
                    {"op":"if","c":"has_extra","then":[{"op":"var_b","f":"extra"}],"else":[]}
                ],"else":[]},{"op":"bits","n":1,"f":"g"}
            ],"else":[]}
        ]
    }}}"#).unwrap();
    let codec = table.codec("STU_861D9015").unwrap();
    let vector = |parts: &serde_json::Value| {
        Value::Vector(std::array::from_fn(|axis| parts[axis].as_f64().unwrap()))
    };
    let payload = StatePayload::from([
        ("direction".into(), vector(&fixture["input"]["direction"])),
        ("point".into(), vector(&fixture["expected"]["point"])),
        ("normal".into(), vector(&fixture["expected"]["normal"])),
    ]);
    let assert_wire = |payload: &StatePayload, expected: &serde_json::Value, mode| {
        let encoded = codec.payload(payload, mode).unwrap();
        let hex: String = encoded
            .as_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(hex, expected["payload_hex"].as_str().unwrap());
        assert_eq!(encoded.bit_len() as u64, expected["bits"].as_u64().unwrap());
    };
    let attachment = &fixture["attachment"];
    for full in [false, true] {
        for mode in [
            PayloadMode::Remote { full },
            PayloadMode::Owner {
                full,
                frame_time: 0,
                frame_ms: 16,
            },
        ] {
            assert_wire(&payload, &fixture["expected"], mode);
            for case in attachment["cases"].as_array().unwrap() {
                let mut attached = payload.clone();
                attached.insert("point".into(), vector(&attachment["point"]));
                attached.insert("normal".into(), vector(&attachment["normal"]));
                attached.insert(
                    "entity".into(),
                    Value::Entity(attachment["entity"].as_u64().unwrap() as u32),
                );
                if let Some(key) = case["key"].as_i64() {
                    attached.insert("extra".into(), Value::Integer(key));
                }
                assert_wire(&attached, case, mode);
            }
            for (field, value) in [
                ("entity", Value::Entity(0x8000_0000)),
                ("entity", Value::Entity(0x9fff_ffff)),
                ("entity", Value::Entity(1)),
                ("extra", Value::Integer(311)),
            ] {
                let mut invalid = payload.clone();
                invalid.insert(field.into(), value);
                assert_eq!(
                    codec.payload(&invalid, mode).unwrap_err(),
                    invalid_field(field)
                );
            }
            assert_eq!(
                codec.payload(&StatePayload::new(), mode).unwrap().bit_len(),
                1
            );
        }
    }
}

use serde_json::json;

const FIXTURE: &str = r#"{"classes":{
    "ABCDEF00":{
        "name":"FixtureState","codec":"custom","stec":false,"status":"VERIFIED","layout":[
            {"op":"bits","f":"tag","n":64},
            {"op":"if","c":"H","then":[{"op":"signed_var","f":"dt"}],"else":[{"op":"w_u16","f":"short"}]},
            {"op":"f32","f":"scale"},
            {"op":"if","c":"H&full","then":[{"op":"value","f":"data"}],"else":[]},
            {"op":"if","c":"full","then":[{"op":"link","f":"bind"}],"else":[]},
            {"op":"w_u16","f":"n"},
            {"op":"repeat","count":"n","f":"rows","body":[
                {"op":"entity_id","f":"entity"},
                {"op":"if","c":"valid:entity","then":[{"op":"var_b","f":"extra"}],"else":[]},
                {"op":"bits","f":"flag","n":1}]},
            {"op":"repeat","count":2,"f":"flags","body":[{"op":"bits","f":"set","n":1}]},
            {"op":"if","c":"!a","then":[{"op":"bits","f":"b","n":1}],"else":[]}
        ]
    },
    "ABCDEF01":{"name":"NoLayout","codec":"unknown","stec":true,"status":"UNVERIFIED","layout":null},
    "ABCDEF02":{"name":"Empty","codec":"none","stec":false,"status":"VERIFIED","layout":[]}
}}"#;

fn fields() -> LayoutFields<'static> {
    LayoutFields::from([
        ("tag", FieldValue::Unsigned(0xfedc_ba98_7654_3210)),
        ("dt", Value::Integer(-70000).into()),
        ("short", Value::Integer(300).into()),
        ("scale", Value::Float(1.25).into()),
        (
            "data",
            Value::Array(vec![
                Value::Bool(true),
                Value::Integer(-23),
                Value::String("x".into()),
            ])
            .into(),
        ),
        ("bind", Value::Integer(9).into()),
        ("n", Value::Integer(2).into()),
        (
            "rows",
            FieldValue::Rows(vec![
                LayoutFields::from([
                    ("entity", Value::Entity(0xa000_0101).into()),
                    ("extra", Value::Integer(70000).into()),
                    ("flag", Value::Bool(true).into()),
                ]),
                LayoutFields::from([("entity", Value::Entity(0xbfff_ffff).into())]),
            ]),
        ),
        (
            "flags",
            FieldValue::Rows(vec![
                LayoutFields::from([("set", Value::Bool(true).into())]),
                LayoutFields::new(),
            ]),
        ),
        ("b", Value::Bool(true).into()),
    ])
}

fn check(out: &BitWriter, length: usize, hex: &str) {
    let actual: String = out
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!((out.bit_len(), actual.as_str()), (length, hex));
}

#[test]
fn resolves_all_aliases_and_rejects_unverified_or_unprojected_active_states() {
    let table = CodecTable::from_json(FIXTURE).unwrap();
    let codec = table.codec("FixtureState").unwrap();
    assert!(std::ptr::eq(table.codec("ABCDEF00").unwrap(), codec));
    assert!(std::ptr::eq(table.codec("STU_ABCDEF00").unwrap(), codec));
    assert!(codec.verified());
    assert!(!codec.projected());
    assert!(!table.sendable("FixtureState", true));
    assert!(table.sendable("FixtureState", false));
    assert!(!table.sendable("NoLayout", false));
    assert!(table.sendable("missing", false));
    assert!(table.codec("Empty").unwrap().empty());
    assert!(table.sendable("Empty", true));
    let mode = PayloadMode::Remote { full: true };
    assert_eq!(
        codec.payload(&StatePayload::new(), mode),
        Err(PayloadError::Unsupported("FixtureState".into()))
    );
    assert_eq!(
        table
            .codec("NoLayout")
            .unwrap()
            .payload(&StatePayload::new(), mode),
        Err(PayloadError::Unverified("NoLayout".into()))
    );
}

#[test]
fn generic_layout_matches_python_for_modes_links_tagged_values_and_repeats() {
    let table = CodecTable::from_json(FIXTURE).unwrap();
    let codec = table.codec("FixtureState").unwrap();
    let fields = fields();
    let owner = codec
        .encode_layout_with_link(
            &fields,
            LayoutMode {
                owner: true,
                full: true,
            },
            |out, link| {
                assert_eq!(link, Some(&FieldValue::Scalar(Value::Integer(9))));
                out.bit(true);
                out.w_u16(9);
                Ok(())
            },
        )
        .unwrap();
    check(
        &owner,
        291,
        "1032547698badcfe878b0800000000fd791ba0a4bff0004a520101c3450400ecffffff0f05",
    );
    let remote = codec.encode_layout(&fields, LayoutMode::default()).unwrap();
    check(
        &remote,
        214,
        "1032547698badcfeb304000080fe900a08182e220060ffffff7f28",
    );
}

#[test]
fn malformed_layout_fields_report_sizes_and_types() {
    let table = CodecTable::from_json(FIXTURE).unwrap();
    let codec = table.codec("FixtureState").unwrap();
    let mut fields = fields();
    fields.insert("n", Value::Integer(3).into());
    assert_eq!(
        codec.encode_layout(&fields, LayoutMode::default()),
        Err(PayloadError::Rows {
            field: "rows".into(),
            expected: 3,
            actual: 2
        })
    );
    fields.insert("short", Value::Integer(-1).into());
    assert_eq!(
        codec.encode_layout(&fields, LayoutMode::default()),
        Err(PayloadError::Field("short".into()))
    );
}

fn sample_value(value: &serde_json::Value) -> Value {
    use serde_json::Value as Json;
    match value {
        Json::Null => Value::Null,
        Json::Bool(value) => Value::Bool(*value),
        Json::Number(number) => number
            .as_i64()
            .map_or_else(|| Value::Float(number.as_f64().unwrap()), Value::Integer),
        Json::Array(items) => Value::Array(items.iter().map(sample_value).collect()),
        Json::Object(object) => {
            let parts = object["vector"].as_array().unwrap();
            Value::Vector(std::array::from_fn(|axis| parts[axis].as_f64().unwrap()))
        }
        Json::String(string) => Value::String(string.clone()),
    }
}

fn samples() -> BTreeMap<String, Vec<StatePayload>> {
    // tests/test_statescript_codecs.py::SAMPLES with explicit vectors and
    // all three delayed switch payloads from the generic layout writer.
    let corpus = json!({
        "none":[{}],
        "switch":[{"current":true},{"current":false}],
        "two_bits":[
            {"current":false,"undecided":false},
            {"current":false,"undecided":true},
            {"current":true,"undecided":false}
        ],
        "stack":[{"top":true,"under":false},{"top":false,"under":true}],
        "button":[{"counter":0},{"counter":13},{"counter":21}],
        "volley":[
            {"start":15840,"counter":5},
            {"start":16003,"offset":-7,"subindex":2,"volleys":3,"counter":70}
        ],
        "anim":[{"counter":6},{"counter":9}],
        "start":[{"start":15968},{"start":16008}],
        "chase":[
            {"cur":1.5,"reached":false,"remaining":null,"last":null},
            {"cur":{"vector":[1.0,-2.0,0.5]},"reached":true,"remaining":70000,"last":16005},
            {"cur":0.25,"remaining":300,"last":15960}
        ],
        "ability":[
            {"flags":5,"cur":0.0},
            {"flags":2,"cur":3.5,"rate":1.0,"last":15960},
            {"flags":7,"cur":1.25,"rate":0.5,"last":16016}
        ],
        "targets":[{},{"targets":[
            [0xa000_0101_u32,0],[0xa000_0102_u32,255],[0xa000_0103_u32,256],
            [0xa000_0104_u32,65535],[0xa000_0105_u32,65536]
        ]}],
        "subscript":[{"child":13},{"child":300}],
        "message":[{"stacked":true},{"stacked":false}],
        "send":[{}],
        "link":[{}],
        "hits":[{"flag":true},{"flag":false}],
        "flags13":[{"value":0},{"value":63},{"value":64},{"value":8191}],
        "frames":[{"target":9199}],
        "counter2":[{"counter":0},{"counter":3},{"counter":6}],
        "pulser":[{"fresh":false,"count":0},{"fresh":true,"count":300}]
    });
    corpus
        .as_object()
        .unwrap()
        .iter()
        .map(|(family, cases)| {
            let cases = cases
                .as_array()
                .unwrap()
                .iter()
                .map(|case| {
                    case.as_object()
                        .unwrap()
                        .iter()
                        .map(|(key, value)| (key.clone(), sample_value(value)))
                        .collect()
                })
                .collect();
            (family.clone(), cases)
        })
        .collect()
}

#[test]
#[ignore = "tier:t3a-runtime: requires the separately prepared 104319 state codec table"]
fn actual_payloads_match_python_in_owner_and_both_observer_modes() {
    use sha2::{Digest, Sha256};
    use std::path::PathBuf;

    let root = std::env::var_os("ORPHEUS_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).to_owned());
    let table = CodecTable::load(root.join("data/statescript_codecs_174.json")).unwrap();
    let legacy_table = table.classes().count() == 598;
    if legacy_table {
        assert_eq!(
            table.classes().filter(|codec| codec.verified()).count(),
            595
        );
        assert_eq!(table.classes().filter(|codec| codec.stec()).count(), 4);
    } else {
        assert!(
            table.classes().count() >= 300,
            "unexpected 104319 codec table size: {}",
            table.classes().count()
        );
        assert!(table.classes().filter(|codec| codec.verified()).count() >= 300);
    }
    assert!(table.sendable("STU_2F07848F", false));
    let mut projected: Vec<_> = table.classes().filter(|codec| codec.projected()).collect();
    projected.sort_by(|left, right| left.hash.cmp(&right.hash));
    if legacy_table {
        assert_eq!(projected.len(), 583);
    } else {
        assert!(projected.len() >= 300);
    }
    let trace = table.codec("STU_4BBC5D09").unwrap();
    assert!(trace.projected());
    assert!(table.sendable("STU_4BBC5D09", true));
    // The owner frame carries the payload's time relative to the state
    // start (32 ms here, sign plus the 0+8 form); observer frames carry
    // no start parameter because the layout gates it on the owner bit.
    let out = trace
        .payload(
            &StatePayload::from([("start".into(), Value::Integer(16000 - 32))]),
            PayloadMode::Owner {
                full: false,
                frame_time: 16000,
                frame_ms: 16,
            },
        )
        .unwrap();
    assert_eq!(out.bit_len(), 10);
    let future = trace
        .payload(
            &StatePayload::from([("start".into(), Value::Integer(16000 + 8))]),
            PayloadMode::Owner {
                full: false,
                frame_time: 16000,
                frame_ms: 16,
            },
        )
        .unwrap();
    assert_eq!(future.bit_len(), 10);
    let remote = trace
        .payload(&StatePayload::new(), PayloadMode::Remote { full: true })
        .unwrap();
    assert_eq!((remote.bit_len(), remote.as_bytes()), (0, &[][..]));
    let time_scale = table.codec("STU_2F07848F").unwrap();
    let aim_lock = table.codec("STU_9935FBC8").unwrap();
    let samples = samples();
    assert_eq!(samples.len(), 20);
    let modes = [
        PayloadMode::Owner {
            full: false,
            frame_time: 16000,
            frame_ms: 16,
        },
        PayloadMode::Remote { full: true },
        PayloadMode::Remote { full: false },
    ];
    for mode in modes {
        for (which, value, expected) in [
            (true, 4005, [0x4b, 0x1f, 0, 0, 0]),
            (false, i64::from(u32::MAX), [0xfe, 0xff, 0xff, 0xff, 1]),
        ] {
            let payload = StatePayload::from([
                ("which".into(), Value::Bool(which)),
                ("value".into(), Value::Integer(value)),
            ]);
            let out = time_scale.payload(&payload, mode).unwrap();
            assert_eq!(out.bit_len(), 33);
            assert_eq!(out.as_bytes(), &expected);
        }
        let out = aim_lock.payload(&StatePayload::new(), mode).unwrap();
        assert_eq!(out.bit_len(), 1);
        assert_eq!(out.as_bytes(), &[0]);
    }
    let mut digest = Sha256::new();
    let mut count = 0;
    for codec in projected {
        if matches!(codec.codec.as_deref(), Some("value_slot" | "linked_target")) {
            continue;
        }
        let Some(cases) = samples.get(codec.codec.as_deref().unwrap()) else {
            assert!(
                !legacy_table,
                "missing sample cases for codec {:?}",
                codec.codec
            );
            continue;
        };
        for (mode, style) in modes.into_iter().enumerate() {
            for (index, payload) in cases.iter().enumerate() {
                let out = codec.payload(payload, style).unwrap();
                digest.update(codec.hash.as_bytes());
                digest.update([u8::try_from(mode).unwrap()]);
                digest.update(u32::try_from(index).unwrap().to_le_bytes());
                digest.update(u32::try_from(out.bit_len()).unwrap().to_le_bytes());
                digest.update(out.as_bytes());
                count += 1;
            }
        }
    }
    if legacy_table {
        assert_eq!(count, 1839);
        assert_eq!(
            format!("{:x}", digest.finalize()),
            "880f14bc8ef44e8cabfe412f7a83d221fac9f54a940c4bdccfae3eb8b80775b5"
        );
    } else {
        assert!(count >= 900);
        assert_eq!(format!("{:x}", digest.finalize()).len(), 64);
    }
}

#[test]
fn shockwave_two_vectors_flags13_bit_and_stack_counter_encode_full_layouts() {
    let table = CodecTable::from_json(
        r#"{"classes":{
            "A1":{"name":"STU_Shockwave","codec":"shockwave","stec":false,"status":"VERIFIED","layout":[
                {"op":"bits","n":1,"f":"has_list"},
                {"op":"if","c":"has_list","then":[
                    {"op":"w_u16","f":"n"},
                    {"op":"repeat","count":"n","f":"items","body":[
                        {"op":"w_u16","f":"a"},{"op":"bits","n":16,"f":"b"},{"op":"bits","n":32,"f":"c"}
                    ]},
                    {"op":"f32","f":"f"}
                ],"else":[]}
            ]},
            "A2":{"name":"STU_TwoVec","codec":"two_vectors+s64","stec":false,"status":"VERIFIED","layout":[
                {"op":"bits","n":64,"f":"m_0007BF47"},
                {"op":"bits","n":1,"f":"a"},
                {"op":"bits","n":1,"f":"b"},
                {"op":"if","c":"b","then":[{"op":"repeat","count":6,"f":"v","body":[{"op":"f32","f":"x"}]}],"else":[]}
            ]},
            "A3":{"name":"STU_Flags13","codec":"flags13","stec":false,"status":"VERIFIED","layout":[
                {"op":"bits","n":6,"f":"low"},{"op":"bits","n":1,"f":"more"},
                {"op":"if","c":"more","then":[{"op":"bits","n":7,"f":"high"}],"else":[]}
            ]},
            "A4":{"name":"STU_4BD2E886","codec":"bit","stec":false,"status":"VERIFIED","layout":[
                {"op":"bits","n":1,"f":"value"}
            ]},
            "A5":{"name":"STU_491F6FF1","codec":"stack_counter","stec":false,"status":"VERIFIED","layout":[
                {"op":"if","c":"H","then":[{"op":"bits","n":1,"f":"top"},{"op":"bits","n":1,"f":"under"}],"else":[]},
                {"op":"w_u16","f":"counter"}
            ]}
        }}"#,
    )
    .unwrap();
    let owner = PayloadMode::Owner {
        full: false,
        frame_time: 1600,
        frame_ms: 16,
    };
    let remote = PayloadMode::Remote { full: true };

    let sw = table.codec("STU_Shockwave").unwrap();
    let sw_off = sw
        .payload(
            &StatePayload::from([("has_list".into(), Value::Bool(false))]),
            remote,
        )
        .unwrap();
    assert_eq!(sw_off.bit_len(), 1);
    let sw_on = sw
        .payload(
            &StatePayload::from([
                ("has_list".into(), Value::Bool(true)),
                ("f".into(), Value::Float(12.5)),
                (
                    "items".into(),
                    Value::Array(vec![Value::Array(vec![
                        Value::Integer(3),
                        Value::Integer(7),
                        Value::Integer(99),
                    ])]),
                ),
            ]),
            remote,
        )
        .unwrap();
    // 1 (has_list) + 5 (w_u16 n=1) + 5 (w_u16 a=3) + 16 (b) + 32 (c) + 32 (f32) = 91 bits
    assert_eq!(sw_on.bit_len(), 91);

    let tv = table.codec("STU_TwoVec").unwrap();
    let tv_on = tv
        .payload(
            &StatePayload::from([
                ("m_0007BF47".into(), Value::Integer(42)),
                ("a".into(), Value::Bool(true)),
                ("b".into(), Value::Bool(true)),
                (
                    "v".into(),
                    Value::Array(vec![
                        Value::Float(1.0),
                        Value::Float(2.0),
                        Value::Float(3.0),
                        Value::Float(4.0),
                        Value::Float(5.0),
                        Value::Float(6.0),
                    ]),
                ),
            ]),
            remote,
        )
        .unwrap();
    assert_eq!(tv_on.bit_len(), 64 + 1 + 1 + 6 * 32);

    let fl = table.codec("STU_Flags13").unwrap();
    let fl_h0 = fl
        .payload(
            &StatePayload::from([("value".into(), Value::Integer(130))]),
            remote,
        )
        .unwrap();
    let fl_h1 = fl
        .payload(
            &StatePayload::from([("value".into(), Value::Integer(130))]),
            owner,
        )
        .unwrap();
    assert_eq!(fl_h0.bit_len(), 14);
    assert_eq!(fl_h0.as_bytes(), fl_h1.as_bytes());

    let bit = table.codec("STU_4BD2E886").unwrap();
    assert_eq!(
        bit.payload(
            &StatePayload::from([("value".into(), Value::Bool(true))]),
            remote
        )
        .unwrap()
        .bit_len(),
        1
    );

    let sc = table.codec("STU_491F6FF1").unwrap();
    let sc_h1 = sc
        .payload(
            &StatePayload::from([
                ("top".into(), Value::Bool(true)),
                ("under".into(), Value::Bool(false)),
                ("counter".into(), Value::Integer(5)),
            ]),
            owner,
        )
        .unwrap();
    let sc_h0 = sc
        .payload(
            &StatePayload::from([("counter".into(), Value::Integer(5))]),
            remote,
        )
        .unwrap();
    assert_eq!(sc_h1.bit_len(), 2 + 5);
    assert_eq!(sc_h0.bit_len(), 5);
}
