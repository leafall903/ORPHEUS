use std::collections::BTreeMap;

use bevy_ecs::prelude::Resource;

use super::super::RoomSimulation;

pub(crate) const NAMEPLATE_DURATION_TICKS: u32 = 313;

#[derive(Resource, Default)]
pub(crate) struct BotNameplateTimersResource(BTreeMap<(u32, u32), u32>);

impl RoomSimulation {
    pub(in crate::game_combat) fn record_bot_damage_nameplate(
        &mut self,
        attacker_owner: u32,
        bot_wire: u32,
        tick: u32,
    ) {
        let expires = tick.saturating_add(NAMEPLATE_DURATION_TICKS);
        let mut res = self
            .world
            .get_resource_or_insert_with(BotNameplateTimersResource::default);
        res.0.insert((attacker_owner, bot_wire), expires);
    }

    pub fn is_bot_nameplate_visible(&self, viewer_owner: u32, bot_wire: u32, tick: u32) -> bool {
        self.world
            .get_resource::<BotNameplateTimersResource>()
            .and_then(|res| res.0.get(&(viewer_owner, bot_wire)).copied())
            .is_some_and(|expires| expires > tick)
    }
}
