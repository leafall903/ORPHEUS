use super::{Component, InitFault, RailArrival, Site, World, machine::StateKey, vm::Vm};

impl Component {
    #[doc(hidden)]
    pub fn debug_end_state(
        &mut self,
        instance: u16,
        raw: u16,
        world: &mut impl World,
    ) -> Result<(), InitFault> {
        self.end_state(instance, raw, world)
    }

    /// Activate or withdraw a state whose enclosing scope is paced by the room.
    pub fn set_host_state_active(
        &mut self,
        instance: u16,
        raw: u16,
        active: bool,
        world: &mut impl World,
    ) -> Result<(), InitFault> {
        self.run(world, |vm| {
            let key = StateKey { instance, raw };
            match (
                active,
                vm.state(key)
                    .is_some_and(|state| state.active && !state.ending),
            ) {
                (true, false) => vm.begin(key, 0),
                (false, true) => vm.end(key, false, 0),
                _ => Ok(()),
            }
        })
    }

    /// Run an authored action whose enclosing lifecycle is paced by the room.
    pub fn run_host_action(
        &mut self,
        instance: u16,
        position: u16,
        world: &mut impl World,
    ) -> Result<bool, InitFault> {
        let mut ran = false;
        self.run(world, |vm| {
            let Some(node) = vm
                .machine
                .snapshot
                .instances
                .get(&instance)
                .and_then(|_| vm.graph(instance).node(position))
                .filter(|node| node.is_action())
            else {
                return Ok(());
            };
            ran = vm.run_node(instance, node, None, 0)?;
            Ok(())
        })?;
        Ok(ran)
    }

    /// Deliver an arrival to the authored state that issued the rail command.
    /// Returns false when the command site is inactive or the sample is invalid.
    pub fn report_rail_arrival(
        &mut self,
        command: Site,
        arrival: RailArrival,
        world: &mut impl World,
    ) -> Result<bool, InitFault> {
        let mut accepted = false;
        self.run(world, |vm| {
            accepted = vm.rail_arrival(command, arrival)?;
            Ok(())
        })?;
        Ok(accepted)
    }

    pub(super) fn run(
        &mut self,
        world: &mut dyn World,
        operation: impl FnOnce(&mut Vm<'_, '_, '_>) -> Result<(), InitFault>,
    ) -> Result<(), InitFault> {
        if self.halted {
            return Err(InitFault::Halted);
        }
        self.run_with_budget(world, operation)
    }

    pub(super) fn run_with_budget(
        &mut self,
        world: &mut dyn World,
        operation: impl FnOnce(&mut Vm<'_, '_, '_>) -> Result<(), InitFault>,
    ) -> Result<(), InitFault> {
        self.machine.work_left = self.machine.max_work;
        let result = operation(&mut Vm::new(&self.graphs, world, &mut self.machine));
        self.halted |= result.is_err();
        if !self.halted {
            self.machine.capture_outputs();
        }
        result
    }
}
