use std::{collections::BTreeSet, io};

use super::{
    DIRECTION, ObjectiveStack, active_stack,
    push_block::{PushBlock, initial_assignment, instance_var, linked, switch_inputs},
    tracking::CartTracking,
};
use crate::{
    script_expr::{self, Scope, Variable},
    script_graph::{Graph, Node},
    script_init::Instance,
    script_wire::{Value, Variables},
};

const SPEED_SCALE: Variable = Variable {
    scope: Scope::Instance,
    id: 9671,
};
const BALANCE_WEIGHT: Variable = Variable {
    scope: Scope::Instance,
    id: 9083,
};
#[derive(Clone, Copy)]
pub(super) struct ForwardMotion {
    direction: u16,
    animation: u16,
    mapping: u16,
}

pub(in crate::pvp_mode) struct ForwardMotionView {
    pub(in crate::pvp_mode) direction: ObjectiveStack,
    pub(in crate::pvp_mode) animation: u16,
    pub(in crate::pvp_mode) counter: i64,
    pub(in crate::pvp_mode) mapping: u16,
}

impl ForwardMotion {
    pub(super) fn bind(
        graph: &Graph,
        command: u16,
        nodes: &mut BTreeSet<u16>,
    ) -> io::Result<(Self, u16)> {
        let mut bind = || {
            let rail = graph.node(command)?;
            let mut directions = child_states(graph, rail).filter(|node| {
                node.class == "STUStatescriptStateStack"
                    && node.is_networked()
                    && node
                        .field("m_out_Var")
                        .and_then(|field| script_expr::dynamic(field).ok().flatten())
                        == Some(DIRECTION)
            });
            let direction = directions.next().filter(|_| directions.next().is_none())?;
            let unique_child = |class| {
                let mut children = child_states(graph, direction)
                    .filter(|node| node.class == class && node.is_networked());
                children.next().filter(|_| children.next().is_none())
            };
            let animation = unique_child("STUStatescriptStateAnim")?;
            let mapping = unique_child("STUStatescriptStateDataFlowMapping")?;
            let motion = Self {
                direction: direction.state?,
                animation: animation.state?,
                mapping: mapping.state?,
            };
            nodes.extend([direction.pos, animation.pos, mapping.pos]);
            Some((motion, mapping.pos))
        };
        bind().ok_or_else(|| io::Error::other("missing unique authored forward rail presentation"))
    }

    pub(super) fn view(self, root: &Instance) -> io::Result<Option<ForwardMotionView>> {
        let Some(animation) = root
            .states
            .get(&self.animation)
            .filter(|state| state.active)
        else {
            return Ok(None);
        };
        if !root
            .states
            .get(&self.mapping)
            .is_some_and(|state| state.active)
        {
            return Err(io::Error::other(
                "missing active forward rail data flow mapping",
            ));
        }
        Ok(Some(ForwardMotionView {
            direction: active_stack(root, self.direction)?,
            animation: self.animation,
            counter: i64::from(animation.activation & 7),
            mapping: self.mapping,
        }))
    }
}

pub(super) fn child_states<'a>(graph: &'a Graph, node: &'a Node) -> impl Iterator<Item = &'a Node> {
    node.links("m_subgraphPlug")
        .filter(|&(_, port)| port == "m_beginPlug")
        .filter_map(|(pos, _)| graph.node(pos?))
        .filter(|node| node.runs_on_server())
}

pub(super) struct CartDrive {
    pub(super) nodes: [u16; 12],
    pub(super) entry: u16,
    pub(super) scale: u16,
    pub(super) command: u16,
    pub(super) hold: u16,
    pub(super) retreat: u16,
    pub(super) automatic: u16,
    pub(super) automatic_command: u16,
    pub(super) initial: Variables,
}

fn sends_arrival(node: &Node) -> bool {
    node.runs_on_server()
        && node.class == "STUStatescriptActionSendGameMessage"
        && node.literal_game_message_id() == Some(super::waypoints::WAYPOINT_ARRIVAL)
}

pub(super) fn player_arrival_nodes(graph: &Graph, drive: u16) -> io::Result<[u16; 3]> {
    let bind = || {
        let drive = graph.node(drive)?;
        let test = linked(
            graph,
            drive,
            crate::schema::fields::CART_DRIVE_PARAM,
            "m_beginPlug",
        )?;
        let mut sends = test
            .links("m_onFalsePlug")
            .filter(|&(_, port)| port == "m_inPlug")
            .filter_map(|(pos, _)| graph.node(pos?))
            .filter(|node| sends_arrival(node));
        let send = sends.next().filter(|_| sends.next().is_none())?;
        let finish = linked(graph, drive, "m_onFinishedPlug", "m_inPlug")?;
        (test.class == "STUStatescriptStateBooleanSwitch"
            && finish.class == "STUStatescriptActionSetVar")
            .then_some([test.pos, send.pos, finish.pos])
    };
    bind().ok_or_else(|| io::Error::other("missing authored player rail arrival branch"))
}

pub(super) fn automatic_arrival_node(graph: &Graph, drive: u16) -> io::Result<u16> {
    graph
        .node(drive)
        .and_then(|node| {
            linked(
                graph,
                node,
                crate::schema::fields::CART_DRIVE_PARAM,
                "m_inPlug",
            )
        })
        .filter(|node| sends_arrival(node))
        .map(|node| node.pos)
        .ok_or_else(|| io::Error::other("missing authored automatic rail arrival branch"))
}

impl CartDrive {
    pub(super) fn bind(
        graph: &Graph,
        tracking: &CartTracking,
        block: &PushBlock,
    ) -> io::Result<Self> {
        let mut branches = graph.nodes.iter().filter_map(|parent| {
            let wide = linked(graph, parent, "m_subgraphPlug", "m_beginPlug")?;
            if parent.class != "STUStatescriptStateStack"
                || !reads_condition(wide, &[tracking.attackers])
            {
                return None;
            }
            let eligible = linked(graph, wide, "m_falseSubgraphPlug", "m_beginPlug")?;
            if !reads_condition(eligible, &[tracking.eligible_attackers, block.output]) {
                return None;
            }
            let drive = linked(graph, eligible, "m_trueSubgraphPlug", "m_beginPlug")?;
            (drive.class == crate::schema::classes::CART_DRIVE_STATE
                && drive.field("m_speed").is_some())
            .then_some([parent, wide, eligible, drive])
        });
        let [parent, wide, eligible, drive] = branches
            .next()
            .filter(|_| branches.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique authored player rail branch"))?;
        let (unattended, wait, hold, retreat) = unattended_rail(graph, wide, drive)
            .ok_or_else(|| io::Error::other("missing unique authored unattended rail branch"))?;
        let mut advance_messages = drive
            .links("m_onBeginPlug")
            .filter(|&(_, port)| port == "m_inPlug")
            .filter_map(|(position, _)| graph.node(position?))
            .filter(|node| {
                node.runs_on_server()
                    && node.class == "STUStatescriptActionSendGameMessage"
                    && node.literal_game_message_id() == Some(super::PLAYER_ADVANCE)
                    && node.field("m_targets").and_then(instance_var)
                        == Some(tracking.eligible_attackers)
            });
        let advance_message = advance_messages
            .next()
            .filter(|_| advance_messages.next().is_none())
            .ok_or_else(|| io::Error::other("missing authored player rail advance message"))?;
        let mut retreat_messages = child_states(graph, retreat).filter_map(|wait| {
            let send = linked(graph, wait, "m_onFinishedPlug", "m_inPlug")?;
            (wait.class == "STUStatescriptStateWait"
                && send.class == "STUStatescriptActionSendGameMessage"
                && send.literal_game_message_id() == Some(super::PLAYER_RETREAT))
            .then_some([wait.pos, send.pos])
        });
        let [retreat_wait, retreat_message] = retreat_messages
            .next()
            .filter(|_| retreat_messages.next().is_none())
            .ok_or_else(|| io::Error::other("missing authored player rail retreat message"))?;
        let mut automatic_branches = graph.nodes.iter().filter_map(|selector| {
            if selector.class != "STUStatescriptStateBooleanSwitch" {
                return None;
            }
            let player = linked(graph, selector, "m_falseSubgraphPlug", "m_beginPlug")?;
            if player.pos != parent.pos {
                return None;
            }
            let automatic = linked(graph, selector, "m_trueSubgraphPlug", "m_beginPlug")?;
            (automatic.class == drive.class && automatic.field("m_speed").is_some())
                .then_some(automatic)
        });
        let automatic = automatic_branches
            .next()
            .filter(|_| automatic_branches.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique authored automatic rail branch"))?;
        let mut scales = graph.nodes.iter().filter(|node| {
            node.runs_on_server()
                && node.class == "STUStatescriptStateStack"
                && node.field("m_out_Var").and_then(instance_var) == Some(SPEED_SCALE)
        });
        let scale = scales
            .next()
            .filter(|_| scales.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique authored rail speed scale"))?;
        let initial_weight = initial_assignment(graph, BALANCE_WEIGHT)
            .ok_or_else(|| io::Error::other("missing authored rail balance input"))?;
        let mut initial = Variables::from([
            (BALANCE_WEIGHT.id, initial_weight),
            (block.output.id, Value::Bool(false)),
            (tracking.eligible_attackers.id, Value::Array(Vec::new())),
        ]);
        if let Some(timeout) = wait.field("m_timeout").and_then(instance_var) {
            let value = initial_assignment(graph, timeout)
                .ok_or_else(|| io::Error::other("missing authored unattended rail delay"))?;
            initial.insert(timeout.id, value);
        }
        Ok(Self {
            nodes: [
                parent.pos,
                wide.pos,
                eligible.pos,
                drive.pos,
                advance_message.pos,
                scale.pos,
                unattended.pos,
                wait.pos,
                hold.pos,
                retreat.pos,
                retreat_wait,
                retreat_message,
            ],
            entry: parent
                .state
                .ok_or_else(|| io::Error::other("missing player rail entry state"))?,
            scale: scale
                .state
                .ok_or_else(|| io::Error::other("missing rail speed scale state"))?,
            command: drive.pos,
            hold: hold.pos,
            retreat: retreat.pos,
            automatic: automatic
                .state
                .ok_or_else(|| io::Error::other("missing automatic rail entry state"))?,
            automatic_command: automatic.pos,
            initial,
        })
    }
}

fn unattended_rail<'a>(
    graph: &'a Graph,
    occupancy: &'a Node,
    player: &'a Node,
) -> Option<(&'a Node, &'a Node, &'a Node, &'a Node)> {
    let unattended = linked(graph, occupancy, "m_trueSubgraphPlug", "m_beginPlug")?;
    let rail = |node: &Node| node.class == player.class && node.field("m_speed").is_some();
    let mut branches = child_states(graph, unattended).filter_map(|wait| {
        if wait.class != "STUStatescriptStateWait" {
            return None;
        }
        let retreat =
            linked(graph, wait, "m_onFinishedPlug", "m_beginPlug").filter(|node| rail(node))?;
        let hold =
            linked(graph, wait, "m_subgraphPlug", "m_beginPlug").filter(|node| rail(node))?;
        Some((unattended, wait, hold, retreat))
    });
    branches.next().filter(|_| branches.next().is_none())
}

fn reads_condition(node: &Node, variables: &[Variable]) -> bool {
    switch_inputs(node).is_some_and(|inputs| {
        inputs.len() == variables.len()
            && variables.iter().all(|variable| {
                inputs
                    .iter()
                    .any(|input| instance_var(input) == Some(*variable))
            })
    })
}
