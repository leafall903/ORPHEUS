//! Ray-receiver geometry: single source lives in
//! `game_combat::deployables::receivers` (the originally tracked path);
//! this module re-exports it for the hitscan pipeline.

pub(crate) use crate::game_combat::deployables::receivers::*;
