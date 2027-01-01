//! Owner-only presentation capture for `STUStatescriptStateWeaponVolley` rounds.

use crate::{
    script_expr::{self, Scope, Variable},
    script_wire::Value,
};

use super::Vm;
use crate::script_init::{
    HUD_HEALTH, HUD_MAX_HEALTH, OWNER_HEALTH, SUBGRAPH_STATES,
    machine::{LinkValue, StateKey},
    shapes::{array_field, field, raw_indices, source_key},
    types::{ShotOwnerPresentation, StackBinding},
};

impl<'graph, 'world, 'machine> Vm<'graph, 'world, 'machine> {
    pub(super) fn volley_owner_presentation(&self, key: StateKey) -> Option<ShotOwnerPresentation> {
        let instance = self.machine.snapshot.instances.get(&key.instance)?;
        if instance.is_server_only() {
            return None;
        }
        let graph = self.graph(key.instance);
        let volley_node = graph.state(usize::from(key.raw))?;
        let main = instance.states.get(&key.raw)?.clone();
        let mut states = vec![(key.instance, key.raw, main)];
        let children = volley_node
            .field("m_subgraphPlug")
            .map(|plug| array_field(plug, SUBGRAPH_STATES))
            .unwrap_or_default();
        let mut variables: Vec<(Variable, Value, Vec<StackBinding>)> = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        let mut push = |variable: Variable| {
            let scope = u8::from(variable.scope == Scope::Entity);
            if !graph
                .sync_vars
                .iter()
                .any(|sync| sync.0 == Some(variable.id) && sync.1 == scope)
                || (variable.scope == Scope::Entity
                    && matches!(variable.id, OWNER_HEALTH | HUD_HEALTH | HUD_MAX_HEALTH))
                || graph.server_only_variables().any(|id| id == variable.id)
                || !seen.insert((scope, variable.id))
            {
                return;
            }
            let source = source_key(key.instance, variable);
            let bindings: Vec<StackBinding> = self
                .machine
                .links
                .get(&source)
                .into_iter()
                .flatten()
                .filter(|entry| entry.stack)
                .map(|entry| StackBinding {
                    instance: entry.state.instance,
                    raw_state: entry.state.raw,
                    priority: entry.priority,
                    slot: u8::from(matches!(entry.output, LinkValue::AbilityStack)),
                })
                .collect();
            variables.push((variable, self.machine.value(source, None), bindings));
        };
        for (&raw, state) in &instance.states {
            if !state.active || !raw_indices(children).any(|child| child == raw) {
                continue;
            }
            let Some(node) = graph
                .state(usize::from(raw))
                .filter(|node| node.is_networked())
            else {
                continue;
            };
            let output = match node.class.as_str() {
                "STUStatescriptStateStack" => "m_out_Var",
                "STUStatescriptStateDataFlowMapping" => "m_answer",
                _ => continue,
            };
            states.push((key.instance, raw, state.clone()));
            if let Ok(Some(variable)) = script_expr::lvalue(field(&node.fields, output)) {
                push(variable);
            }
        }
        for name in [
            crate::schema::fields::EFFECT_FIELD_24E351A4,
            crate::schema::fields::EFFECT_FIELD_17770E7E,
            crate::schema::fields::EFFECT_FIELD_3FFC9EB9,
        ] {
            if let Ok(Some(variable)) = script_expr::lvalue(field(&volley_node.fields, name)) {
                push(variable);
            }
        }
        if let Some(inputs) = volley_node.frame_action_variables() {
            for variable in inputs {
                push(variable);
            }
        }
        // A required value can be bound by another active provider. Retain
        // only those referenced networked states, rather than its whole body.
        for (_, _, bindings) in &variables {
            for binding in bindings {
                if states
                    .iter()
                    .any(|(id, raw, _)| *id == binding.instance && *raw == binding.raw_state)
                {
                    continue;
                }
                let Some(provider) = self
                    .machine
                    .snapshot
                    .instances
                    .get(&binding.instance)
                    .filter(|instance| !instance.is_server_only())
                else {
                    continue;
                };
                let Some(state) = provider
                    .states
                    .get(&binding.raw_state)
                    .filter(|state| state.active)
                else {
                    continue;
                };
                if self
                    .graph(binding.instance)
                    .state(usize::from(binding.raw_state))
                    .is_some_and(|node| node.is_networked())
                {
                    states.push((binding.instance, binding.raw_state, state.clone()));
                }
            }
        }
        Some(ShotOwnerPresentation {
            now_ms: self.machine.now_ms,
            states,
            variables,
        })
    }
}
