use std::{collections::BTreeSet, io, sync::Arc};

use super::{
    ROOT_INSTANCE,
    activation::SETTLEMENT,
    automatic_hold::HELD_OPEN,
    drive::child_states,
    push_block::{instance_var, linked, switch_inputs},
};
use crate::{
    game_content::PlacementScriptBinding,
    pvp_mode::objective_registration::receiver_nodes,
    script_expr::{self, EmptyContext, Variable},
    script_graph::{Graph, GraphStore, Node},
    script_init::{Component, Instance, Root},
    script_wire::{Value, Variables},
};

const ANIM: &str = "STUStatescriptStateAnim";
const SET_VAR: &str = "STUStatescriptActionSetVar";
const UNLOCK_EFFECT: u64 = 0x0240_0000_0000_016d;
const PROGRESS_MAPPING: u64 = 0x0240_0000_0000_002d;

// The main cart and its gate-impact presenter occupy the first two wire instances.
pub(in crate::pvp_mode) const FIRST_ATTACHMENT_INSTANCE: u16 = 3;

pub(super) fn attachment_roots(
    graphs: &GraphStore,
    bindings: &[PlacementScriptBinding],
    main: u32,
) -> io::Result<(Vec<Root>, bool)> {
    let mut effects = Vec::new();
    let mut progress_only = Vec::new();
    for binding in bindings.iter().filter(|binding| binding.graph != main) {
        let graph = graphs
            .graph(binding.graph)
            .ok_or_else(|| io::Error::other("missing authored cart attachment graph"))?;
        let mut nodes = attachment_receiver_nodes(graph, UNLOCK_EFFECT);
        let receives_unlock_effect = !nodes.is_empty();
        nodes.extend(attachment_receiver_nodes(graph, PROGRESS_MAPPING));
        if nodes.is_empty() {
            continue;
        }
        if receives_unlock_effect {
            effects.push((binding, nodes));
        } else {
            progress_only.push((binding, nodes));
        }
    }
    let receives_unlock_effect = !effects.is_empty();
    // Keep the existing effect instance IDs when mounting progress-only attachments.
    let roots = effects
        .into_iter()
        .chain(progress_only)
        .enumerate()
        .map(|(index, (binding, nodes))| {
            let id = (usize::from(FIRST_ATTACHMENT_INSTANCE) + index)
                .try_into()
                .map_err(io::Error::other)?;
            let mut root = Root::scoped(id, binding.graph, Arc::new(nodes));
            for (&id, operand) in &binding.variables {
                let value =
                    script_expr::evaluate(operand, &mut EmptyContext).map_err(io::Error::other)?;
                root.variables.insert(id, value);
            }
            Ok(root)
        })
        .collect::<io::Result<_>>()?;
    Ok((roots, receives_unlock_effect))
}

fn attachment_receiver_nodes(graph: &Graph, message: u64) -> BTreeSet<u16> {
    graph
        .entries
        .iter()
        .flatten()
        .filter_map(|&pos| graph.node(pos))
        .filter(|node| {
            node.runs_on_server()
                && node.class == "STUStatescriptEntryGameMessage"
                && node.literal_game_message_id() == Some(message)
        })
        .map(|entry| receiver_nodes(graph, entry))
        .filter(|nodes| nodes.len() > 1)
        .flatten()
        .collect()
}

#[derive(Clone, Copy)]
pub(super) struct CartUnlock {
    pub(super) switch: u16,
    pub(super) holds: Option<[u16; 2]>,
    duration: Variable,
    locked: u16,
    unlocking: u16,
    settled: Variable,
    settlement_animation: u16,
}

pub(in crate::pvp_mode) struct CartUnlockView {
    pub(in crate::pvp_mode) duration: (u32, Value),
    pub(in crate::pvp_mode) locked: Option<(u16, i64)>,
    pub(in crate::pvp_mode) unlocking: Option<(u16, i64, u64)>,
    pub(in crate::pvp_mode) settled: (u32, Value),
    pub(in crate::pvp_mode) settlement: Option<(u16, i64, u64)>,
}

impl CartUnlock {
    pub(super) fn bind(
        graph: &Graph,
        parent: u16,
        times: Option<[f64; 2]>,
        has_attachments: bool,
        nodes: &mut BTreeSet<u16>,
        initial: &mut Variables,
    ) -> io::Result<Self> {
        let parent = graph
            .node(parent)
            .ok_or_else(|| io::Error::other("missing cart activation parent"))?;
        let mut branches = waits(graph, parent, "m_subgraphPlug").filter_map(|delay| {
            let mut successors = waits(graph, delay, "m_onFinishedPlug");
            let duration = successors.next().filter(|_| successors.next().is_none())?;
            Some([delay, duration])
        });
        let waits = branches
            .next()
            .filter(|_| branches.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique authored cart unlock wait chain"))?;
        if has_attachments {
            bind_effect_sender(graph, waits[0], nodes)?;
        }
        let mut animations =
            child_states(graph, waits[1]).filter(|node| node.class == ANIM && node.is_networked());
        let unlocking = animations
            .next()
            .filter(|_| animations.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique authored cart unlock animation"))?;
        let write = linked(graph, unlocking, "m_onBeginPlug", "m_inPlug")
            .filter(|node| node.class == SET_VAR)
            .ok_or_else(|| io::Error::other("missing cart unlock latch write"))?;
        let latch = write
            .field("m_out_Var")
            .and_then(instance_var)
            .ok_or_else(|| io::Error::other("missing cart unlock latch variable"))?;
        let duration = timeout(waits[1])?;
        let mut locks = graph.nodes.iter().filter_map(|switch| {
            let [first, second] = switch_inputs(switch)? else {
                return None;
            };
            if [instance_var(first), instance_var(second)] != [Some(latch), Some(duration)] {
                return None;
            }
            let locked = linked(graph, switch, "m_falseSubgraphPlug", "m_beginPlug")?;
            (locked.class == ANIM && locked.is_networked()).then_some((switch, locked))
        });
        let (switch, locked) = locks
            .next()
            .filter(|_| locks.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique authored cart lock branch"))?;
        let mut resets = graph.nodes.iter().filter_map(|node| {
            if !node.runs_on_server()
                || node.class != SET_VAR
                || node.pos == write.pos
                || node.field("m_out_Var").and_then(instance_var) != Some(latch)
            {
                return None;
            }
            script_expr::evaluate(node.field("m_value")?, &mut EmptyContext).ok()
        });
        let reset = resets
            .next()
            .filter(|_| resets.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique authored cart latch initializer"))?;
        // The full cart initializer also resets rail state. Import its latch
        // input and run the original switch without rerunning the rail writes.
        initial.insert(latch.id, reset);
        nodes.extend([switch.pos, locked.pos, unlocking.pos, write.pos]);
        let (settled, settlement_animation) = bind_settlement(graph, switch, nodes, initial)?;
        let holds = if let Some(times) = times {
            let mut states = [0; 2];
            for ((wait, time), state) in waits.into_iter().zip(times).zip(&mut states) {
                let mut stacks = child_states(graph, wait).filter(|node| {
                    node.class == "STUStatescriptStateStack"
                        && node.is_networked()
                        && node
                            .field("m_out_Var")
                            .and_then(|field| script_expr::dynamic(field).ok().flatten())
                            == Some(HELD_OPEN)
                });
                let stack = stacks
                    .next()
                    .filter(|_| stacks.next().is_none())
                    .ok_or_else(|| io::Error::other("missing unique authored unlock hold"))?;
                initial.insert(timeout(wait)?.id, Value::Float(time));
                nodes.extend([wait.pos, stack.pos]);
                *state = state_number(stack)?;
            }
            Some(states)
        } else {
            None
        };
        Ok(Self {
            switch: state_number(switch)?,
            holds,
            duration,
            locked: state_number(locked)?,
            unlocking: state_number(unlocking)?,
            settled,
            settlement_animation,
        })
    }

    pub(super) fn view(self, vm: &Component, root: &Instance) -> io::Result<CartUnlockView> {
        let active = |raw| root.states.get(&raw).filter(|state| state.active);
        let duration = vm
            .resolved_variable(ROOT_INSTANCE, self.duration)
            .ok_or_else(|| io::Error::other("missing cart unlock duration"))?;
        let timed =
            |raw| active(raw).map(|state| (raw, i64::from(state.activation & 7), state.start_ms));
        Ok(CartUnlockView {
            duration: (self.duration.id, duration),
            locked: active(self.locked).map(|state| (self.locked, i64::from(state.activation & 7))),
            unlocking: timed(self.unlocking),
            settled: (
                self.settled.id,
                vm.resolved_variable(ROOT_INSTANCE, self.settled)
                    .filter(|value| matches!(value, Value::Bool(_)))
                    .ok_or_else(|| io::Error::other("missing authored cart settled latch"))?,
            ),
            settlement: timed(self.settlement_animation),
        })
    }
}

fn bind_effect_sender(graph: &Graph, wait: &Node, nodes: &mut BTreeSet<u16>) -> io::Result<()> {
    let sends_to_self = |node: &Node| {
        node.runs_on_server()
            && node.class == "STUStatescriptActionSendGameMessage"
            && node.field("m_targets").is_some_and(|target| {
                script_expr::native_shape(target, crate::schema::classes::TARGET_ARRAY_FILTER, None)
            })
    };
    let mut branches = wait
        .links("m_onFinishedPlug")
        .filter(|&(_, port)| port == "m_inPlug")
        .filter_map(|(pos, _)| graph.node(pos?))
        .filter(|node| sends_to_self(node))
        .filter_map(|relay| {
            let sender = linked(graph, relay, "m_outPlug", "m_inPlug")?;
            (sends_to_self(sender) && sender.literal_game_message_id() == Some(UNLOCK_EFFECT))
                .then_some([wait.pos, relay.pos, sender.pos])
        });
    let branch = branches
        .next()
        .filter(|_| branches.next().is_none())
        .ok_or_else(|| io::Error::other("missing unique authored cart unlock effect sender"))?;
    nodes.extend(branch);
    Ok(())
}

fn bind_settlement(
    graph: &Graph,
    lock: &Node,
    nodes: &mut BTreeSet<u16>,
    initial: &mut Variables,
) -> io::Result<(Variable, u16)> {
    let mut receivers = graph.entries.iter().flatten().filter_map(|&pos| {
        let entry = graph.node(pos)?;
        if !entry.runs_on_server()
            || entry.class != "STUStatescriptEntryGameMessage"
            || entry.literal_game_message_id() != Some(SETTLEMENT)
        {
            return None;
        }
        let write = linked(graph, entry, "m_outPlug", "m_inPlug")?;
        let settled = instance_var(write.field("m_out_Var")?)?;
        (write.class == SET_VAR).then_some((entry, settled))
    });
    let (entry, settled) = receivers
        .next()
        .filter(|_| receivers.next().is_none())
        .ok_or_else(|| io::Error::other("missing unique authored cart settlement entry"))?;
    let mut animations = child_states(graph, lock).filter_map(|switch| {
        if switch.class != "STUStatescriptStateBooleanSwitch"
            || switch.field("m_condition").and_then(instance_var) != Some(settled)
        {
            return None;
        }
        let animation = linked(graph, switch, "m_trueSubgraphPlug", "m_beginPlug")?;
        (animation.class == ANIM && animation.is_networked()).then_some((switch, animation))
    });
    let (switch, animation) = animations
        .next()
        .filter(|_| animations.next().is_none())
        .ok_or_else(|| io::Error::other("missing unique authored cart settlement animation"))?;
    let receiver = receiver_nodes(graph, entry);
    let mut resets = graph.nodes.iter().filter_map(|node| {
        if !node.runs_on_server()
            || node.class != SET_VAR
            || receiver.contains(&node.pos)
            || node.field("m_out_Var").and_then(instance_var) != Some(settled)
        {
            return None;
        }
        script_expr::evaluate(node.field("m_value")?, &mut EmptyContext).ok()
    });
    let reset = resets
        .next()
        .filter(|value| value == &Value::Bool(false) && resets.next().is_none())
        .ok_or_else(|| io::Error::other("missing authored cart settlement initializer"))?;
    initial.insert(settled.id, reset);
    nodes.extend(receiver);
    nodes.extend([switch.pos, animation.pos]);
    Ok((settled, state_number(animation)?))
}

fn waits<'a>(graph: &'a Graph, parent: &'a Node, output: &str) -> impl Iterator<Item = &'a Node> {
    parent
        .links(output)
        .filter(|&(_, port)| port == "m_beginPlug")
        .filter_map(|(pos, _)| graph.node(pos?))
        .filter(|node| node.runs_on_server() && node.class == "STUStatescriptStateWait")
}

fn timeout(wait: &Node) -> io::Result<Variable> {
    wait.field("m_timeout")
        .and_then(instance_var)
        .ok_or_else(|| io::Error::other("missing authored unlock timeout variable"))
}

fn state_number(node: &Node) -> io::Result<u16> {
    node.state
        .ok_or_else(|| io::Error::other("missing authored unlock state number"))
}
