//! Junkenstein encounter, gate, boss damage, and hero replay regressions.

use super::*;
use crate::script_init::WorldEntities as _;

mod cassidy_abilities;
mod gate_and_clock;
mod mode_and_victory;
pub(super) use gate_and_clock::verify_normal_cassidy_damage_and_charge;
