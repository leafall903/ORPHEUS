use std::{collections::BTreeSet, io, time::Duration};

use super::{
    ObjectiveStack, ROOT_INSTANCE, active_stack,
    automatic_hold::ROUTE_ARRIVALS,
    push_block::{instance_var, linked},
    waypoints::WAYPOINT_REACHED,
};
use crate::{
    pvp_mode::objective_registration::objective_stack,
    script_expr::{Scope, Variable},
    script_graph::{Graph, Node},
    script_init::{Component, Instance},
    script_wire::{Value, Variables},
};

pub(in crate::pvp_mode) const WAYPOINT_HOLD: Variable = Variable {
    scope: Scope::Instance,
    id: 1975,
};
const PREVIOUS_SECTION: Variable = Variable {
    scope: Scope::Instance,
    id: 13185,
};
const CHECKPOINT_EFFECT: u64 = 0x0240_0000_0000_04e7;
const CHECKPOINT_CALLOUT: u64 = 0x0240_0000_0000_0932;

pub(super) struct CartDwell {
    wait: u16,
    stack: u16,
}

impl CartDwell {
    pub(super) fn bind(
        graph: &Graph,
        nodes: &mut BTreeSet<u16>,
        initial: &mut Variables,
    ) -> io::Result<Self> {
        let stack = objective_stack(graph, WAYPOINT_HOLD)?;
        let mut branches = graph.entries.iter().flatten().filter_map(|&pos| {
            let entry = graph.node(pos)?;
            if entry.class != "STUStatescriptEntryGameMessage"
                || !entry.runs_on_server()
                || entry.literal_game_message_id() != Some(WAYPOINT_REACHED)
            {
                return None;
            }
            let mut candidates = children(graph, entry, "m_outPlug", "m_inPlug")
                .filter(|node| node.class == crate::schema::classes::CONDITION_PREDICATE_WRAPPER)
                .flat_map(|condition| {
                    children(graph, condition, "m_truePlug", "m_beginPlug")
                        .filter(|wait| {
                            wait.class == "STUStatescriptStateWait"
                                && linked(graph, wait, "m_subgraphPlug", "m_beginPlug")
                                    .is_some_and(|child| child.pos == stack.pos)
                        })
                        .map(move |wait| (entry, condition, wait))
                });
            candidates.next().filter(|_| candidates.next().is_none())
        });
        let (entry, condition, wait) = branches
            .next()
            .filter(|_| branches.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique waypoint dwell branch"))?;
        let mut arrival_updates =
            children(graph, condition, "m_truePlug", "m_inPlug").filter(|node| {
                node.class == "STUStatescriptActionSetVar"
                    && node.field("m_out_Var").and_then(instance_var) == Some(ROUTE_ARRIVALS)
            });
        let count_arrival = arrival_updates
            .next()
            .filter(|_| arrival_updates.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique waypoint arrival counter"))?;
        let mut feedback = children(graph, count_arrival, "m_outPlug", "m_inPlug")
            .filter_map(|branch| checkpoint_feedback(graph, branch));
        let feedback_nodes = feedback
            .next()
            .filter(|_| feedback.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique waypoint feedback branch"))?;
        nodes.extend(feedback_nodes);
        // The previous-section filter reads the original startup value until
        // round activation mounts its section restoration branch.
        let mut defaults = graph.nodes.iter().filter_map(|node| {
            if !node.runs_on_server()
                || node.class != "STUStatescriptActionSetVar"
                || node.field("m_out_Var").and_then(instance_var) != Some(PREVIOUS_SECTION)
            {
                return None;
            }
            let value = node.field("m_value")?;
            (value.get("$")?.as_str()? == "STUConfigVarInt")
                .then(|| value.get("m_value")?.as_i64())
                .flatten()
        });
        let previous_section = defaults
            .next()
            .filter(|_| defaults.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique waypoint filter initializer"))?;
        initial.insert(PREVIOUS_SECTION.id, Value::Integer(previous_section));
        nodes.extend([
            entry.pos,
            condition.pos,
            count_arrival.pos,
            wait.pos,
            stack.pos,
        ]);
        Ok(Self {
            wait: wait
                .state
                .ok_or_else(|| io::Error::other("missing dwell wait state"))?,
            stack: stack
                .state
                .ok_or_else(|| io::Error::other("missing dwell stack state"))?,
        })
    }

    pub(super) fn resume_at(&self, vm: &Component) -> Option<Duration> {
        vm.snapshot()?
            .pending_timers
            .get(&ROOT_INSTANCE)?
            .iter()
            .find(|timer| timer.raw_state == self.wait)
            .map(|timer| Duration::from_millis(timer.due_ms))
    }

    pub(super) fn view(
        &self,
        vm: &Component,
        root: &Instance,
    ) -> io::Result<Option<(ObjectiveStack, Value)>> {
        if !root
            .states
            .get(&self.stack)
            .is_some_and(|state| state.active)
        {
            return Ok(None);
        }
        let value = vm
            .resolved_variable(ROOT_INSTANCE, WAYPOINT_HOLD)
            .ok_or_else(|| io::Error::other("missing active waypoint hold value"))?;
        Ok(Some((active_stack(root, self.stack)?, value)))
    }
}

fn checkpoint_feedback(graph: &Graph, branch: &Node) -> Option<[u16; 4]> {
    if branch.class != crate::schema::classes::CONDITION_PREDICATE_WRAPPER {
        return None;
    }
    let criterion = linked(graph, branch, "m_truePlug", "m_inPlug")?;
    let effect = linked(graph, criterion, "m_outPlug", "m_inPlug")?;
    let callout = linked(graph, effect, "m_outPlug", "m_inPlug")?;
    (criterion.class == "STUStatescriptActionCriteria"
        && effect.class == crate::schema::classes::CART_DWELL_FEEDBACK
        && effect.is_networked()
        && effect.remote >= 0
        && effect.literal_game_message_id() == Some(CHECKPOINT_EFFECT)
        && callout.class == crate::schema::classes::OBJECTIVE_HEADING_STATE
        && callout.is_networked()
        && callout.remote >= 0
        && callout.literal_game_message_id() == Some(CHECKPOINT_CALLOUT))
    .then_some([branch.pos, criterion.pos, effect.pos, callout.pos])
}

fn children<'a>(
    graph: &'a Graph,
    node: &'a Node,
    output: &str,
    input: &'a str,
) -> impl Iterator<Item = &'a Node> {
    node.links(output)
        .filter(move |&(_, port)| port == input)
        .filter_map(|(pos, _)| graph.node(pos?))
        .filter(|node| node.runs_on_server())
}
