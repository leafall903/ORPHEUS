use std::{collections::BTreeSet, io};

use super::{MODE_ROOT_INSTANCE, MatchPhase, state_number};
use crate::{
    pvp_mode::cart_progress::push_block::linked,
    room_script_world::RoomScriptWorld,
    script_expr::{self, Scope, Variable},
    script_graph::Graph,
    script_init::{Component, Snapshot},
    script_wire::Value,
};

const CAPTURE_EFFECT: u64 = 0x0240_0000_0000_0290;
const CAPTURE_CALLOUT: u64 = 0x0240_0000_0000_0930;

pub(super) struct HandoffFeedback {
    wait: u16,
    phase: Variable,
    actions: [u16; 2],
}

impl HandoffFeedback {
    pub(super) fn bind(graph: &Graph, nodes: &mut BTreeSet<u16>) -> io::Result<Self> {
        let mut branches = graph.nodes.iter().filter_map(|wait| {
            if wait.class != "STUStatescriptStateWait" || !wait.runs_on_server() {
                return None;
            }
            let guard = linked(graph, wait, "m_onFinishedPlug", "m_inPlug")?;
            let effect = linked(graph, guard, "m_truePlug", "m_inPlug")?;
            let callout = linked(graph, effect, "m_outPlug", "m_inPlug")?;
            if guard.class != crate::schema::classes::CONDITION_PREDICATE_WRAPPER
                || effect.class != crate::schema::classes::CART_DWELL_FEEDBACK
                || effect.literal_game_message_id() != Some(CAPTURE_EFFECT)
                || callout.class != crate::schema::classes::OBJECTIVE_HEADING_STATE
                || callout.literal_game_message_id() != Some(CAPTURE_CALLOUT)
                || [effect, callout].iter().any(|action| {
                    !action.is_networked()
                        || usize::try_from(action.remote)
                            .ok()
                            .and_then(|remote| graph.remote_node(remote))
                            .is_none_or(|node| node.pos != action.pos)
                })
            {
                return None;
            }
            let phase =
                script_expr::dynamic(guard.field("m_condition.m_expression.m_dynamicVars[0]")?)
                    .ok()
                    .flatten()
                    .filter(|phase| phase.scope == Scope::Instance)?;
            Some((wait, guard, effect, callout, phase))
        });
        let (wait, guard, effect, callout, phase) = branches
            .next()
            .filter(|_| branches.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique authored capture handoff feedback"))?;
        nodes.extend([wait.pos, guard.pos, effect.pos, callout.pos]);
        Ok(Self {
            wait: state_number(wait)?,
            phase,
            actions: [effect.pos, callout.pos],
        })
    }

    pub(super) fn sample_phase(
        &self,
        mode: &mut Component,
        phase: MatchPhase,
        world: &mut RoomScriptWorld<'_>,
    ) -> io::Result<()> {
        mode.set_instance_variable(
            MODE_ROOT_INSTANCE,
            self.phase.id,
            Value::Integer(phase as i64),
            world,
        )
        .map_err(io::Error::other)
    }

    pub(super) fn start(
        &self,
        mode: &mut Component,
        world: &mut RoomScriptWorld<'_>,
    ) -> io::Result<()> {
        mode.set_host_state_active(MODE_ROOT_INSTANCE, self.wait, true, world)
            .and_then(|()| mode.run_now(world))
            .map_err(io::Error::other)
    }

    pub(super) fn waiting(&self, snapshot: &Snapshot) -> bool {
        snapshot
            .instances
            .get(&MODE_ROOT_INSTANCE)
            .and_then(|instance| instance.states.get(&self.wait))
            .is_some_and(|state| state.active)
    }

    pub(super) fn owns_action(&self, position: u16) -> bool {
        self.actions.contains(&position)
    }
}
