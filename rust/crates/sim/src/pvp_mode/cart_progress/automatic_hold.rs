use std::{collections::BTreeSet, io};

use super::{
    ObjectiveStack, ROOT_INSTANCE, active_stack,
    drive::child_states,
    push_block::{instance_var, linked},
};
use crate::{
    script_expr::{self, EmptyContext, Scope, Variable},
    script_graph::Graph,
    script_init::{Component, Instance},
    script_wire::{Value, Variables},
};

pub(in crate::pvp_mode) const HELD_OPEN: Variable = Variable {
    scope: Scope::Entity,
    id: 8413,
};
pub(in crate::pvp_mode) const ROUTE_ARRIVALS: Variable = Variable {
    scope: Scope::Instance,
    id: 953,
};

pub(in crate::pvp_mode) struct AutomaticHoldView {
    pub(in crate::pvp_mode) stack: ObjectiveStack,
    pub(in crate::pvp_mode) arrivals: Value,
}

pub(super) fn bind(
    graph: &Graph,
    mapping: u16,
    nodes: &mut BTreeSet<u16>,
    initial: &mut Variables,
) -> io::Result<u16> {
    let mapping = graph
        .node(mapping)
        .ok_or_else(|| io::Error::other("missing automatic rail data flow mapping"))?;
    let mut branches = child_states(graph, mapping).filter(|hold| {
        hold.class == "STUStatescriptStateStack"
            && hold.is_networked()
            && hold
                .field("m_out_Var")
                .and_then(|field| script_expr::dynamic(field).ok().flatten())
                == Some(HELD_OPEN)
    });
    let hold = branches
        .next()
        .filter(|_| branches.next().is_none())
        .ok_or_else(|| io::Error::other("missing unique authored automatic overtime hold"))?;
    let mut initializers = graph
        .entries
        .iter()
        .flatten()
        .filter_map(|&pos| graph.node(pos))
        .filter(|entry| entry.class == "STUStatescriptEntry" && entry.runs_on_server())
        .filter_map(|entry| {
            std::iter::successors(Some(entry), |node| {
                linked(graph, node, "m_outPlug", "m_inPlug")
                    .filter(|action| action.class == "STUStatescriptActionSetVar")
            })
            .take(graph.nodes.len())
            .find(|action| action.field("m_out_Var").and_then(instance_var) == Some(ROUTE_ARRIVALS))
        });
    let initial_arrivals = initializers
        .next()
        .filter(|_| initializers.next().is_none())
        .and_then(|action| action.field("m_value"))
        .and_then(|value| script_expr::evaluate(value, &mut EmptyContext).ok())
        .ok_or_else(|| io::Error::other("missing unique authored route-arrival initializer"))?;
    initial.insert(ROUTE_ARRIVALS.id, initial_arrivals);
    nodes.insert(hold.pos);
    hold.state
        .ok_or_else(|| io::Error::other("missing automatic overtime hold state number"))
}

pub(super) fn held_open(vm: &Component) -> bool {
    vm.resolved_variable(ROOT_INSTANCE, HELD_OPEN) == Some(Value::Bool(true))
}

pub(super) fn view(
    vm: &Component,
    root: &Instance,
    state: u16,
) -> io::Result<Option<AutomaticHoldView>> {
    if !root.states.get(&state).is_some_and(|state| state.active) {
        return Ok(None);
    }
    let arrivals = vm
        .resolved_variable(ROOT_INSTANCE, ROUTE_ARRIVALS)
        .ok_or_else(|| io::Error::other("missing route-arrival count for overtime hold"))?;
    Ok(Some(AutomaticHoldView {
        stack: active_stack(root, state)?,
        arrivals,
    }))
}

pub(super) fn unlock_view(
    root: &Instance,
    states: Option<[u16; 2]>,
) -> io::Result<Option<ObjectiveStack>> {
    states
        .into_iter()
        .flatten()
        .find(|state| root.states.get(state).is_some_and(|state| state.active))
        .map(|state| active_stack(root, state))
        .transpose()
}
