use std::{collections::BTreeSet, io};

use super::{
    ObjectiveStack, ROOT_INSTANCE, active_stack,
    drive::child_states,
    push_block::{initial_assignment, instance_var, linked},
};
use crate::{
    pvp_mode::{MatchPhase, objective_registration::receiver_nodes},
    room_script_world::{PlacementDispatch, RoomScriptWorld},
    script_expr::{self, Scope, Variable},
    script_graph::{Graph, Node},
    script_init::{Component, Instance, RoomPublication},
    script_wire::{Value, Variables},
};

const ACTIVATION: u64 = 0x0240_0000_0000_0919;
const ACTIVATION_CALLOUT: u64 = 0x0240_0000_0000_0931;
pub(super) const SETTLEMENT: u64 = 0x0240_0000_0000_09b1;
pub(super) const COMPLETION_CREDIT: u64 = 0x0240_0000_0000_09b0;
const BATTLE_PHASE: u32 = 59;
const ROUND_WINNER: u32 = 7525;
const INITIAL_PEAK_DISTANCE: u32 = 12506;
const ROUND_IS_FINAL: Variable = Variable {
    scope: Scope::Entity,
    id: 18600,
};
pub(in crate::pvp_mode) const CART_REFERENCE: Variable = Variable {
    scope: Scope::Instance,
    id: 0x088e,
};
pub(super) const ACTIVE: Variable = Variable {
    scope: Scope::Entity,
    id: 699,
};

pub(in crate::pvp_mode) struct CartPublisher {
    state: u16,
    distance: u16,
}

#[derive(Default)]
pub(in crate::pvp_mode) struct CartPublications {
    pub(in crate::pvp_mode) active: Vec<RoomPublication>,
    pub(in crate::pvp_mode) settlement: Vec<PlacementDispatch>,
}

impl CartPublisher {
    pub(in crate::pvp_mode) fn bind(
        graph: &Graph,
        nodes: &mut BTreeSet<u16>,
        initial: &mut Variables,
    ) -> io::Result<Self> {
        let mut matches = graph.nodes.iter().filter(|node| {
            node.runs_on_server()
                && node.class == crate::schema::classes::PRESENTER_BINDING_STATE
                && node.literal_game_message_id() == Some(ACTIVATION)
                && node.field("m_target.m_targets").and_then(instance_var) == Some(CART_REFERENCE)
        });
        let node = matches
            .next()
            .filter(|_| matches.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique authored cart activation publisher"))?;
        // The enclosing battle graph is still hosted by the compatibility
        // round. Seed the authored clock-rate and final-section inputs.
        for id in [10354, 16160] {
            let variable = Variable {
                scope: Scope::Instance,
                id,
            };
            let value = initial_assignment(graph, variable)
                .ok_or_else(|| io::Error::other("missing authored cart activation input"))?;
            initial.insert(id, value);
        }
        nodes.insert(node.pos);
        let mut branches = child_states(graph, node).filter_map(|stack| {
            if stack.class != "STUStatescriptStateStack" {
                return None;
            }
            let end: BTreeSet<_> = stack
                .links("m_onEndPlug")
                .filter_map(|(pos, _)| graph.node(pos?))
                .flat_map(|action| receiver_nodes(graph, action))
                .collect();
            end.iter()
                .any(|&pos| {
                    graph.node(pos).and_then(Node::literal_game_message_id) == Some(SETTLEMENT)
                })
                .then_some((stack, end))
        });
        let (distance, end) = branches
            .next()
            .filter(|_| branches.next().is_none())
            .ok_or_else(|| io::Error::other("missing authored cart settlement branch"))?;
        nodes.insert(distance.pos);
        nodes.extend(end);
        Ok(Self {
            state: node
                .state
                .ok_or_else(|| io::Error::other("missing cart publisher state"))?,
            distance: distance
                .state
                .ok_or_else(|| io::Error::other("missing cart distance stack state"))?,
        })
    }

    pub(in crate::pvp_mode) fn sample(
        &self,
        mode: &mut Component,
        instance: u16,
        active: bool,
        (phase, winner): (MatchPhase, Option<u8>),
        peak_distance: f64,
        world: &mut RoomScriptWorld<'_>,
    ) -> io::Result<Vec<RoomPublication>> {
        // The candidate room currently hosts the standard single-round mode.
        if active && mode.resolved_variable(instance, ROUND_IS_FINAL) == Some(Value::Null) {
            mode.set_entity_variable(ROUND_IS_FINAL.id, Value::Bool(false), world)
                .map_err(io::Error::other)?;
        }
        let distance_active = mode
            .snapshot()
            .and_then(|snapshot| snapshot.instances.get(&instance))
            .and_then(|root| root.states.get(&self.distance))
            .is_some_and(|state| state.active);
        if active && !distance_active {
            mode.set_instance_variable(
                instance,
                INITIAL_PEAK_DISTANCE,
                Value::Float(peak_distance),
                world,
            )
            .map_err(io::Error::other)?;
        }
        if distance_active && !active {
            // The authored battle phase uses 4 for settlement. The compatibility
            // phase enum also includes client presentation states.
            let phase = if phase == MatchPhase::Complete {
                4
            } else {
                phase as i64
            };
            for (id, value) in [
                (BATTLE_PHASE, Value::Integer(phase)),
                (
                    ROUND_WINNER,
                    winner.map_or(Value::Integer(-1), |team| Value::Integer(i64::from(team))),
                ),
            ] {
                mode.set_instance_variable(instance, id, value, world)
                    .map_err(io::Error::other)?;
            }
        }
        mode.set_host_state_active(instance, self.state, active, world)
            .and_then(|()| mode.run_now(world))
            .map_err(io::Error::other)?;
        let mut publications = mode.room_publications(world).map_err(io::Error::other)?;
        publications.retain(|publication| publication.message.id == ACTIVATION);
        if publications.len() != usize::from(active) {
            return Err(io::Error::other(
                "cart activation publisher did not produce the expected subscription input",
            ));
        }
        Ok(publications)
    }
}

pub(super) struct CartActivation {
    pub(super) receiver: u16,
    pub(super) nodes: [u16; 5],
    stack: u16,
    pub(super) parent: u16,
}

impl CartActivation {
    pub(super) fn bind(graph: &Graph, tracking: u16) -> io::Result<Self> {
        let mut matches = graph
            .nodes
            .iter()
            .filter_map(|node| bind_receiver(graph, node, tracking));
        matches
            .next()
            .filter(|_| matches.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique authored cart activation receiver"))
    }

    pub(super) fn stack(
        &self,
        vm: &Component,
        root: &Instance,
    ) -> io::Result<Option<ObjectiveStack>> {
        (vm.resolved_variable(ROOT_INSTANCE, ACTIVE) == Some(Value::Bool(true)))
            .then(|| active_stack(root, self.stack))
            .transpose()
    }
}

pub(super) fn completion_credit_nodes(graph: &Graph) -> io::Result<BTreeSet<u16>> {
    let mut entries = graph.nodes.iter().filter(|node| {
        node.runs_on_server()
            && node.class == "STUStatescriptEntryGameMessage"
            && node.game_message_id() == Some(COMPLETION_CREDIT)
    });
    let entry = entries
        .next()
        .filter(|_| entries.next().is_none())
        .ok_or_else(|| io::Error::other("missing unique authored cart completion receiver"))?;
    Ok(receiver_nodes(graph, entry))
}

fn bind_receiver(graph: &Graph, receiver: &Node, tracking: u16) -> Option<CartActivation> {
    if !receiver.runs_on_server()
        || receiver.class != "STUStatescriptStateGameMessageEntry"
        || receiver.literal_game_message_id() != Some(ACTIVATION)
    {
        return None;
    }
    let relay = linked(
        graph,
        receiver,
        crate::schema::fields::PRESENTER_BINDING_OUTPUT,
        "m_inPlug",
    )?;
    let stack = linked(graph, relay, "m_outPlug", "m_beginPlug")?;
    if stack.class != "STUStatescriptStateStack"
        || !stack.is_networked()
        || script_expr::dynamic(stack.field("m_out_Var")?)
            .ok()
            .flatten()
            != Some(ACTIVE)
    {
        return None;
    }
    let parent = stack
        .links("m_subgraphPlug")
        .filter(|(_, port)| *port == "m_beginPlug")
        .filter_map(|(pos, _)| graph.node(pos?))
        .find(|node| {
            node.runs_on_server()
                && node
                    .links("m_subgraphPlug")
                    .any(|(pos, port)| pos == Some(tracking) && port == "m_beginPlug")
        })?;
    let mut callouts = stack
        .links("m_subgraphPlug")
        .filter(|(_, port)| *port == "m_inPlug")
        .filter_map(|(pos, _)| graph.node(pos?))
        .filter(|node| {
            node.runs_on_server()
                && node.is_networked()
                && node.remote >= 0
                && node.class == crate::schema::classes::OBJECTIVE_HEADING_STATE
                && node.literal_game_message_id() == Some(ACTIVATION_CALLOUT)
        });
    let callout = callouts.next().filter(|_| callouts.next().is_none())?;
    Some(CartActivation {
        receiver: receiver.state?,
        stack: stack.state?,
        parent: parent.pos,
        nodes: [receiver.pos, relay.pos, stack.pos, parent.pos, callout.pos],
    })
}
