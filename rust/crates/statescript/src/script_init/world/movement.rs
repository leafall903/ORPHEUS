//! `WorldMovement` capability sub-trait for StateScript hosts.

use crate::{script_expr, script_init::SurfaceTargetMode, script_wire::Value};

use super::super::world_types::{
    AiFacing, HookPullGeometry, LandingSelection, MovementSample, PhysicsExplosion, Relocation,
    ScriptedMotion, Site, SweptDisplacement, VelocityOp, WallContactState,
};

pub trait WorldMovement {
    /// Whether this script site has a rail binding that can accept speed commands.
    fn has_rail_speed(&self, _site: Site) -> bool {
        false
    }

    /// Set a signed speed in metres per second, or release this site's command.
    /// The host owns rail integration and the track limits.
    #[must_use]
    fn set_rail_speed(&mut self, _site: Site, _now_ms: u64, _speed: Option<f64>) -> bool;

    #[must_use]
    fn edit_velocity(&mut self, _site: Site, _frame: u32, _value: Value, _cap: bool) -> bool;

    /// Queue a horizontal velocity cap for the frame after the action ran.
    #[must_use]
    fn cap_horizontal_velocity(&mut self, _site: Site, _frame: u32, _cap: f64) -> bool;

    /// Queue a vertical reset and a world-space impulse as one movement edit.
    #[must_use]
    fn apply_velocity_impulse(
        &mut self,
        _site: Site,
        _frame: u32,
        _vertical: f64,
        _delta: [f64; 3],
    ) -> bool;

    /// Queue an ordered list of authored `STU_FF3471E9` velocity operations.
    #[must_use]
    fn apply_velocity_ops(&mut self, _site: Site, _frame: u32, _ops: &[VelocityOp]) -> bool;

    /// Queue a horizontal swept blink along current movement throttle (or facing).
    #[must_use]
    fn queue_blink(&mut self, _site: Site, _frame: u32, _distance: f64, _dur: f64) -> bool;

    #[must_use]
    fn record_recall_sample(&mut self, _site: Site, _window_secs: f64) -> bool;

    #[must_use]
    fn execute_recall(
        &mut self,
        _site: Site,
        _frame: u32,
        _lookback: f64,
        _dur: f64,
    ) -> Option<[f64; 3]>;

    /// Identify a live rigid script subject without granting player actions.
    fn is_live_rigid_subject(&self, _site: Site) -> bool {
        false
    }

    #[must_use]
    fn apply_rigid_teleport(&mut self, _site: Site, _relocation: Relocation) -> bool;

    fn can_simulate_physics_explosion(&self, _site: Site) -> bool {
        false
    }

    #[must_use]
    fn apply_physics_explosion(&mut self, _site: Site, _request: PhysicsExplosion) -> bool;

    /// None indicates that the host cannot resolve this entity's presence.
    fn entity_velocity(&self, _entity: u32) -> script_expr::VelocityQuery {
        script_expr::VelocityQuery::Unavailable
    }

    fn body_angle(&self, _entity: u32, _axis: script_expr::BodyAngle) -> script_expr::AngleQuery {
        script_expr::AngleQuery::Unavailable
    }

    fn known_position(&self, _entity: u32) -> Option<[f64; 3]> {
        None
    }

    /// Admit movement for the bound body at the supplied future simulation frame.
    /// None means unavailable; Some(false) is an ordinary supported refusal.
    #[must_use]
    fn queue_scripted_motion(
        &mut self,
        _site: Site,
        _frame: u32,
        _motion: ScriptedMotion,
    ) -> Option<bool>;

    /// Compatibility entry for hosts and graphs that only schedule swept motion.
    #[must_use]
    fn queue_swept_displacement(
        &mut self,
        site: Site,
        frame: u32,
        displacement: SweptDisplacement,
    ) -> Option<bool> {
        self.queue_scripted_motion(site, frame, ScriptedMotion::Sweep(displacement))
    }

    #[must_use]
    fn set_cinematic_aim_lock(&mut self, _site: Site, _active: bool) -> bool;

    #[must_use]
    fn set_captured_aim_lock(&mut self, _site: Site, _degrees: Option<[f64; 2]>) -> bool;

    #[must_use]
    fn set_pitch_lock(&mut self, _site: Site, _degrees: Option<f64>) -> bool;

    #[must_use]
    fn set_surface_target_mode(&mut self, _site: Site, _mode: Option<SurfaceTargetMode>) -> bool;

    /// Admit or release an authored self-facing claim, keyed by its originating site.
    #[must_use]
    fn set_facing_claim(&mut self, _site: Site, _record: AiFacing, _active: bool) -> Option<bool> {
        None
    }

    fn creation_position(&mut self, _entity: u32) -> Option<[f64; 3]> {
        None
    }

    fn forward(&self, _entity: u32) -> Option<[f64; 3]> {
        None
    }

    /// View pitch in degrees for GetViewPitch operands (the hook-line and
    /// wheel-aim accessors). None means the pose does not expose a pitch.
    fn pitch(&self, _entity: u32) -> Option<f64> {
        None
    }

    /// Authored operands may use the room's actor sample instead of a profile-specific lookup.
    fn authored_position(&mut self, _entity: u32) -> Option<[f64; 3]> {
        None
    }

    fn authored_forward(&self, entity: u32) -> Option<[f64; 3]> {
        self.forward(entity)
    }

    /// The mover geometry a hook launch measures a ledge lip against: the
    /// owner's own capsule sizes, step band and walkable slope (T-0013 uses
    /// only these, never a hero table or a new constant). Worlds with no
    /// character mover answer None and the trace keeps the direct pull.
    fn hook_pull_geometry(&self, _site: Site) -> Option<HookPullGeometry> {
        None
    }

    /// The owner body's mover collision category (the team's proxy bit), as
    /// the movement pipeline carries it. None when the body has no mover.
    fn owner_collision_category(&self, _site: Site) -> Option<u16> {
        None
    }

    /// Register a controller's physical wall contact. A host may aggregate
    /// simultaneous controllers and return the resulting body contact state
    /// along with the entity variable ID bound to that contact state.
    #[must_use]
    fn set_wall_contact_state(&mut self, site: Site, contact: bool) -> Option<WallContactState>;

    /// The implicit owner's pose flags and air duration, if the host can read them.
    fn movement_sample(&self, _site: Site) -> Option<MovementSample> {
        None
    }

    /// A dynamic range is evaluated by the caller's VM, where its variable is bound.
    fn select_landing_with_range(&mut self, site: Site, _reach: Option<f64>) -> LandingSelection {
        self.select_landing(site)
    }

    fn select_landing(&mut self, _site: Site) -> LandingSelection {
        LandingSelection::Unhandled
    }

    /// Reset authored movement state for `STU_6FEE499E` (`m_93CDFD2F`: 0 or 1).
    #[must_use]
    fn reset_movement_state(&mut self, site: Site, frame: u32, mode: u8) -> bool;
}
