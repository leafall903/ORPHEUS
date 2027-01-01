use super::*;
use crate::game_clock::SEND_EVERY;
use crate::game_content::PRACTICE_RANGE_MAP;
use crate::world::movement_record;
use sha2::{Digest, Sha256};

const TRAINING: u64 = 0x02e0_0000_0000_016b;
const TRAINING_BODY: u64 = 0x0400_0000_0000_1403;
const FAR_RUNNER: u64 = 0x02e0_0000_0000_016e;

pub(super) fn walker(target: [f64; 3]) -> Bot {
    Bot::new(
        BOT_ENTITY,
        Arc::new(BotSpawn {
            hero: TRAINING,
            name: "Training Bot".into(),
            body: TRAINING_BODY,
            team: 1,
            health: 200.0,
            position: [0.0; 3],
            yaw: 0,
            placement_graphs: Vec::new(),
            route: vec![[0.0; 3], target],
            initial_index: 0,
            hero_body: false,
        }),
        BotWalk::from_mover(4.5, 1.0, 15.0),
    )
}

mod combat_impulses;
mod patrol_and_routes;
