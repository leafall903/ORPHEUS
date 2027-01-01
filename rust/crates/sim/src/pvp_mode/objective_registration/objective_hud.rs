use std::{collections::BTreeSet, io};

use super::{
    ACTIVE_CART, CURRENT_OBJECTIVE, MODE_ROOT_INSTANCE, ObjectiveStack, active_stack,
    objective_goal::ObjectiveGoal, objective_stack, state_number,
};
use crate::pvp_mode::cart_progress::CART_REFERENCE;
use crate::{
    room_script_world::RoomScriptWorld,
    script_expr::{self, Scope, Variable},
    script_graph::{Graph, asset_guid},
    script_init::Component,
    script_wire::{Value, Variables},
};

pub(crate) const HUD_PROGRESS: u32 = 0x349c;
pub(super) const HUD_PROGRESS_IDENTIFIER: u64 = 0x0d80_0000_0000_349c;
pub(super) const POINT_PROGRESS: u32 = 0x268a;
pub(super) const POINT_REFERENCE: Variable = Variable {
    scope: Scope::Instance,
    id: 0x26ad,
};

pub(super) struct ObjectiveHud {
    stack: u16,
    goal: Option<ObjectiveGoal>,
}

pub(crate) struct ObjectiveHudView {
    pub(crate) progress: Value,
    pub(crate) stack: ObjectiveStack,
    pub(crate) goal: Option<Value>,
}

impl ObjectiveHud {
    pub(super) fn bind(
        graph: &Graph,
        nodes: &mut BTreeSet<u16>,
        initial: &mut Variables,
    ) -> io::Result<Self> {
        let binding = graph.entries.iter().flatten().find_map(|&pos| {
            let entry = graph.node(pos)?;
            if entry.class != "STUStatescriptEntry" || !entry.runs_on_server() {
                return None;
            }
            let children = || {
                entry
                    .links("m_outPlug")
                    .filter(|&(_, input)| input == "m_beginPlug")
                    .filter_map(|(pos, _)| graph.node(pos?))
            };
            let publisher = children().find(|node| {
                node.runs_on_server()
                    && node.class == crate::schema::classes::OBJECTIVE_GOAL_BINDING
                    && node.field("m_values[0].m_identifier").and_then(asset_guid)
                        == Some(HUD_PROGRESS_IDENTIFIER)
            })?;
            let output = script_expr::dynamic(publisher.field("m_values[0].m_value")?)
                .ok()
                .flatten()
                .filter(|output| output.scope == Scope::Entity)?;
            let stack = objective_stack(graph, output).ok()?;
            children()
                .any(|node| node.pos == stack.pos)
                .then_some((entry, stack, publisher))
        });
        let (entry, stack, publisher) =
            binding.ok_or_else(|| io::Error::other("missing authored objective HUD progress"))?;
        nodes.extend([entry.pos, stack.pos, publisher.pos]);
        Ok(Self {
            stack: state_number(stack)?,
            goal: ObjectiveGoal::bind(graph, entry, nodes, initial)?,
        })
    }

    pub(super) fn sync(
        &self,
        mode: &mut Component,
        select_goal: bool,
        world: &mut RoomScriptWorld<'_>,
    ) -> io::Result<ObjectiveHudView> {
        let cart = mode
            .resolved_variable(MODE_ROOT_INSTANCE, ACTIVE_CART)
            .filter(|value| matches!(value, Value::Entity(_)))
            .unwrap_or(Value::Null);
        let point = if cart == Value::Null {
            mode.resolved_variable(MODE_ROOT_INSTANCE, CURRENT_OBJECTIVE)
                .filter(|value| matches!(value, Value::Entity(_)))
                .ok_or_else(|| io::Error::other("missing active capture point for HUD"))?
        } else {
            Value::Null
        };
        // The full battle state binds these references. Until it is mounted,
        // supply the references selected by the authored objective stacks.
        for (reference, value) in [(CART_REFERENCE, cart), (POINT_REFERENCE, point)] {
            if mode.resolved_variable(MODE_ROOT_INSTANCE, reference) != Some(value.clone()) {
                mode.set_instance_variable(MODE_ROOT_INSTANCE, reference.id, value, world)
                    .map_err(io::Error::other)?;
            }
        }
        mode.run_now(world).map_err(io::Error::other)?;
        let (registered, progress) = mode
            .code_value(HUD_PROGRESS_IDENTIFIER, Value::Null, world)
            .map_err(io::Error::other)?;
        if !registered || !matches!(progress, Value::Float(value) if value.is_finite()) {
            return Err(io::Error::other("missing numeric objective HUD progress"));
        }
        let goal = match &self.goal {
            Some(goal) => goal.sync(mode, select_goal, world)?,
            None => None,
        };
        let root = mode
            .snapshot()
            .and_then(|snapshot| snapshot.instances.get(&MODE_ROOT_INSTANCE))
            .ok_or_else(|| io::Error::other("missing objective HUD mode instance"))?;
        Ok(ObjectiveHudView {
            progress,
            stack: active_stack(root, self.stack)?,
            goal,
        })
    }
}
