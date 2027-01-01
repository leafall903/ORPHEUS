use std::{collections::BTreeSet, io};

use super::push_block::{initial_assignment, linked};
use crate::{
    script_expr::{Scope, Variable},
    script_graph::{Graph, Node},
    script_init::Instance,
    script_wire::Variables,
};

const MUSIC: u64 = 0x0240_0000_0000_0665;
const CALLOUT: u64 = 0x0240_0000_0000_0933;
const WARNING_DISTANCE: Variable = Variable {
    scope: Scope::Instance,
    id: 7893,
};

#[derive(Clone, Copy)]
pub(super) struct FinishWarning {
    publisher: u16,
}

impl FinishWarning {
    pub(super) fn bind(
        graph: &Graph,
        nodes: &mut BTreeSet<u16>,
        initial: &mut Variables,
    ) -> io::Result<Self> {
        let mut branches = graph.entries.iter().flatten().filter_map(|&pos| {
            let entry = graph.node(pos)?;
            bind_branch(graph, entry)
        });
        let (publisher, branch) = branches
            .next()
            .filter(|_| branches.next().is_none())
            .ok_or_else(|| {
                io::Error::other("missing unique authored cart finish warning branch")
            })?;
        let distance = initial_assignment(graph, WARNING_DISTANCE)
            .ok_or_else(|| io::Error::other("missing authored cart warning distance"))?;
        initial.insert(WARNING_DISTANCE.id, distance);
        nodes.extend(branch);
        Ok(Self { publisher })
    }

    pub(super) fn active_state(self, instance: &Instance) -> Option<u16> {
        instance
            .states
            .get(&self.publisher)
            .filter(|state| state.active)
            .map(|_| self.publisher)
    }
}

fn bind_branch(graph: &Graph, entry: &Node) -> Option<(u16, [u16; 9])> {
    if !entry.runs_on_server() || entry.class != "STUStatescriptEntry" {
        return None;
    }
    let active = linked(graph, entry, "m_outPlug", "m_beginPlug")?;
    let range = linked(graph, active, "m_trueSubgraphPlug", "m_beginPlug")?;
    let publisher = linked(graph, range, "m_trueSubgraphPlug", "m_beginPlug")?;
    if publisher.class != crate::schema::classes::PRESENTER_BINDING_STATE
        || !publisher.is_networked()
        || publisher.literal_game_message_id() != Some(MUSIC)
    {
        return None;
    }
    let criterion = linked(graph, publisher, "m_onBeginPlug", "m_inPlug")?;
    let wait = linked(graph, criterion, "m_outPlug", "m_beginPlug")?;
    let relay = linked(graph, wait, "m_onFinishedPlug", "m_inPlug")?;
    let callout_guard = linked(graph, relay, "m_outPlug", "m_beginPlug")?;
    let callout = linked(graph, callout_guard, "m_onBeginPlug", "m_inPlug")?;
    if criterion.class != "STUStatescriptActionCriteria"
        || wait.class != "STUStatescriptStateWait"
        || relay.class != crate::schema::classes::MESSAGE_DISPATCH_STATE
        || callout.class != crate::schema::classes::OBJECTIVE_HEADING_STATE
        || !callout.is_networked()
        || callout.literal_game_message_id() != Some(CALLOUT)
    {
        return None;
    }
    let branch = [
        entry,
        active,
        range,
        publisher,
        criterion,
        wait,
        relay,
        callout_guard,
        callout,
    ];
    Some((publisher.state?, branch.map(|node| node.pos)))
}
