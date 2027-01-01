//! Room-owned dynamic entities admitted by their authored definition.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use bevy_ecs::{component::Component, entity::Entity, resource::Resource, world::World};

use super::{RoomActorsIndexResource, deployables::FIRST_PET_WIRE};
use crate::{game_bots::BOT_ENTITY, room_primitives::rotate_vec, script_graph::GraphStore};
use crate::{
    game_content::TaggedPlacementPosition, room_primitives::MAP_ENTITY_BIT,
    room_script_world::components::RoomTaggedPlacements,
};

#[derive(Component)]
pub(crate) struct DynamicDefinition {
    pub(crate) definition: u64,
    pub(crate) position: [f64; 3],
    rotation: [f64; 4],
    pub(crate) velocity: [f64; 3],
    fixed: bool,
    tags: BTreeSet<u64>,
    pub(super) graphs: Arc<GraphStore>,
}

impl DynamicDefinition {
    /// Scripted teleports park the body immediately, keeping its identity and bindings.
    pub(crate) fn teleport(&mut self, destination: [f64; 3]) {
        self.position = destination;
        self.velocity = [0.0; 3];
        self.fixed = true;
    }

    pub(crate) fn forward(&self) -> [f64; 3] {
        rotate_vec(self.rotation, [0.0, 0.0, 1.0])
    }

    pub(crate) fn hardpoint(&self, hardpoint: u64) -> Option<[f64; 3]> {
        let local = *self
            .graphs
            .entity_body(self.definition)?
            .rigid_sphere
            .as_ref()?
            .root_hardpoints
            .get(&hardpoint)?;
        let offset = rotate_vec(self.rotation, local);
        Some(std::array::from_fn(|axis| {
            self.position[axis] + offset[axis]
        }))
    }
}

/// Maps placed identities and identities from the actor sequence. Retired entries
/// stay recognizable to synchronous existence queries after ECS removal.
#[derive(Default, Resource)]
struct DynamicDefinitions(BTreeMap<u32, Option<Entity>>);

/// A known rigid tag with no live subjects is different from an unsupported query.
#[derive(Resource, Default)]
struct RigidTags {
    members: BTreeMap<u64, BTreeSet<u32>>,
    unresolved: BTreeSet<u64>,
}

pub(crate) fn mount_placements(
    world: &mut World,
    graphs: &Arc<GraphStore>,
    placements: &[TaggedPlacementPosition],
) -> Result<(), String> {
    let mut tags = RigidTags::default();
    for tag in graphs.rigid_target_tags() {
        tags.members.entry(tag).or_default();
    }
    let mut anchors = Vec::new();
    let mut definitions = DynamicDefinitions::default();
    for row in placements {
        let Some(definition) = row.definition.filter(|&id| {
            graphs
                .entity_body(id)
                .is_some_and(|body| body.rigid_sphere.is_some())
        }) else {
            if row.definition.is_none() {
                // Missing provenance cannot prove absence for a known rigid tag.
                tags.unresolved.extend(
                    row.target_tags
                        .iter()
                        .filter(|tag| tags.members.contains_key(*tag))
                        .copied(),
                );
            }
            anchors.push(row);
            continue;
        };
        let wire = MAP_ENTITY_BIT | row.placeable;
        let rotation = row
            .rotation
            .filter(|q| (q.iter().map(|x| x * x).sum::<f64>() - 1.0).abs() < 0.001)
            .ok_or_else(|| format!("invalid rigid placement rotation for {wire}"))?;
        if definitions.0.contains_key(&wire) || !row.position.iter().all(|v| v.is_finite()) {
            return Err(format!("invalid rigid placement {wire}"));
        }
        let mut authored: BTreeSet<_> = row.target_tags.iter().copied().collect();
        if let Some(extra) = graphs
            .entity_body(definition)
            .and_then(|b| b.target_tags.as_ref())
        {
            authored.extend(extra);
        }
        for &tag in &authored {
            tags.members.entry(tag).or_default().insert(wire);
        }
        let actor = world
            .spawn(DynamicDefinition {
                definition,
                position: row.position,
                rotation,
                velocity: [0.0; 3],
                fixed: false,
                tags: authored,
                graphs: Arc::clone(graphs),
            })
            .id();
        definitions.0.insert(wire, Some(actor));
    }
    world.insert_resource(RoomTaggedPlacements::new(anchors));
    world.insert_resource(definitions);
    world.insert_resource(tags);
    Ok(())
}

pub(crate) fn live_targets(world: &World, tag: u64) -> Option<Vec<u32>> {
    let index = world.get_resource::<RigidTags>()?;
    if index.unresolved.contains(&tag) {
        return None;
    }
    let wires = index.members.get(&tag)?;
    Some(
        wires
            .iter()
            .copied()
            .filter(|&wire| get(world, wire).is_some())
            .collect(),
    )
}

pub(crate) fn set_tag(world: &mut World, wire: u32, tag: u64, active: bool) -> bool {
    let Some(actor) = subject(world, wire) else {
        return false;
    };
    let Some(mut body) = world.get_mut::<DynamicDefinition>(actor) else {
        return false;
    };
    if active {
        body.tags.insert(tag);
    } else {
        body.tags.remove(&tag);
    }
    let mut index = world.resource_mut::<RigidTags>();
    if active {
        index.members.entry(tag).or_default().insert(wire);
    } else if let Some(wires) = index.members.get_mut(&tag) {
        wires.remove(&wire);
    }
    true
}

pub(crate) fn has_tag(world: &World, wire: u32, tag: u64) -> Option<bool> {
    exists(world, wire).map(|_| get(world, wire).is_some_and(|body| body.tags.contains(&tag)))
}

pub(super) fn subject(world: &World, wire: u32) -> Option<Entity> {
    world
        .get_resource::<DynamicDefinitions>()?
        .0
        .get(&wire)
        .copied()
        .flatten()
}

pub(crate) fn subject_matches(world: &World, wire: u32, actor: Entity) -> bool {
    subject(world, wire) == Some(actor) && world.get::<DynamicDefinition>(actor).is_some()
}

pub(crate) fn is_authorized_site(world: &World, wire: u32, actor: Entity) -> bool {
    world.contains_resource::<RoomActorsIndexResource>()
        && world.contains_resource::<crate::room_script_world::components::ScriptEnvResource>()
        && ((wire == crate::script_runtime::GAME_MODE_ENTITY
            && world
                .get::<crate::room_script_world::components::RoomPublicationSubject>(actor)
                .is_some_and(|subject| subject.wire == wire))
            || subject_matches(world, wire, actor))
}

pub(crate) fn exists(world: &World, wire: u32) -> Option<bool> {
    let entry = world.get_resource::<DynamicDefinitions>()?.0.get(&wire)?;
    Some(entry.is_some_and(|entity| world.get::<DynamicDefinition>(entity).is_some()))
}

pub(crate) fn get(world: &World, wire: u32) -> Option<&DynamicDefinition> {
    world.get(subject(world, wire)?)
}

pub(crate) fn create(
    world: &mut World,
    graphs: Arc<GraphStore>,
    definition: u64,
    position: [f64; 3],
    yaw_radians: f64,
) -> Result<u32, String> {
    let shape = graphs
        .entity_body(definition)
        .and_then(|record| record.rigid_sphere.as_ref())
        .ok_or_else(|| format!("missing scripted rigid definition {definition:016X}"))?;
    if !shape.radius.is_finite() || shape.radius <= 0.0 || shape.collision_mask == 0 {
        return Err(format!("invalid rigid definition {definition:016X}"));
    }
    if !(yaw_radians as f32).is_finite() || position.iter().any(|axis| !(*axis as f32).is_finite())
    {
        return Err("invalid rigid definition transform".into());
    }
    let actors = world
        .get_resource::<RoomActorsIndexResource>()
        .ok_or("missing room actor allocator")?;
    let wire = actors.next_bot;
    if !(BOT_ENTITY..FIRST_PET_WIRE).contains(&wire)
        || actors.actor_entity_for_wire(wire).is_some()
        || exists(world, wire).is_some()
    {
        return Err("room actor allocator exhausted or collided".into());
    }

    let tags = graphs
        .entity_body(definition)
        .and_then(|b| b.target_tags.clone())
        .unwrap_or_default();
    world.init_resource::<RigidTags>();
    let mut index = world.resource_mut::<RigidTags>();
    for &tag in &tags {
        index.members.entry(tag).or_default().insert(wire);
    }
    let (sin, cos) = (yaw_radians * 0.5).sin_cos();
    let actor = world
        .spawn(DynamicDefinition {
            definition,
            position,
            rotation: [0.0, sin, 0.0, cos],
            velocity: [0.0; 3],
            fixed: false,
            tags,
            graphs,
        })
        .id();
    world.init_resource::<DynamicDefinitions>();
    world
        .resource_mut::<DynamicDefinitions>()
        .0
        .insert(wire, Some(actor));
    world.resource_mut::<RoomActorsIndexResource>().next_bot = wire + 1;
    Ok(wire)
}

pub(crate) fn has_live_bodies(world: &World) -> Option<bool> {
    let index = world.get_resource::<DynamicDefinitions>()?;
    Some(
        index
            .0
            .values()
            .flatten()
            .any(|&actor| world.get::<DynamicDefinition>(actor).is_some()),
    )
}

pub(crate) fn apply_explosion(
    world: &mut World,
    request: crate::script_init::PhysicsExplosion,
) -> bool {
    let magnitude = request.strength + request.impulse;
    if !magnitude.is_finite()
        || !request.radius.is_finite()
        || request.radius <= 0.0
        || !request
            .center
            .iter()
            .chain(request.direction.iter().flatten())
            .all(|v| v.is_finite())
    {
        return false;
    }
    if let Some(queries) = world
        .get_resource::<super::ecs_resources::RoomSpatialStateResource>()
        .and_then(|s| s.spatial_queries.as_ref())
    {
        queries.break_in_sphere(request.center, request.radius);
    }
    let Some(index) = world.get_resource::<DynamicDefinitions>() else {
        return false;
    };
    let actors: Vec<_> = index.0.values().flatten().copied().collect();
    for actor in actors {
        let Some(mut body) = world.get_mut::<DynamicDefinition>(actor) else {
            continue;
        };
        if body.fixed {
            continue;
        }
        let Some(shape) = body
            .graphs
            .entity_body(body.definition)
            .and_then(|b| b.rigid_sphere.as_ref())
        else {
            continue;
        };
        let offset = rotate_vec(body.rotation, shape.center);
        let delta: [f64; 3] =
            std::array::from_fn(|i| body.position[i] + offset[i] - request.center[i]);
        let distance = delta.iter().map(|x| x * x).sum::<f64>().sqrt();
        if !distance.is_finite() || distance > shape.radius + request.radius {
            continue;
        }
        let direction = match request.direction {
            Some(direction) => direction,
            None if distance > 1e-8 => delta.map(|v| v / distance),
            None => continue,
        };
        let next: [f64; 3] = std::array::from_fn(|i| body.velocity[i] + direction[i] * magnitude);
        if next.iter().all(|v| v.is_finite()) {
            body.velocity = next;
        }
    }
    true
}

pub(crate) fn retire(world: &mut World, wire: u32) {
    let Some(mut definitions) = world.get_resource_mut::<DynamicDefinitions>() else {
        return;
    };
    if let Some(actor) = definitions.0.get_mut(&wire).and_then(Option::take) {
        if let Some(body) = world
            .get_entity_mut(actor)
            .ok()
            .and_then(|mut actor| actor.take::<DynamicDefinition>())
        {
            let mut index = world.resource_mut::<RigidTags>();
            for tag in body.tags {
                if let Some(wires) = index.members.get_mut(&tag) {
                    wires.remove(&wire);
                }
            }
        }
        world.despawn(actor);
    }
}

#[cfg(test)]
mod tests {
    use crate::script_init::{
        WorldEntities as _, WorldMessaging as _, WorldMovement as _, WorldSpatial as _,
        WorldSpawnsAi as _,
    };

    use super::*;
    use crate::{
        game_combat::RoomSimulation,
        room_primitives::MAP_ENTITY_BIT,
        room_script_world::{
            RoomScriptWorld,
            components::{RoomPublicationSubject, ScriptEnvResource, ScriptSubjectComponent},
        },
        script_init::{CreationKind, EntityCreation, Site, World as _},
        world::GAME_MODE_ENTITY,
    };
    use orpheus_runtime::format::parse_guid;
    use serde_json::Value;

    fn fixture() -> Value {
        serde_json::from_str(include_str!(
            "../../../../../fixtures/behavior/room-dynamic-definition-lifecycle-v1.json"
        ))
        .unwrap()
    }

    fn room(fixture: &Value) -> (RoomSimulation, Entity) {
        let graphs =
            GraphStore::from_json(&serde_json::to_vec(&fixture["bundle"]).unwrap()).unwrap();
        let mut room = RoomSimulation::new(Vec::new()).unwrap();
        room.world
            .insert_resource(ScriptEnvResource::new(Arc::new(graphs), 0));
        let mode = room
            .world
            .spawn(RoomPublicationSubject {
                wire: GAME_MODE_ENTITY,
                position: None,
            })
            .id();
        (room, mode)
    }

    fn site(entity: u32) -> Site {
        Site {
            entity,
            graph: 97,
            node: Some(5),
            instance: 1,
        }
    }

    fn creation(case: &Value) -> EntityCreation {
        EntityCreation {
            kind: CreationKind::Definition {
                definition: parse_guid(case["definition"].as_str().unwrap()).unwrap(),
                yaw_radians: case["yaw_radians"].as_f64().unwrap(),
            },
            position: serde_json::from_value(case["position"].clone()).unwrap(),
        }
    }

    fn assert_point(actual: [f64; 3], expected: &Value) {
        let expected: [f64; 3] = serde_json::from_value(expected.clone()).unwrap();
        for (actual, expected) in actual.into_iter().zip(expected) {
            assert!((actual - expected).abs() < 1e-12, "{actual} != {expected}");
        }
    }

    #[test]
    #[ignore = "tier:t3a-runtime: requires the prepared 104319 rigid definitions and graph"]
    fn prepared_rigid_control_begin_parks_both_authored_definitions() {
        use crate::script_init::{Component as Vm, MAX_INIT_WORK, Root};
        let _runtime = crate::test_support::runtime::shared_runtime_104319()
            .root_dir()
            .to_path_buf();
        let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
        let mut room = RoomSimulation::new(Vec::new()).unwrap();
        room.world
            .insert_resource(ScriptEnvResource::new(Arc::clone(&graphs), 0));
        for definition in [0x0400_0000_0000_15de, 0x0400_0000_0000_3b45] {
            let wire = create(
                &mut room.world,
                Arc::clone(&graphs),
                definition,
                [1.0; 3],
                0.0,
            )
            .unwrap();
            let actor = subject(&room.world, wire).unwrap();
            room.world
                .get_mut::<DynamicDefinition>(actor)
                .unwrap()
                .velocity = [2.0; 3];
            let mut host = RoomScriptWorld::new(&mut room.world, actor);
            let mut vm = Vm::start(
                Arc::clone(&graphs),
                wire,
                Default::default(),
                vec![Root::listener(1, 0x0c43, None)],
                0,
                &mut host,
                MAX_INIT_WORK,
            )
            .unwrap();
            // The test drives the enclosing state. The original begin plug
            // chooses the action, its recipient and its destination.
            vm.set_host_state_active(1, 36, true, &mut host).unwrap();
            let snapshot = vm.snapshot().unwrap();
            assert!(
                snapshot.diagnostics.is_empty(),
                "{:?}",
                snapshot.diagnostics
            );
            let body = get(&room.world, wire).unwrap();
            assert_eq!(body.position, [0.0, 1000.0, 0.0]);
            assert_eq!(body.velocity, [0.0; 3]);
            assert!(body.fixed);
        }
    }

    fn teleport_fixture() -> Value {
        serde_json::from_str(include_str!(
            "../../../../../fixtures/behavior/room-rigid-teleport-v1.json"
        ))
        .unwrap()
    }

    #[test]
    fn declared_self_tag_is_empty_until_live_message_delivery() {
        use crate::game_combat::definition_messages;
        let mut fixture = teleport_fixture();
        let data = fixture["input"].clone();
        let tag =
            crate::script_expr::target_tag_config(&data["tag_action"]["m_targetTags"]).unwrap();
        let graph = &mut fixture["bundle"]["graphs"][0];
        graph["nodes"][1]["class"] = "STU_3E5D9838".into();
        graph["nodes"][1]["fields"] = data["tag_action"].clone();
        graph["nodes"][0]["fields"]["m_outPlug"]["links"] = serde_json::json!([[1, "m_inPlug"]]);
        let mount = |input: &Value| {
            let (mut room, mode) = room(input);
            let graphs = Arc::clone(&room.world.resource::<ScriptEnvResource>().graphs);
            mount_placements(&mut room.world, &graphs, &[]).unwrap();
            (room, mode)
        };
        let (mut sim, mode) = mount(&fixture);
        assert_eq!(live_targets(&sim.world, tag), Some(vec![]));
        let source = site(GAME_MODE_ENTITY);
        let mut host = RoomScriptWorld::new(&mut sim.world, mode);
        let wire = host
            .create_entity(source, &creation(&data))
            .unwrap()
            .unwrap();
        let topic = parse_guid(data["topic"].as_str().unwrap()).unwrap();
        assert!(host.send_message(source, wire, topic, &Default::default()));
        assert_eq!(live_targets(&sim.world, tag), Some(vec![]));
        definition_messages::advance(&mut sim.world, data["now_ms"].as_u64().unwrap()).unwrap();
        assert_eq!(live_targets(&sim.world, tag), Some(vec![wire]));
        retire(&mut sim.world, wire);
        assert_eq!(live_targets(&sim.world, tag), Some(vec![]));
        for (path, replacement) in [
            ("/class", Value::from("STU_85438EDF")),
            ("/fields/m_31714AFC", data["foreign_target"].clone()),
            ("/client_only", Value::from(true)),
        ] {
            let mut other = fixture.clone();
            *other["bundle"]["graphs"][0]["nodes"][1]
                .pointer_mut(path)
                .unwrap() = replacement;
            assert_eq!(live_targets(&mount(&other).0.world, tag), None);
        }
    }

    fn exercise_teleport(fixture: &Value, accepted: bool) {
        use crate::game_combat::definition_messages;
        use crate::script_init::{PhysicsExplosion, Relocation, ScriptedMotion};
        use crate::script_wire::{Value as ScriptValue, Variables};

        let input = &fixture["input"];
        let expected = &fixture["expected"];
        let (mut room, mode) = room(fixture);
        let mode_site = site(GAME_MODE_ENTITY);
        let origin = creation(input);
        let destination = serde_json::from_value(expected["destination"].clone()).unwrap();
        let mut host = RoomScriptWorld::new(&mut room.world, mode);
        assert!(!host.is_live_rigid_subject(mode_site));
        let receiver = host.create_entity(mode_site, &origin).unwrap().unwrap();
        let control = host
            .create_entity(
                mode_site,
                &EntityCreation {
                    position: destination,
                    ..creation(input)
                },
            )
            .unwrap()
            .unwrap();
        let impulse = |center| PhysicsExplosion {
            center,
            radius: 0.5,
            direction: Some([0.0, 1.0, 0.0]),
            strength: 5.0,
            impulse: 2.0,
        };
        assert!(host.apply_physics_explosion(mode_site, impulse(origin.position)));
        let topic = parse_guid(input["topic"].as_str().unwrap()).unwrap();
        assert!(host.send_message(mode_site, receiver, topic, &Variables::new()));
        let actor = subject(&room.world, receiver).unwrap();
        let body = get(&room.world, receiver).unwrap();
        let rotation = body.rotation;
        assert!(!body.fixed);
        assert_eq!(body.position, origin.position);
        assert_point(body.velocity, &expected["moving"]);

        let mut host = RoomScriptWorld::new(&mut room.world, actor);
        assert!(host.is_live_rigid_subject(site(receiver)));
        assert!(!host.is_live_rigid_subject(site(control)));
        let relocation = Relocation::new(destination).unwrap();
        assert!(!host.apply_rigid_teleport(site(control), relocation));
        assert_eq!(
            host.queue_scripted_motion(site(receiver), 1, ScriptedMotion::Teleport(relocation)),
            None
        );
        assert_eq!(
            host.queue_scripted_motion(site(receiver), 1, ScriptedMotion::Relocate(relocation)),
            None
        );

        definition_messages::advance(&mut room.world, input["now_ms"].as_u64().unwrap()).unwrap();
        let continued = u32::try_from(expected["continued_variable"].as_u64().unwrap()).unwrap();
        assert_eq!(
            definition_messages::variable(&room.world, receiver, continued),
            Some(ScriptValue::Integer(
                expected["continued_value"].as_i64().unwrap()
            ))
        );
        assert_eq!(
            definition_messages::variable(&room.world, control, continued),
            None
        );
        assert!(subject_matches(&room.world, receiver, actor));
        let body = get(&room.world, receiver).unwrap();
        assert_eq!(body.fixed, accepted);
        assert_eq!(body.rotation, rotation);
        assert_eq!(
            body.position,
            if accepted {
                destination
            } else {
                origin.position
            }
        );
        let velocity = if accepted {
            &expected["stopped"]
        } else {
            &expected["moving"]
        };
        assert_point(body.velocity, velocity);

        let mut host = RoomScriptWorld::new(&mut room.world, mode);
        assert!(host.apply_physics_explosion(mode_site, impulse(destination)));
        assert_point(get(&room.world, receiver).unwrap().velocity, velocity);
        assert_point(
            get(&room.world, control).unwrap().velocity,
            &expected["moving"],
        );
        retire(&mut room.world, receiver);
        let host = RoomScriptWorld::new(&mut room.world, actor);
        assert!(!host.is_live_rigid_subject(site(receiver)));
    }

    #[test]
    fn rigid_listener_teleports_self_and_stays_fixed_under_impulses() {
        exercise_teleport(&teleport_fixture(), true);
    }

    #[test]
    fn rigid_listener_rejects_foreign_and_out_of_bounds_teleports() {
        let mut foreign = teleport_fixture();
        foreign["bundle"]["graphs"][0]["nodes"][1]["fields"]["m_target"] =
            foreign["input"]["foreign_target"].clone();
        exercise_teleport(&foreign, false);

        let mut outside = teleport_fixture();
        outside["bundle"]["graphs"][0]["nodes"][1]["fields"]["m_AF774F7D"]["m_value"]["Y"] =
            outside["input"]["outside_limit"].clone();
        exercise_teleport(&outside, false);
    }

    fn impulse_fixture() -> Value {
        serde_json::from_str(include_str!(
            "../../../../../fixtures/behavior/room-rigid-impulse-v1.json"
        ))
        .unwrap()
    }

    #[test]
    fn rigid_listener_filters_controlled_contacts_in_its_own_frame() {
        let fixture = impulse_fixture();
        let data = &fixture["input"];
        let (mut room, mode) = room(&fixture);
        let mode_site = site(GAME_MODE_ENTITY);
        let graphs = Arc::clone(&room.world.resource::<ScriptEnvResource>().graphs);
        mount_placements(&mut room.world, &graphs, &[]).unwrap();
        let mut host = RoomScriptWorld::new(&mut room.world, mode);
        let [receiver, other] = [0usize, 1].map(|i| {
            host.create_entity(mode_site, &creation(&data["accepted"][i]))
                .unwrap()
                .unwrap()
        });
        let actor = subject(&room.world, receiver).unwrap();
        let source = site(receiver);
        let host = RoomScriptWorld::new(&mut room.world, actor);
        let rows = data["actors"].as_array().unwrap();
        let wire = |row: &Value| u32::try_from(row["wire"].as_u64().unwrap()).unwrap();
        assert_eq!(host.entity_filter_flags(source, other), Some(0));
        assert_eq!(host.entity_filter_flags(source, wire(&rows[0])), None);
        let bodies: Vec<_> = rows.iter().map(|row| (wire(row), true, false)).collect();
        let mut frame = super::super::script_requests::tests::request_frame(&bodies);
        for row in rows {
            let target = frame.script_targets.get_mut(&wire(row)).unwrap();
            target.controller = serde_json::from_value(row["controller"].clone()).unwrap();
            target.filter_flags = row["flags"].as_u64();
        }
        room.world.resource_mut::<ScriptEnvResource>().spatial_frame = Some(Arc::new(frame));
        let host = RoomScriptWorld::new(&mut room.world, actor);
        let mut filter = data["contact_filter"].clone();
        assert!(host.scene_filter_policy(source, &filter).is_some());
        assert!(host.scene_filter_policy(site(other), &filter).is_none());
        filter["m_66747E7D"] = 1.into();
        assert!(host.scene_filter_policy(source, &filter).is_none());
        for row in rows {
            assert_eq!(
                host.entity_filter_flags(source, wire(row)),
                row["expected"].as_u64()
            );
            assert_eq!(host.entity_filter_flags(site(other), wire(row)), None);
        }
        assert_eq!(host.entity_filter_flags(source, 999), None);
        retire(&mut room.world, other);
        let host = RoomScriptWorld::new(&mut room.world, actor);
        assert_eq!(host.entity_filter_flags(source, other), None);
    }

    #[test]
    fn rigid_listener_rejects_unresolved_authored_operands() {
        use crate::script_expr::VelocityQuery;
        use crate::script_wire::Variables;

        for field in [
            "m_position",
            "m_direction",
            "m_radius",
            "m_6EFD110C",
            "m_65438EEB",
        ] {
            let mut fixture = impulse_fixture();
            fixture["bundle"]["graphs"][0]["nodes"][1]["fields"][field] = serde_json::json!(false);
            let data = &fixture["input"];
            let (mut room, mode) = room(&fixture);
            let mode_site = site(GAME_MODE_ENTITY);
            let mut host = RoomScriptWorld::new(&mut room.world, mode);
            let wire = host
                .create_entity(mode_site, &creation(&data["accepted"][0]))
                .unwrap()
                .unwrap();
            let topic = parse_guid(data["topic"].as_str().unwrap()).unwrap();
            assert!(host.send_message(mode_site, wire, topic, &Variables::new()));
            crate::game_combat::definition_messages::advance(
                &mut room.world,
                data["now_ms"].as_u64().unwrap(),
            )
            .unwrap();
            let host = RoomScriptWorld::new(&mut room.world, mode);
            assert_eq!(
                host.entity_velocity(wire),
                VelocityQuery::Present([0.0; 3]),
                "{field}"
            );
        }
    }

    #[test]
    fn rigid_listener_consumes_impulses_only_for_live_overlapping_spheres() {
        use crate::script_expr::VelocityQuery;
        use crate::script_init::PhysicsExplosion;
        use crate::script_wire::Variables;

        let fixture = impulse_fixture();
        let data = &fixture["input"];
        let expected = &fixture["expected"];
        let (mut room, mode) = room(&fixture);
        let mode_site = site(GAME_MODE_ENTITY);
        let graphs = Arc::clone(&room.world.resource::<ScriptEnvResource>().graphs);
        mount_placements(&mut room.world, &graphs, &[]).unwrap();
        let player_wire = room.actors_index().next_bot - 1;
        let player = room
            .world
            .spawn(ScriptSubjectComponent {
                entity: player_wire,
                ..Default::default()
            })
            .id();
        let mut host = RoomScriptWorld::new(&mut room.world, mode);
        assert_eq!(host.has_dynamic_map_rigid_bodies(mode_site), Some(false));
        let [receiver, concentric, outside] = [0usize, 1, 2].map(|i| {
            host.create_entity(mode_site, &creation(&data["accepted"][i]))
                .unwrap()
                .unwrap()
        });
        let topic = parse_guid(data["topic"].as_str().unwrap()).unwrap();
        assert!(host.send_message(mode_site, receiver, topic, &Variables::new()));
        let velocity = |host: &RoomScriptWorld<'_>, wire, key: &str| {
            let VelocityQuery::Present(value) = host.entity_velocity(wire) else {
                panic!("missing rigid body velocity");
            };
            assert_point(value, &expected[key]);
        };
        velocity(&host, receiver, "untouched");
        let now = data["now_ms"].as_u64().unwrap();
        crate::game_combat::definition_messages::advance(&mut room.world, now).unwrap();
        let actor = subject(&room.world, receiver).unwrap();
        let host = RoomScriptWorld::new(&mut room.world, actor);
        assert!(host.can_simulate_physics_explosion(site(receiver)));
        assert!(!host.can_simulate_physics_explosion(site(outside)));
        // A rotated local center puts the receiver just on the outer boundary.
        velocity(&host, receiver, "directed");
        velocity(&host, concentric, "directed");
        velocity(&host, outside, "untouched");
        let radial = &data["radial"];
        let request = PhysicsExplosion {
            center: serde_json::from_value(radial["center"].clone()).unwrap(),
            radius: radial["radius"].as_f64().unwrap(),
            strength: radial["strength"].as_f64().unwrap(),
            impulse: radial["impulse"].as_f64().unwrap(),
            direction: None,
        };
        let mut host = RoomScriptWorld::new(&mut room.world, player);
        assert!(!host.apply_physics_explosion(site(player_wire), request));
        assert!(!host.apply_physics_explosion(mode_site, request));
        let mut host = RoomScriptWorld::new(&mut room.world, mode);
        assert!(!host.apply_physics_explosion(
            mode_site,
            PhysicsExplosion {
                radius: f64::NAN,
                ..request
            }
        ));
        assert!(host.apply_physics_explosion(mode_site, request));
        velocity(&host, receiver, "accumulated");
        velocity(&host, concentric, "directed");
        velocity(&host, outside, "untouched");
        for wire in [receiver, concentric, outside] {
            assert!(host.retire_definitions(mode_site, &[wire]));
            assert_eq!(host.entity_velocity(wire), VelocityQuery::Unbound);
        }
        assert_eq!(host.has_dynamic_map_rigid_bodies(mode_site), Some(false));
        assert!(!host.apply_physics_explosion(mode_site, request));
    }

    #[test]
    fn unresolved_placement_does_not_claim_an_empty_live_inventory() {
        let fixture = fixture();
        let data = &fixture["inventory"];
        let shared = parse_guid(data["shared"].as_str().unwrap()).unwrap();
        let rows: Vec<TaggedPlacementPosition> = serde_json::from_value(serde_json::json!([
            {"placeable":data["placed"], "position":data["pose"], "target_tags":[shared]}
        ]))
        .unwrap();
        let (mut room, mode) = room(&fixture);
        let graphs = Arc::clone(&room.world.resource::<ScriptEnvResource>().graphs);
        mount_placements(&mut room.world, &graphs, &rows).unwrap();
        let host = RoomScriptWorld::new(&mut room.world, mode);
        assert_eq!(host.live_tag_targets(site(GAME_MODE_ENTITY), shared), None);
    }

    #[test]
    fn placed_and_created_definitions_share_only_live_authored_tags() {
        let fixture = fixture();
        let data = &fixture["inventory"];
        let tag = |key: &str| parse_guid(data[key].as_str().unwrap()).unwrap();
        let (shared, local, anchor) = (tag("shared"), tag("local"), tag("anchor"));
        let placed = data["placed"].as_u64().unwrap() as u32;
        let marker = data["static"].as_u64().unwrap() as u32;
        let wire = MAP_ENTITY_BIT | placed;
        let definition =
            parse_guid(fixture["accepted"][1]["definition"].as_str().unwrap()).unwrap();
        let rows: Vec<TaggedPlacementPosition> = serde_json::from_value(serde_json::json!([
            {"placeable":placed, "definition":definition, "position":data["pose"],
             "rotation":data["rotation"], "target_tags":[local]},
            {"placeable":marker, "position":data["pose"], "target_tags":[anchor]}
        ]))
        .unwrap();
        let (mut room, mode) = room(&fixture);
        let mode_site = site(GAME_MODE_ENTITY);
        let graphs = Arc::clone(&room.world.resource::<ScriptEnvResource>().graphs);
        let next = room.actors_index().next_bot;
        mount_placements(&mut room.world, &graphs, &rows).unwrap();
        let mut host = RoomScriptWorld::new(&mut room.world, mode);
        assert_eq!(host.live_tag_targets(site(wire), shared), None);
        assert_eq!(host.live_tag_targets(mode_site, anchor), None);
        assert_eq!(
            host.tagged_scene_placements(mode_site, anchor),
            Some(vec![MAP_ENTITY_BIT | marker])
        );
        assert_eq!(host.live_tag_targets(mode_site, local), Some(vec![wire]));
        assert_eq!(host.live_tag_targets(mode_site, shared), Some(vec![wire]));
        assert_eq!(host.entity_definition(mode_site, wire), Some(definition));
        assert_eq!(host.has_target_tag(mode_site, wire, local), Some(true));
        assert_point(host.forward(wire).unwrap(), &data["forward"]);
        assert_point(host.position(wire).unwrap(), &data["pose"]);
        let request = creation(&fixture["accepted"][0]);
        assert_eq!(host.create_entity(mode_site, &request), Ok(Some(next)));
        let mut ordered = vec![wire, next];
        ordered.sort_unstable();
        assert_eq!(host.live_tag_targets(mode_site, shared), Some(ordered));
        assert_eq!(host.has_target_tag(mode_site, next, local), Some(false));
        assert_eq!(host.add_target_tag(site(wire), next, local), None);
        assert_eq!(
            host.add_target_tag(mode_site, MAP_ENTITY_BIT | marker, local),
            Some(false)
        );
        for _ in 0..2 {
            assert_eq!(host.add_target_tag(mode_site, next, local), Some(true));
        }
        assert_eq!(
            host.live_tag_targets(mode_site, local),
            host.live_tag_targets(mode_site, shared)
        );
        for _ in 0..2 {
            assert_eq!(host.remove_target_tag(mode_site, next, local), Some(true));
        }
        assert_eq!(host.live_tag_targets(mode_site, local), Some(vec![wire]));
        let actor = subject(&room.world, next).unwrap();
        let mut body = RoomScriptWorld::new(&mut room.world, actor);
        assert_eq!(body.add_target_tag(site(next), next, local), Some(true));
        assert!(body.has_target_tag(site(next), next, local).unwrap());
        assert_eq!(body.remove_target_tag(site(next), next, local), Some(true));
        let mut host = RoomScriptWorld::new(&mut room.world, mode);
        assert!(host.retire_definitions(mode_site, &[wire]));
        assert!(host.retire_definitions(mode_site, &[wire]));
        assert_eq!(host.add_target_tag(mode_site, wire, local), Some(false));
        assert_eq!(host.entity_exists(wire), Some(false));
        assert_eq!(host.entity_definition(mode_site, wire), None);
        assert_eq!(host.has_target_tag(mode_site, wire, shared), Some(false));
        assert_eq!(host.position(wire), None);
        assert_eq!(host.forward(wire), None);
        assert_eq!(host.live_tag_targets(mode_site, local), Some(vec![]));
        assert_eq!(host.live_tag_targets(mode_site, shared), Some(vec![next]));
        assert!(host.retire_definitions(mode_site, &[next]));
        assert_eq!(host.live_tag_targets(mode_site, shared), Some(vec![]));
        assert_eq!(host.create_entity(mode_site, &request), Ok(Some(next + 1)));
        assert_eq!(
            host.live_tag_targets(mode_site, shared),
            Some(vec![next + 1])
        );
    }

    #[test]
    fn mode_definition_tracks_authored_pose_until_idempotent_retirement() {
        let fixture = fixture();
        let (mut room, mode) = room(&fixture);
        let mode_site = site(GAME_MODE_ENTITY);
        let first = room.actors_index().next_bot;
        let hardpoint = parse_guid(fixture["hardpoint"].as_str().unwrap()).unwrap();
        let absent_hardpoint = parse_guid(fixture["absent_hardpoint"].as_str().unwrap()).unwrap();
        let before = room.world.entities().len();
        for (index, case) in fixture["accepted"].as_array().unwrap().iter().enumerate() {
            let request = creation(case);
            let wire = first + index as u32;
            let mut host = RoomScriptWorld::new(&mut room.world, mode);
            assert_eq!(host.entity_exists(wire), None);
            assert!(host.entity_exists(wire).is_none());
            assert_eq!(host.create_entity(mode_site, &request), Ok(Some(wire)));
            assert_eq!(host.entity_exists(wire), Some(true));
            let expected = parse_guid(case["definition"].as_str().unwrap()).unwrap();
            assert_eq!(host.entity_definition(mode_site, wire), Some(expected));
            assert_eq!(host.position(wire), Some(request.position));
            assert_point(host.forward(wire).unwrap(), &case["forward"]);
            assert_point(
                host.body_hardpoint_position(wire, hardpoint).unwrap(),
                &case["world_hardpoint"],
            );
            assert_point(
                host.placement_hardpoint_position(wire, hardpoint).unwrap(),
                &case["world_hardpoint"],
            );
            assert_eq!(
                host.placement_hardpoint_position(wire, absent_hardpoint),
                None
            );
            if index > 0 {
                assert_eq!(host.entity_exists(wire - 1), Some(false));
            }
            assert!(host.retire_definitions(mode_site, &[wire]));
            assert!(host.retire_definitions(mode_site, &[wire]));
            assert_eq!(host.entity_exists(wire), Some(false));
            assert_eq!(host.position(wire), None);
            assert_eq!(host.entity_definition(mode_site, wire), None);
            assert_eq!(host.placement_hardpoint_position(wire, hardpoint), None);
            assert_eq!(room.world.entities().len(), before);
        }
    }

    #[test]
    fn unsupported_definition_requests_preserve_actor_identity_and_service_boundaries() {
        let fixture = fixture();
        let (mut room, mode) = room(&fixture);
        let next = room.actors_index().next_bot;
        let mode_site = site(GAME_MODE_ENTITY);
        let valid = creation(&fixture["accepted"][0]);
        let player_wire = next - 1;
        let player = room
            .world
            .spawn(ScriptSubjectComponent {
                entity: player_wire,
                ..Default::default()
            })
            .id();
        let placement_wire = MAP_ENTITY_BIT | 113;
        let placement = room
            .world
            .spawn(RoomPublicationSubject {
                wire: placement_wire,
                position: Some([0.0; 3]),
            })
            .id();
        let baseline = room.world.entities().len();
        let mut host = RoomScriptWorld::new(&mut room.world, mode);
        for case in fixture["rejected"].as_array().unwrap() {
            assert!(
                host.create_entity(mode_site, &creation(case)).is_err(),
                "{case}"
            );
        }
        assert_eq!(host.create_entity(site(placement_wire), &valid), Ok(None));
        assert_eq!(host.entity_exists(next), None);
        assert_eq!(room.world.entities().len(), baseline);
        assert_eq!(room.actors_index().next_bot, next);

        let mut host = RoomScriptWorld::new(&mut room.world, mode);
        assert_eq!(host.create_entity(mode_site, &valid), Ok(Some(next)));
        assert!(host.retire_definitions(mode_site, &[GAME_MODE_ENTITY]));
        assert_eq!(host.entity_exists(GAME_MODE_ENTITY), Some(true));
        for (subject, wire) in [(player, player_wire), (placement, placement_wire)] {
            let mut host = RoomScriptWorld::new(&mut room.world, subject);
            assert!(!host.retire_definitions(site(wire), &[next]));
            assert!(!host.retire_definitions(mode_site, &[next]));
            assert_eq!(host.create_entity(site(wire), &valid), Ok(None));
            assert!(!host.retire_definitions(site(wire), &[next]));
            assert_eq!(host.entity_exists(next), Some(true));
        }
        let actor = subject(&room.world, next).unwrap();
        let mut host = RoomScriptWorld::new(&mut room.world, actor);
        assert!(host.retire_definitions(site(next), &[next]));
        assert_eq!(host.entity_exists(next), Some(false));
        assert!(!host.retire_definitions(site(next), &[next]));
        assert_eq!(room.world.entities().len(), baseline);
        assert_eq!(room.actors_index().next_bot, next + 1);
    }
}
