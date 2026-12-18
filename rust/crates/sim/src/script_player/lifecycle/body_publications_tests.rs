use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;

use crate::{
    game_replication::OwnerBodyRuntime,
    pvp_mode::BODY_PUBLICATION_TOPICS,
    room_script_world::{RoomScriptWorld, components::RoomPublicationSubject},
    script_graph::GraphStore,
    script_init::{Component, MAX_INIT_WORK, Root},
    script_player::fixture_body_factory,
    script_wire::{Value, Variables},
    world::GAME_MODE_ENTITY,
};

#[derive(Deserialize)]
struct Contract {
    input: Input,
    expected: Expected,
}

#[derive(Deserialize)]
struct Input {
    topics: [String; 3],
    values: [i64; 3],
}

#[derive(Deserialize)]
struct Expected {
    phase: [i64; 3],
    round_end: [i64; 3],
    withdrawn: [i64; 3],
}

fn fixture_graphs(input: &Input) -> Arc<GraphStore> {
    let graph = |index, publish: bool| {
        let mut nodes = vec![json!({
            "pos":0,"uid":0,"rid":0,"class":"STUStatescriptEntry","remote":-1,
            "state":null,"client_only":false,"server_only":false,
            "fields":{"m_outPlug":{"$":"Plug","links":[[1,"m_beginPlug"],[2,"m_beginPlug"],[3,"m_beginPlug"]],"m_FF3DAF1E":[]}}
        })];
        for (i, topic) in input.topics.iter().enumerate() {
            let (class, mut fields) = if publish {
                (
                    "STU_38EE1100",
                    json!({
                        "m_67FD6A60":0,
                        "m_target":{"$":"STU_1D719351","m_111E4A0E":0,"m_1199BFE0":0,"m_6A8DB059":1},
                        "m_params":[{"m_B5051BCE":"0x0A40000000000009",
                            "m_value":{"$":"STUConfigVarDynamic","m_identifier":40+i,"m_60DB8F99":true}}]
                    }),
                )
            } else {
                (
                    "STUStatescriptStateGameMessageEntry",
                    json!({
                        "m_params":[{"m_B5051BCE":"0x0A40000000000009",
                            "m_out_Var":{"$":"STUConfigVarDynamic","m_identifier":50+i,"m_60DB8F99":false}}]
                    }),
                )
            };
            fields["m_gameMessage"] = json!({"m_gameMessage":topic});
            fields["m_2BBEEAB8"] = json!(true);
            fields["m_ADEB6E05"] = json!(false);
            nodes.push(json!({
                "pos":i+1,"uid":i+1,"rid":i+1,"class":class,"remote":-1,
                "state":i,"client_only":false,"server_only":false,"fields":fields
            }));
        }
        json!({
            "index":index,"items":nodes.len(),"nodes":nodes,"states":[1,2,3],"entries":[0],
            "remote":[],"sync_vars":[],"containers":{},"unknown_nodes":[],"fields":{},
            "header":{"m_nodesBitCount":4,"m_statesBitCount":4,
                "m_remoteSyncNodesBitCount":4,"m_syncVarsBitCount":4}
        })
    };
    let data =
        json!({"version":1,"missing":[],"bodies":{},"graphs":[graph(1,true),graph(2,false)]});
    Arc::new(GraphStore::from_json(&serde_json::to_vec(&data).unwrap()).unwrap())
}

#[test]
fn body_phase_sampling_and_withdrawal_preserve_unrelated_subscriptions() {
    let Contract { input, expected } = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/body-publication-scope-v1.json"
    )))
    .unwrap();
    let graphs = fixture_graphs(&input);
    let mut ecs = bevy_ecs::world::World::new();
    let subject = ecs
        .spawn(RoomPublicationSubject {
            wire: GAME_MODE_ENTITY,
            position: None,
        })
        .id();
    let mut host = RoomScriptWorld::new(&mut ecs, subject);
    let variables = [40, 41, 42]
        .into_iter()
        .zip(input.values.map(Value::Integer))
        .collect();
    let mut mode = Component::start(
        Arc::clone(&graphs),
        GAME_MODE_ENTITY,
        variables,
        vec![Root::new(1, 1)],
        0,
        &mut host,
        MAX_INIT_WORK,
    )
    .unwrap();
    let all = mode.room_publications(&mut host).unwrap();
    let selected = mode
        .room_publications_for_topics(&BODY_PUBLICATION_TOPICS, &mut host)
        .unwrap();
    let [phase, ended, other] = all.as_slice() else {
        panic!("unexpected publishers: {all:?}")
    };
    for (row, topic) in all.iter().zip(&input.topics) {
        assert_eq!(row.message.id, orpheus_core::parse_guid(topic).unwrap());
    }
    assert_eq!(selected, all[..2]);
    assert!(mode.snapshot().unwrap().diagnostics.is_empty());

    let (factory, spawn) = fixture_body_factory();
    let mut body = factory.start(spawn).unwrap();
    let mut root = Root::new(1, 2);
    for id in [50, 51, 52] {
        root.variables.insert(id, Value::Integer(0));
    }
    let mut host = RoomScriptWorld::new(&mut body.ecs, body.subject);
    body.component = Component::start(
        graphs,
        spawn.entity,
        Variables::new(),
        vec![root],
        0,
        &mut host,
        MAX_INIT_WORK,
    )
    .unwrap();
    body.component
        .reconcile_room_publications(std::slice::from_ref(other), &mut host)
        .unwrap();
    for (rows, values) in [
        (std::slice::from_ref(phase), expected.phase),
        (std::slice::from_ref(ended), expected.round_end),
        (&[][..], expected.withdrawn),
    ] {
        body.reconcile_mode_publications(rows).unwrap();
        let snapshot = body.component.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{:?}",
            snapshot.diagnostics
        );
        let root = &snapshot.instances[&1];
        for (id, value) in [50, 51, 52].into_iter().zip(values) {
            assert_eq!(root.variables[&id], Value::Integer(value));
        }
    }
}
