//! Synthetic script and input builders shared by the room scenarios.
use super::*;

pub(super) fn factory(graph: Json, classes: Json) -> PlayerBodyFactory {
    factory_with_graphs(graph, classes, Vec::new())
}

pub(super) fn factory_with_graphs(
    graph: Json,
    classes: Json,
    mut graphs: Vec<Json>,
) -> PlayerBodyFactory {
    graphs.push(graph.clone());
    let hero = Hero {
        en_name: None,
        guid: SOLDIER,
        body: 0x0400_0000_0000_0001,
        name: "Fixture".into(),
        role: "Damage".into(),
    };
    let bundle = json!({
        "version":1, "missing":[], "authored_classes":classes,
        "graphs":graphs, "bodies":{
            format!("0x{:016X}",hero.body):{
                "hero":format!("0x{:016X}",hero.guid), "name":"Fixture",
                "graphs":[{"graph":graph["index"],"m_75408640":0}], "manager":null,"weapons":[]
            }
        }
    });
    PlayerBodyFactory::from_body(
        Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap()),
        Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
        PRACTICE_RANGE_MODE,
        &hero,
        Some(crate::game_pools::HealthPools {
            health: 200.0,
            armour: 0.0,
            shields: 0.0,
        }),
        false,
    )
    .unwrap()
    .with_strict(true)
}

pub(super) fn pulse_factory(
    radius: f64,
    delta: f64,
    relation: &str,
    require_sight: bool,
    self_pulse: Option<f64>,
) -> PlayerBodyFactory {
    // Use the interval graph's start/abort messages and replace its single target action.
    let mut interval = fixture!("script-interval-health")["input"]["bundle"].take();
    let mut radial = fixture!("script-radial-health")["input"]["bundle"].take();
    let mut action = radial["graphs"][0]["nodes"][1].take();
    action["fields"]["area"]["line_of_sight"] = json!(require_sight);
    action["fields"]["area"]["radius"] = json!(radius);
    action["fields"]["area"]["filter"]["relation"] = json!(relation);
    action["fields"]["delta"] = json!(delta);
    action["fields"]["edge_scale"] = json!(1);
    action["fields"]["m_outPlug"]["links"] = json!([]);
    let mut graph = interval["graphs"][0].take();
    let mut classes = interval["authored_classes"].take();
    classes
        .as_array_mut()
        .unwrap()
        .push(radial["authored_classes"][0].take());
    if let Some(amount) = self_pulse {
        // A relational filter excludes its source. The same interval can
        // independently request self-healing on the owner's entity.
        let mut heal = graph["nodes"][1].take();
        let pos = graph["nodes"].as_array().unwrap().len();
        for key in ["pos", "uid", "rid"] {
            heal[key] = json!(pos);
        }
        heal["fields"]["delta"] = json!(amount);
        graph["nodes"].as_array_mut().unwrap().push(heal);
        graph["items"] = json!(pos + 1);
        graph["nodes"][0]["fields"]["on_interval"]["links"]
            .as_array_mut()
            .unwrap()
            .push(json!([pos, "m_inPlug"]));
    }
    graph["nodes"][1] = action;
    factory(graph, classes)
}

pub(super) fn self_heal_factory(amount: f64) -> PlayerBodyFactory {
    let mut interval = fixture!("script-interval-health")["input"]["bundle"].take();
    let mut graph = interval["graphs"][0].take();
    graph["nodes"][1]["fields"]["delta"] = json!(amount);
    factory(graph, interval["authored_classes"].take())
}

pub(super) fn volley_factory(button: u32, fields: Json, interruptible: bool) -> PlayerBodyFactory {
    factory(volley_graph(button, fields, interruptible), json!([]))
}

pub(super) fn gun(count: u32, rate: f64, amount: f64) -> Json {
    json!({"m_A17BE89B":count,"m_numShotsPerSecond":rate,"m_FEC435C6":100,
        "m_6396149F":{"m_modifyHealth":{"m_amount":amount}}})
}

pub(super) fn projectile_fields(count: u32, rate: f64, amount: f64) -> Json {
    let mut fields = gun(count, rate, amount);
    fields["m_45271E8C"] = json!(true);
    fields["m_projectileSpeed"] = json!(80);
    fields["m_projectileLifetime"] = json!(2);
    fields["m_numProjectilesPerShot"] = json!(1);
    fields
}

pub(super) const OUTGOING: &str = "0x0D80000000000317";
pub(super) const INCOMING: &str = "0x0D80000000000318";

pub(super) fn node(pos: usize, class: &str, state: Option<usize>, fields: Json) -> Json {
    json!({
        "pos":pos, "uid":pos, "rid":pos, "class":class, "remote":-1, "state":state,
        "client_only":false, "server_only":class!="STUStatescriptEntry", "fields":fields
    })
}

/// Node positions and state slots are separate spaces in the VM.
pub(super) fn graph(index: u32, nodes: Vec<Json>) -> Json {
    let mut states = vec![];
    let mut entries = vec![];
    let mut inputs = vec![];
    for n in &nodes {
        if let Some(state) = n["state"].as_u64() {
            assert_eq!(state as usize, states.len());
            states.push(&n["pos"]);
            if n["class"] == "STUStatescriptStateLogicalButton" {
                inputs.push(state);
            }
        }
        if n["class"] == "STUStatescriptEntry" {
            entries.push(&n["pos"]);
        }
    }
    json!({
        "index":index,"items":nodes.len(),"nodes":nodes,"states":states,"entries":entries,
        "remote":[],"sync_vars":[],"containers":{},"unknown_nodes":[],
        "fields":{"m_680A2CB2":inputs},
        "header":{"m_nodesBitCount":4,"m_statesBitCount":4,
            "m_remoteSyncNodesBitCount":4,"m_syncVarsBitCount":4}
    })
}

pub(super) fn status_graphs() -> Vec<Json> {
    let fixture = fixture!("hero-room-status");
    let definitions = fixture["input"]["graphs"].as_object().unwrap();
    definitions
        .iter()
        .map(|(index, pairs)| {
            let nodes = pairs
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .map(|(pos, pair)| node(pos, pair[0].as_str().unwrap(), None, pair[1].clone()))
                .collect();
            graph(index.parse().unwrap(), nodes)
        })
        .collect()
}

pub(super) fn entry(states: std::ops::Range<usize>) -> Json {
    let links: Vec<_> = states.map(|pos| json!([pos, "m_beginPlug"])).collect();
    node(
        0,
        "STUStatescriptEntry",
        None,
        json!({"m_outPlug":{"$":"Plug","links":links}}),
    )
}

pub(super) fn button_node(pos: usize, button: u32, links: Json) -> Json {
    node(
        pos,
        "STUStatescriptStateLogicalButton",
        Some(pos - 1),
        json!({
            "m_2BBEEAB8":true,"m_logicalButton":button,
            "m_onGoingDownPlug":{"$":"Plug","links":links}
        }),
    )
}

pub(super) fn volley_graph(button: u32, mut fields: Json, interruptible: bool) -> Json {
    let mut input = button_node(1, button, json!([[2, "m_beginPlug"]]));
    if interruptible {
        input["fields"]["m_onComingUpPlug"] = json!({"$":"Plug","links":[[2,"m_F198FD3A"]]});
    }
    fields["m_2BBEEAB8"] = json!(true);
    graph(
        42,
        vec![
            entry(1..2),
            input,
            node(2, "STUStatescriptStateWeaponVolley", Some(1), fields),
        ],
    )
}

pub(super) fn modifier(pos: usize, stat: &str, value: f64) -> Json {
    node(
        pos,
        "STUStatescriptStateCombatModFilter",
        Some(pos - 1),
        json!({
            "m_2BBEEAB8":true,"m_60703B1E":stat,"m_41B10FF2":1,
            "m_50530EAB":{"$":"STUConfigVarFloat","m_value":value}
        }),
    )
}

pub(super) fn modifier_graph(index: u32, entries: &[(&str, f64)]) -> Json {
    let mut nodes = vec![entry(1..entries.len() + 1)];
    for (stat, value) in entries {
        nodes.push(modifier(nodes.len(), stat, *value));
    }
    graph(index, nodes)
}

pub(super) fn launch_factory(button: u32, [x, y, z]: Vec3) -> PlayerBodyFactory {
    let input = button_node(1, button, json!([[2, "m_inPlug"]]));
    let fields = json!({
        "m_BC5E91CF":[
          {"$":"STU_9AF0FA80","m_A9561CA0":2,"m_9B7A63EA":{"$":"STUConfigVarInt","m_value":0}},
          {"$":"STU_4635C5E2","m_CFEC5F76":1,"m_9B7A63EA":{"$":"STUConfigVarVec3","m_value":{"X":x,"Y":y,"Z":z}}}
        ], "m_outPlug":{"$":"Plug","links":[]}, "m_ADEB6E05":true
    });

    factory(
        graph(
            42,
            vec![entry(1..2), input, node(2, "STU_FF3471E9", None, fields)],
        ),
        json!([]),
    )
}
