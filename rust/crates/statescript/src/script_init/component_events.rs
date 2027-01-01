use std::sync::Arc;

use super::{
    Component, HealthTargetFacts, HostHealthContext, InitFault, presentation_target_available,
};
use crate::script_expr;
use crate::script_wire::{Value, Variables};

impl Component {
    /// Queue an authored elimination event (`0x0240...0093`) to complete
    /// gameplay listeners whose required message parameters are satisfied.
    pub fn queue_authored_elimination_event(
        &mut self,
        target: Arc<HealthTargetFacts>,
        final_blow: bool,
    ) -> Result<usize, InitFault> {
        if self.halted {
            return Err(InitFault::Halted);
        }
        if target.target == self.machine.snapshot.entity
            || !script_expr::valid_entity(target.target)
            || !presentation_target_available(&target)
        {
            return Ok(0);
        }
        self.machine.queue_confirmed_elimination_entries(
            &self.graphs,
            Variables::from([
                (0x15, Value::Entity(target.target)),
                (0x91, Value::Bool(final_blow)),
            ]),
            HostHealthContext {
                target_facts: Some(target),
                ..HostHealthContext::default()
            },
        )
    }
}
