//! Per-peer world delivery, including the owning player's body lifetime.

use std::{
    borrow::Borrow,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    io,
    ops::Range,
    sync::Arc,
    time::Duration,
};

use crate::{
    commands::{Command, CommandQueue},
    game_body::{BodyCreate, BodyView, owner_pose},
    game_bots::BOT_RECORD_DELAY,
    game_clock::{MAX_LEASE_FRAME, SEND_EVERY, TICK_PERIOD},
    game_combat::{
        AdmittedFlight, BioticField, BotReplacement, CombatError, FlightOutcome, HealingPulse,
        PlayerBodyState, PosedBioticField, PosedHitscan, PosedProjectile, PosedShot,
        RoomSimulation,
    },
    game_controller::ControllerFrame,
    game_egress::{DeliveryReport, FrameRecords, GameEgress, RecordSource, SendError, SentFrame},
    game_heroes::Hero,
    game_messages::Message,
    game_parameters::{ClientGameMessage, ClientWheelAction, ClientWheelUse, HeroSelectRequest},
    game_projectiles::{OwnerProjectiles, ProjectileDelivery, ProjectileLeases, ProjectileToken},
    match_scene::{
        PlayerAppearance, Possession, bot_controller_create, bot_controller_possession,
        custom_countdown_delta, team_bit,
    },
    mover::Mover,
    mover_correction::{Correction, CorrectionHistory},
    mover_kinematics::Poses,
    mover_modifiers::{Modifier, ModifierKey},
    projectile_flight::ProjectileFlight,
    pvp_mode::MatchPhase,
    scene_assets::PreparedScene,
    script_init::{HostEvent, HostHealthContext, InitFault, RoomMessage, Snapshot},
    script_player::OwnerBodySpawn,
    script_snapshot_wire::CountdownFrame,
    script_snapshot_wire::{ProjectedSnapshot, SnapshotEncoder, View},
    script_stream::{BodyStream, ChangeKey, DeltaKind, ScriptChunk, Stream},
    vitals::{Damage, Death, Vitals},
    world::{
        Component as WorldComponent, Create, EntityUpdate, GAME_MODE_ENTITY, MAX_PAYLOAD, Movement,
        Operation, SkinTheme, frame,
    },
};

const BODY_REUSE_DELAY: Duration = Duration::from_secs(30);
// Resource bound for this worker. The reference keeps 64 predicted states and
// 32 commands. A farther-ahead command can be retried once the clock catches up.
const MAX_INPUT_LEAD: u32 = 96;
// Several retransmit windows and brief client hitches fit before a peer exhausts
// this queue. One final leave marker may follow the accepted prefix when the cap is reached.
const MAX_PENDING_INPUT: usize = 1024;
// BodyScript.command retains this many intermediate VM frames before its
// requested frame. The first neutral release runs even across a larger gap.
const MAX_SCRIPT_TAIL: u32 = 256;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BodyId {
    pub entity: u32,
    pub generation: u64,
}

/// Steps of opening the hero picker for a Workshop script.
///
/// After a pick the client keeps a private "confirmed" flag (288B, variable 17598) and shows the
/// picker without its hero list. The hero-select key clears the flag, a server open does not. The
/// flag follows changes of the replicated `PICKED` variable, so raise that once and then open.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum ScriptedSelect {
    #[default]
    Idle,
    RaisePicked,
    Open,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OwnerRoomActivity {
    Regular,
    Encounter { active: bool },
}

impl OwnerRoomActivity {
    pub fn allows_body_activity(self) -> bool {
        !matches!(self, Self::Encounter { active: false })
    }

    pub fn encounter_active(self) -> bool {
        matches!(self, Self::Encounter { active: true })
    }
}

#[derive(Clone, Copy)]
pub struct Body {
    pub id: BodyId,
    pub hero: u64,
    pub skin: SkinTheme,
}

#[derive(Default)]
struct BotControllerState {
    created: bool,
    possessed: Option<u32>,
    possessed_acked: Option<u32>,
    /// Counts name changes, so a lost record cannot bring an old name back.
    renames: u32,
    name: String,
}

/// A running owner VM and the authored data used to encode its snapshots.
/// A supported modifier projection is required before the mover can correct
/// the owner's prediction, even if the current set of modifiers is empty.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TemporaryControl {
    pub key: crate::script_init::MoveToKey,
    pub target: u32,
}

pub trait OwnerBodyRuntime: Send + Sync {
    /// Detach the live StateScript `Component` when transferring an alternate
    /// possessable entity out of player control into an unpossessed room entity.
    fn into_component(self: Box<Self>) -> Option<crate::script_init::Component> {
        None
    }
    fn projectile_output(
        &self,
        _shot: &crate::script_init::ShotEvent,
    ) -> Option<crate::script_expr::Variable> {
        None
    }
    fn bind_projectile_output(
        &mut self,
        _instance: u16,
        _var: crate::script_expr::Variable,
        _entity: u32,
    ) -> bool {
        false
    }
    fn status_script(
        &mut self,
        _op: crate::game_combat::status_scripts::StatusScriptOp<'_>,
    ) -> Result<Option<u16>, String> {
        Ok(None)
    }
    fn set_room_activity(&mut self, _activity: OwnerRoomActivity) {}
    fn receive_respawn(&mut self) -> Result<usize, InitFault> {
        Ok(0)
    }
    fn set_encounter_active(&mut self, _active: bool) -> io::Result<()> {
        Ok(())
    }
    fn receive_applied_damage(
        &mut self,
        damage: crate::game_combat::AppliedDamage,
    ) -> io::Result<()>;
    fn receive_applied_heal(&mut self, _source: u32, _target: u32, _amount: f64) -> io::Result<()> {
        Ok(())
    }
    fn take_velocity_changes(&mut self) -> Vec<(u32, crate::mover::VelocityChange, bool)> {
        Vec::new()
    }
    fn continuous_corrections(&self) -> bool {
        self.movement_modifiers().is_some()
    }
    fn requires_server_motion_window(&self) -> bool {
        false
    }
    fn take_scripted_motion(&mut self) -> Option<(u32, crate::script_init::ScriptedMotion)> {
        None
    }
    /// Begins a state in the owner stream through the production lifecycle
    /// begin ? the same entry a subgraph launch edge takes. Test lanes use
    /// it for the authored re-arm that support graphs will call in the
    /// room feed.
    #[cfg(test)]
    fn begin_state(&mut self, instance: u16, raw: u16) -> Result<(), InitFault>;
    fn owner_move(&self) -> Option<(crate::script_init::MoveToKey, [f64; 3], f64)> {
        None
    }
    fn take_script_requests(&mut self) -> Vec<crate::game_combat::RoomScriptRequest> {
        Vec::new()
    }
    fn receive_room_message(
        &mut self,
        sender: u32,
        message: RoomMessage,
    ) -> Result<usize, InitFault>;
    fn receive_authored_entity_message(
        &mut self,
        _sender: u32,
        _message: RoomMessage,
    ) -> Result<usize, InitFault> {
        Ok(0)
    }
    fn receive_deployment_message(
        &mut self,
        _sender: u32,
        _message: RoomMessage,
    ) -> Result<usize, InitFault> {
        Ok(0)
    }

    fn receive_authored_room_message(
        &mut self,
        sender: u32,
        message: RoomMessage,
        _emitted_ms: Option<u64>,
    ) -> Result<usize, InitFault> {
        self.receive_room_message(sender, message)
    }
    fn reconcile_room_membership(
        &mut self,
        _publications: &[crate::script_init::RoomPublication],
        _frame: u32,
        _healing_allowed: bool,
    ) -> Result<(), InitFault> {
        Ok(())
    }
    fn reconcile_mode_publications(
        &mut self,
        _publications: &[crate::script_init::RoomPublication],
    ) -> Result<(), InitFault> {
        Ok(())
    }
    fn has_room_membership(&self) -> bool {
        false
    }
    /// Networked `(graph, state)` of the spawn-room hero-change prompt host
    /// while this body is qualified inside a friendly spawn room.
    fn spawn_room_prompt(&self) -> Option<(u32, u16)> {
        None
    }
    fn set_entity_variable(
        &mut self,
        _variable: u32,
        _value: crate::script_wire::Value,
    ) -> Result<(), InitFault> {
        Ok(())
    }
    /// Rounds left in the weapon's clip and the rounds a full clip holds, zero while ammo is
    /// unlimited.
    fn weapon_clip(&self) -> Option<[i64; 2]> {
        None
    }
    fn set_weapon_clip(&mut self, _ammo: i64) -> Result<(), InitFault> {
        Ok(())
    }
    /// Resize the clip. Zero makes ammo unlimited until the next size.
    fn set_weapon_clip_size(&mut self, _size: i64) -> Result<(), InitFault> {
        Ok(())
    }
    fn set_wheel_cosmetics(&mut self, _cosmetics: crate::match_scene::WheelCosmetics) {}
    fn queue_wheel_selection(
        &mut self,
        _action: ClientWheelAction,
        _command_frame: Option<u32>,
    ) -> Result<usize, InitFault> {
        Ok(0)
    }
    fn queue_wheel_use(
        &mut self,
        _report: ClientWheelUse,
        _sent_instance_start: Option<u64>,
    ) -> Result<usize, InitFault> {
        Ok(0)
    }
    fn wheel_actions_available(&self) -> bool {
        false
    }
    fn receive_host_event(
        &mut self,
        event: HostEvent,
        context: HostHealthContext,
    ) -> Result<usize, InitFault>;
    fn receive_authored_hit_feedback(
        &mut self,
        event: HostEvent,
        context: &HostHealthContext,
        variant: f32,
    ) -> Result<usize, InitFault>;
    fn receive_authored_elimination_feedback(
        &mut self,
        target: Arc<crate::script_init::HealthTargetFacts>,
    ) -> Result<usize, InitFault>;
    fn set_spatial_frame(&mut self, _frame: Arc<crate::game_combat::RoomSpatialFrame>) {}
    fn set_defenders(&mut self, _defenders: Arc<[u32]>) {}
    fn set_team_member_counts(&mut self, _counts: crate::game_instance::TeamMemberCounts) {}
    fn take_sightings(&mut self) -> Vec<crate::pve_encounter::messages::DefenderSighting> {
        Vec::new()
    }
    fn receive_sighting(
        &mut self,
        _message: crate::pve_encounter::messages::DefenderSighting,
    ) -> io::Result<()> {
        Ok(())
    }
    fn receive_defender_message(
        &mut self,
        _message: crate::pve_encounter::messages::DefenderMessage,
    ) -> io::Result<usize> {
        Ok(0)
    }
    fn cinematic_aim(&self) -> Option<[i32; 2]> {
        None
    }

    fn yaw_steer(&self) -> Option<crate::script_init::YawSteerConfig> {
        None
    }

    fn pitch_lock(&self) -> Option<i32> {
        None
    }

    fn surface_target_mode(&self) -> Option<crate::script_init::SurfaceTargetMode> {
        None
    }

    fn authored_facing(&self) -> Option<[i32; 2]> {
        None
    }

    fn move_request(&self) -> Option<([f64; 3], f64)> {
        None
    }

    /// The just-processed step retired an active owner drive through a fresh
    /// raw command jump (player cancellation, not completion), stamped with the
    /// processing command frame: the mover keeps the pose's measured velocity
    /// exactly once for that same frame instead of subtracting the drive
    /// contribution, without any added impulse. The stamp is always consumed,
    /// so a missed frame cannot leak a late release.
    fn take_owner_motion_release(&mut self, _at_frame: Option<u32>) -> bool {
        false
    }

    fn active_tether(&self) -> Option<crate::script_init::TetherConstraint> {
        None
    }

    fn is_ball_roll_active(&self) -> bool {
        false
    }

    fn mover_override(&self) -> Option<crate::mover_settings::MoverSettings> {
        None
    }

    fn direction_modifiers(
        &self,
    ) -> Option<
        &BTreeMap<crate::mover_modifiers::ModifierKey, crate::mover_modifiers::DirectionModifier>,
    > {
        None
    }

    fn take_body_swap(&mut self) -> Option<u64> {
        None
    }
    fn take_started_abilities(&mut self) -> u64 {
        0
    }
    fn temporary_control(&mut self) -> Option<TemporaryControl> {
        None
    }
    fn pet_owner(&self) -> Option<u32> {
        None
    }
    fn projectile_create_components(&self, _definition: u64) -> (bool, bool) {
        (false, false)
    }

    fn deflect_state(&self) -> Option<crate::script_init::DeflectState> {
        None
    }

    /// `(outgoing_damage, incoming_damage, outgoing_heal, incoming_heal, cc_immune)`
    fn combat_modifiers(&self) -> (f64, f64, f64, f64, bool) {
        (1.0, 1.0, 1.0, 1.0, false)
    }

    fn is_recalling(&self) -> bool {
        false
    }
    fn is_model_suppressed(&self) -> bool {
        false
    }
    fn clear_recall_history(&mut self) {}

    fn is_hacked(&self) -> bool {
        false
    }

    fn set_control_blocked(&mut self, _blocked: bool) {}

    fn set_ult_charge_scale(&mut self, _scale: f64) {}

    fn set_ult_charge_inhibited(&mut self, _inhibited: bool) {}

    fn is_ult_active(&self) -> bool {
        false
    }

    fn set_cooldown_scale(&mut self, _scale: f64) {}

    fn ult_charge_percent(&self) -> f64 {
        0.0
    }

    fn add_ult_charge_points(&mut self, _points: f64) -> io::Result<()> {
        Ok(())
    }

    fn set_ult_charge_percent(&mut self, _percent: f64) -> io::Result<()> {
        Ok(())
    }

    fn refill_ultimate(&mut self) -> io::Result<bool> {
        Ok(false)
    }

    fn reset_all_cooldowns(&mut self) -> io::Result<usize> {
        Ok(0)
    }

    fn set_ability_cooldown(&mut self, _button_mask: u32, _seconds: f64) -> io::Result<usize> {
        Ok(0)
    }

    fn is_emoting(&self) -> bool {
        false
    }

    fn set_on_fire(&mut self, _active: bool) {}

    fn sync_death_hud(&mut self, _remaining_secs: f64, _total_secs: f64) -> bool {
        false
    }

    fn has_deadeye(&self) -> bool {
        false
    }

    fn set_deadeye_targets(&mut self, _scene: crate::script_player::DeadeyeScene) {}

    #[cfg(test)]
    fn set_deadeye_scene(&mut self, scene: &PreparedScene, team: u8) -> io::Result<()> {
        if self.has_deadeye() {
            self.set_deadeye_targets(scene.deadeye_scene(team).map_err(io::Error::other)?);
        }
        Ok(())
    }

    fn snapshot(&self) -> Option<&Snapshot>;
    #[cfg(any(test, feature = "test-support"))]
    fn random_checkpoint(&self) -> Option<crate::script_init::RandomCheckpoint> {
        None
    }
    fn encoder(&self) -> SnapshotEncoder<'_>;
    fn advance(&mut self, command: Command, mover: &Mover, step: BodyStep) -> io::Result<()>;
    fn frame_ms(&self) -> u32;

    fn target_tags(&self) -> crate::script_init::TargetTagSnapshot {
        Default::default()
    }
    fn target_filter_flags(&self) -> Option<u64> {
        None
    }

    fn vitals(&self) -> Option<&Vitals> {
        None
    }

    /// Transfer modeled health to the native body when this runtime is retired.
    fn take_vitals(&mut self) -> Option<Vitals>;

    fn heal(&mut self, _amount: f64) -> f64 {
        0.0
    }

    fn receive_damage(
        &mut self,
        _amount: f64,
        _source: Death,
        _tags: &crate::script_init::HitTags,
    ) -> Damage {
        Damage::default()
    }

    fn receive_damage_with_options(
        &mut self,
        amount: f64,
        source: Death,
        tags: &crate::script_init::HitTags,
        _options: crate::vitals::DamageOptions,
    ) -> Damage {
        self.receive_damage(amount, source, tags)
    }

    fn active_critical_profile(&self) -> Option<u64> {
        None
    }

    fn publish_death(
        &mut self,
        _killer: u32,
        _impact: Option<&crate::game_hitscan::Impact>,
        _source: Option<crate::game_combat::DeathSourceFacts>,
    ) -> Result<(), InitFault> {
        Ok(())
    }

    /// New health revisions supersede older ones, including any slot clears.
    fn take_health_update(&mut self) -> Option<WorldComponent> {
        None
    }

    fn projectile_leases(&self) -> Option<&ProjectileLeases> {
        None
    }

    fn movement_modifiers(&self) -> Option<&BTreeMap<ModifierKey, Modifier>> {
        None
    }

    fn take_shots(&mut self, _command: Option<Command>, _mover: &Mover) -> Vec<PosedShot> {
        Vec::new()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BodyStep {
    Posed,
    UnposedBoundary,
    UnposedTimer,
}

pub struct Record {
    update: EntityUpdate,
    delivery: Delivery,
}

impl Record {
    pub fn baseline(update: EntityUpdate) -> Self {
        Self {
            update,
            delivery: Delivery::Baseline,
        }
    }

    fn script(chunk: ScriptChunk, close: bool) -> Self {
        Self {
            update: chunk.update,
            delivery: Delivery::Script {
                last: chunk.last,
                close,
                resend: chunk.resend,
            },
        }
    }
}

pub struct Ready<'a> {
    pub index: usize,
    record: &'a Arc<Record>,
}

impl Ready<'_> {
    pub fn tracked(&self) -> Arc<Record> {
        Arc::clone(self.record)
    }
}

impl Borrow<EntityUpdate> for Ready<'_> {
    fn borrow(&self) -> &EntityUpdate {
        &self.record.update
    }
}

#[cfg(any(test, feature = "test-support"))]
pub struct OwnerScriptFault {
    pub id: BodyId,
    pub frame: u32,
    // Owner egress can fail without attempting a script step.
    pub step: Option<BodyStep>,
    pub error: io::Error,
}

#[derive(Clone, Copy)]
struct PendingOwnerCorrection {
    id: BodyId,
    sequence: u32,
    pose: Correction,
    retry: bool,
    sent_at: Option<Duration>,
}

struct TemporaryControlDelivery {
    source: BodyId,
    lease: TemporaryControl,
    active: bool,
    possession_acked: bool,
    stream: BodyStream<ProjectedSnapshot>,
}

pub struct WorldDelivery {
    owner: u32,
    queued: Vec<Arc<Record>>,
    #[cfg_attr(any(test, feature = "test-support"), doc(hidden))]
    pub created: HashSet<u32>,
    initial_baseline_entities: HashSet<u32>,
    bots: HashMap<u32, BotLifetime>,
    pending_respawn_presentation: HashSet<u32>,
    bot_controllers: HashMap<u32, BotControllerState>,
    health_updates: HashMap<u32, u64>,
    health_revision: u64,
    // These barriers belong to the peer's reliable stream and survive world clears.
    entity_notice_ordinals: HashMap<u32, u32>,
    started: Option<u32>,
    pub presentation_due: bool,
    controller: Stream,
    mode_phase_frame: u32,
    controller_pending: Option<ControllerFrame<'static>>,
    controller_skins: bool,
    controller_allow_select: bool,
    controller_select_locked: bool,
    controller_target_console: Option<(u32, u64)>,
    mode: Stream,
    custom_mode_view: Option<(MatchPhase, u32)>,
    payload_mode_view: Option<ProjectedSnapshot>,
    objective_views: BTreeMap<u32, ObjectiveView>,
    objective_placements: BTreeMap<u32, bool>,
    workshop_ui: delivery::WorkshopUi,
    practice_target_picker_open: bool,
    practice_console_pos: Option<[f64; 3]>,
    payload_pose: Option<crate::world::Movement>,
    payload_cart_phase: Option<MatchPhase>,
    payload_progress_bound: bool,
    payload_viewer_team: Option<u8>,
    payload_refresh_rows: bool,
    payload_audio: Option<crate::pvp_mode::AudioTimeline>,
    payload_cues: Vec<crate::room_primitives::VoiceCue>,
    control_body_round: Option<usize>,
    countdown: Option<CountdownFrame>,
    encounter_post_match_queued: bool,
    encounter_screens: Option<ProjectedSnapshot>,
    encounter_notifications: Option<ProjectedSnapshot>,
    encounter_notification_turn: bool,
    encounter_phases: BTreeMap<u16, u16>,
    encounter_result_queued: bool,
    encounter_outcome_queued: bool,
    gate_team_sent: Option<i8>,
    select_open: bool,
    viewer_team: u8,
    assembly_selection_reset: bool,
    assembly_choice: Option<u64>,
    assembly_confirmed: bool,
    refresh_selection: bool,
    scripted_select: ScriptedSelect,
    deferred_hero_pick: Option<(Duration, Message)>,
    picker: Option<crate::scene_assets::AssemblyPicker>,
    team_controller_refresh: Option<delivery::TeamControllerRefresh>,
    team_updates: HashMap<u32, delivery::TeamUpdate>,
    pub body: Option<Body>,
    bound: Option<BodyId>,
    generation: u64,
    bodies: HashMap<u32, (u64, Lifetime)>,
    remote_players: HashMap<u32, (BodyId, BotLifetime)>,
    input: InputQueue,
    pub body_script: Option<BodyScript>,
    temporary_control: Option<TemporaryControlDelivery>,
    death_view_target: Option<u32>,
    death_started_at: Option<Duration>,
    pending_swap_notices: std::collections::VecDeque<delivery::notices::HeroSwapNotice>,
    swap_notice_active: bool,
    last_swap_notice_at: Option<Duration>,
    detached_motion: Option<(BodyId, CorrectionHistory)>,
    pending_owner_correction: Option<PendingOwnerCorrection>,
    #[cfg(any(test, feature = "test-support"))]
    pub owner_script_fault: Option<OwnerScriptFault>,
    projectile_destroys: HashMap<u32, (BodyId, ProjectileToken)>,
    attached_children: BTreeMap<u32, u32>,
    pub(crate) scene_views: BTreeMap<u32, BodyStream<ProjectedSnapshot>>,
    retiring_nameplate_chunks: HashSet<(u32, u32)>,
    pub(in crate::game_replication) pet_script_entities: HashSet<u32>,
    observed_projectiles: observed_projectiles::ObservedProjectiles,
    projectile_references: scripted_projectiles::ProjectileReferences,
    projectile_position_frames: HashMap<u32, u32>,
    bot_chunk_waited: bool,
    last_sent_remote_movement: Option<u32>,
    last_command_ack: Option<u32>,
    measured_rtt_us: Option<u32>,
    last_input_received: Option<Duration>,
    last_frame_us: u32,
    gate: Option<u32>,
    /// Deployed Venom Mine actors this connection has been shown.
    mine_seen: HashMap<u32, MineView>,
    mine_retiring: HashMap<u32, MineView>,
    /// Owner-only notice-host helpers presented for retired actors, each
    /// owning its wire until its own acknowledged or capped cleanup
    /// (bounded set; see `delivery::mine_notice`).
    mine_notices: Vec<MineNotice>,
    /// Passive terminal snapshot parked for the helper at retirement,
    /// consumed (or dropped) by the release pass; never sent with actions.
    mine_notice_projection: HashMap<u32, crate::script_snapshot_wire::ProjectedSnapshot>,
    /// Linear probe cursor for the notice-host identity block.
    next_notice: u32,
    /// Delivery passes counted for the bounded terminal-projection wait.
    mine_owner_handoffs: HashMap<u32, (ProjectileToken, u32)>,
    /// The re-keyed terminal projection carrying the presenter's authored
    /// end callouts, pre-encoded per viewer wire at retirement; consumed by
    /// the `Destroy` so the callouts reach transport with the entity's last
    /// record (and dropped with the view if the `Destroy` never lands).
    /// The re-keyed terminal projection carrying the presenter's authored
    /// end callouts, pre-encoded per viewer wire at retirement; consumed by
    /// the `Destroy` so the callouts reach transport with the entity's last
    /// record (and dropped with the view if the `Destroy` never lands).
    mine_end_projection: HashMap<u32, crate::script_snapshot_wire::ProjectedSnapshot>,
    mine_observer_handoffs: HashMap<u32, (u64, u32)>,
    /// The acknowledged actor-identity table each observer stream last
    /// produced a clean snapshot under. Actor references resolve through
    /// that table, which can change without the snapshot revision moving
    /// (create acknowledgements, retirements), so a clean fast return also
    /// requires the table to be unchanged since the snapshot was marked.
    observer_clean_identities: HashMap<u32, BTreeSet<(u32, u32)>>,
    runtime_diagnostics: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct MineView {
    actor: u32,
    generation: bevy_ecs::entity::Entity,
    wire: u32,
    create_sent: bool,
    records_in_flight: u32,
    /// Set at create from the same condition that admitted the owner-only
    /// pet-owner reference; durable, never derived from the transient
    /// handoff maps.
    owner_view: bool,
    /// The owner's final projection (a re-baselined scene chunk) is in
    /// flight: the `Destroy` record waits for its acknowledgement.
    terminal_pending: bool,
    /// The terminal projection was acknowledged (or expired); the pending
    /// `Destroy` goes out on the next delivery pass.
    terminal_acked: bool,
    /// Simulation millisecond at which the terminal projection first rode
    /// the stream (`None` while the baseline acknowledgement is pending);
    /// the display hold is counted from it.
    terminal_submitted_at: Option<u64>,
    /// Absolute simulation millisecond at which an unacknowledged terminal
    /// expires and the `Destroy` follows regardless (bounded fallback).
    terminal_noack_at: u64,
    /// Surface position bits (f32), team tag and definition captured at
    ///create: the notice-host diagnostic needs them after the
    /// actor has already left the live list.
    notice_position_bits: [u32; 3],
    notice_team: u64,
    notice_definition: u64,
}

///: one owner-only, presentation-only notice host (opt-in
/// diagnostic): its wire is reserved from the deployed-actor block until
/// bounded cleanup, the create rides the controller link (comp 72), and
/// the frozen passive terminal state is one acknowledged full projection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct MineNotice {
    wire: u32,
    create_sent: bool,
    records_in_flight: u32,
    /// Simulation millisecond at which the helper's `Destroy` is due.
    release_at: u64,
    /// The bare `Destroy` has been queued; the view clears once it is
    /// acknowledged (or the hard cleanup cap expires).
    destroy_pushed: bool,
    /// The queued `Destroy` reached transport at least once; the clear only
    /// considers acknowledged (`records_in_flight == 0`) *sent* destroys,
    /// never one that has merely been queued this very pass.
    destroy_sent: bool,
}

struct ObjectiveView {
    stream: Stream,
    snapshot: ProjectedSnapshot,
    door_state: Option<crate::room_primitives::DoorState>,
    capture_state: Option<crate::pvp_mode::presentation::CapturePresentation>,
}

mod body;
mod delivery;
mod observed_projectiles;
mod scripted_projectiles;

pub use body::validate_body_baselines;
use body::{BodyScript, InputQueue};
use delivery::{BotLifetime, Delivery, Lifetime};

#[cfg(any(test, feature = "test-support"))]
#[path = "game_replication/test_helpers_test.rs"]
pub mod test_helpers;

#[cfg(test)]
pub mod tests;
