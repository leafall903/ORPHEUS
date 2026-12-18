use std::io;

use super::*;
use crate::match_scene::hidden_bot_controller_create;

impl WorldDelivery {
    pub fn present_bot_controllers(&mut self, scene: &PreparedScene) -> io::Result<()> {
        if !self.world_started() {
            return Ok(());
        }
        for bot in scene.simulation().seated_bots() {
            let Some(&state) = self.bot_controllers.get(&bot.controller) else {
                self.bot_controllers
                    .insert(bot.controller, BotControllerState::default());
                let update = if bot.hidden {
                    hidden_bot_controller_create(
                        bot.controller,
                        bot.team,
                        u64::from(bot.controller),
                        &bot.name,
                        bot.hero,
                    )?
                } else {
                    bot_controller_create(bot.controller, bot.slot, bot.team)?
                };
                self.push(Record {
                    update,
                    delivery: Delivery::BotControllerCreate,
                });
                continue;
            };
            if state.created
                && self.created.contains(&bot.body)
                && self.tracks_current_bot(bot.body)
                && state.possessed != Some(bot.body)
            {
                if let Some(entry) = self.bot_controllers.get_mut(&bot.controller) {
                    entry.possessed = Some(bot.body);
                }
                self.push(Record {
                    update: bot_controller_possession(bot.controller, bot.body, bot.hero),
                    delivery: Delivery::BotPossession { body: bot.body },
                });
            }
        }
        Ok(())
    }
}
