use super::encode::write_mask;
use crate::script_init::{
    CapsulePlacement, PhysicsExplosion, Relocation, ScriptedMotion, SurfaceTargetMode, VelocityOp,
    WallContactState, WorldPresentation,
};
mod actor_rekey;
mod animation_elapsed;
mod arming;
mod barrier_health;
mod callouts;
pub(super) mod entity_test_reader;
mod owner_instance_visibility;
mod owner_volley;
mod scene_isolation;
use super::*;
use crate::script_expr::Scope;
use crate::script_init::{
    Diagnostic, EmptyWorld, Issue, MAX_INIT_WORK, MovementSample, Root, Site, Snapshot, initialize,
};
use crate::script_stream::{BodyStream, ChangeKey, DeltaKind};
use serde_json::{Value as Json, json};

mod voice;

const ENTITY: u32 = 0xa000_0101;

pub(crate) const CODECS: &str = r#"{"classes":{
    "12340001":{"name":"STUStatescriptState","codec":"none","stec":false,"status":"VERIFIED","layout":[]},
    "12340002":{"name":"STUStatescriptStateBooleanSwitch","codec":"switch","stec":false,"status":"VERIFIED",
        "layout":[{"op":"bits","f":"current","n":1}]},
    "B591EBFE":{"name":"STU_B591EBFE","codec":"two_bits","stec":false,"status":"VERIFIED",
        "layout":[{"op":"bits","f":"a","n":1},{"op":"if","c":"!a",
                   "then":[{"op":"bits","f":"b","n":1}],"else":[]}]},
    "12340003":{"name":"STU_37D754C8","codec":"subscript","stec":false,"status":"VERIFIED",
        "layout":[{"op":"if","c":"H","then":[{"op":"w_u16","f":"child"},{"op":"bits","f":"flag","n":1}],"else":[]}]},
    "12340004":{"name":"STUStatescriptStateGameMessageEntry","codec":"message","stec":false,"status":"VERIFIED",
        "layout":[{"op":"if","c":"H","then":[{"op":"bits","f":"has_sender","n":1},
                  {"op":"if","c":"has_sender","then":[{"op":"bits","f":"sender_kind","n":1},{"op":"var_b","f":"sender"}],"else":[]}],"else":[]},
                  {"op":"bits","f":"stacked","n":1}]},
    "12340005":{"name":"STUStatescriptStateWait","codec":"none","stec":false,"status":"VERIFIED","layout":[]},
    "594C2D80":{"name":"STUStatescriptStateStack","codec":"stack","stec":false,"status":"VERIFIED",
        "layout":[{"op":"if","c":"H","then":[{"op":"bits","f":"top","n":1},
                  {"op":"bits","f":"under","n":1}],"else":[]}]},
    "B480A974":{"name":"STUStatescriptStateLogicalButton","codec":"button","stec":true,"status":"VERIFIED",
        "layout":[{"op":"if","c":"H","then":[{"op":"bits","f":"counter","n":4}],"else":[]}]},
    "C38B92B4":{"name":"STUStatescriptStateAbility","codec":"ability","stec":false,"status":"VERIFIED",
        "layout":[{"op":"bits","f":"flags","n":8},{"op":"link","f":"link"},
                  {"op":"bits","f":"has_cur","n":1},{"op":"if","c":"has_cur",
                   "then":[{"op":"f32","f":"cur"},{"op":"bits","f":"has_rate","n":1},
                           {"op":"if","c":"has_rate","then":[{"op":"f32","f":"rate"}],"else":[]},
                           {"op":"var_b","f":"t"}],"else":[]}]},
    "2F4E2E3F":{"name":"STU_2F4E2E3F","codec":"none","stec":false,"status":"VERIFIED","layout":[]},
    "6AE5D1A1":{"name":"STUStatescriptStateChaseVar","codec":"chase","stec":false,"status":"VERIFIED",
        "layout":[{"op":"bits","f":"vector","n":1},{"op":"bits","f":"has_remaining","n":1},
                  {"op":"bits","f":"reached","n":1},{"op":"f32","f":"x"},
                  {"op":"if","c":"vector","then":[{"op":"f32","f":"y"},{"op":"f32","f":"z"}],"else":[]},
                  {"op":"if","c":"has_remaining","then":[{"op":"bits","f":"big","n":1},
                   {"op":"if","c":"big","then":[{"op":"bits","f":"remaining","n":32}],
                    "else":[{"op":"bits","f":"remaining","n":16}]}],"else":[]},
                  {"op":"bits","f":"has_last","n":1},{"op":"if","c":"has_last",
                   "then":[{"op":"var_b","f":"t"}],"else":[]}]},
    "EED6D952":{"name":"STUStatescriptStateWeaponVolley","codec":"volley","stec":true,"status":"VERIFIED",
        "layout":[{"op":"if","c":"H","then":[{"op":"signed_var","f":"t1"},
                  {"op":"bits","f":"has_offset","n":1},{"op":"if","c":"has_offset",
                   "then":[{"op":"signed_var","f":"offset"},{"op":"w_u16","f":"subindex"}],"else":[]}],
                   "else":[]},
                  {"op":"bits","f":"has_volleys","n":1},{"op":"if","c":"has_volleys",
                   "then":[{"op":"w_u16","f":"volleys"}],"else":[]},{"op":"bits","f":"counter","n":6}]},
    "D74D4F47":{"name":"STU_D74D4F47","codec":"frames","stec":false,"status":"VERIFIED",
        "layout":[{"op":"bits","f":"target","n":32}]},
    "96F1DBCF":{"name":"STU_96F1DBCF","codec":"flags13","stec":false,"status":"VERIFIED",
        "layout":[{"op":"bits","f":"low","n":6},{"op":"bits","f":"more","n":1},
                  {"op":"if","c":"more","then":[{"op":"bits","f":"high","n":7}],"else":[]}]},
    "77E13026":{"name":"STU_77E13026","codec":"hits","stec":false,"status":"VERIFIED",
        "layout":[{"op":"w_u16","f":"n"},{"op":"repeat","count":"n","f":"hits","body":[]},
                  {"op":"bits","n":1,"f":"flag"}]},
    "41E3C7A7":{"name":"STUStatescriptStateTrackTargets","codec":"targets","stec":false,"status":"VERIFIED",
        "layout":[{"op":"bits","n":1,"f":"has_list"},{"op":"if","c":"has_list",
                   "then":[{"op":"w_u16","f":"n"},{"op":"repeat","count":"n","f":"targets","body":[]}],
                   "else":[]}]},
    "9028E035":{"name":"STU_9028E035","codec":"link","stec":false,"status":"VERIFIED",
        "layout":[{"op":"link","f":"link"}]}
}}"#;

fn node(position: u16, class: &str, state: Option<u16>, mut fields: Json) -> Json {
    fields["m_2BBEEAB8"] = json!(state.is_some());
    fields["m_ADEB6E05"] = json!(false);
    json!({
        "pos":position, "class":class, "uid":position, "rid":position,
        "remote":-1, "state":state, "client_only":false, "server_only":false,
        "fields":fields,
    })
}

fn graph(
    index: u32,
    nodes: Vec<Json>,
    states: Json,
    entries: Json,
    remote: Json,
    sync: Json,
) -> Json {
    json!({
        "index":index, "items":nodes.len(), "nodes":nodes, "states":states,
        "entries":entries, "remote":remote, "sync_vars":sync, "containers":{},
        "unknown_nodes":[], "fields":{"m_9CEC6985":["0x0D800000000001A4"]},
        "header":{
            "m_nodesBitCount":4, "m_statesBitCount":4,
            "m_remoteSyncNodesBitCount":4, "m_syncVarsBitCount":4
        }
    })
}

fn fixture() -> (GraphStore, Snapshot) {
    let root = graph(
        42,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({
                    "m_outPlug":{"$":"Plug","links":[[1,"m_beginPlug"],[2,"m_beginPlug"],
                        [3,"m_beginPlug"],[4,"m_beginPlug"]],"m_FF3DAF1E":[]}
                }),
            ),
            node(
                1,
                "STUStatescriptStateBooleanSwitch",
                Some(0),
                json!({
                    "m_condition":{"$":"STUConfigVarBool","m_value":true}
                }),
            ),
            node(
                2,
                "STU_37D754C8",
                Some(1),
                json!({
                    "m_36F7B64C":{"m_36F7B64C":{"m_C974E369":{"m_graph":"0x058000000000002B"}}}
                }),
            ),
            node(
                3,
                "STUStatescriptState",
                Some(2),
                json!({"m_45216F79":null}),
            ),
            node(4, "STUStatescriptStateGameMessageEntry", Some(3), json!({})),
        ],
        json!([1, 2, 3, 4]),
        json!([0]),
        json!([null, 3, 1, 2, 4, 1]),
        json!([[100, 0, 0], [100, 0, 0], [200, 1, 0], [null, 0, 0]]),
    );
    let child = graph(43, vec![], json!([]), json!([]), json!([]), json!([]));
    let graphs = GraphStore::from_json(
        &serde_json::to_vec(&json!({
            "version":1, "graphs":[root,child], "bodies":{}, "missing":[]
        }))
        .unwrap(),
    )
    .unwrap();
    let entity = Variables::from([
        (7, Value::Asset(0x0580_0000_0000_0042)),
        (55, Value::Integer(-12)),
        (253, Value::Float(200.0)),
        (420, Value::Integer(666)),
    ]);
    let mut root = Root::new(1, 42);
    root.variables.extend([
        (100, Value::Integer(17)),
        (200, Value::Bool(true)),
        (300, Value::Float(3.5)),
        (400, Value::Null),
        (420, Value::Integer(2)),
    ]);
    let snapshot = initialize(
        &graphs,
        ENTITY,
        entity,
        vec![root],
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    assert!(
        snapshot.initialization_complete(),
        "{:?}",
        snapshot.diagnostics
    );
    (graphs, snapshot)
}

fn check(bits: &BitWriter, length: usize, hex: &str) {
    let actual: String = bits
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!((bits.bit_len(), actual.as_str()), (length, hex));
}

/// Raw state 2 is not a stack, so projecting this binding fails.
fn invalid_binding() -> StackBinding {
    StackBinding {
        instance: 1,
        raw_state: 2,
        slot: 0,
        priority: crate::script_expr::StackPriority {
            level: 0,
            above_equals: true,
        },
    }
}

fn table() -> Value {
    Value::Map(vec![(Value::Asset(1), Value::Integer(2))])
}

fn set_variable(snapshot: &mut Snapshot, owner: u16, variable: u32, value: Option<Value>) {
    let values = match owner {
        0 => {
            snapshot.variables_revision += 1;
            &mut snapshot.variables
        }
        id => {
            let inst = snapshot.instances.get_mut(&id).unwrap();
            inst.revision += 1;
            &mut inst.variables
        }
    };
    match value {
        Some(value) => values.insert(variable, value),
        None => values.shift_remove(&variable),
    };
}

fn after_body_change(mut snapshot: ProjectedSnapshot) -> ProjectedSnapshot {
    snapshot.variables.values.swap_remove(&55);
    let root = std::sync::Arc::make_mut(snapshot.instances.get_mut(&1).unwrap());
    root.variables.values.insert(100, Value::Integer(99));
    root.variables.values.swap_remove(&200);
    root.states
        .get_mut(&0)
        .unwrap()
        .payload
        .insert("current".into(), Value::Bool(false));
    root.states.remove(&1);
    root.states.remove(&2);
    snapshot.instances.remove(&2);
    snapshot
}

fn check_emote_presentation_projection(mode: &Json, observed: bool, supported: bool) {
    use crate::script_init::Component;
    use std::sync::Arc;

    let class = mode["class"].as_str().unwrap();
    let graph_id = u32::try_from(mode["graph"].as_u64().unwrap()).unwrap();
    let fields = if observed {
        json!({
            "m_3DE788AE":mode["ready_plug"],
            "m_18D94B00":{"$":"client_resource_expression"},
        })
    } else {
        json!({"m_4DA577AC":{"$":"STUConfigVarInt","m_value":mode["literal_mode"]}})
    };
    let mut state = node(1, class, Some(0), fields);
    if observed {
        state["remote"] = json!(0);
    }
    let graph = graph(
        graph_id,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({"m_outPlug":{"$":"Plug","links":[[1,"m_beginPlug"]],"m_FF3DAF1E":[]}}),
            ),
            state,
        ],
        json!([1]),
        json!([0]),
        if observed { json!([1]) } else { json!([]) },
        json!([]),
    );
    let graphs = Arc::new(
        GraphStore::from_json(
            &serde_json::to_vec(&json!({
                "version": 1, "graphs": [graph], "bodies": {}, "missing": [],
            }))
            .unwrap(),
        )
        .unwrap(),
    );
    let codecs = CodecTable::from_json(
        &json!({"classes":{(class.trim_start_matches("STU_")):{
            "name":class,"codec":mode["codec"],"stec":false,"status":"VERIFIED","layout":[],
        }}})
        .to_string(),
    )
    .unwrap();
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let mut component = Component::start(
        Arc::clone(&graphs),
        ENTITY,
        Variables::new(),
        vec![Root::new(1, graph_id)],
        0,
        &mut EmptyWorld,
        MAX_INIT_WORK,
    )
    .unwrap();
    let snapshot = component.snapshot().unwrap();
    if !supported {
        assert!(matches!(
            snapshot.diagnostics.as_slice(),
            [Diagnostic { issue: Issue::UnsupportedState(rejected), .. }] if rejected == class
        ));
        assert!(snapshot.instances[&1].states.is_empty());
        return;
    }
    let owner = encoder.project(snapshot, View::Owner).unwrap();
    let state = &owner.instances[&1].states[&0];
    assert!(state.active && state.payload.is_empty() && state.link.is_none());
    let observer = encoder.project(snapshot, View::Observer).unwrap();
    assert_eq!(
        observer.instances[&1].states.get(&0),
        observed.then_some(state)
    );

    component.debug_end_state(1, 0, &mut EmptyWorld).unwrap();
    for view in [View::Owner, View::Observer] {
        let ended = encoder
            .project(component.snapshot().unwrap(), view)
            .unwrap();
        assert!(ended.instances[&1].states.is_empty());
    }
}

mod delta_encoding;
mod state_codecs;
mod variable_projection;
