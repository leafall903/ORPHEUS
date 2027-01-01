//! Opening the hero picker for a Workshop script.

use super::*;

impl WorldDelivery {
    pub(super) fn step_scripted_select(
        &mut self,
        scene: &PreparedScene,
        tick: u32,
    ) -> io::Result<()> {
        if self.scripted_select == ScriptedSelect::Idle
            || self.controller.latest_data() == 0
            || self.controller.data_in_flight()
        {
            return Ok(());
        }
        let hero = self.body.map(|body| body.hero);
        if self.scripted_select == ScriptedSelect::RaisePicked {
            let before = (self.assembly_choice, self.assembly_confirmed);
            (self.assembly_choice, self.assembly_confirmed) = (hero, true);
            self.refresh_selection = true;
            let sent = self.queue_controller(scene, tick, false, hero);
            self.refresh_selection = false;
            (self.assembly_choice, self.assembly_confirmed) = before;
            self.scripted_select = ScriptedSelect::Open;
            return sent;
        }
        self.scripted_select = ScriptedSelect::Idle;
        self.queue_controller(scene, tick, true, hero)
    }
}
