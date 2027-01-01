//! Keeps a program's memory of a player whose entity id changes, as a bot's does on respawn.

use crate::{
    control_flow::ExecFrame,
    vm::{WorkshopValue, WorkshopVm},
};

fn rebind_value(value: &mut WorkshopValue, old: u32, new: u32) {
    match value {
        WorkshopValue::Entity(entity) if *entity == old => *entity = new,
        WorkshopValue::Array(items) => {
            for item in items {
                rebind_value(item, old, new);
            }
        }
        _ => {}
    }
}

impl WorkshopVm {
    /// `old` is now called `new`: variables, waits, and input overrides follow it.
    pub fn rebind_entity(&mut self, old: u32, new: u32) {
        let swap = |entity: &mut Option<u32>| {
            if *entity == Some(old) {
                *entity = Some(new);
            }
        };
        if let Some(vars) = self.player_vars.remove(&old) {
            self.player_vars.insert(new, vars);
        }
        for value in self
            .player_vars
            .values_mut()
            .chain(std::iter::once(&mut self.global_vars))
            .flat_map(|vars| vars.values_mut())
        {
            rebind_value(value, old, new);
        }
        self.ongoing_latched = std::mem::take(&mut self.ongoing_latched)
            .into_iter()
            .map(|((rule, entity), met)| ((rule, if entity == old { new } else { entity }), met))
            .collect();
        self.player_chases = std::mem::take(&mut self.player_chases)
            .into_iter()
            .map(|((entity, name), chase)| {
                ((if entity == old { new } else { entity }, name), chase)
            })
            .collect();
        for task in &mut self.suspended {
            swap(&mut task.event_player);
            swap(&mut task.attacker);
            swap(&mut task.victim);
            swap(&mut task.healer);
            let cursors = std::iter::once(&mut task.at).chain(&mut task.callers);
            for frame in cursors.flat_map(|cursor| &mut cursor.frames) {
                if let ExecFrame::For { target, .. } = frame {
                    swap(target);
                }
            }
        }
        for hud in self.hud_sources.values_mut() {
            swap(&mut hud.event_player);
            swap(&mut hud.attacker);
            swap(&mut hud.victim);
            swap(&mut hud.healer);
        }
        for mark in self.mark_sources.values_mut() {
            swap(&mut mark.event_player);
        }
        if let Some(facing) = self.active_facings.remove(&old) {
            self.active_facings.insert(new, facing);
        }
        if let Some(throttle) = self.active_throttles.remove(&old) {
            self.active_throttles.insert(new, throttle);
        }
        for facing in self.active_facings.values_mut() {
            swap(&mut facing.event_player);
        }
        for throttle in self.active_throttles.values_mut() {
            swap(&mut throttle.event_player);
        }
    }
}
