//! Layer 2 Native Overwatch 1 Workshop Engine (`orpheus-workshop`).
//!
//! Parses authentic OW1 Workshop rule text (`settings`, `variables`, `rule`)
//! and executes them deterministically on 16ms integer command ticks strictly
//! after Layer 1 ECS/StateScript and strictly before Layer 3 Lua Super-Mods.

#![forbid(unsafe_code)]

mod array_vars;
pub mod ast;
mod bot_control;
mod control_flow;
mod hud;
mod marks;
mod math;
mod missing_values;
mod names;
pub mod parser;
mod parser_actions;
mod rebind;
mod validate;
mod values;
pub mod vm;
mod world;

#[cfg(test)]
mod actions_tests;
#[cfg(test)]
mod bot_control_tests;
#[cfg(test)]
mod control_flow_tests;
#[cfg(test)]
mod hud_tests;
#[cfg(test)]
mod marks_tests;
#[cfg(test)]
mod missing_tests;
#[cfg(test)]
mod names_tests;
#[cfg(test)]
mod subroutine_tests;
#[cfg(test)]
mod task_regression_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod unknown_tests;
#[cfg(test)]
mod values_tests;

pub use ast::{
    WorkshopAction, WorkshopBinOp, WorkshopEventKind, WorkshopExpr, WorkshopModifyOp,
    WorkshopProgram, WorkshopRule, WorkshopTeamFilter, WorkshopUnaryOp, WorkshopWaitBehavior,
};
pub use hud::WorkshopHudView;
pub use marks::{WorkshopEyeView, WorkshopMarkView, WorkshopOverlay};
pub use names::{ScriptName, ScriptNameUse, ScriptNames};
pub use parser::{WorkshopParseError, parse_workshop};
pub use vm::{
    WorkshopEffect, WorkshopEvent, WorkshopGround, WorkshopHudText, WorkshopPlayerState,
    WorkshopSight, WorkshopSightBarriers, WorkshopStatus, WorkshopValue, WorkshopVm,
    WorkshopWorldSnapshot, workshop_button_mask,
};
