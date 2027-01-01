use std::{io, time::Duration};

use super::{ObjectiveStack, ROOT_INSTANCE, active_stack};
use crate::{
    script_expr::{self, EmptyContext, Scope, Variable},
    script_graph::{Graph, Node},
    script_init::{ABORT_PLUG, Component, Instance},
    script_wire::{Value, Variables},
};

pub(super) struct PushBlock {
    pub(super) nodes: [u16; 3],
    pub(super) initial: Variables,
    stack: u16,
    wait: u16,
    pub(super) defenders: Variable,
    pub(super) output: Variable,
}

pub(crate) struct PushBlockView {
    pub(in crate::pvp_mode) variable: u32,
    pub(in crate::pvp_mode) stack: Option<ObjectiveStack>,
}

impl PushBlock {
    pub(super) fn bind(graph: &Graph) -> io::Result<Self> {
        let mut bindings = graph.nodes.iter().filter_map(|node| bind(graph, node));
        bindings
            .next()
            .filter(|_| bindings.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique authored payload push block"))
    }

    pub(super) fn pending_release(&self, vm: &Component) -> Option<u64> {
        self.blocked(vm)
            .then(|| {
                vm.snapshot()?
                    .pending_timers
                    .get(&ROOT_INSTANCE)?
                    .iter()
                    .find(|timer| timer.raw_state == self.wait)
                    .map(|timer| timer.due_ms)
            })
            .flatten()
    }

    pub(super) fn push_start(&self, vm: &Component, release: Option<u64>) -> f64 {
        if self.blocked(vm) {
            f64::INFINITY
        } else {
            release.map_or(f64::NEG_INFINITY, |ms| {
                Duration::from_millis(ms).as_secs_f64()
            })
        }
    }

    fn blocked(&self, vm: &Component) -> bool {
        vm.resolved_variable(ROOT_INSTANCE, self.output) == Some(Value::Bool(true))
    }

    pub(super) fn view(&self, vm: &Component, instance: &Instance) -> io::Result<PushBlockView> {
        Ok(PushBlockView {
            variable: self.output.id,
            stack: self
                .blocked(vm)
                .then(|| active_stack(instance, self.stack))
                .transpose()?,
        })
    }
}

fn bind(graph: &Graph, switch: &Node) -> Option<PushBlock> {
    let [condition] = switch_inputs(switch)? else {
        return None;
    };
    let defenders = instance_var(condition)?;
    let stack = linked(graph, switch, "m_onTruePlug", "m_beginPlug")?;
    let wait = linked(graph, switch, "m_falseSubgraphPlug", "m_beginPlug")?;
    if stack.class != "STUStatescriptStateStack"
        || !stack.is_networked()
        || wait.class != "STUStatescriptStateWait"
        || linked(graph, wait, "m_onFinishedPlug", ABORT_PLUG)?.pos != stack.pos
    {
        return None;
    }
    let output = instance_var(stack.field("m_out_Var")?)?;
    // The switch's stack must be consumed by the player rail-advance state.
    graph.nodes.iter().find(|node| {
        switch_inputs(node).is_some_and(|inputs| {
            inputs
                .iter()
                .any(|field| instance_var(field) == Some(output))
        }) && linked(graph, node, "m_trueSubgraphPlug", "m_beginPlug")
            .is_some_and(|next| next.class == crate::schema::classes::CART_DRIVE_STATE)
    })?;
    let mut initial = Variables::from([(defenders.id, Value::Array(Vec::new()))]);
    if let Some(timeout) = instance_var(wait.field("m_timeout")?) {
        // Only the input value is read here. The original init entry also
        // starts states outside this mounted part of the cart graph.
        initial.insert(timeout.id, initial_assignment(graph, timeout)?);
    }
    Some(PushBlock {
        nodes: [switch.pos, stack.pos, wait.pos],
        initial,
        stack: stack.state?,
        wait: wait.state?,
        defenders,
        output,
    })
}

pub(in crate::pvp_mode) fn initial_assignment(graph: &Graph, target: Variable) -> Option<Value> {
    let mut assignments = graph.nodes.iter().filter(|node| {
        node.runs_on_server()
            && node.class == "STUStatescriptActionSetVar"
            && node.field("m_out_Var").and_then(instance_var) == Some(target)
    });
    let assignment = assignments
        .next()
        .filter(|_| assignments.next().is_none())?;
    if ["m_index", "m_key"].iter().any(|field| {
        assignment
            .field(field)
            .is_some_and(|value| !value.is_null())
    }) {
        return None;
    }
    script_expr::evaluate(assignment.field("m_value")?, &mut EmptyContext).ok()
}

pub(super) fn instance_var(value: &serde_json::Value) -> Option<Variable> {
    script_expr::dynamic(value)
        .ok()
        .flatten()
        .filter(|var| var.scope == Scope::Instance)
}

pub(super) fn switch_inputs(node: &Node) -> Option<&[serde_json::Value]> {
    (node.runs_on_server() && node.class == "STUStatescriptStateBooleanSwitch").then_some(())?;
    node.field("m_condition.m_expression.m_dynamicVars")?
        .as_array()
        .map(Vec::as_slice)
}

pub(in crate::pvp_mode) fn linked<'a>(
    graph: &'a Graph,
    node: &Node,
    output: &str,
    input: &str,
) -> Option<&'a Node> {
    let mut links = node.links(output);
    let (position, port) = links.next()?;
    if port != input || links.next().is_some() {
        return None;
    }
    graph.node(position?).filter(|node| node.runs_on_server())
}
