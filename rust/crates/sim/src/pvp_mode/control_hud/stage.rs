use std::{collections::BTreeSet, io};

use serde_json::Value as Config;

use super::{MODE_ROOT_INSTANCE, STAGE, active_stack, ownership::LOCKED, synced_stack_binding};
use crate::{
    pvp_mode::objective_registration::ObjectiveStack,
    room_script_world::RoomScriptWorld,
    script_expr::{Scope, Variable, dynamic},
    script_graph::{Graph, asset_guid},
    script_init::{Component, Instance},
    script_wire::Value,
};

pub(in crate::pvp_mode) const STAGE_NAME: Variable = Variable {
    scope: Scope::Entity,
    id: 0x1ddb,
};
pub(in crate::pvp_mode) const STAGE_NAMES: Variable = Variable {
    scope: Scope::Instance,
    id: 0x1de5,
};
pub(in crate::pvp_mode) const HUD_STAGE_LABEL: u32 = 0x06d9;
pub(in crate::pvp_mode) const HUD_STAGE_LOCK: u32 = 0x2a56;

const ROUND_CONTEXT: Variable = Variable {
    scope: Scope::Entity,
    id: 0x59dc,
};
const POINT_LOCK: Variable = Variable {
    scope: Scope::Entity,
    id: LOCKED,
};

pub(super) struct StageHud {
    name_stack: u16,
    context_state: u16,
    label: Config,
    lock: Config,
}

pub(in crate::pvp_mode) struct StageHudView {
    pub(in crate::pvp_mode) name_stack: ObjectiveStack,
    pub(in crate::pvp_mode) names: Value,
    pub(in crate::pvp_mode) name: Value,
    pub(in crate::pvp_mode) label: Value,
    pub(in crate::pvp_mode) lock: Value,
    pub(in crate::pvp_mode) point_locked: Value,
}

impl StageHud {
    pub(super) fn bind(graph: &Graph, nodes: &mut BTreeSet<u16>) -> io::Result<Self> {
        let (publisher, name_stack) =
            synced_stack_binding(graph, STAGE_NAME, &[STAGE_NAMES.id, STAGE])?;
        let missing =
            || io::Error::other("missing or ambiguous authored Control stage HUD binding");
        let mut contexts = graph.nodes.iter().filter(|node| {
            node.client_only
                && node.class == "STUStatescriptStateStack"
                && node
                    .field("m_out_Var")
                    .and_then(|value| dynamic(value).ok().flatten())
                    == Some(ROUND_CONTEXT)
        });
        let context = contexts
            .next()
            .filter(|_| contexts.next().is_none())
            .ok_or_else(missing)?;
        let rows = crate::schema::node_field_chain(
            context,
            &["m_value", crate::schema::fields::CONTROL_STAGE_VALUE],
        )
        .and_then(Config::as_array)
        .ok_or_else(missing)?;
        let member = |id| {
            let identifier = 0x0d80_0000_0000_0000 | u64::from(id);
            let mut matching = rows
                .iter()
                .filter(|row| row.get("m_identifier").and_then(asset_guid) == Some(identifier));
            matching
                .next()
                .filter(|_| matching.next().is_none())?
                .get("m_value")
        };
        let label = member(HUD_STAGE_LABEL)
            .filter(|value| value["$"] == crate::schema::classes::CONTROL_STAGE_SELECTOR)
            .and_then(|value| value.get("m_displayText"))
            .ok_or_else(missing)?;
        nodes.insert(publisher.pos);
        Ok(Self {
            name_stack,
            context_state: context.state.ok_or_else(missing)?,
            label: label.clone(),
            lock: member(HUD_STAGE_LOCK).ok_or_else(missing)?.clone(),
        })
    }

    pub(super) fn start(
        &self,
        mode: &mut Component,
        host: &mut RoomScriptWorld<'_>,
    ) -> io::Result<()> {
        mode.set_host_state_active(MODE_ROOT_INSTANCE, self.name_stack, true, host)
            .map_err(io::Error::other)
    }

    pub(super) fn view(
        &self,
        mode: &Component,
        root: &Instance,
        host: &mut RoomScriptWorld<'_>,
    ) -> io::Result<StageHudView> {
        let read = |variable| mode.resolved_variable(MODE_ROOT_INSTANCE, variable);
        let mut evaluate = |config| {
            // The client owns the Stack and presenter. Sample the authored member
            // expressions against the mode instance that supplies their inputs.
            mode.evaluate_state_config(MODE_ROOT_INSTANCE, self.context_state, config, host)
                .map_err(io::Error::other)
        };
        match (
            read(STAGE_NAME),
            read(STAGE_NAMES),
            read(POINT_LOCK),
            evaluate(&self.label)?,
            evaluate(&self.lock)?,
        ) {
            (
                Some(name @ Value::Asset(_)),
                Some(names @ Value::Array(_)),
                Some(point_locked @ Value::Bool(_)),
                label @ Value::Asset(_),
                lock @ Value::Bool(_),
            ) => Ok(StageHudView {
                name_stack: active_stack(root, self.name_stack)?,
                names,
                name,
                label,
                lock,
                point_locked,
            }),
            _ => Err(io::Error::other("invalid authored Control stage HUD value")),
        }
    }
}
