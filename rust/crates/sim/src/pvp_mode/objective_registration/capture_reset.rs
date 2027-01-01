//! Initial timed point reset through the authored mode broadcast and placement receiver.

use super::{
    ATTACKING_TEAM, MODE_ROOT_INSTANCE, ObjectiveInput, SECTION, objective_hud::POINT_PROGRESS,
    objective_stack, receiver_nodes, startup_variables, state_number,
};
use crate::{
    game_content::MapObjective,
    room_script_world::{
        RoomScriptWorld,
        components::{RoomPlacementScriptVariables, RoomPublicationSubject},
    },
    script_expr::{self, EmptyContext, Scope},
    script_graph::{Graph, GraphStore},
    script_init::{Component, MAX_INIT_WORK, RoomMessage, Root},
    script_wire::{Value, Variables},
    world::GAME_MODE_ENTITY,
};
use bevy_ecs::world::World as EcsWorld;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::Arc,
};

const POINT_RESET: u64 = 0x0240_0000_0000_07a0;

pub(super) struct CaptureReset {
    broadcast: u16,
    team_stack: u16,
}

impl CaptureReset {
    pub(super) fn bind(graph: &Graph, nodes: &mut BTreeSet<u16>) -> io::Result<Self> {
        let mut senders = graph.nodes.iter().filter(|node| {
            node.runs_on_server()
                && node.class == crate::schema::classes::MESSAGE_DISPATCH_STATE
                && node.literal_game_message_id() == Some(POINT_RESET)
        });
        let sender = senders
            .next()
            .filter(|_| senders.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique authored point reset broadcast"))?;
        let team = sender
            .field("m_params[0].m_value")
            .and_then(|value| script_expr::dynamic(value).ok().flatten())
            .filter(|variable| variable.scope == Scope::Entity)
            .ok_or_else(|| io::Error::other("missing point reset team input"))?;
        let stack = objective_stack(graph, team)?;
        nodes.extend([sender.pos, stack.pos]);
        Ok(Self {
            broadcast: sender.pos,
            team_stack: state_number(stack)?,
        })
    }

    pub(super) fn initialize(
        &self,
        ecs: &mut EcsWorld,
        graphs: &Arc<GraphStore>,
        mode: &mut Component,
        selector: u16,
        input: ObjectiveInput,
        points: &[(u32, &MapObjective)],
    ) -> io::Result<BTreeMap<u32, Variables>> {
        let section = i64::try_from(input.section).map_err(io::Error::other)?;
        let subject = ecs
            .spawn(RoomPublicationSubject {
                wire: GAME_MODE_ENTITY,
                position: None,
            })
            .id();
        let mut outgoing = Vec::new();
        let sent = {
            let mut world =
                RoomScriptWorld::new(ecs, subject).with_placement_dispatches(&mut outgoing);
            mode.set_entity_variable(SECTION, Value::Integer(section), &mut world)
                .and_then(|()| {
                    mode.set_entity_variable(
                        ATTACKING_TEAM,
                        Value::Integer(i64::from(input.attacking_team)),
                        &mut world,
                    )
                })
                .and_then(|()| {
                    mode.set_host_state_active(MODE_ROOT_INSTANCE, selector, true, &mut world)
                })
                .and_then(|()| {
                    mode.set_host_state_active(
                        MODE_ROOT_INSTANCE,
                        self.team_stack,
                        true,
                        &mut world,
                    )
                })
                .and_then(|()| mode.run_host_action(MODE_ROOT_INSTANCE, self.broadcast, &mut world))
        };
        ecs.despawn(subject);
        let sent = sent.map_err(io::Error::other)?;
        let [dispatch] = outgoing.as_slice() else {
            return Err(io::Error::other(
                "expected one authored point reset broadcast",
            ));
        };
        if !sent
            || dispatch.source.entity != GAME_MODE_ENTITY
            || dispatch.target.is_some()
            || dispatch.message.id != POINT_RESET
        {
            return Err(io::Error::other("invalid authored point reset broadcast"));
        }
        let mut initialized = BTreeMap::new();
        for &(entity, point) in points {
            let vm = reset_point(ecs, graphs, entity, point, &dispatch.message)?;
            ecs.resource_mut::<RoomPlacementScriptVariables>()
                .0
                .get_mut(&entity)
                .ok_or_else(|| io::Error::other("point reset before objective registration"))?
                .extend(startup_variables(&vm, entity)?);
            if point.outline.is_some() {
                let initial = vm
                    .snapshot()
                    .and_then(|snapshot| snapshot.instances.values().next())
                    .ok_or_else(|| io::Error::other("missing reset point instance"))?
                    .variables
                    .clone();
                initialized.insert(entity, initial);
            }
        }
        Ok(initialized)
    }
}

fn reset_point(
    ecs: &mut EcsWorld,
    graphs: &Arc<GraphStore>,
    entity: u32,
    point: &MapObjective,
    message: &RoomMessage,
) -> io::Result<Component> {
    let mut receivers = point.script_bindings.iter().filter_map(|binding| {
        let graph = graphs.graph(binding.graph)?;
        let mut entries = graph.entries.iter().flatten().filter_map(|&pos| {
            let node = graph.node(pos)?;
            (node.runs_on_server()
                && node.class == "STUStatescriptEntryGameMessage"
                && node.literal_game_message_id() == Some(message.id))
            .then_some(node)
        });
        let entry = entries.next().filter(|_| entries.next().is_none())?;
        Some((binding, graph, entry))
    });
    let (binding, graph, entry) = receivers
        .next()
        .filter(|_| receivers.next().is_none())
        .ok_or_else(|| {
            io::Error::other(format!(
                "missing unique point reset receiver for {entity:#010x}"
            ))
        })?;
    let mut root = Root::scoped_server_only(graph.index, Arc::new(receiver_nodes(graph, entry)));
    for (&id, operand) in &binding.variables {
        let value = script_expr::evaluate(operand, &mut EmptyContext).map_err(io::Error::other)?;
        root.variables.insert(id, value);
    }
    let subject = ecs
        .spawn(RoomPublicationSubject {
            wire: entity,
            position: Some(point.position),
        })
        .id();
    let result = (|| {
        let mut world = RoomScriptWorld::new(ecs, subject);
        let mut vm = Component::start_with_public_schema(
            Arc::clone(graphs),
            entity,
            Variables::new(),
            vec![root],
            0,
            &mut world,
            MAX_INIT_WORK,
        )
        .map_err(io::Error::other)?;
        if vm
            .queue_placement_message_from(GAME_MODE_ENTITY, message.clone())
            .map_err(io::Error::other)?
            != 1
        {
            return Err(io::Error::other(
                "authored point reset message was not queued",
            ));
        }
        vm.advance_frame(1, &mut world).map_err(io::Error::other)?;
        if !vm
            .snapshot()
            .is_some_and(|snapshot| snapshot.variables.contains_key(&POINT_PROGRESS))
        {
            return Err(io::Error::other(format!(
                "point {entity:#010x} did not initialize progress"
            )));
        }
        Ok(vm)
    })();
    ecs.despawn(subject);
    result
}
