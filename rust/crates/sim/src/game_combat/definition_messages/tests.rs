use std::sync::Arc;

use orpheus_runtime::format::parse_guid;
use serde_json::Value as Json;

use crate::{
    game_combat::RoomSimulation,
    room_script_world::{
        RoomScriptWorld,
        components::{RoomPublicationSubject, ScriptEnvResource},
    },
    script_graph::GraphStore,
    script_init::{CreationKind, EntityCreation, Site},
    script_wire::{Value, Variables},
    world::GAME_MODE_ENTITY,
};

#[test]
fn definition_inbox_dispatches_fifo_only_to_live_bound_receivers() {
    let contract: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/room-definition-inbox-v1.json"
    )))
    .unwrap();
    let input = &contract["input"];
    let expected = &contract["expected"];
    let id = |section: &Json, key: &str| u32::try_from(section[key].as_u64().unwrap()).unwrap();
    let guid = |key| parse_guid(input[key].as_str().unwrap()).unwrap();
    let graphs =
        Arc::new(GraphStore::from_json(&serde_json::to_vec(&contract["bundle"]).unwrap()).unwrap());
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.world
        .insert_resource(ScriptEnvResource::new(graphs, guid("mode")));
    room.world
        .insert_resource(crate::room_script_world::components::AreaModeRules(
            Variables::new(),
        ));
    let publisher = room
        .world
        .spawn(RoomPublicationSubject {
            wire: GAME_MODE_ENTITY,
            position: None,
        })
        .id();
    let site = Site {
        entity: GAME_MODE_ENTITY,
        graph: id(input, "mode_graph"),
        node: Some(u16::try_from(id(input, "send_node")).unwrap()),
        instance: 1,
    };
    let operation = |key| EntityCreation {
        kind: CreationKind::Definition {
            definition: guid(key),
            yaw_radians: 0.0,
        },
        position: [1.0, 2.0, 3.0],
    };
    assert!(
        room.world
            .resource::<ScriptEnvResource>()
            .graphs
            .mode_message_graph(guid("mode"), guid("topic"))
            .is_none()
    );
    let mut host = RoomScriptWorld::new(&mut room.world, publisher);
    use crate::script_init::{WorldEntities as _, WorldMessaging as _, WorldSpawnsAi as _};
    let receiver = host
        .create_entity(site, &operation("receiver"))
        .unwrap()
        .unwrap();
    let untouched = host
        .create_entity(site, &operation("receiver"))
        .unwrap()
        .unwrap();
    let unbound = host
        .create_entity(site, &operation("unbound"))
        .unwrap()
        .unwrap();
    let retired = host
        .create_entity(site, &operation("receiver"))
        .unwrap()
        .unwrap();
    let topic = guid("topic");
    let message = |value| Variables::from([(id(input, "slot"), Value::Integer(value))]);
    let [first, second]: [i64; 2] = serde_json::from_value(input["sequence"].clone()).unwrap();
    assert!(host.send_message(site, receiver, topic, &message(first)));
    assert!(host.send_message(site, receiver, topic, &message(second)));
    assert!(!host.send_message(site, id(input, "unknown_wire"), topic, &message(first)));
    assert!(!host.send_message(site, unbound, topic, &message(first)));
    assert!(host.send_message(site, retired, topic, &message(first)));
    assert!(host.retire_definitions(site, &[retired]));
    assert_eq!(host.entity_exists(retired), Some(false));

    let now = input["now_ms"].as_u64().unwrap();
    let payload = id(expected, "payload_variable");
    let from = id(expected, "source_variable");
    let binding = id(expected, "binding_variable");
    let startup = id(expected, "startup_variable");
    assert_eq!(super::variable(&room.world, receiver, payload), None);
    super::advance(&mut room.world, now).unwrap();
    assert_eq!(
        super::variable(&room.world, receiver, payload),
        expected["final_value"].as_i64().map(Value::Integer)
    );
    assert_eq!(
        super::variable(&room.world, receiver, from),
        Some(Value::Entity(GAME_MODE_ENTITY))
    );
    assert_eq!(
        super::variable(&room.world, receiver, binding),
        expected["binding_value"].as_i64().map(Value::Integer)
    );
    let mode = room
        .world
        .resource::<super::ModeListener>()
        .vm
        .snapshot()
        .unwrap();
    assert!(mode.diagnostics.is_empty(), "{:?}", mode.diagnostics);
    assert_eq!(
        mode.variables[&id(expected, "return_sender")],
        Value::Entity(receiver)
    );
    assert_eq!(
        mode.variables[&id(expected, "return_payload")],
        Value::Integer(second)
    );
    assert_eq!(
        mode.variables[&id(expected, "read_after_send")],
        Value::Integer(expected["binding_value"].as_i64().unwrap())
    );
    for wire in [untouched, unbound, retired] {
        assert_eq!(super::variable(&room.world, wire, payload), None);
        assert_eq!(super::variable(&room.world, wire, from), None);
        assert_eq!(super::variable(&room.world, wire, binding), None);
    }
    for wire in [receiver, untouched, unbound, retired] {
        assert_eq!(super::variable(&room.world, wire, startup), None);
    }
    super::advance(&mut room.world, now).unwrap();
    assert_eq!(
        super::variable(&room.world, receiver, payload),
        Some(Value::Integer(second))
    );
}
