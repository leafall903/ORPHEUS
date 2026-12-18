use super::*;
use crate::{
    contact_world::ContactWorld,
    mover::Mover,
    mover_settings::MoverSettings,
    room_primitives::MAP_ENTITY_BIT,
    room_script_world::{
        RoomScriptWorld,
        components::{RoomPublicationSample, RoomPublicationSubject, ScriptEnvResource},
    },
    script_graph::GraphStore,
    script_init::{Component, MAX_INIT_WORK, Root},
    script_wire::{Value, Variables},
};
use serde_json::Value as Json;

#[test]
#[ignore = "requires derived 104319 placement bindings"]
fn prepared_placement_receivers_partition_controlled_bodies() {
    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/statescript-placement-recipients-v1.json"
    ))
    .unwrap();
    let dir = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let graphs = Arc::new(GraphStore::load(dir.join("data/game_graphs_174.json.gz")).unwrap());
    let maps: Json =
        serde_json::from_slice(&std::fs::read(dir.join("data/game_maps_174.json")).unwrap())
            .unwrap();
    let frame = 1;
    let mut room = RoomSimulation::new(fixture_bots()).unwrap();
    let contact = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let players: Vec<(u32, u8)> = serde_json::from_value(contract["players"].clone()).unwrap();
    for (slot, (entity, team)) in players.into_iter().enumerate() {
        let mover = Mover::new(
            MoverSettings::default(),
            Arc::clone(&contact),
            [0.0; 3],
            0,
            0x08,
        )
        .unwrap();
        room.spawn_player_body(PlayerBodyState::new(
            BodyId {
                entity,
                generation: 1,
            },
            entity - 1,
            slot as u8,
            team,
            1,
            mover,
            None,
            frame,
            None,
        ))
        .unwrap();
    }
    room.enable_spatial_queries(
        false,
        Arc::new(fixture_ground()),
        RoomSpatialNeeds::EntityFacts,
    );
    let spatial = room.capture_spatial_frame(frame).unwrap().unwrap();
    room.world
        .insert_resource(ScriptEnvResource::new(Arc::clone(&graphs), 0));
    let expected: Vec<Vec<u32>> = serde_json::from_value(contract["by_team"].clone()).unwrap();
    let mut samples = 0;
    for key in ["0x08000000000006B3", "0x0800000000000CEB"] {
        for row in maps[key]["area_script_placements_by_mode"]["0x0230000000000020"]
            .as_array()
            .unwrap()
        {
            let binding = &row["script_bindings"][0];
            let graph = binding["graph"].as_u64().unwrap() as u32;
            if !matches!(graph, 0x29ba | 0x29bc) {
                continue;
            }
            let scores: Vec<(i64, Vec<[u32; 2]>)> =
                serde_json::from_value(contract["scores"][format!("{graph:x}")].clone()).unwrap();
            let wire = MAP_ENTITY_BIT | row["placeable"].as_u64().unwrap() as u32;
            let subject = room
                .world
                .spawn((
                    RoomPublicationSubject {
                        wire,
                        position: Some(serde_json::from_value(row["position"].clone()).unwrap()),
                    },
                    RoomPublicationSample {
                        time_ms: 0,
                        spatial: Arc::clone(&spatial),
                    },
                ))
                .id();
            for side in [0, 1] {
                for (weight, effects) in &scores {
                    let mut root = Root::new(1, graph);
                    for (id, operand) in binding["variables"].as_object().unwrap() {
                        let value = if let Some(n) = operand.as_i64() {
                            Value::Integer(n)
                        } else {
                            Value::Asset(
                                orpheus_core::parse_guid(operand["m_effect"].as_str().unwrap())
                                    .unwrap(),
                            )
                        };
                        root.variables.insert(id.parse().unwrap(), value);
                    }
                    let mut world = RoomScriptWorld::new(&mut room.world, subject);
                    let mut component = Component::start(
                        Arc::clone(&graphs),
                        wire,
                        Variables::new(),
                        vec![root],
                        0,
                        &mut world,
                        MAX_INIT_WORK,
                    )
                    .unwrap();
                    let params = Variables::from([
                        (0x8d, Value::Integer(side)),
                        (0x8e, Value::Integer(*weight)),
                    ]);
                    assert_eq!(
                        component
                            .queue_message(1, 0x02400000000013d7, params)
                            .unwrap(),
                        1
                    );
                    component.run_now(&mut world).unwrap();
                    let snap = component.snapshot().unwrap();
                    assert!(snap.diagnostics.is_empty(), "{:?}", snap.diagnostics);
                    let vars = &snap.instances[&1].variables;
                    assert_eq!(vars[&4914], Value::Integer(side));
                    assert_eq!(vars[&13151], Value::Integer(*weight));
                    samples += 1;
                    if vars[&1777] == Value::Integer(side) {
                        assert!(snap.frame_actions.is_empty());
                        continue;
                    }
                    for (id, team) in [(9252, side), (8959, 1 - side)] {
                        let group = expected[team as usize]
                            .iter()
                            .copied()
                            .map(Value::Entity)
                            .collect();
                        assert_eq!(vars[&id], Value::Array(group));
                    }
                    let published: Vec<_> = snap
                        .frame_actions
                        .iter()
                        .map(|action| {
                            let node = graphs
                                .graph(graph)
                                .unwrap()
                                .node(action.callout.position)
                                .unwrap();
                            assert!(node.is_networked());
                            ["m_effect", "m_9CCD4C7F"].map(|field| {
                                crate::script_expr::dynamic(node.field(field).unwrap())
                                    .unwrap()
                                    .unwrap()
                                    .id
                            })
                        })
                        .collect();
                    assert_eq!(&published, effects);
                }
            }
        }
    }
    assert_eq!(samples, 80);
}
