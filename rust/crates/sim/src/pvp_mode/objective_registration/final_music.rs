use std::{collections::BTreeSet, io};

use super::{MODE_ROOT_INSTANCE, ObjectiveStack, active_stack, state_number};
use crate::{
    pvp_mode::cart_progress::push_block::linked,
    room_script_world::RoomScriptWorld,
    script_expr::{self, Scope, Variable},
    script_graph::{Graph, Node},
    script_init::{Component, Instance},
    script_wire::Value,
};

const FINAL_MUSIC: u64 = 0x0240_0000_0000_0d18;

pub(super) struct FinalMusic {
    stack: u16,
    publisher: u16,
    remaining: Variable,
    rounded: Variable,
}

pub(crate) struct FinalMusicView {
    pub(crate) stack: ObjectiveStack,
    pub(crate) rounded: (u32, Value),
    pub(crate) publisher: Option<u16>,
}

impl FinalMusic {
    pub(super) fn bind(graph: &Graph, nodes: &mut BTreeSet<u16>) -> io::Result<Option<Self>> {
        let mut publishers = graph.nodes.iter().filter(|node| {
            node.runs_on_server()
                && node.is_networked()
                && node.class == crate::schema::classes::PRESENTER_BINDING_STATE
                && node.literal_game_message_id() == Some(FINAL_MUSIC)
        });
        let Some(publisher) = publishers.next() else {
            return Ok(None);
        };
        let invalid = || io::Error::other("missing unique authored final clock music branch");
        if publishers.next().is_some() {
            return Err(invalid());
        }

        let entity_var = |node: &Node, field: &str| {
            script_expr::dynamic(node.field(field)?)
                .ok()
                .flatten()
                .filter(|variable| variable.scope == Scope::Entity)
        };
        let mut branches = graph.nodes.iter().filter_map(|stack| {
            if !stack.runs_on_server()
                || !stack.is_networked()
                || stack.class != "STUStatescriptStateStack"
            {
                return None;
            }
            let countdown = linked(graph, stack, "m_subgraphPlug", "m_beginPlug")?;
            let window = linked(graph, countdown, "m_subgraphPlug", "m_beginPlug")?;
            if countdown.class != crate::schema::classes::SOUND_EFFECT_CALLOUT
                || window.class != "STUStatescriptStateBooleanSwitch"
                || linked(graph, window, "m_trueSubgraphPlug", "m_beginPlug")?.pos != publisher.pos
            {
                return None;
            }
            let rounded = entity_var(stack, "m_out_Var")?;
            if entity_var(countdown, crate::schema::fields::ASSEMBLY_EFFECT_ASSET) != Some(rounded)
                || entity_var(window, "m_condition.m_expression.m_dynamicVars[0]") != Some(rounded)
            {
                return None;
            }
            let remaining = entity_var(stack, "m_value.m_expression.m_dynamicVars[0]")?;
            Some((stack, countdown, window, remaining, rounded))
        });
        let (stack, countdown, window, remaining, rounded) = branches
            .next()
            .filter(|_| branches.next().is_none())
            .ok_or_else(invalid)?;
        nodes.extend([stack.pos, countdown.pos, window.pos, publisher.pos]);
        Ok(Some(Self {
            stack: state_number(stack)?,
            publisher: state_number(publisher)?,
            remaining,
            rounded,
        }))
    }

    pub(super) fn sample(
        &self,
        mode: &mut Component,
        remaining: Option<f64>,
        world: &mut RoomScriptWorld<'_>,
    ) -> io::Result<()> {
        if let Some(seconds) = remaining {
            mode.set_entity_variable(self.remaining.id, Value::Float(seconds), world)
                .map_err(io::Error::other)?;
        }
        // The room still owns the enclosing battle phase. The graph owns
        // its rounding, music window, and publication lifecycle.
        mode.set_host_state_active(MODE_ROOT_INSTANCE, self.stack, remaining.is_some(), world)
            .map_err(io::Error::other)
    }

    pub(super) fn view(
        &self,
        mode: &Component,
        root: &Instance,
    ) -> io::Result<Option<FinalMusicView>> {
        if !root
            .states
            .get(&self.stack)
            .is_some_and(|state| state.active)
        {
            return Ok(None);
        }
        let rounded = mode
            .resolved_variable(MODE_ROOT_INSTANCE, self.rounded)
            .filter(|value| matches!(value, Value::Float(_) | Value::Integer(_)))
            .ok_or_else(|| io::Error::other("missing authored rounded battle clock"))?;
        Ok(Some(FinalMusicView {
            stack: active_stack(root, self.stack)?,
            rounded: (self.rounded.id, rounded),
            publisher: root
                .states
                .get(&self.publisher)
                .filter(|state| state.active)
                .map(|_| self.publisher),
        }))
    }
}
