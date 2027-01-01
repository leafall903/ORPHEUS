//! Workshop-facing StateScript helpers (per-button ability cooldown mutation).

use crate::{script_runtime::held_button_mask, script_wire::Value};

use super::{
    Component, InitFault, World,
    machine::{StateKey, VarKey},
};

/// Shared variable that counts down the seconds until an ability's next charge.
/// Every ability with charges chases it to zero and adds a charge when it gets there.
const CHARGE_REFILL_VAR: u32 = 0x3d;

impl Component {
    /// Set remaining cooldown (in seconds) on active ability states bound to `button_mask`.
    ///
    /// An ability with charges has no cooldown of its own, so this sets the time left until its
    /// next charge instead. It does nothing while all charges are full.
    pub fn set_ability_cooldown(
        &mut self,
        button_mask: u32,
        seconds: f64,
        world: &mut impl World,
    ) -> Result<usize, InitFault> {
        if button_mask == 0 || !seconds.is_finite() {
            return Ok(0);
        }
        let clamped = seconds.clamp(0.0, 600.0);
        let mut updated = 0usize;
        self.run(world, |vm| {
            let graphs = vm.graphs;
            let abilities: Vec<_> = vm
                .machine
                .snapshot
                .instances
                .iter()
                .flat_map(|(&instance, inst)| {
                    let graph = graphs.graph(inst.graph);
                    inst.states.iter().filter_map(move |(&raw, state)| {
                        if !state.active {
                            return None;
                        }
                        let node = graph?.state(usize::from(raw))?;
                        (state.ability_cooldown.is_some()
                            || node.class == "STUStatescriptStateAbility")
                            .then_some((StateKey { instance, raw }, node))
                    })
                })
                .collect();
            let mut keys = Vec::new();
            for (key, node) in abilities {
                let bound = vm.ability_buttons(key, node).is_some_and(|buttons| {
                    buttons
                        .into_iter()
                        .any(|button| held_button_mask(button) == Some(button_mask))
                });
                if bound {
                    keys.push(key);
                }
            }
            let now_ms = vm.machine.now_ms;
            for key in keys {
                if vm
                    .state(key)
                    .is_some_and(|state| state.ability_cooldown.is_none())
                {
                    // The refill timer runs in the same script as the ability it belongs to.
                    let Some(instance) = vm.machine.snapshot.instances.get_mut(&key.instance)
                    else {
                        continue;
                    };
                    for state in instance.states.values_mut().filter(|state| state.active) {
                        let refills = matches!(
                            state.linked_variable,
                            Some(
                                VarKey::Entity(CHARGE_REFILL_VAR)
                                    | VarKey::Instance(_, CHARGE_REFILL_VAR)
                            )
                        );
                        if let Some(chase) = state
                            .chase
                            .as_mut()
                            .filter(|chase| refills && !chase.reached)
                        {
                            // The next tick publishes the value, or adds the charge at zero.
                            chase.current = Value::Float(clamped);
                            chase.last_ms = now_ms;
                            updated += 1;
                            vm.machine.snapshot_dirty = true;
                        }
                    }
                    continue;
                }
                updated += 1;
                if vm.cooldown_remaining(key) == clamped {
                    continue;
                }
                if let Some(target) = vm.state(key).and_then(|state| state.linked_variable) {
                    vm.write(target, Value::Float(clamped))?;
                } else if let Some(cd) = vm
                    .state_mut(key)
                    .and_then(|state| state.ability_cooldown.as_mut())
                {
                    cd.current = clamped;
                    cd.last_ms = now_ms;
                    vm.machine.snapshot_dirty = true;
                }
            }
            vm.run()
        })?;
        Ok(updated)
    }
}
