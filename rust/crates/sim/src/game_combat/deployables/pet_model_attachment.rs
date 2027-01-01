use super::*;

pub(super) type PetScriptControls = (bool, Option<Movement>, Option<Vec3>, Option<i32>);

pub(super) fn evaluate_pet_script_controls(
    component: &Component,
    graphs: &GraphStore,
    host: &mut crate::room_script_world::RoomScriptWorld<'_>,
) -> Option<PetScriptControls> {
    let snapshot = component.snapshot()?;
    let mut hidden = false;
    let mut relative_model_pose = None;
    let mut position = None;
    let mut yaw = None;
    for (&id, instance) in &snapshot.instances {
        let graph = graphs.graph(instance.graph)?;
        for (&raw, state) in &instance.states {
            if !state.active {
                continue;
            }
            let node = graph.state(usize::from(raw))?;
            if node.class == crate::schema::classes::PRESENTER_MODEL_ATTACHMENT {
                let config = node.field(crate::schema::fields::PET_ATTACH_PARAM_C)?;
                let value = component
                    .evaluate_state_config(id, raw, config, host)
                    .ok()?;
                hidden |= script_expr::truthy(&value);
            }
            if node.class == crate::schema::classes::PET_MODEL_ATTACHMENT {
                let reference = node
                    .field(crate::schema::fields::PET_ATTACH_PARAM_A)
                    .unwrap_or(&Json::Null);
                let bone = node
                    .field(crate::schema::fields::PET_ATTACH_PARAM_D)
                    .unwrap_or(&Json::Null);
                let offset = node
                    .field(crate::schema::fields::PET_ATTACH_PARAM_B)
                    .unwrap_or(&Json::Null);
                let offset = if offset.is_null() {
                    Some([0.0; 3])
                } else {
                    match component.evaluate_state_config(id, raw, offset, host) {
                        Ok(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => Some(v),
                        _ => None,
                    }
                };
                let bone = if bone.is_null() {
                    Some(0)
                } else {
                    match component.evaluate_state_config(id, raw, bone, host) {
                        Ok(Value::Asset(v)) if v == 0 || v >> 48 == 0x0880 => Some(v),
                        Ok(Value::Null) => Some(0),
                        _ => None,
                    }
                };
                let eval_ref = component.evaluate_state_config(id, raw, reference, host);
                if let (Ok(Value::Entity(reference)), Some(offset), Some(bone)) =
                    (eval_ref, offset, bone)
                {
                    if let Some(point) = crate::script_init::WorldSpatial::body_bone_point(
                        host, reference, bone, offset,
                    ) {
                        position = Some(point);
                        yaw = crate::script_init::WorldMovement::forward(host, reference)
                            .and_then(crate::facing::angles)
                            .map(|a| a[0]);
                        relative_model_pose = Some(Movement {
                            position: offset,
                            parent: Some((reference, bone as u32)),
                            ..Movement::default()
                        });
                    }
                }
            }
        }
    }
    Some((hidden, relative_model_pose, position, yaw))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        contact_world::ContactWorld,
        game_combat::{PlayerBodyState, tests::fixture_ground},
        game_replication::BodyId,
        mover::Mover,
        mover_settings::MoverSettings,
        script_graph::RoomSpatialNeeds,
    };

    #[test]
    fn room_pet_relative_model_pose_defaults_zero_offset_and_publishes_bone_motion() {
        let fixture: Json = serde_json::from_str(include_str!(
            "../../../../../../fixtures/behavior/pet-model-attachment-v1.json"
        ))
        .unwrap();
        let guid = |key: &str| orpheus_core::parse_guid(fixture[key].as_str().unwrap()).unwrap();
        for case in fixture["pose_cases"].as_array().unwrap() {
            let mut bundle = fixture["bundle"].clone();
            bundle["graphs"][0]["nodes"][1]["fields"]["m_4B679A9F"] = if case["offset"].is_null() {
                Json::Null
            } else {
                serde_json::json!({"$": "STUConfigVarVec3", "m_value": {"X": case["offset"][0], "Y": case["offset"][1], "Z": case["offset"][2]}})
            };
            let graphs = Arc::new(GraphStore::from_json(bundle.to_string().as_bytes()).unwrap());
            let mut room = RoomSimulation::new(Vec::new()).unwrap();
            room.set_script_graphs(Arc::clone(&graphs), 1);
            room.enable_spatial_queries(
                false,
                Arc::new(fixture_ground()),
                RoomSpatialNeeds::EntityFacts,
            );
            let owner = BodyId {
                entity: 0xa000_0101,
                generation: 1,
            };
            let wire = 0xc008_7106;
            let contact = Arc::new(ContactWorld::new(Vec::new()).unwrap());
            let mover = |pose: &Json| {
                Mover::new(
                    MoverSettings::default(),
                    Arc::clone(&contact),
                    serde_json::from_value(pose["position"].clone()).unwrap(),
                    pose["yaw"].as_i64().unwrap() as i32,
                    0x08,
                )
                .unwrap()
            };
            let create = EntityUpdate {
                entity: owner.entity,
                operation: Some(Operation::Create(Box::new(Create::new(
                    guid("parent_definition"),
                    vec![],
                )))),
                ..Default::default()
            };
            room.spawn_player_body(PlayerBodyState::new(
                owner,
                70,
                0,
                0,
                1,
                mover(&fixture["poses"][0]),
                None,
                10,
                Some(create),
            ))
            .unwrap();
            room.prepare_spatial_frame(10).unwrap();
            room.spawn_room_pet(
                owner.entity,
                0,
                wire,
                guid("pet_definition"),
                None,
                [-50.0, -50.0, -50.0],
                0,
                None,
                None,
                10,
            );
            let pet_ecs = room.actors_index().pet_entities[&wire];
            {
                let mut comp = room
                    .world
                    .get_mut::<RoomPet>(pet_ecs)
                    .unwrap()
                    .component
                    .take()
                    .unwrap();
                let mut host =
                    crate::room_script_world::RoomScriptWorld::new(&mut room.world, pet_ecs);
                comp.set_instance_variable(1, 40, Value::Entity(owner.entity), &mut host)
                    .unwrap();
                assert!(
                    comp.snapshot().unwrap().instances[&1].states[&0].active,
                    "the authored entry must actually activate the relative pose control before measuring it"
                );
                room.world.get_mut::<RoomPet>(pet_ecs).unwrap().component = Some(comp);
            }
            for (index, pose) in fixture["poses"].as_array().unwrap().iter().enumerate() {
                let tick = 11 + index as u32;
                room.player_body_mut(owner).unwrap().mover = mover(pose);
                room.prepare_spatial_frame(tick).unwrap();
                room.advance_deployables(tick);
                let expected: Vec3 =
                    serde_json::from_value(case["expected"][index].clone()).unwrap();
                let pet = room.world.get::<RoomPet>(pet_ecs).unwrap();
                assert!(
                    pet.position
                        .iter()
                        .zip(expected)
                        .all(|(a, b)| (a - b).abs() < 1e-8),
                    "{} at pose{index}: authored model point {:?}, expected {expected:?}",
                    case["name"],
                    pet.position
                );
                let update = room
                    .published_pet_movements()
                    .find(|u| u.entity == wire)
                    .expect("an applied pose control must publish the actor movement");
                let local = case["offset"]
                    .as_array()
                    .map(|values| std::array::from_fn(|axis| values[axis].as_f64().unwrap()))
                    .unwrap_or([0.0; 3]);
                let pose = update.movement.unwrap();
                assert_eq!(
                    pose.position, local,
                    "the wire retains model-local XYZ, not baked world XYZ"
                );
                assert_eq!(pose.parent, Some((owner.entity, guid("bone") as u32)));
                assert_eq!((pose.yaw, pose.pitch, pose.body_pitch), (0, 0, 0));
                assert_eq!(pose.velocity, [0.0; 3]);
                let create = pet.create(wire).unwrap();
                let Some(Operation::Create(c)) = &create.operation else {
                    panic!("model Create");
                };
                assert_eq!(c.position, local.map(|axis| axis as f32));
                assert_eq!(c.rotation, [0.0, 0.0, 0.0, 1.0]);
                assert_eq!(c.movement, Some(pose));
                assert!(!pet.hidden_by_script);
            }
        }
    }

    #[test]
    fn relative_model_wire_frame_tracks_animated_volume_instead_of_physical_roots() {
        let spec: Json = serde_json::from_str(include_str!(
            "../../../../../../fixtures/behavior/relative-model-frame-volume-v1.json"
        ))
        .unwrap();
        let base: Json = serde_json::from_str(include_str!(
            "../../../../../../fixtures/behavior/pet-model-attachment-v1.json"
        ))
        .unwrap();
        let vec3 = |value: &Json| serde_json::from_value::<Vec3>(value.clone()).unwrap();
        let owner = BodyId {
            entity: spec["parent_entity"].as_u64().unwrap() as u32,
            generation: 1,
        };
        let bone = spec["bone"].as_u64().unwrap() as u32;
        let physical_root = vec3(&spec["physical_root"]);
        let offset = vec3(&spec["local_position"]);
        let mut bundle = base["bundle"].clone();
        let key = base["parent_definition"].as_str().unwrap();
        bundle["bodies"][key]["model_hardpoints"][0]["reference_bones"] =
            serde_json::json!([[bone, [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]]]);
        bundle["graphs"][0]["nodes"][1]["fields"]["m_888BCD8B"]["m_bone"] = serde_json::json!(
            format!("0x{:016X}", 0x0880_0000_0000_0000_u64 | u64::from(bone))
        );
        let graphs = Arc::new(GraphStore::from_json(bundle.to_string().as_bytes()).unwrap());
        let mut room = RoomSimulation::new(Vec::new()).unwrap();
        room.set_script_graphs(graphs, 1);
        room.enable_spatial_queries(
            false,
            Arc::new(fixture_ground()),
            RoomSpatialNeeds::EntityFacts,
        );
        let contact = Arc::new(ContactWorld::new(Vec::new()).unwrap());
        let mover = Mover::new(MoverSettings::default(), contact, physical_root, 0, 0x08).unwrap();
        let parent_definition =
            orpheus_core::parse_guid(base["parent_definition"].as_str().unwrap()).unwrap();
        let create = EntityUpdate {
            entity: owner.entity,
            operation: Some(Operation::Create(Box::new(Create::new(
                parent_definition,
                vec![],
            )))),
            ..Default::default()
        };
        room.spawn_player_body(PlayerBodyState::new(
            owner,
            70,
            0,
            0,
            1,
            mover,
            None,
            10,
            Some(create),
        ))
        .unwrap();
        room.prepare_spatial_frame(10).unwrap();
        let pet_definition =
            orpheus_core::parse_guid(base["pet_definition"].as_str().unwrap()).unwrap();
        let wire = 0xc008_7109;
        room.spawn_room_pet(
            owner.entity,
            0,
            wire,
            pet_definition,
            None,
            physical_root,
            0,
            None,
            None,
            10,
        );
        let pet_ecs = room.actors_index().pet_entities[&wire];
        {
            let mut comp = room
                .world
                .get_mut::<RoomPet>(pet_ecs)
                .unwrap()
                .component
                .take()
                .unwrap();
            let mut host = crate::room_script_world::RoomScriptWorld::new(&mut room.world, pet_ecs);
            comp.set_instance_variable(1, 40, Value::Entity(owner.entity), &mut host)
                .unwrap();
            room.world.get_mut::<RoomPet>(pet_ecs).unwrap().component = Some(comp);
        }
        room.prepare_spatial_frame(11).unwrap();
        room.advance_deployables(11);
        let update = room
            .published_pet_movements()
            .find(|u| u.entity == wire)
            .unwrap();
        let received = update.movement.unwrap();
        assert_eq!(received.parent, Some((owner.entity, bone)));
        assert_eq!(received.position, offset);
        assert_eq!(
            room.world.get::<RoomPet>(pet_ecs).unwrap().position,
            physical_root,
            "the authoritative physics root remains world-space"
        );
        let low = vec3(&spec["model_bounds"]["min"]);
        let high = vec3(&spec["model_bounds"]["max"]);
        let endpoints = [
            vec3(&spec["body_capsule_local"]["bottom"]),
            vec3(&spec["body_capsule_local"]["top"]),
        ];
        let radius = spec["body_capsule_local"]["radius"].as_f64().unwrap();
        let reference: [f64; 16] = serde_json::from_value(spec["reference_frame"].clone()).unwrap();
        let wrong_bone: [f64; 16] =
            serde_json::from_value(spec["wrong_bone_frame"].clone()).unwrap();
        let apply = |m: [f64; 16], p: Vec3| {
            std::array::from_fn::<_, 3, _>(|axis| {
                m[12 + axis]
                    + (0..3)
                        .map(|column| m[column * 4 + axis] * p[column])
                        .sum::<f64>()
            })
        };
        let contains = |m: [f64; 16], origin: Vec3| {
            endpoints.iter().all(|&local| {
                let point = apply(m, local);
                (0..3).all(|column| {
                    let x = (0..3)
                        .map(|axis| (point[axis] - origin[axis]) * m[column * 4 + axis])
                        .sum::<f64>();
                    low[column] - 1e-8 <= x - radius && x + radius <= high[column] + 1e-8
                })
            })
        };
        let mut failed_controls = [false; 4];
        for frame in spec["live_frames"].as_array().unwrap() {
            let matrix: [f64; 16] = serde_json::from_value(frame.clone()).unwrap();
            let origin = apply(matrix, received.position);
            assert!(
                contains(matrix, origin),
                "received native bone-local pose must enclose the animated body"
            );
            let transposed = std::array::from_fn(|i| matrix[(i % 4) * 4 + i / 4]);
            let mutants = [
                apply(reference, offset),
                apply(matrix, physical_root),
                apply(transposed, offset),
                apply(wrong_bone, received.position),
            ];
            for (index, mutant) in mutants.into_iter().enumerate() {
                failed_controls[index] |= !contains(matrix, mutant);
            }
        }
        assert!(
            failed_controls.into_iter().all(|failed| failed),
            "each documented wrong-frame control must fail the volume contract"
        );
    }

    #[test]
    fn room_pet_named_bone_create_retains_world_physics_and_local_receiver_geometry() {
        let spec: Json = serde_json::from_str(include_str!(
            "../../../../../../fixtures/behavior/pet-bone-frame-v1.json"
        ))
        .unwrap();
        let input = &spec["synthetic"];
        let fixture: Json = serde_json::from_str(include_str!(
            "../../../../../../fixtures/behavior/pet-model-attachment-v1.json"
        ))
        .unwrap();
        let graphs =
            Arc::new(GraphStore::from_json(fixture["bundle"].to_string().as_bytes()).unwrap());
        let definition =
            orpheus_core::parse_guid(fixture["pet_definition"].as_str().unwrap()).unwrap();
        let owner = 0xa000_0101;
        let wire = 0xc008_7110;
        let position: Vec3 = serde_json::from_value(input["world_position"].clone()).unwrap();
        let local: Vec3 = serde_json::from_value(input["local_position"].clone()).unwrap();
        let native = Movement {
            position: local,
            parent: Some((owner, 17)),
            ..Movement::default()
        };
        let mut room = RoomSimulation::new(Vec::new()).unwrap();
        room.set_script_graphs(graphs, 1);
        room.spawn_room_pet_with_native_pose(
            owner,
            0,
            wire,
            definition,
            Some(owner),
            position,
            16384,
            None,
            Some([0.4, 1.3, 0.2]),
            10,
            None,
            Some(native),
        );
        let pet_ecs = room.actors_index().pet_entities[&wire];
        let pet = room.world.get::<RoomPet>(pet_ecs).unwrap();
        assert_eq!(pet.position, position);
        let update = pet.create(wire).unwrap();
        let Some(Operation::Create(create)) = &update.operation else {
            panic!("create");
        };
        assert_eq!(create.position, local.map(|axis| axis as f32));
        assert_eq!(create.rotation, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(create.movement_parent, Some(owner));
        let received = create.movement.unwrap();
        assert_eq!(received.parent, Some((owner, 17)));
        let frame: [f64; 16] = serde_json::from_value(input["bone_world_frame"].clone()).unwrap();
        let world: [f64; 3] = std::array::from_fn(|axis| {
            frame[12 + axis]
                + (0..3)
                    .map(|column| frame[column * 4 + axis] * received.position[column])
                    .sum::<f64>()
        });
        assert!(
            world
                .into_iter()
                .zip(position)
                .all(|(a, b)| (a - b).abs() < 0.001)
        );
        assert_eq!(
            pet.position, position,
            "native serialization must not move world physics"
        );
    }
}
