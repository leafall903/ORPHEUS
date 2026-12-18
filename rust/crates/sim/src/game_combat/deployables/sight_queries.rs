//! Authored shape and sight origins are independent for ordinary script actors.

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::{
        collision_cache::{CollisionCache, Mesh, Triangle},
        collision_scene::CollisionScene,
        game_combat::{RoomSimulation, RoomSpatialNeeds},
        room_script_world::RoomScriptWorld,
        script_init::{Site, World},
    };
    use serde_json::json;

    #[test]
    fn ordinary_actor_queries_keep_shape_and_sight_origins_separate() {
        let contract: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../../fixtures/behavior/deployable-sight-origin-v1.json"
        ))
        .unwrap();
        let mut bots = crate::game_combat::tests::fixture_bots();
        let source = bots[0].entity;
        let target = bots[1].entity;
        bots[0].position = [0.0; 3];
        bots[1].position = [0.0, 0.0, 4.0];
        let mut room = RoomSimulation::new(bots).unwrap();
        let cache = CollisionCache {
            header: serde_json::from_value(json!({
                "meshes": [[4, 4]], "hulls": 0, "models": 0, "placements": 0, "identifiers": []
            }))
            .unwrap(),
            meshes: vec![Mesh {
                vertices: vec![
                    [-1.0, -3.0, 2.0],
                    [1.0, -3.0, 2.0],
                    [1.0, 3.0, 2.0],
                    [-1.0, 3.0, 2.0],
                ],
                triangles: [[0, 1, 2], [0, 2, 3], [2, 1, 0], [3, 2, 0]]
                    .into_iter()
                    .map(|corners| Triangle {
                        corners,
                        wings: [-1; 3],
                        mask: 0xffff,
                        surface: 0,
                    })
                    .collect(),
            }],
            hulls: vec![],
            models: vec![],
            placements: vec![],
        };
        room.enable_spatial_queries(
            false,
            Arc::new(CollisionScene::movement_probe(&cache, &Default::default()).unwrap()),
            RoomSpatialNeeds::Queries,
        );
        let mut frame = room.capture_spatial_frame(10).unwrap().unwrap();
        // A script source is published but deliberately has no target capsule.
        Arc::make_mut(&mut frame)
            .script_targets
            .get_mut(&source)
            .unwrap()
            .candidate_index = None;
        assert!(frame.actor_pose(source).is_some());
        assert!(frame.actor_identity(source).is_none());
        let source_ecs = room
            .world
            .spawn((
                crate::room_script_world::components::ScriptSubjectComponent {
                    entity: source,
                    controller: 0,
                    owner: 0xa000_0101,
                    hero: 0,
                    body_definition: 0x0400_0000_0000_7110,
                    team: Some(0),
                    body_filter: 0,
                    pool_types_known: true,
                    dead: false,
                    placement_graphs: Vec::new(),
                    admits_velocity_ops: false,
                    admits_generic_runtime: true,
                    admits_generic_beam: true,
                    admits_dynamic_rigid_bodies_query: false,
                    admits_local_command_query: false,
                    in_transfer_startup: false,
                    controller_on_fire: false,
                    voice_variant_counter: 0,
                    voice_cooldowns: std::collections::BTreeMap::new(),
                },
                crate::room_script_world::components::ScriptPoseComponent::default(),
            ))
            .id();
        let mut env = crate::room_script_world::components::ScriptEnvResource::new(
            Arc::new(
                crate::script_graph::GraphStore::from_json(
                    br#"{"version":1,"graphs":[],"bodies":{},"missing":[]}"#,
                )
                .unwrap(),
            ),
            1,
        );
        env.spatial_frame = Some(frame);
        room.world.insert_resource(env);
        let site = Site {
            entity: source,
            instance: 1,
            graph: 1,
            node: Some(1),
        };
        let host = RoomScriptWorld::new(&mut room.world, source_ecs);
        for case in contract["cases"].as_array().unwrap() {
            let vec = |key: &str| serde_json::from_value::<[f64; 3]>(case[key].clone()).unwrap();
            let found = host
                .cone_targets_with_sight_origin(
                    site,
                    0,
                    vec("shape"),
                    10.0,
                    case["angle"].as_f64().unwrap(),
                    0.0,
                    case["yaw"].as_f64(),
                    case["pitch"].as_f64(),
                    Some(vec("sight")),
                    true,
                    &json!({}),
                )
                .expect("supported sight-origin query");
            assert_eq!(
                found.iter().any(|p| p.entity == target),
                case["target"].as_bool().unwrap(),
                "{case}"
            );
        }
    }
}
