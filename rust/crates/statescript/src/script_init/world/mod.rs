//! World query trait and explicit domain capability sub-traits for StateScript execution.

mod combat;
mod entities;
mod messaging;
mod movement;
mod presentation;
mod spatial;
mod spawns_ai;

pub use super::world_types::*;
pub use combat::WorldCombat;
pub use entities::WorldEntities;
pub use messaging::WorldMessaging;
pub use movement::WorldMovement;
pub use presentation::WorldPresentation;
pub use spatial::WorldSpatial;
pub use spawns_ai::WorldSpawnsAi;

use crate::script_wire::Value;

/// Core StateScript host trait exposing universal identity/pose reads plus
/// explicit opt-in domain capability accessors.
pub trait World {
    /// Some(Null) is a known unset variable. None means the query is unavailable.
    fn entity_variable(&mut self, entity: u32, id: u32) -> Option<Value>;

    /// None means unavailable; a known entity at the origin returns Some([0.0; 3]).
    fn position(&mut self, entity: u32) -> Option<[f64; 3]>;

    /// Optional `WorldCombat` capability handle.
    fn combat(&self) -> Option<&dyn WorldCombat> {
        None
    }
    /// Optional mutable `WorldCombat` capability handle.
    fn combat_mut(&mut self) -> Option<&mut dyn WorldCombat> {
        None
    }
    /// Optional `WorldMovement` capability handle.
    fn movement(&self) -> Option<&dyn WorldMovement> {
        None
    }
    /// Optional mutable `WorldMovement` capability handle.
    fn movement_mut(&mut self) -> Option<&mut dyn WorldMovement> {
        None
    }
    /// Optional `WorldSpatial` capability handle.
    fn spatial(&self) -> Option<&dyn WorldSpatial> {
        None
    }
    /// Optional mutable `WorldSpatial` capability handle.
    fn spatial_mut(&mut self) -> Option<&mut dyn WorldSpatial> {
        None
    }
    /// Optional `WorldMessaging` capability handle.
    fn messaging(&self) -> Option<&dyn WorldMessaging> {
        None
    }
    /// Optional mutable `WorldMessaging` capability handle.
    fn messaging_mut(&mut self) -> Option<&mut dyn WorldMessaging> {
        None
    }
    /// Optional `WorldEntities` capability handle.
    fn entities(&self) -> Option<&dyn WorldEntities> {
        None
    }
    /// Optional mutable `WorldEntities` capability handle.
    fn entities_mut(&mut self) -> Option<&mut dyn WorldEntities> {
        None
    }
    /// Optional `WorldSpawnsAi` capability handle.
    fn spawns_ai(&self) -> Option<&dyn WorldSpawnsAi> {
        None
    }
    /// Optional mutable `WorldSpawnsAi` capability handle.
    fn spawns_ai_mut(&mut self) -> Option<&mut dyn WorldSpawnsAi> {
        None
    }
    /// Optional `WorldPresentation` capability handle.
    fn presentation(&self) -> Option<&dyn WorldPresentation> {
        None
    }
    /// Optional mutable `WorldPresentation` capability handle.
    fn presentation_mut(&mut self) -> Option<&mut dyn WorldPresentation> {
        None
    }
}
