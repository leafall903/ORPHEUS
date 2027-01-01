use crate::script_init::WorldEntities as _;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value as Json, json};

use crate::{
    game_bots::BotWalk,
    game_combat::{
        CombatError, ENCOUNTER_INSTANCE, EncounterPhase, EncounterRegistration, GateDamageStage,
        GateHealth, GateState, RoomSimulation,
    },
    game_heroes::HeroCatalog,
    mover_settings::{MoverCatalog, MoverSettings},
    npc_catalog::NpcDefinition,
    pve_encounter::messages::{
        BOSS_PAUSE, ENCOUNTER_RESULT, POST_MATCH_COMPLETE, POST_MATCH_PHASE,
    },
    scene_assets::{BotQueries, JunkensteinGate, SpawnAnchors},
    script_codecs::CodecTable,
    script_enemy::SceneMessage,
    script_expr::{Scope, Variable},
    script_graph::GraphStore,
    script_init::{self, InitFault, Root, StateKind},
    script_stream::{BodyStream, DeltaKind},
    script_wire::{Value, Variables},
    world::GAME_MODE_ENTITY,
};

pub(super) const GATE_ENTITY: u32 = 0x8000_0032;
pub(super) const FIXTURE_MODE: u64 = 0x0230_0000_0000_019f;
pub(super) const GATE_DAMAGE_MSG: u64 = 0x0240_0000_0000_06b2;
pub(super) const GATE_PING_MSG: u64 = 0x0240_0000_0000_06f9;
pub(super) const CLEAR_COUNTDOWN_MSG: u64 = 0x0240_0000_0000_06fa;
pub(super) const TRIGGER_END_MSG: u64 = 0x0240_0000_0000_06fb;
pub(super) const TRIGGER_FAULT_MSG: u64 = 0x0240_0000_0000_06fc;
pub(super) const READY_MSG: u64 = 0x0240_0000_0000_06fd;
pub(super) const TRIGGER_COMPLETE_MSG: u64 = 0x0240_0000_0000_06fe;
pub(super) const READY_PARAM: u32 = 0x039f;

pub(super) const ENCOUNTER_CODECS: &str = r#"{"classes":{
    "12340001":{"name":"STUStatescriptState","codec":"none","stec":false,"status":"VERIFIED","layout":[]},
    "12340002":{"name":"STUStatescriptStateBooleanSwitch","codec":"switch","stec":false,"status":"VERIFIED",
        "layout":[{"op":"bits","f":"current","n":1}]},
    "12340004":{"name":"STUStatescriptStateGameMessageEntry","codec":"message","stec":false,"status":"VERIFIED",
        "layout":[{"op":"if","c":"H","then":[{"op":"bits","f":"has_sender","n":1}],"else":[]},
                  {"op":"bits","f":"stacked","n":1}]},
    "594C2D80":{"name":"STUStatescriptStateStack","codec":"stack","stec":false,"status":"VERIFIED",
        "layout":[{"op":"if","c":"H","then":[{"op":"bits","f":"top","n":1},
                  {"op":"bits","f":"under","n":1}],"else":[]}]},
    "6AE5D1A1":{"name":"STUStatescriptStateChaseVar","codec":"chase","stec":false,"status":"VERIFIED",
        "layout":[{"op":"bits","f":"vector","n":1},{"op":"bits","f":"has_remaining","n":1},
                  {"op":"bits","f":"reached","n":1},{"op":"f32","f":"x"},
                  {"op":"if","c":"vector","then":[{"op":"f32","f":"y"},{"op":"f32","f":"z"}],"else":[]},
                  {"op":"if","c":"has_remaining","then":[{"op":"bits","f":"big","n":1},
                   {"op":"if","c":"big","then":[{"op":"bits","f":"remaining","n":32}],
                    "else":[{"op":"bits","f":"remaining","n":16}]}],"else":[]},
                  {"op":"bits","f":"has_last","n":1},{"op":"if","c":"has_last",
                   "then":[{"op":"var_b","f":"t"}],"else":[]}]},
    "38EE1100":{"name":"STU_38EE1100","codec":"send","stec":false,"status":"VERIFIED","layout":[]}
}}"#;

pub(super) fn var(id: u32, entity: bool) -> Json {
    json!({"$": "STUConfigVarDynamic", "m_identifier": id, "m_60DB8F99": entity})
}

pub(super) fn plug(links: &[(u16, &str)], states: &[u16]) -> Json {
    json!({"$": "Plug", "links": links, "m_FF3DAF1E": states})
}

pub(super) fn node(position: u16, class: &str, state: Option<u16>, mut fields: Json) -> Json {
    fields["m_2BBEEAB8"] = json!(state.is_some());
    fields["m_ADEB6E05"] = json!(
        class.contains("Action")
            || matches!(
                class,
                "STU_0F647E55" | "STU_57692020" | "STU_100EF8C2" | "STU_C43F9944" | "STU_523EE38D"
            )
    );
    json!({
        "pos": position,
        "class": class,
        "uid": position,
        "rid": position,
        "remote": -1,
        "state": state,
        "client_only": false,
        "server_only": false,
        "fields": fields,
    })
}

pub(super) fn remote_node(
    position: u16,
    class: &str,
    state: Option<u16>,
    remote: i16,
    mut fields: Json,
) -> Json {
    fields["m_2BBEEAB8"] = json!(state.is_some());
    fields["m_ADEB6E05"] = json!(matches!(class, "STU_100EF8C2"));
    json!({
        "pos": position,
        "class": class,
        "uid": position,
        "rid": position,
        "remote": remote,
        "state": state,
        "client_only": false,
        "server_only": false,
        "fields": fields,
    })
}

pub(super) fn graph(
    index: u32,
    items: u16,
    nodes: Vec<Json>,
    states: Json,
    entries: Json,
    remote: Json,
    sync_vars: Json,
) -> Json {
    json!({
        "index": index,
        "items": items,
        "nodes": nodes,
        "states": states,
        "entries": entries,
        "remote": remote,
        "sync_vars": sync_vars,
        "containers": {},
        "unknown_nodes": [],
        "fields": {},
        "header": {
            "m_nodesBitCount": 6,
            "m_statesBitCount": 6,
            "m_remoteSyncNodesBitCount": 4,
            "m_syncVarsBitCount": 4
        }
    })
}

pub(super) fn gate_graph_json() -> Json {
    let nodes = vec![
        node(
            0,
            "STUStatescriptEntry",
            None,
            json!({
                "m_outPlug": plug(&[
                    (1, "m_inPlug"),
                    (2, "m_inPlug"),
                    (3, "m_inPlug"),
                    (4, "m_inPlug"),
                    (5, "m_beginPlug"),
                    (6, "m_beginPlug"),
                    (14, "m_beginPlug"),
                    (15, "m_beginPlug"),
                    (16, "m_beginPlug"),
                    (17, "m_beginPlug"),
                ], &[])
            }),
        ),
        node(
            1,
            "STU_0F647E55",
            None,
            json!({
                "m_67465E75": {"$": "STUConfigVarInt", "m_value": 2},
                "m_targets": {"$": "STU_B5A0CAF0"}
            }),
        ),
        node(
            2,
            "STUStatescriptActionSetVar",
            None,
            json!({
                "m_out_Var": var(8571, true),
                "m_value": {"$": "STUConfigVarInt", "m_value": 1}
            }),
        ),
        node(
            3,
            "STUStatescriptActionSetVar",
            None,
            json!({
                "m_out_Var": var(8569, true),
                "m_value": {"$": "STUConfigVarFloat", "m_value": 0.0}
            }),
        ),
        node(
            4,
            "STUStatescriptActionSetVar",
            None,
            json!({
                "m_out_Var": var(7786, true),
                "m_value": {"$": "STUConfigVarFloat", "m_value": 1000.0}
            }),
        ),
        node(
            5,
            "STUStatescriptStateStack",
            Some(0),
            json!({
                "m_out_Var": var(7786, true),
                "m_value": var(8567, false)
            }),
        ),
        node(
            6,
            "STUStatescriptStateBooleanSwitch",
            Some(2),
            json!({
                "m_condition": {
                    "$": "STU_919FD47C",
                    "m_expression": {
                        "m_opcodes": [8, 0, 6, 0, 36, 0],
                        "m_dynamicVars": [var(8571, true)],
                        "m_D99EF254": [0.0]
                    }
                }
            }),
        ),
        node(
            7,
            "STUStatescriptEntryGameMessage",
            None,
            json!({
                "m_gameMessage": {"m_gameMessage": format!("0x{GATE_DAMAGE_MSG:016X}")},
                "m_outPlug": plug(&[(8, "m_inPlug")], &[])
            }),
        ),
        node(
            8,
            "STUStatescriptActionSetVar",
            None,
            json!({
                "m_out_Var": var(8569, true),
                "m_value": {
                    "$": "STU_919FD47C",
                    "m_expression": {
                        "m_opcodes": [8, 0, 13, 1, 23, 0],
                        "m_dynamicVars": [var(8569, true), var(0x03ac, false)],
                        "m_D99EF254": []
                    }
                },
                "m_outPlug": plug(&[(9, "m_inPlug")], &[])
            }),
        ),
        node(
            9,
            "STUStatescriptActionSetVar",
            None,
            json!({
                "m_out_Var": var(8571, true),
                "m_value": {
                    "$": "STU_919FD47C",
                    "m_expression": {
                        "m_opcodes": [6, 0, 8, 0, 8, 1, 24, 8, 0, 26, 64, 0],
                        "m_dynamicVars": [var(7786, true), var(8569, true)],
                        "m_D99EF254": [0.0]
                    }
                },
                "m_outPlug": plug(&[(11, "m_inPlug")], &[])
            }),
        ),
        node(10, "STUStatescriptState", Some(3), json!({})),
        node(
            11,
            "STUStatescriptActionSendGameMessage",
            None,
            json!({
                "m_gameMessage": {"m_gameMessage": format!("0x{GATE_PING_MSG:016X}")},
                "m_targets": {"$": "STU_A3DEF368"}
            }),
        ),
        node(
            12,
            "STUStatescriptEntryGameMessage",
            None,
            json!({
                "m_gameMessage": {"m_gameMessage": format!("0x{ENCOUNTER_RESULT:016X}")},
                "m_outPlug": plug(&[(13, "m_inPlug")], &[])
            }),
        ),
        node(
            13,
            "STUStatescriptActionSetVar",
            None,
            json!({
                "m_out_Var": var(1303, false),
                "m_value": {
                    "$": "STU_919FD47C",
                    "m_expression": {
                        "m_opcodes": [13, 0, 0],
                        "m_dynamicVars": [var(0x03b5, false)],
                        "m_D99EF254": []
                    }
                }
            }),
        ),
        node(
            14,
            "STUStatescriptStateBooleanSwitch",
            Some(7),
            json!({
                "m_condition": {
                    "$": "STU_919FD47C",
                    "m_expression": {
                        "m_opcodes": [8, 0, 6, 0, 36, 0],
                        "m_dynamicVars": [var(8571, true)],
                        "m_D99EF254": [0.75]
                    }
                },
                "m_trueSubgraphPlug": plug(&[(10, "m_beginPlug")], &[3])
            }),
        ),
        node(
            15,
            "STUStatescriptStateBooleanSwitch",
            Some(8),
            json!({
                "m_condition": {
                    "$": "STU_919FD47C",
                    "m_expression": {
                        "m_opcodes": [8, 0, 6, 0, 33, 8, 0, 6, 1, 36, 25, 0],
                        "m_dynamicVars": [var(8571, true)],
                        "m_D99EF254": [0.75, 0.50]
                    }
                },
                "m_trueSubgraphPlug": plug(&[(20, "m_beginPlug")], &[4])
            }),
        ),
        node(
            16,
            "STUStatescriptStateBooleanSwitch",
            Some(9),
            json!({
                "m_condition": {
                    "$": "STU_919FD47C",
                    "m_expression": {
                        "m_opcodes": [8, 0, 6, 0, 33, 8, 0, 6, 1, 36, 25, 0],
                        "m_dynamicVars": [var(8571, true)],
                        "m_D99EF254": [0.50, 0.25]
                    }
                },
                "m_trueSubgraphPlug": plug(&[(21, "m_beginPlug")], &[5])
            }),
        ),
        node(
            17,
            "STUStatescriptStateBooleanSwitch",
            Some(10),
            json!({
                "m_condition": {
                    "$": "STU_919FD47C",
                    "m_expression": {
                        "m_opcodes": [8, 0, 6, 0, 33, 8, 0, 6, 1, 36, 25, 0],
                        "m_dynamicVars": [var(8571, true)],
                        "m_D99EF254": [0.25, 0.0]
                    }
                },
                "m_trueSubgraphPlug": plug(&[(22, "m_beginPlug")], &[6])
            }),
        ),
        node(20, "STUStatescriptState", Some(4), json!({})),
        node(21, "STUStatescriptState", Some(5), json!({})),
        node(22, "STUStatescriptState", Some(6), json!({})),
    ];
    graph(
        0x0ca7,
        23,
        nodes,
        json!([5, null, 6, 10, 20, 21, 22, 14, 15, 16, 17]),
        json!([0, 7, 12]),
        json!([6, 10, 20, 21, 22]),
        json!([[8571, 0, 0], [8569, 0, 0], [7786, 0, 0]]),
    )
}

pub(super) fn mode_graphs_json() -> Vec<Json> {
    let shared = graph(
        0x0c8e,
        0,
        vec![],
        json!([]),
        json!([]),
        json!([]),
        json!([]),
    );

    let mut encounter_states = vec![Json::Null; 53];
    encounter_states[0] = json!(1); // BooleanSwitch watching gate 8571 < 1.0
    encounter_states[1] = json!(2); // State activated on foreign change
    encounter_states[25] = json!(76); // BOSS_PAUSE persistent send
    encounter_states[3] = json!(18); // POST_MATCH_PHASE persistent send
    encounter_states[4] = json!(9); // 0x180a post-match subscript
    encounter_states[52] = json!(4); // Countdown ChaseVar

    let encounter_nodes = vec![
        node(
            0,
            "STUStatescriptEntry",
            None,
            json!({
                "m_outPlug": plug(&[(1, "m_beginPlug"), (4, "m_beginPlug")], &[])
            }),
        ),
        node(
            1,
            "STUStatescriptStateBooleanSwitch",
            Some(0),
            json!({
                "m_condition": {
                    "$": "STU_919FD47C",
                    "m_configVars": [{"$": "STUConfigVarInt", "m_value": 8571}],
                    "m_expression": {
                        "m_opcodes": [8, 0, 14, 0, 15, 6, 0, 34, 0],
                        "m_dynamicVars": [var(8439, true)],
                        "m_D99EF254": [1.0]
                    }
                },
                "m_trueSubgraphPlug": plug(&[(2, "m_beginPlug")], &[1])
            }),
        ),
        node(
            2,
            "STUStatescriptState",
            Some(1),
            json!({
                "m_onBeginPlug": plug(&[(3, "m_inPlug")], &[])
            }),
        ),
        node(
            3,
            "STUStatescriptActionSetVar",
            None,
            json!({
                "m_out_Var": var(9001, true),
                "m_value": {"$": "STUConfigVarInt", "m_value": 1}
            }),
        ),
        node(
            4,
            "STUStatescriptStateChaseVar",
            Some(52),
            json!({
                "m_out_Var": var(1303, true),
                "m_EB0FC261": {"$": "STUConfigVarFloat", "m_value": 3.0}
            }),
        ),
        node(
            5,
            "STUStatescriptEntryGameMessage",
            None,
            json!({
                "m_gameMessage": {"m_gameMessage": format!("0x{GATE_PING_MSG:016X}")},
                "m_outPlug": plug(&[(6, "m_inPlug")], &[])
            }),
        ),
        node(
            6,
            "STUStatescriptActionSetVar",
            None,
            json!({
                "m_out_Var": var(9002, true),
                "m_value": {"$": "STUConfigVarInt", "m_value": 1}
            }),
        ),
        node(
            7,
            "STUStatescriptEntryGameMessage",
            None,
            json!({
                "m_gameMessage": {"m_gameMessage": format!("0x{CLEAR_COUNTDOWN_MSG:016X}")},
                "m_outPlug": plug(&[(4, script_init::ABORT_PLUG)], &[])
            }),
        ),
        node(
            8,
            "STUStatescriptEntryGameMessage",
            None,
            json!({
                "m_gameMessage": {"m_gameMessage": format!("0x{TRIGGER_END_MSG:016X}")},
                "m_outPlug": plug(&[
                    (76, "m_beginPlug"),
                    (18, "m_beginPlug"),
                    (265, "m_inPlug"),
                    (84, "m_inPlug"),
                ], &[])
            }),
        ),
        node(
            9,
            "STU_37D754C8",
            Some(4),
            json!({
                "m_36F7B64C": {
                    "m_36F7B64C": {
                        "m_C974E369": {"m_graph": "0x058000000000180A"}
                    }
                }
            }),
        ),
        node(
            12,
            "STUStatescriptEntryGameMessage",
            None,
            json!({
                "m_gameMessage": {"m_gameMessage": format!("0x{TRIGGER_COMPLETE_MSG:016X}")},
                "m_outPlug": plug(&[(9, "m_beginPlug")], &[])
            }),
        ),
        node(
            10,
            "STUStatescriptEntryGameMessage",
            None,
            json!({
                "m_gameMessage": {"m_gameMessage": format!("0x{TRIGGER_FAULT_MSG:016X}")},
                "m_outPlug": plug(&[(11, "m_inPlug")], &[])
            }),
        ),
        node(
            11,
            "STUStatescriptEntry",
            None,
            json!({
                "m_outPlug": plug(&[(11, "m_inPlug")], &[])
            }),
        ),
        node(
            18,
            "STU_38EE1100",
            Some(3),
            json!({
                "m_gameMessage": {"m_gameMessage": format!("0x{POST_MATCH_PHASE:016X}")},
                "m_target": {
                    "$": "STU_1D719351",
                    "m_111E4A0E": 0,
                    "m_1199BFE0": 1,
                    "m_6A8DB059": 1
                },
                "m_67FD6A60": 1
            }),
        ),
        node(
            76,
            "STU_38EE1100",
            Some(25),
            json!({
                "m_gameMessage": {"m_gameMessage": format!("0x{BOSS_PAUSE:016X}")},
                "m_target": {
                    "$": "STU_1D719351",
                    "m_111E4A0E": 0,
                    "m_1199BFE0": 1,
                    "m_6A8DB059": 1
                },
                "m_67FD6A60": 1
            }),
        ),
        node(
            84,
            "STU_57692020",
            None,
            json!({
                "m_gameMessage": {"m_gameMessage": format!("0x{ENCOUNTER_RESULT:016X}")},
                "m_params": [
                    {"m_B5051BCE": "0x0A400000000003AE", "m_value": {"$": "STUConfigVarInt", "m_value": 1}},
                    {"m_B5051BCE": "0x0A400000000003AD", "m_value": {"$": "STUConfigVarInt", "m_value": 2}},
                    {"m_B5051BCE": "0x0A400000000003B4", "m_value": {"$": "STUConfigVarInt", "m_value": 100}},
                    {"m_B5051BCE": "0x0A400000000003B5", "m_value": {"$": "STUConfigVarInt", "m_value": 3}}
                ]
            }),
        ),
        remote_node(
            265,
            "STU_100EF8C2",
            None,
            0,
            json!({
                "m_gameMessage": {"m_gameMessage": "0x02400000000006E0"}
            }),
        ),
    ];

    let encounter = graph(
        0x0c8c,
        266,
        encounter_nodes,
        Json::Array(encounter_states),
        json!([0, 5, 7, 8, 10, 12]),
        json!([4, 265]),
        json!([[1303, 0, 0]]),
    );

    let post_match_child = graph(
        0x180a,
        29,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({
                    "m_outPlug": plug(&[(28, "m_inPlug")], &[])
                }),
            ),
            node(
                28,
                "STU_C43F9944",
                None,
                json!({
                    "m_gameMessage": {"m_gameMessage": format!("0x{POST_MATCH_COMPLETE:016X}")}
                }),
            ),
        ],
        json!([]),
        json!([0]),
        json!([]),
        json!([]),
    );

    let enemy_body = graph(
        0x0cbc,
        58,
        vec![
            node(
                0,
                "STUStatescriptEntryGameMessage",
                None,
                json!({
                    "m_gameMessage": {"m_gameMessage": format!("0x{ENCOUNTER_RESULT:016X}")},
                    "m_outPlug": plug(&[(57, "m_inPlug")], &[])
                }),
            ),
            node(
                57,
                "STU_523EE38D",
                None,
                json!({
                    "m_entity": {"$": "STU_B5A0CAF0"}
                }),
            ),
        ],
        json!([]),
        json!([0]),
        json!([]),
        json!([]),
    );

    let enemy_control = graph(43, 0, vec![], json!([]), json!([]), json!([]), json!([]));

    vec![
        shared,
        encounter,
        post_match_child,
        enemy_body,
        enemy_control,
    ]
}

pub(super) fn synthetic_bundle() -> (Arc<GraphStore>, Arc<CodecTable>) {
    let mut graphs = vec![gate_graph_json()];
    graphs.extend(mode_graphs_json());
    let body_def = json!({
        "hero": "0x02E0000000000175",
        "name": "Synthetic Zomnic",
        "manager": null,
        "weapons": [],
        "graphs": [{"graph": 0x0cbc, "m_1EB5A024": null, "m_75408640": 0}],
        "target_tags": []
    });
    let control_def = json!({
        "hero": null,
        "name": "Synthetic Zomnic Control",
        "manager": null,
        "weapons": [],
        "ai_weapon_identifiers": {"0": [0x0d80_0000_0000_023au64]},
        "graphs": [{"graph": 43, "m_1EB5A024": null, "m_75408640": 0}],
        "target_tags": []
    });
    let bundle = json!({
        "version": 1,
        "graphs": graphs,
        "bodies": {},
        "entities": {},
        "missing": [],
        "junkenstein": {
            "pairs": {
                "0x02E0000000000175": {
                    "body": "0x04000000000016BE",
                    "controller": "0x04000000000016BF"
                }
            },
            "entities": {
                "0x04000000000016BE": body_def,
                "0x04000000000016BF": control_def
            }
        }
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    let codecs = Arc::new(CodecTable::from_json(ENCOUNTER_CODECS).unwrap());
    (graphs, codecs)
}

pub(super) fn synthetic_gate() -> JunkensteinGate {
    JunkensteinGate {
        entity: GATE_ENTITY,
        position: [0.0, 0.0, 0.0],
        graph: 0x0ca7,
    }
}

pub(super) fn build_registration(
    room: &mut RoomSimulation,
    graphs: Arc<GraphStore>,
    codecs: Arc<CodecTable>,
) -> EncounterRegistration {
    let gate = synthetic_gate();
    let mut gate_state = GateState::default();
    let mode_variables = Variables::from([(8439, Value::Entity(gate.entity))]);
    let gate_script = room
        .with_gate_script_world(
            Arc::clone(&graphs),
            FIXTURE_MODE,
            gate.entity,
            &mut gate_state,
            Arc::new(mode_variables.clone()),
            |world| {
                script_init::Component::start(
                    Arc::clone(&graphs),
                    gate.entity,
                    Variables::new(),
                    vec![Root::new(1, gate.graph)],
                    0,
                    world,
                    script_init::MAX_INIT_WORK,
                )
            },
        )
        .unwrap();
    let gate_variables = gate_script
        .snapshot()
        .expect("started gate script")
        .variables
        .clone();
    let anchors = Arc::new(SpawnAnchors::default());
    let mut result_action = None;
    let mut screens_complete = false;
    let script = room
        .with_encounter_script_world(
            Arc::clone(&graphs),
            FIXTURE_MODE,
            gate,
            anchors,
            gate_variables,
            0,
            0,
            None,
            &mut result_action,
            &mut screens_complete,
            |startup| {
                script_init::Component::start(
                    Arc::clone(&graphs),
                    GAME_MODE_ENTITY,
                    mode_variables,
                    vec![Root::new(1, 0x0c8e), Root::new(ENCOUNTER_INSTANCE, 0x0c8c)],
                    0,
                    startup,
                    script_init::MAX_INIT_WORK,
                )
            },
        )
        .unwrap();
    assert!(
        script.snapshot().unwrap().initialization_complete(),
        "encounter diagnostics: {:?}",
        script.snapshot().unwrap().diagnostics
    );
    EncounterRegistration {
        voice_set: crate::pve_encounter::voice::ENCOUNTER_VOICE_SET,
        graphs,
        npcs: None,
        heroes: Arc::new(HeroCatalog::default()),
        movers: Arc::new(MoverCatalog::with_entries([
            (
                crate::mover_settings::SOLDIER_BODY,
                crate::mover_settings::MoverSettings::default(),
            ),
            (
                0x0400_0000_0000_1403,
                crate::mover_settings::MoverSettings::default(),
            ),
            (
                0x0400_0000_0000_16be,
                crate::mover_settings::MoverSettings::default(),
            ),
            (
                0x0000_0000_0000_0002,
                crate::mover_settings::MoverSettings::default(),
            ),
        ])),
        mode: FIXTURE_MODE,
        script,
        codecs: Some(codecs),
        gate_script,
        gate_state,
        team: 0,
        difficulty: 0,
        ready_message: READY_MSG,
        ready_parameter: READY_PARAM,
        result_action: None,
        screens_complete: false,
    }
}

pub(super) fn setup_registered_room() -> (RoomSimulation, Arc<GraphStore>, Arc<CodecTable>) {
    let (graphs, codecs) = synthetic_bundle();
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.register_junkenstein_gate(synthetic_gate(), Arc::new(SpawnAnchors::default()))
        .unwrap();
    let reg = build_registration(&mut room, Arc::clone(&graphs), Arc::clone(&codecs));
    room.register_junkenstein_encounter(reg).unwrap();
    (room, graphs, codecs)
}

pub(super) fn setup_room_with_gate_graph(
    gate_graph: Json,
) -> (RoomSimulation, Arc<GraphStore>, Arc<CodecTable>) {
    let mut graphs = vec![gate_graph];
    graphs.extend(mode_graphs_json());
    let bundle = json!({
        "version": 1,
        "graphs": graphs,
        "bodies": {},
        "entities": {},
        "missing": []
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    let codecs = Arc::new(CodecTable::from_json(ENCOUNTER_CODECS).unwrap());
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.register_junkenstein_gate(synthetic_gate(), Arc::new(SpawnAnchors::default()))
        .unwrap();
    let reg = build_registration(&mut room, Arc::clone(&graphs), Arc::clone(&codecs));
    room.register_junkenstein_encounter(reg).unwrap();
    (room, graphs, codecs)
}

mod lifecycle_and_validation;
