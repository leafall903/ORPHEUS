use std::sync::Arc;

use crate::script_expr::{Scope, Variable};
use crate::script_wire::{self, Value};

use super::{FrozenVolley, ProjectedSnapshot, ProjectedState, View};

#[derive(Clone, Debug)]
pub(super) struct OwnerVolley {
    pub(super) state: ProjectedState,
    pub(super) extra_states: Vec<OwnerVolleyState>,
    pub(super) presentation: Vec<(Variable, Option<Value>, Option<Vec<script_wire::Binding>>)>,
}

impl OwnerVolley {
    pub(super) fn new(
        state: ProjectedState,
        extra_states: Vec<OwnerVolleyState>,
        mut presentation: Vec<(Variable, Option<Value>, Option<Vec<script_wire::Binding>>)>,
    ) -> Self {
        if let Some((ammo_var, ammo0)) = state.volley.and_then(|volley| volley.ammo) {
            if let Some((_, value, _)) = presentation
                .iter_mut()
                .find(|(variable, _, _)| *variable == ammo_var)
            {
                *value = Some(Value::Integer(ammo0));
            }
        }
        Self {
            state,
            extra_states,
            presentation,
        }
    }

    pub(super) fn is_ammo(&self, variable: Variable) -> bool {
        self.state
            .volley
            .and_then(|volley| volley.ammo)
            .is_some_and(|(ammo, _)| ammo == variable)
    }
}

#[derive(Clone, Debug)]
pub(super) struct OwnerVolleyState {
    pub(super) instance: u16,
    pub(super) raw: u16,
    pub(super) graph: u32,
    pub(super) parent: Option<(u16, u16)>,
    pub(super) state: ProjectedState,
}

impl ProjectedSnapshot {
    /// Preserve the H1 memento sampled for the same shot. Observer stacks have
    /// empty H0 payloads and unbound values, so they cannot stand in for H1.
    pub(crate) fn capture_owner_volley(&self, volley: &mut FrozenVolley) -> bool {
        if self.view != View::Owner || self.entity != volley.event.entity {
            return false;
        }
        let Some(instance) = self
            .instances
            .get(&volley.event.instance)
            .filter(|instance| {
                instance.graph == volley.event.graph && instance.parent == volley.parent
            })
        else {
            return false;
        };
        let Some(state) = instance
            .states
            .get(&volley.event.raw_state)
            .filter(|state| {
                state.volley.map(|v| v.identity) == volley.state.volley.map(|v| v.identity)
                    && state.payload.get("volleys") == volley.state.payload.get("volleys")
            })
        else {
            return false;
        };
        let mut extra_states = Vec::new();
        for (raw, _) in &volley.extra_states {
            let Some(extra) = instance.states.get(raw).filter(|state| state.active) else {
                return false;
            };
            extra_states.push(OwnerVolleyState {
                instance: volley.event.instance,
                raw: *raw,
                graph: instance.graph,
                parent: instance.parent,
                state: extra.clone(),
            });
        }
        let presentation = volley
            .presentation
            .iter()
            .map(|(variable, _)| {
                let values = match variable.scope {
                    Scope::Entity => &self.variables,
                    Scope::Instance => &instance.variables,
                };
                (
                    *variable,
                    values.values.get(&variable.id).cloned(),
                    values.bindings.get(&variable.id).cloned(),
                )
            })
            .collect();
        volley.owner = Some(OwnerVolley::new(state.clone(), extra_states, presentation));
        true
    }

    pub(super) fn retain_owner_volley(&mut self, volley: &FrozenVolley) -> bool {
        let Some(owner) = &volley.owner else {
            return false;
        };
        let Some(_instance) = self
            .instances
            .get(&volley.event.instance)
            .filter(|instance| {
                instance.graph == volley.event.graph && instance.parent == volley.parent
            })
        else {
            return false;
        };
        if !owner.extra_states.iter().all(|state| {
            self.instances.get(&state.instance).is_some_and(|instance| {
                instance.graph == state.graph && instance.parent == state.parent
            })
        }) {
            return false;
        }
        {
            let Some(inst_arc) = self.instances.get_mut(&volley.event.instance) else {
                return false;
            };
            let instance = Arc::make_mut(inst_arc);
            instance.revision = 0;
            instance
                .states
                .insert(volley.event.raw_state, owner.state.clone());
        }
        for state in &owner.extra_states {
            let Some(prov_arc) = self.instances.get_mut(&state.instance) else {
                return false;
            };
            let provider = Arc::make_mut(prov_arc);
            provider.revision = 0;
            provider.states.insert(state.raw, state.state.clone());
        }
        for (variable, value, bindings) in &owner.presentation {
            let variables = match variable.scope {
                Scope::Entity => &mut self.variables,
                Scope::Instance => {
                    let Some(inst_arc) = self.instances.get_mut(&volley.event.instance) else {
                        return false;
                    };
                    let instance = Arc::make_mut(inst_arc);
                    instance.variables_revision = 0;
                    &mut instance.variables
                }
            };
            if owner.is_ammo(*variable) {
                if let Some(bindings) = bindings {
                    variables.bindings.insert(variable.id, bindings.clone());
                } else {
                    variables.bindings.remove(&variable.id);
                }
                continue;
            }
            if let Some(value) = value {
                variables.values.insert(variable.id, value.clone());
            } else {
                variables.values.shift_remove(&variable.id);
            }
            if let Some(bindings) = bindings {
                variables.bindings.insert(variable.id, bindings.clone());
            } else {
                variables.bindings.remove(&variable.id);
            }
        }
        true
    }

    pub(super) fn has_owner_volley(&self, volley: &FrozenVolley) -> bool {
        let Some(owner) = &volley.owner else {
            return false;
        };
        self.instances
            .get(&volley.event.instance)
            .is_some_and(|instance| {
                instance.graph == volley.event.graph
                    && instance.parent == volley.parent
                    && instance.states.get(&volley.event.raw_state) == Some(&owner.state)
                    && owner.extra_states.iter().all(|state| {
                        self.instances.get(&state.instance).is_some_and(|provider| {
                            provider.graph == state.graph
                                && provider.parent == state.parent
                                && provider.states.get(&state.raw) == Some(&state.state)
                        })
                    })
                    && owner
                        .presentation
                        .iter()
                        .all(|(variable, value, bindings)| {
                            let values = match variable.scope {
                                Scope::Entity => &self.variables,
                                Scope::Instance => &instance.variables,
                            };
                            (owner.is_ammo(*variable)
                                || values.values.get(&variable.id) == value.as_ref())
                                && values.bindings.get(&variable.id) == bindings.as_ref()
                        })
            })
    }
}
