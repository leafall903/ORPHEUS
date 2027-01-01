//! Room instances for the authored rail waypoint range subscription.

use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::Arc,
};

use bevy_ecs::{entity::Entity, world::World as EcsWorld};

use super::{ROOT_INSTANCE, push_block::linked};
use crate::{
    game_content::PayloadRoute,
    pvp_mode::{objective_registration::receiver_nodes, room_signs::CHECKPOINT_SECTION},
    room_primitives::MAP_ENTITY_BIT,
    room_script_world::{
        PlacementDispatch, RoomScriptWorld,
        components::{RoomPlacementScriptVariables, RoomPublicationSubject},
    },
    script_expr::{self, EmptyContext},
    script_graph::{Graph, GraphStore, Node},
    script_init::{Component, MAX_INIT_WORK, RoomMessage, RoomPublication, Root},
    script_wire::Value,
};

const WAYPOINT_RANGE: u64 = 0x0240_0000_0000_0937;
pub(super) const WAYPOINT_ARRIVAL: u64 = 0x0240_0000_0000_0070;
pub(super) const WAYPOINT_REACHED: u64 = 0x0240_0000_0000_007c;
const WAYPOINT_GATE_TAGS: u64 = 0x0240_0000_0000_0938;
pub(in crate::pvp_mode) const CART_GATE_TARGETS: u64 = 0x0240_0000_0000_097b;
const CART_PARAMETER: u32 = 0x09;
const SECTION_PARAMETER: u32 = 0x045e;
const BROADCAST_SECTION_PARAMETER: u32 = 0x55;

pub(super) struct WaypointResponse {
    pub(super) section: i64,
    pub(super) cart_messages: [RoomMessage; 2],
    pub(super) section_notice: Option<PlacementDispatch>,
}

pub(super) struct CartWaypoints {
    pub(super) placements: BTreeMap<usize, Waypoint>,
    publications: Vec<RoomPublication>,
}

pub(super) struct Waypoint {
    pub(super) wire: u32,
    position: [f64; 3],
    vm: Component,
}

impl CartWaypoints {
    pub(super) fn mount(
        ecs: &mut EcsWorld,
        graphs: &Arc<GraphStore>,
        route: &PayloadRoute,
    ) -> io::Result<Self> {
        let mut placements = BTreeMap::new();
        for (&index, placement) in &route.waypoints {
            let mut candidates = placement.script_bindings.iter().filter_map(|binding| {
                let graph = graphs.graph(binding.graph)?;
                let (entry, subscriber) =
                    startup_pair(graph, "STUStatescriptStateGameMessageEntry", WAYPOINT_RANGE)?;
                Some((binding, graph, entry, subscriber))
            });
            let (binding, graph, entry, subscriber) = candidates
                .next()
                .filter(|_| candidates.next().is_none())
                .ok_or_else(|| {
                    io::Error::other("waypoint has no unique attached range receiver")
                })?;
            let mut root = Root::scoped(
                ROOT_INSTANCE,
                binding.graph,
                Arc::new(
                    [entry.pos, subscriber.pos]
                        .into_iter()
                        .chain(arrival_nodes(graph)?)
                        .collect(),
                ),
            );
            for (&id, operand) in &binding.variables {
                let value =
                    script_expr::evaluate(operand, &mut EmptyContext).map_err(io::Error::other)?;
                root.variables.insert(id, value);
            }
            let wire = MAP_ENTITY_BIT | placement.placeable;
            let position = route.nodes[index].position;
            // Checkpoint initialization has already run on the same placement.
            let shared = ecs
                .resource::<RoomPlacementScriptVariables>()
                .0
                .get(&wire)
                .cloned()
                .unwrap_or_default();
            let entity = spawn_subject(ecs, wire, position);
            let result = Component::start_with_public_schema(
                Arc::clone(graphs),
                wire,
                shared,
                vec![root],
                0,
                &mut RoomScriptWorld::new(ecs, entity),
                MAX_INIT_WORK,
            );
            ecs.despawn(entity);
            let vm = result.map_err(io::Error::other)?;
            if !vm.snapshot().is_some_and(|snapshot| {
                snapshot.diagnostics.is_empty()
                    && subscriber
                        .state
                        .zip(snapshot.instances.get(&ROOT_INSTANCE))
                        .and_then(|(state, root)| root.states.get(&state))
                        .is_some_and(|state| state.active)
            }) {
                return Err(io::Error::other("waypoint range subscriber did not start"));
            }
            placements.insert(index, Waypoint { wire, position, vm });
        }
        Ok(Self {
            placements,
            publications: Vec::new(),
        })
    }

    pub(super) fn sample(
        &mut self,
        ecs: &mut EcsWorld,
        subject: Entity,
        cart: &mut Component,
        time_ms: u64,
    ) -> io::Result<()> {
        if self.placements.is_empty() {
            return Ok(());
        }
        let mut publications = cart
            .room_publications(&mut RoomScriptWorld::new(ecs, subject))
            .map_err(io::Error::other)?;
        publications.retain(|publication| publication.message.id == WAYPOINT_RANGE);
        if self.publications == publications {
            return Ok(());
        }
        for waypoint in self.placements.values_mut() {
            let entity = spawn_subject(ecs, waypoint.wire, waypoint.position);
            let mut host = RoomScriptWorld::new(ecs, entity);
            let result = waypoint
                .vm
                .advance_clock(time_ms, &mut host)
                .and_then(|()| {
                    waypoint
                        .vm
                        .reconcile_room_publications(&publications, &mut host)
                });
            ecs.despawn(entity);
            result.map_err(io::Error::other)?;
        }
        self.publications = publications;
        Ok(())
    }
}

impl Waypoint {
    pub(super) fn receive_arrival(
        &mut self,
        ecs: &mut EcsWorld,
        dispatch: PlacementDispatch,
        time_ms: u64,
    ) -> io::Result<WaypointResponse> {
        let cart = dispatch.source.entity;
        if dispatch.target != Some(self.wire) || dispatch.message.id != WAYPOINT_ARRIVAL {
            return Err(io::Error::other("rail arrival sent to the wrong placement"));
        }
        let mut responses = Vec::new();
        let entity = spawn_subject(ecs, self.wire, self.position);
        let result = (|| {
            let mut host =
                RoomScriptWorld::new(ecs, entity).with_placement_dispatches(&mut responses);
            self.vm.advance_clock(time_ms, &mut host)?;
            self.vm.queue_entity_message_from(
                cart,
                dispatch.message.id,
                dispatch.message.parameters,
            )?;
            self.vm.run_now(&mut host)
        })();
        ecs.despawn(entity);
        result.map_err(io::Error::other)?;
        let mut responses = responses.into_iter();
        let (Some(reached), Some(gate_tags)) = (responses.next(), responses.next()) else {
            return Err(io::Error::other("missing authored waypoint responses"));
        };
        let section_notice = responses.next();
        if reached.source.entity != self.wire
            || reached.target.is_some()
            || reached.message.id != WAYPOINT_REACHED
            || reached.message.parameters.get(&CART_PARAMETER) != Some(&Value::Entity(cart))
            || gate_tags.source.entity != self.wire
            || gate_tags.target != Some(cart)
            || gate_tags.message.id != WAYPOINT_GATE_TAGS
            || responses.next().is_some()
            || section_notice.as_ref().is_some_and(|notice| {
                notice.source.entity != self.wire
                    || notice.target.is_some()
                    || notice.message.id != CHECKPOINT_SECTION
                    || notice.message.parameters.len() != 1
                    || notice.message.parameters.get(&BROADCAST_SECTION_PARAMETER)
                        != reached.message.parameters.get(&SECTION_PARAMETER)
            })
            || self
                .vm
                .snapshot()
                .is_none_or(|snapshot| !snapshot.diagnostics.is_empty())
        {
            return Err(io::Error::other("invalid authored waypoint response"));
        }
        let section = match reached.message.parameters.get(&SECTION_PARAMETER) {
            Some(Value::Integer(section)) => *section,
            Some(Value::Float(section))
                if (-1.0..=f64::from(u32::MAX)).contains(section) && section.fract() == 0.0 =>
            {
                *section as i64
            }
            _ => return Err(io::Error::other("invalid authored waypoint section")),
        };
        Ok(WaypointResponse {
            section,
            cart_messages: [reached.message, gate_tags.message],
            section_notice,
        })
    }
}

fn arrival_nodes(graph: &Graph) -> io::Result<[u16; 6]> {
    let mut candidates = graph.entries.iter().flatten().filter_map(|&pos| {
        let entry = graph.node(pos)?;
        if !entry.runs_on_server()
            || entry.class != "STUStatescriptEntryGameMessage"
            || entry.literal_game_message_id() != Some(WAYPOINT_ARRIVAL)
        {
            return None;
        }
        let state = linked(graph, entry, "m_outPlug", "m_beginPlug")?;
        let mut outputs = state
            .links("m_onBeginPlug")
            .filter(|&(_, port)| port == "m_inPlug")
            .filter_map(|(pos, _)| graph.node(pos?))
            .filter(|node| {
                node.runs_on_server()
                    && node.class == crate::schema::classes::MESSAGE_DISPATCH_STATE
                    && node.literal_game_message_id() == Some(WAYPOINT_REACHED)
            });
        let reached = outputs.next().filter(|_| outputs.next().is_none())?;
        let gate_tags = linked(graph, reached, "m_outPlug", "m_inPlug")?;
        let mut notices = state
            .links("m_onBeginPlug")
            .filter(|&(_, port)| port == "m_inPlug")
            .filter_map(|(pos, _)| graph.node(pos?))
            .filter(|condition| {
                condition.runs_on_server()
                    && condition.class == crate::schema::classes::CONDITION_PREDICATE_WRAPPER
            })
            .flat_map(|condition| {
                condition
                    .links("m_truePlug")
                    .filter(|&(_, port)| port == "m_inPlug")
                    .filter_map(|(pos, _)| graph.node(pos?))
                    .filter(|notice| {
                        notice.runs_on_server()
                            && notice.class == crate::schema::classes::MESSAGE_DISPATCH_STATE
                            && notice.literal_game_message_id() == Some(CHECKPOINT_SECTION)
                    })
                    .map(move |notice| (condition, notice))
            });
        let (condition, notice) = notices.next().filter(|_| notices.next().is_none())?;
        (gate_tags.class == "STUStatescriptActionSendGameMessage"
            && gate_tags.literal_game_message_id() == Some(WAYPOINT_GATE_TAGS))
        .then_some([
            entry.pos,
            state.pos,
            reached.pos,
            gate_tags.pos,
            condition.pos,
            notice.pos,
        ])
    });
    candidates
        .next()
        .filter(|_| candidates.next().is_none())
        .ok_or_else(|| io::Error::other("missing unique authored waypoint arrival receiver"))
}

pub(super) fn cart_gate_nodes(graph: &Graph) -> io::Result<BTreeSet<u16>> {
    let mut receivers = graph
        .entries
        .iter()
        .flatten()
        .filter_map(|&pos| graph.node(pos))
        .filter(|node| {
            node.runs_on_server()
                && node.class == "STUStatescriptEntryGameMessage"
                && node.literal_game_message_id() == Some(WAYPOINT_GATE_TAGS)
        });
    let receiver = receivers
        .next()
        .filter(|_| receivers.next().is_none())
        .ok_or_else(|| io::Error::other("missing unique cart gate tag receiver"))?;
    let (entry, publisher) = startup_pair(
        graph,
        crate::schema::classes::PRESENTER_BINDING_STATE,
        CART_GATE_TARGETS,
    )
    .ok_or_else(|| io::Error::other("missing unique authored cart gate publisher"))?;
    let mut nodes = receiver_nodes(graph, receiver);
    nodes.extend([entry.pos, publisher.pos]);
    Ok(nodes)
}

fn spawn_subject(ecs: &mut EcsWorld, wire: u32, position: [f64; 3]) -> Entity {
    ecs.spawn(RoomPublicationSubject {
        wire,
        position: Some(position),
    })
    .id()
}

pub(super) fn publisher_nodes(graph: &Graph) -> io::Result<[u16; 2]> {
    let (entry, publisher) = startup_pair(
        graph,
        crate::schema::classes::PRESENTER_BINDING_STATE,
        WAYPOINT_RANGE,
    )
    .ok_or_else(|| io::Error::other("missing unique authored waypoint range publisher"))?;
    Ok([entry.pos, publisher.pos])
}

fn startup_pair<'a>(graph: &'a Graph, class: &str, topic: u64) -> Option<(&'a Node, &'a Node)> {
    let mut candidates = graph.entries.iter().flatten().filter_map(|&pos| {
        let entry = graph.node(pos)?;
        if !entry.runs_on_server() || entry.class != "STUStatescriptEntry" {
            return None;
        }
        let mut nodes = entry
            .links("m_outPlug")
            .filter(|&(_, port)| port == "m_beginPlug")
            .filter_map(|(pos, _)| graph.node(pos?))
            .filter(|node| {
                node.runs_on_server()
                    && node.class == class
                    && node.literal_game_message_id() == Some(topic)
            });
        let node = nodes.next().filter(|_| nodes.next().is_none())?;
        Some((entry, node))
    });
    candidates.next().filter(|_| candidates.next().is_none())
}

#[cfg(test)]
mod tests;
