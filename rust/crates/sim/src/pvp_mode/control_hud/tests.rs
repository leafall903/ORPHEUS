use serde_json::{Value as Json, json};

use super::*;
use crate::pvp_rules::SettingRow;

pub(in crate::pvp_mode) fn assert_stage_selection(
    contract: &Json,
    overrides: &CustomModeRules,
    fixed_stage: usize,
) {
    let rule = contract["rule"].as_u64().unwrap() as u32;
    let cases = contract["cases"].as_array().unwrap();
    let graph_index = 42;
    let mode = 0xa5;
    let dynamic =
        |id, shared| json!({"$":"STUConfigVarDynamic", "m_identifier":id, "m_60DB8F99":shared});
    let node = |pos: usize, class: &str, state: Option<u16>, remote: i16, fields: Json| {
        json!({
            "pos":pos, "rid":pos, "uid":pos, "class":class, "state":state, "remote":remote,
            "client_only":false, "server_only":false, "fields":fields
        })
    };
    let mut operands = Vec::new();
    let mut assignments = Vec::new();
    for (index, case) in cases.iter().enumerate() {
        let pos = index + 4;
        operands.push(json!({
            "$":"STU_ACACAD83", "links":[[pos, "m_inPlug"]],
            "m_value":{"$":"STUConfigVarIdentifier", "m_identifier":case[0]}
        }));
        assignments.push(node(
            pos,
            "STUStatescriptActionSetVar",
            None,
            -1,
            json!({
                "m_out_Var":dynamic(STAGE,false),
                "m_value":{"$":"STUConfigVarInt", "m_value":case[1]}, "m_ADEB6E05":1
            }),
        ));
    }
    let mut nodes = vec![
        node(
            0,
            "STUStatescriptEntry",
            None,
            -1,
            json!({
                "m_outPlug":{"$":"STUStatescriptOutputPlug", "links":[[1,"m_beginPlug"],[2,"m_beginPlug"]]}
            }),
        ),
        node(
            1,
            "STU_DEBD057B",
            Some(0),
            -1,
            json!({
                "m_262AE982":{"$":"STU_3832D36C", "m_value":dynamic(rule,true)},
                "m_F0F0720B":1, "m_2BBEEAB8":1, "m_05706D1C":operands,
                "m_A5EF385D":{"$":"STU_904BFCEC", "links":[[3,"m_beginPlug"]], "m_FF3DAF1E":[2]}
            }),
        ),
        node(
            2,
            "STUStatescriptStateStack",
            Some(1),
            0,
            json!({
                "m_2BBEEAB8":1, "m_out_Var":dynamic(STAGE,true), "m_value":dynamic(STAGE,false)
            }),
        ),
        node(
            3,
            "STU_2F4E2E3F",
            Some(2),
            -1,
            json!({
                "m_2BBEEAB8":1, "m_B7A3CF78":dynamic(ROUND_NUMBER_INPUT.id,false)
            }),
        ),
    ];
    nodes.extend(assignments);
    let bundle = json!({
        "version":1, "bodies":{}, "missing":[],
        "mode_rulesets":[{"mode":format!("{mode:#018X}"), "rules":[{"id":rule,"value":contract["default"]}]}],
        "graphs":[{
            "index":graph_index, "items":nodes.len(), "entries":[0], "states":[1,2,3], "remote":[2],
            "sync_vars":[[STAGE,0,1],[STAGE,1,1]], "containers":{}, "unknown_nodes":[], "fields":{},
            "nodes":nodes, "header":{
                "m_nodesBitCount":4, "m_statesBitCount":4, "m_remoteSyncNodesBitCount":4, "m_syncVarsBitCount":4
            }
        }]
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    let mut scope = BTreeSet::new();
    let selection = StageSelection::bind(graphs.graph(graph_index).unwrap(), &mut scope).unwrap();
    let scope = Arc::new(scope);
    let default = graphs.mode_ruleset_value(mode, 0, selection.rule());
    let Some(Value::Asset(default_identifier)) = default else {
        panic!("missing authored default stage rule");
    };
    let mut random_override = overrides.clone();
    random_override.map_overrides.insert(
        0,
        SettingRow {
            id: rule,
            raw: default_identifier as u32,
            value_type: 3,
        },
    );
    for (rules, expected) in [
        (Some(overrides), Some(fixed_stage)),
        (None, None),
        (Some(&random_override), None),
    ] {
        let mut ecs = EcsWorld::new();
        ecs.insert_resource(ScriptEnvResource::new(Arc::clone(&graphs), mode));
        let subject = ecs
            .spawn((
                RoomPublicationSubject {
                    wire: GAME_MODE_ENTITY,
                    position: None,
                },
                RoomPublicationRules(
                    selection
                        .input(default.clone(), rules)
                        .into_iter()
                        .collect(),
                ),
            ))
            .id();
        let mut world = RoomScriptWorld::new(&mut ecs, subject).with_viewer_team(-1);
        let mut root = Root::scoped(MODE_ROOT_INSTANCE, graph_index, Arc::clone(&scope));
        root.variables
            .insert(ROUND_NUMBER_INPUT.id, Value::Integer(0));
        let vm = Component::start_with_public_schema(
            Arc::clone(&graphs),
            GAME_MODE_ENTITY,
            Variables::new(),
            vec![root],
            0,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        assert!(vm.snapshot().unwrap().diagnostics.is_empty());
        assert_eq!(selection.initial_stage(&vm, cases.len()).unwrap(), expected);
    }
}

#[test]
#[ignore = "tier:t3a-runtime: requires prepared 104319 Control mode and overlay graphs"]
fn prepared_control_room_appearance_follows_mode_provider() {
    use crate::{
        game_content::MapCatalog,
        pvp_mode::{MODE_CONTROL, START_IMMEDIATELY},
        room_primitives::BarrierKind,
        room_script_world::components::RoomPublicationModeInputs,
    };

    let contract: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/control-room-appearance-provider-v1.json"
    )))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let state = |name: &str| expected[name].as_u64().unwrap() as u16;
    let dir = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
    let map = MapCatalog::load(dir.join("data/game_maps_174.json"))
        .unwrap()
        .game_map(
            orpheus_core::parse_guid(input["map"].as_str().unwrap()).unwrap(),
            MODE_CONTROL,
            "Control",
            false,
            &[6, 6],
        )
        .unwrap();
    let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
    let wire = scene
        .control_round()
        .unwrap()
        .barriers
        .entries
        .iter()
        .find(|entry| {
            entry.kind == BarrierKind::Overlay
                && entry.placeable == input["placeable"].as_u64().unwrap() as u32
        })
        .unwrap()
        .entity;
    let ecs = &mut scene.simulation_mut().world;
    let topic = orpheus_core::parse_guid(expected["topic"].as_str().unwrap()).unwrap();
    let providers = ecs.resource_scope(
        |ecs, mut hud: bevy_ecs::change_detection::Mut<'_, ControlHud>| {
            let mut host = RoomScriptWorld::new(ecs, hud.subject).with_viewer_team(-1);
            hud.mode
                .room_publications(&mut host)
                .unwrap()
                .into_iter()
                .filter(|row| row.message.id == topic)
                .collect::<Vec<_>>()
        },
    );
    assert_eq!(providers.len(), 1);
    let provider = &providers[0];
    assert_eq!(provider.source.entity, GAME_MODE_ENTITY);
    assert_eq!(provider.source.instance, MODE_ROOT_INSTANCE);
    assert!(provider.recipients.is_none());
    assert!(provider.message.parameters.is_empty());
    let graphs = Arc::clone(&ecs.resource::<ScriptEnvResource>().graphs);
    let mode = graphs.graph(provider.source.graph).unwrap();
    assert_eq!(
        mode.node(provider.source.node.unwrap()).unwrap().state,
        Some(state("publisher"))
    );

    // This isolated receiver uses schema defaults. The runtime has no overlay
    // placement overrides, so this does not assert either team's visibility.
    let subject = ecs
        .spawn((
            RoomPublicationSubject {
                wire,
                position: None,
            },
            RoomPublicationModeInputs(Variables::new()),
        ))
        .id();
    let mut host = RoomScriptWorld::new(ecs, subject);
    let root = Root::new(1, input["receiver_graph"].as_u64().unwrap() as u32);
    let mut vm = Component::start_with_public_schema(
        graphs,
        wire,
        Variables::new(),
        vec![root],
        0,
        &mut host,
        MAX_INIT_WORK,
    )
    .unwrap();
    for step in input["provider_present"].as_array().unwrap() {
        let present = step.as_bool().unwrap();
        vm.reconcile_room_publications(if present { &providers } else { &[] }, &mut host)
            .unwrap();
        let snapshot = vm.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{:?}",
            snapshot.diagnostics
        );
        let states = &snapshot.instances[&1].states;
        let active = |name| states.get(&state(name)).is_some_and(|s| s.active);
        assert!(active("subscription"));
        assert_eq!(active("provided"), present);
        assert_eq!(active("withdrawn"), !present);
    }
}

#[test]
fn appearance_provider_requires_one_networked_startup_broadcast() {
    let contract: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/control-room-appearance-provider-v1.json"
    )))
    .unwrap();
    for case in contract["binding_cases"].as_array().unwrap() {
        let publisher = |pos: u16| {
            json!({
                "pos":pos,"rid":pos,"uid":pos,"class":"STU_38EE1100","state":pos-1,"remote":pos-1,
                "client_only":false,"server_only":false,
                "fields":{
                    "m_gameMessage":{"$":"STUConfigVarGameMessage","m_gameMessage":contract["expected"]["topic"]},
                    "m_target":{"$":case["target"]}
                }
            })
        };
        let links = (1..=case["publisher_count"].as_u64().unwrap())
            .map(|pos| json!([pos, "m_beginPlug"]))
            .collect::<Vec<_>>();
        let bundle = json!({
            "version":1,"bodies":{},"missing":[],
            "graphs":[{
                "index":42,"items":3,"entries":[0],"states":[1,2],"remote":[1,2],
                "sync_vars":[],"containers":{},"unknown_nodes":[],"fields":{},
                "header":{"m_nodesBitCount":4,"m_statesBitCount":4,"m_remoteSyncNodesBitCount":4,"m_syncVarsBitCount":4},
                "nodes":[
                    {"pos":0,"uid":0,"rid":0,"class":"STUStatescriptEntry","state":null,"remote":-1,
                     "client_only":false,"server_only":false,
                     "fields":{"m_outPlug":{"$":"STUStatescriptOutputPlug","links":links}}},
                    publisher(1),publisher(2)
                ]
            }]
        });
        let graphs = GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap();
        assert_eq!(
            appearance_provider(graphs.graph(42).unwrap()),
            case["bound"].as_bool().unwrap().then_some((0, 1)),
            "{case}"
        );
    }
}
