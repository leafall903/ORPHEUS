//! Data the Workshop VM reads from the room and the effects it hands back.

use std::sync::Arc;

use crate::{
    ast::WorkshopEventKind,
    vm::{TICKS_PER_SECOND, WorkshopHudText, WorkshopValue},
};

/// Read-only snapshot of a player passed into the Workshop VM on each tick/event.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkshopPlayerState {
    pub entity: u32,
    pub slot: u8,
    pub team: u8,
    pub hero_name: String,
    pub position: [f64; 3],
    pub eye_position: [f64; 3],
    pub facing: [f64; 3],
    pub velocity: [f64; 3],
    pub altitude: f64,
    pub health: f64,
    pub max_health: f64,
    pub ult_charge: f64,
    pub alive: bool,
    pub grounded: bool,
    pub crouching: bool,
    pub is_dummy_bot: bool,
    pub has_spawned: bool,
    pub using_ultimate: bool,
    pub using_ability_1: bool,
    pub using_ability_2: bool,
    pub in_alternate_form: bool,
    pub ammo: [f64; 2],
    pub max_ammo: [f64; 2],
    pub held_buttons: u32,
    /// Movement keys as a local direction: +X left, +Z forward. Zero for bots.
    pub throttle: [f64; 3],
    /// Always false for bots: the room tracks spawn rooms for people only.
    pub in_spawn_room: bool,
    pub statuses: Vec<String>,
    /// Shots fired and shots that hit this match, by hero name. Empty for bots.
    pub shots: Vec<(String, [u32; 2])>,
}

impl Default for WorkshopPlayerState {
    fn default() -> Self {
        Self {
            entity: 0,
            slot: 0,
            team: 0,
            hero_name: String::new(),
            position: [0.0; 3],
            eye_position: [0.0; 3],
            facing: [0.0, 0.0, 1.0],
            velocity: [0.0; 3],
            altitude: 0.0,
            health: 0.0,
            max_health: 0.0,
            ult_charge: 0.0,
            alive: false,
            grounded: false,
            crouching: false,
            is_dummy_bot: false,
            has_spawned: true,
            using_ultimate: false,
            using_ability_1: false,
            using_ability_2: false,
            in_alternate_form: false,
            ammo: [0.0; 2],
            max_ammo: [0.0; 2],
            held_buttons: 0,
            throttle: [0.0; 3],
            in_spawn_room: false,
            statuses: Vec::new(),
            shots: Vec::new(),
        }
    }
}

type GroundProbe = dyn Fn([f64; 3]) -> Option<[f64; 3]> + Send + Sync;

/// Asks the room for the closest place a player can stand. Finds nothing by default.
#[derive(Clone, Default)]
pub struct WorkshopGround(Option<Arc<GroundProbe>>);

impl WorkshopGround {
    pub fn new(probe: impl Fn([f64; 3]) -> Option<[f64; 3]> + Send + Sync + 'static) -> Self {
        Self(Some(Arc::new(probe)))
    }

    pub(crate) fn nearest(&self, position: [f64; 3]) -> Option<[f64; 3]> {
        self.0.as_ref().and_then(|probe| probe(position))
    }
}

impl std::fmt::Debug for WorkshopGround {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "WorkshopGround({})", self.0.is_some())
    }
}

/// Which barriers count when a script asks for line of sight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkshopSightBarriers {
    Ignore,
    /// Barriers of every team but this one.
    EnemiesOf(Option<u8>),
    All,
}

type SightProbe = dyn Fn([f64; 3], [f64; 3], WorkshopSightBarriers) -> bool + Send + Sync;

/// Asks the room whether two points see each other. Everything is visible by default.
#[derive(Clone, Default)]
pub struct WorkshopSight(Option<Arc<SightProbe>>);

impl WorkshopSight {
    pub fn new(
        probe: impl Fn([f64; 3], [f64; 3], WorkshopSightBarriers) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self(Some(Arc::new(probe)))
    }

    pub(crate) fn clear(
        &self,
        from: [f64; 3],
        to: [f64; 3],
        barriers: WorkshopSightBarriers,
    ) -> bool {
        self.0
            .as_ref()
            .is_none_or(|probe| probe(from, to, barriers))
    }
}

impl std::fmt::Debug for WorkshopSight {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "WorkshopSight({})", self.0.is_some())
    }
}

/// Snapshot of room state passed into the Workshop VM.
#[derive(Clone, Debug, Default)]
pub struct WorkshopWorldSnapshot {
    pub tick: u32,
    pub players: Vec<WorkshopPlayerState>,
    pub game_in_progress: bool,
    pub elapsed_seconds: f64,
    pub server_load: f64,
    pub map_name: String,
    /// The active point, checkpoint, or control stage, from 0.
    pub objective_index: usize,
    pub ground: WorkshopGround,
    pub sight: WorkshopSight,
}

impl WorkshopWorldSnapshot {
    pub fn player(&self, entity: u32) -> Option<&WorkshopPlayerState> {
        self.players.iter().find(|p| p.entity == entity)
    }

    pub(crate) fn elapsed_seconds_or_ticks(&self) -> f64 {
        if self.elapsed_seconds > 0.0 && self.elapsed_seconds.is_finite() {
            self.elapsed_seconds
        } else {
            f64::from(self.tick) / TICKS_PER_SECOND
        }
    }
}

/// Event payload for discrete OW1 Workshop triggers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorkshopEvent {
    pub kind: WorkshopEventKind,
    pub event_player: Option<u32>,
    pub attacker: Option<u32>,
    pub victim: Option<u32>,
    pub healer: Option<u32>,
    pub damage: f64,
    pub critical: bool,
}

/// Pure-data effect emitted by the Workshop VM for `RoomSimulation` (Layer 2) to apply.
#[derive(Clone, Debug, PartialEq)]
pub enum WorkshopEffect {
    Teleport {
        entity: u32,
        position: [f64; 3],
    },
    ApplyImpulse {
        entity: u32,
        velocity: [f64; 3],
    },
    SetGravityPercent {
        entity: u32,
        percent: f64,
    },
    SetMoveSpeedPercent {
        entity: u32,
        percent: f64,
    },
    Damage {
        target: u32,
        attacker: Option<u32>,
        amount: f64,
    },
    Heal {
        target: u32,
        healer: Option<u32>,
        amount: f64,
    },
    Kill {
        target: u32,
        killer: Option<u32>,
    },
    Respawn {
        entity: u32,
    },
    SetStatus {
        entity: u32,
        status: String,
        duration: f64,
    },
    ClearStatus {
        entity: u32,
        status: String,
    },
    SetUltimateCharge {
        entity: u32,
        percent: f64,
    },
    SmallMessage {
        audience: Vec<u32>,
        text: String,
    },
    BigMessage {
        audience: Vec<u32>,
        text: String,
    },
    CreateHudText {
        hud: WorkshopHudText,
    },
    DestroyHudText {
        id: u32,
    },
    DestroyAllHudText,
    CreateDummyBot {
        hero: String,
        team: u8,
        slot: i32,
        position: [f64; 3],
        facing: [f64; 3],
    },
    DestroyDummyBot {
        team: u8,
        slot: u8,
    },
    DestroyAllDummyBots,
    PressButton {
        entity: u32,
        button_mask: u32,
    },
    StartHoldingButton {
        entity: u32,
        button_mask: u32,
    },
    StopHoldingButton {
        entity: u32,
        button_mask: u32,
    },
    SetFacingControl {
        entity: u32,
        direction: [f64; 3],
        turn_rate: f64,
        to_player: bool,
    },
    /// Turns the actor once; it may look elsewhere right after.
    SetFacing {
        entity: u32,
        direction: [f64; 3],
        to_player: bool,
    },
    StopFacingControl {
        entity: u32,
    },
    SetThrottleControl {
        entity: u32,
        direction: [f64; 3],
        magnitude: f64,
        to_player: bool,
        add_to_existing: bool,
    },
    StopThrottleControl {
        entity: u32,
    },
    SetPlayerHealth {
        entity: u32,
        amount: f64,
    },
    /// The longest a player waits to come back after dying.
    SetRespawnMaxTime {
        entity: u32,
        seconds: f64,
    },
    /// The heroes a player may pick; `None` lifts the limit.
    SetAllowedHeroes {
        entity: u32,
        heroes: Option<Vec<String>>,
    },
    SetDamageDealtPercent {
        entity: u32,
        percent: f64,
    },
    SetDamageReceivedPercent {
        entity: u32,
        percent: f64,
    },
    SetAmmo {
        entity: u32,
        clip: u8,
        ammo: f64,
    },
    SetMaxAmmo {
        entity: u32,
        clip: u8,
        ammo: f64,
    },
    SetAbilityCooldown {
        entity: u32,
        button_mask: u32,
        cooldown: f64,
    },
    AllowButton {
        entity: u32,
        button_mask: u32,
    },
    DisallowButton {
        entity: u32,
        button_mask: u32,
    },
    WorkshopEntity {
        id: u32,
        name: String,
        args: Vec<WorkshopValue>,
    },
    RoomAction {
        name: String,
        args: Vec<WorkshopValue>,
    },
    DestroyWorkshopEntity {
        id: u32,
    },
}
