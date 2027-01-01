use crate::script_init::{WorldEntities as _, WorldSpawnsAi as _};
use serde_json::json;

use super::*;
use crate::{
    game_bots::BotCatalog, game_combat::RoomSimulation, script_runtime::FRAME_MS,
    script_snapshot_wire::View,
};

mod prepared_firing_and_movement;
mod recipient_scripts;
mod variables_and_cues;
