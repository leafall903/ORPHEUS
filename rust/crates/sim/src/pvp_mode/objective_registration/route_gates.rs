use std::{collections::BTreeSet, io};

use bevy_ecs::world::World as EcsWorld;

use super::receiver_nodes;
use crate::{
    pvp_mode::cart_progress::CART_GATE_TARGETS,
    pvp_mode::{route_gate_doors::GATE_REQUEST, route_gate_effects::is_notification},
    room_script_world::{RoomScriptWorld, components::RoomPublicationSubject},
    script_graph::Graph,
    script_init::{Component, RoomPublication},
    world::GAME_MODE_ENTITY,
};

pub(super) fn bind(graph: &Graph, nodes: &mut BTreeSet<u16>) -> io::Result<()> {
    let mut listeners = graph.entries.iter().flatten().filter_map(|&pos| {
        let entry = graph.node(pos)?;
        if !entry.runs_on_server() || entry.class != "STUStatescriptEntry" {
            return None;
        }
        let mut receivers = entry
            .links("m_outPlug")
            .filter(|&(_, port)| port == "m_beginPlug")
            .filter_map(|(pos, _)| graph.node(pos?))
            .filter(|receiver| {
                receiver.runs_on_server()
                    && receiver.class == "STUStatescriptStateGameMessageEntry"
                    && receiver.literal_game_message_id() == Some(CART_GATE_TARGETS)
            });
        let receiver = receivers.next().filter(|_| receivers.next().is_none())?;
        Some((entry, receiver))
    });
    let (entry, listener) = listeners
        .next()
        .filter(|_| listeners.next().is_none())
        .ok_or_else(|| io::Error::other("missing unique mode route gate subscription"))?;
    nodes.insert(entry.pos);
    nodes.extend(receiver_nodes(graph, listener));
    Ok(())
}

pub(super) fn reconcile(
    ecs: &mut EcsWorld,
    mode: &mut Component,
    publications: &[RoomPublication],
    sample_placements: bool,
) -> io::Result<Vec<RoomPublication>> {
    let subject = ecs
        .spawn(RoomPublicationSubject {
            wire: GAME_MODE_ENTITY,
            position: None,
        })
        .id();
    let mut host = RoomScriptWorld::new(ecs, subject);
    let result = mode
        .reconcile_room_publications(publications, &mut host)
        .and_then(|()| {
            if !sample_placements {
                return Ok(Vec::new());
            }
            let mut placements = mode.room_publications(&mut host)?;
            placements.retain(|publication| {
                publication.recipients.is_some()
                    && (publication.message.id == GATE_REQUEST
                        || is_notification(publication.message.id))
            });
            Ok(placements)
        });
    ecs.despawn(subject);
    result.map_err(io::Error::other)
}
