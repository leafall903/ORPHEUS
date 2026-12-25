//! Room state for deployed Venom Mines: the projectile-to-actor handoff.
//!
//! A volley whose impact spawn names an entity definition and an on-spawn
//! script (see [`super::impact_mine`]) flies as a standard predicted
//! projectile but never detonates: the world hit deploys the authored actor
//! and ends the shot without impact damage, and an expiring flight ends
//! silently (the accepted lane lands it "gone"). The deployed actor
//! replicates on the movement-create shape the reference lane uses: the
//! landing position rides the movement block and the create carries no
//! components — health comes from the definition's own components and the
//! team tag follows as a comp-26 update, as for biotic fields.
//! The actor arms after the contract's
//! authored wait and scans for hostile actors inside the trigger radius on a
//! clear line. A trigger removes the actor and replaces the poison of every
//! hostile within the detonation radius that has a clear line from the mine:
//! the ModifyHealth total drains as integer pulses across the authored
//! window, exactly as the accepted reference lane settles it.
//!
//! The mine survives its owner's death. A replaced or removed owner body and
//! an owner team change both retire it; its poison follows the owner out.
//! Delivery reconciles per viewer: each connection that has not seen a live
//! actor yet receives the same create the first viewer got, and entities
//! that left the room are destroyed, like the reference `_deliver` pass.

use std::collections::BTreeSet;

use bevy_ecs::{component::Component, entity::Entity, resource::Resource, world::World};

use super::CombatError;
use super::impact_mine::{ActorSpawn, MineContract};
use crate::game_hitscan::DamageTags;
use crate::game_hitscan::HurtPose;
use crate::room_script_world::components::ScriptEnvResource;
use crate::script_runtime::FRAME_MS;
use crate::world::SkinTheme;
use orpheus_core::{log_debug, log_info};

/// Server actor range immediately after the pet and deployable ranges.
/// Predicted leases occupy the separate `0xa...`/`0xb...` namespace.
const DEPLOYED_FIRST: u32 = 0xc018_0000;
const DEPLOYED_SPAN: u32 = 0x0004_0000;
/// Accepted impact-spawn standoff, measured along the outward normal.
const SURFACE_OFFSET: f64 = 0.02;
/// One unit of the movement block's quantized angles, the same convention
/// the repo's `direction_for_angles` uses: 65536 units to a full turn.
const ANGLE_STEP: f64 = std::f64::consts::TAU / 65536.0;
/// Half a turn: the orientation that turns the local up axis downwards.
const PITCH_FLIP: i32 = 32768;
/// Below this squared horizontal length the normal points straight along
/// the vertical axis and the yaw from its projection degenerates.
const DEGENERATE_HORIZONTAL: f64 = 1.0e-9;

/// The unit attach normal, or `None` for a degenerate contact.
fn unit_normal(normal: [f64; 3]) -> Option<[f64; 3]> {
    let length = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
    (length.is_finite() && length > f64::EPSILON).then(|| normal.map(|axis| axis / length))
}

/// Yaw about +Y after body pitch about +X, matching the pitched world pose.
/// Local up projects along the heading for positive pitch. Vertical normals
/// have no heading, so use zero yaw for both floor and ceiling.
pub(crate) fn surface_angles(normal: [f64; 3]) -> (i32, i32) {
    let Some(unit) = unit_normal(normal) else {
        return (0, 0);
    };
    let vertical = unit[1];
    let horizontal = (unit[0] * unit[0] + unit[2] * unit[2]).sqrt();
    if horizontal * horizontal < DEGENERATE_HORIZONTAL {
        // Straight up keeps the identity; straight down is the full flip.
        // Yaw is meaningless on the degenerate axis, so keep it fixed.
        let pitch = if vertical < 0.0 { PITCH_FLIP } else { 0 };
        return (0, pitch);
    }
    let yaw = (f64::atan2(unit[0], unit[2]) / ANGLE_STEP).round_ties_even() as i32;
    let pitch = (horizontal.atan2(vertical) / ANGLE_STEP).round_ties_even() as i32;
    (yaw, pitch)
}

/// Reported distance for a settlement without a measured flight ray.
const MIN_SPLASH_DISTANCE: f64 = 0.1;

mod mine_end;

// `record_mine_end` runs inside this module; the other two serve callers
// across `game_combat` and the module tests.
#[allow(unused_imports)]
pub(in crate::game_combat) use mine_end::{end_state_variable, project_mine_end, record_mine_end};
/// A deployed Venom Mine actor entity stored in `RoomSimulation.world`.
#[derive(Component, Clone)]
pub(crate) struct DeployedMineComponent {
    pub(crate) entity: u32,
    pub(crate) owner: u32,
    pub(crate) body: u32,
    pub(crate) team: u8,
    pub(crate) skin: SkinTheme,
    pub(crate) position: [f64; 3],
    /// The unit attach normal: local up for the replicated orientation and
    /// the direction of the surface offset.
    pub(crate) normal: [f64; 3],
    pub(crate) ready: u32,
    pub(crate) definition: u64,
    pub(crate) script: u32,
    pub(crate) contract: MineContract,
    pub(crate) spawn_order: u64,
    /// The frozen presentation VM (`ScriptRequestsOutboxComponent` + the
    /// authored roots) started at deploy; drained once for the authored
    /// producer message, then kept as the actor's presentation host. It is
    /// deliberately never advanced per tick: arming, trigger and poison stay
    /// with the room's mine scan, so the VM cannot double-apply gameplay.
    pub(crate) host: Option<crate::script_init::Component>,
    /// The actor's authored presentation baseline (entity record graph plus
    /// the volley on-spawn script), projected for observers once and re-keyed
    /// per viewer. Shared by every viewer of this actor.
    pub(crate) baseline: Option<std::sync::Arc<crate::script_snapshot_wire::StaticSceneBaseline>>,
    /// Set at deploy, cleared when the room pass arms the presentation on a
    /// tick that carries a spatial frame (the handoff itself can land inside
    /// a mid-tick relaunch stage where the frame is momentarily absent).
    pub(crate) presentation_pending: bool,
    pub(crate) startup_owner: Option<(u32, crate::game_replication::BodyId)>,
    /// The definition's authored model-space receiver mesh, mounted at the
    /// surface pose. `None` for packs without a default-response receiver.
    pub(crate) receiver: Option<std::sync::Arc<crate::game_hitscan::receivers::ReceiverShape>>,
    /// The quantized surface orientation the receiver mesh is mounted with.
    pub(crate) receiver_yaw: i32,
    pub(crate) receiver_pitch: i32,
    /// Authored solid-prop admission: a solid actor blocks and is hurt by
    /// every team; otherwise the ordinary hostility rules apply.
    pub(crate) solid_wall: bool,
    /// The room wire this actor was deployed onto, kept for the terminal
    /// outcome record after the trigger path despawns the component.
    pub(crate) generation: Entity,
}

/// One authored presenter end state of the deployed-actor lifecycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MineEndState {
    /// The authored synced variable to carry in the final projection.
    pub variable: u32,
    /// Which end of the lifecycle the variable marks.
    pub kind: MineEndKind,
}

/// The two terminal states of the authored presenter lifecycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MineEndKind {
    /// The actor triggered on a hostile body.
    Triggered,
    /// The actor was destroyed by damage before (or without) triggering.
    Destroyed,
}

/// A recorded terminal lifecycle event of one deployed actor generation,
/// keyed by (actor wire, generation) so a replaced wire never misattributes
/// it. Delivery turns it into the actor's final immutable projection for the
/// viewers that had seen the actor. `frame` is the room tick that recorded
/// the outcome; the queue keeps the records of the current tick (recorders
/// run before and after the mine step inside one tick) and drops anything
/// older, so the queue stays bounded whatever the recording order.
#[derive(Clone)]
pub(crate) struct MineOutcome {
    pub(crate) actor: u32,
    pub(crate) generation: Entity,
    pub(crate) frame: u32,
    pub(crate) end: MineEndState,
    /// The frozen presentation baseline the outcome was recorded against;
    /// delivery re-keys it per viewer.
    pub(crate) baseline: Option<std::sync::Arc<crate::script_snapshot_wire::StaticSceneBaseline>>,
    /// The presenter's authored end callouts (the `SetVar` and every
    /// networked action the flag branch leads into), executed once at
    /// recording time. Delivery merges them into the terminal projection
    /// that rides the `Destroy`; empty when the pack authored no chain.
    pub(crate) end_callouts: Vec<crate::script_init::FrameCallout>,
}

/// True for the room's deployed-actor identity block (see `DEPLOYED_FIRST`).
/// Delivery uses this to recognize server-issued actor wires, which never
/// carry a generation-stable meaning for a viewer that watched the handoff
/// onto its own predicted projectile wire.
pub(crate) fn is_deployed_identity(entity: u32) -> bool {
    entity.wrapping_sub(DEPLOYED_FIRST) < DEPLOYED_SPAN
}

/// Attach the presentation host and its shared baseline to one live actor,
/// mounting the definition's authored receiver mesh at the surface pose.
pub(crate) fn set_mine_baseline(
    world: &mut World,
    wire: u32,
    host: crate::script_init::Component,
    baseline: crate::script_snapshot_wire::StaticSceneBaseline,
    graphs: &crate::script_graph::GraphStore,
) {
    let baseline = std::sync::Arc::new(baseline);
    let target = world
        .iter_entities()
        .find(|e| {
            e.get::<DeployedMineComponent>()
                .is_some_and(|m| m.entity == wire)
        })
        .map(|e| e.id());
    if let Some(entity) = target {
        if let Some(mut mine) = world.get_mut::<DeployedMineComponent>(entity) {
            mine.host = Some(host);
            mine.baseline = Some(baseline);
            let (yaw, pitch) = surface_angles(mine.normal);
            let receiver = crate::game_hitscan::receivers::ReceiverShape::from_definition(
                graphs,
                mine.definition,
            );
            let solid_wall = receiver
                .as_ref()
                .is_some_and(|shape| shape.policy.has_default_response());
            mine.receiver = receiver.filter(|_| solid_wall);
            mine.receiver_yaw = yaw;
            mine.receiver_pitch = pitch;
            mine.solid_wall = solid_wall;
        }
    }
}

/// Team, pose, surface and hurt-volume facts for one live actor, consumed
/// by the barrier probe's admission rules.
pub(crate) struct MineProbeFacts {
    pub(crate) team: u8,
    pub(crate) receiver: std::sync::Arc<crate::game_hitscan::receivers::ReceiverShape>,
    pub(crate) yaw: i32,
    pub(crate) pitch: i32,
    pub(crate) position: [f64; 3],
}

/// Every live actor with a mountable receiver mesh, for the barrier probe.
pub(crate) fn live_mine_probes(world: &World) -> Vec<(u32, MineProbeFacts)> {
    world
        .iter_entities()
        .filter_map(|e| e.get::<DeployedMineComponent>())
        .filter_map(|mine| {
            let receiver = mine.receiver.clone()?;
            Some((
                mine.entity,
                MineProbeFacts {
                    team: mine.team,
                    receiver,
                    yaw: mine.receiver_yaw,
                    pitch: mine.receiver_pitch,
                    position: mine.position,
                },
            ))
        })
        .collect()
}

/// The actor's hurt volume: the authored receiver mesh mounted at the
/// surface pose, when the definition's receiver responds by default.
pub(crate) fn mine_hurt_pose(world: &World, wire: u32) -> Option<crate::game_hitscan::HurtPose> {
    let mine = live_mine(world, wire)?;
    let receiver = mine.receiver.clone()?;
    Some(crate::game_hitscan::HurtPose::with_receiver(
        crate::game_hitscan::TargetPose {
            feet: mine.position,
            height: 0.0,
            radius: 0.0,
            eye: 0.0,
        },
        receiver,
        mine.position,
        mine.receiver_yaw,
        mine.receiver_pitch,
    ))
}

fn live_mine(world: &World, wire: u32) -> Option<&DeployedMineComponent> {
    world
        .iter_entities()
        .find(|e| {
            e.get::<DeployedMineComponent>()
                .is_some_and(|m| m.entity == wire)
        })
        .and_then(|e| e.get::<DeployedMineComponent>())
}

/// True when the wire names a live deployed actor (not a retiring view).
pub(crate) fn mine_is_live(world: &World, wire: u32) -> bool {
    mine_ecs_entity(world, wire).is_some()
}

/// The wires of every live deployed actor, for the barrier probe registry.
pub(crate) fn live_mine_wires(world: &World) -> Vec<u32> {
    world
        .iter_entities()
        .filter_map(|e| e.get::<DeployedMineComponent>())
        .map(|mine| mine.entity)
        .collect()
}

/// The authored hostility admission of one deployed actor: the owner never
/// damages its own mine, same-team sources never damage it either (only FFA
/// removes the team exclusion, never the owner exclusion), and the authored
/// arming delay gates the pool. One rule for every damage channel. The
/// receiver's default-response flag (a solid prop's `solid_wall`) governs
/// only the mounted hit shape, never the team admission: an allied ray
/// passes the mine without touching the pool.
pub(crate) fn hostile_admission(
    world: &World,
    wire: u32,
    source: u32,
    source_team: Option<u8>,
    free_for_all: bool,
    frame: u32,
) -> bool {
    let Some(mine) = live_mine(world, wire) else {
        return false;
    };
    frame >= mine.ready && source != mine.owner && (free_for_all || Some(mine.team) != source_team)
}

/// The terminal record for one (actor, generation) retired this tick, if
/// any. Read without draining: every viewer's delivery pass of the same
/// tick consults it; the next mine step drops records older than its tick.
pub(crate) fn mine_outcome(world: &World, actor: u32, generation: Entity) -> Option<MineOutcome> {
    world
        .resource::<super::ecs_resources::RoomEventsOutboxResource>()
        .mine_outcomes
        .iter()
        .find(|outcome| outcome.actor == actor && outcome.generation == generation)
        .cloned()
}

/// Native damage to one deployed actor: the authored health pool absorbs
/// the hit; a destroyed actor records its authored `Destroyed` terminal
/// state and despawns, exactly like the trigger path. Returns the applied
/// amount. Admission is the shared hostility rule: same-team sources pass
/// the actor (FFA admits every source but the owner), the owner never
/// damages its own mine, and the authored arming delay gates the pool.
pub(crate) fn damage_mine_ecs(
    world: &mut World,
    wire: u32,
    amount: f64,
    source: u32,
    source_team: Option<u8>,
    free_for_all: bool,
    death: crate::vitals::Death,
) -> f64 {
    if amount <= 0.0 || !amount.is_finite() {
        return 0.0;
    }
    let Some(entity) = mine_ecs_entity(world, wire) else {
        return 0.0;
    };
    let Some(mine) = world.get::<DeployedMineComponent>(entity).cloned() else {
        return 0.0;
    };
    if mine.host.is_none() {
        log_debug!(
            "mine",
            "mine presentation absent: no host/baseline (actor {wire:#010X}, source {source:#010X})"
        );
    }
    if !hostile_admission(world, wire, source, source_team, free_for_all, death.frame) {
        log_debug!(
            "mine",
            "splash passed the mine: hostile admission denied  (owner source, same team, or not yet armed) actor={} source={source} frame={} ready={} owner={} team={} source_team={} free_for_all={free_for_all}",
            wire,
            death.frame,
            mine.ready,
            mine.owner,
            mine.team,
            source_team.unwrap_or(255)
        );
        return 0.0;
    }
    let dealt = {
        let Some(mut vitals) =
            world.get_mut::<crate::room_script_world::components::ScriptVitalsComponent>(entity)
        else {
            return 0.0;
        };
        if vitals.vitals.death().is_some() {
            log_debug!(
                "mine",
                "splash passed a dead mine: the pool was already at zero actor={} source={source}",
                wire
            );
            return 0.0;
        }
        let outcome = vitals.vitals.damage(amount, death);
        (outcome.dealt, outcome.killed)
    };
    let (dealt, killed) = dealt;
    if dealt <= 0.0 {
        log_debug!(
            "mine",
            "splash left no damage on the mine: armor absorbed it to zero actor={} source={source}",
            wire
        );
        return 0.0;
    }
    // The cumulative pool rides the single shared producer, admitted by the
    // definition's `.003` health component — the same rule as pets and
    // impact deployables.
    let wire_vitals = world
        .get_resource::<crate::room_script_world::components::ScriptEnvResource>()
        .zip(world.get::<DeployedMineComponent>(entity))
        .is_some_and(|(env, mine)| {
            crate::game_combat::deployables::entity_mirror_health_admission(
                Some(&env.graphs),
                mine.definition,
            )
        });
    let health_update = {
        let mut taken = None;
        if let Some(mut vitals) =
            world.get_mut::<crate::room_script_world::components::ScriptVitalsComponent>(entity)
        {
            taken = crate::game_combat::deployables::take_entity_health(
                wire,
                &mut vitals.vitals,
                wire_vitals,
            );
        }
        taken
    };
    if let Some(update) = health_update {
        if !world.contains_resource::<super::ecs_resources::RoomEventsOutboxResource>() {
            world.insert_resource(super::ecs_resources::RoomEventsOutboxResource::default());
        }
        world
            .resource_mut::<super::ecs_resources::RoomEventsOutboxResource>()
            .scripted_health
            .push(update);
    }
    if killed {
        log_info!(
            "mine",
            "deployable mine destroyed by hostile damage actor={} source={source} frame={}",
            wire,
            death.frame
        );
        record_mine_end(world, &mine, MineEndKind::Destroyed, death.frame);
        let _ = world.despawn(entity);
    }
    dealt
}

/// Native healing of one deployed actor: the same authored health pool
/// admits repair (and its cumulative wire update), with no lifecycle side
/// effects. Returns the applied amount.
pub(crate) fn heal_mine_ecs(world: &mut World, wire: u32, amount: f64) -> f64 {
    if amount <= 0.0 || !amount.is_finite() {
        return 0.0;
    }
    let Some(entity) = mine_ecs_entity(world, wire) else {
        return 0.0;
    };
    let definition = world
        .get::<DeployedMineComponent>(entity)
        .map(|mine| mine.definition);
    let wire_vitals = definition.is_some_and(|definition| {
        world
            .get_resource::<crate::room_script_world::components::ScriptEnvResource>()
            .is_some_and(|env| {
                crate::game_combat::deployables::entity_mirror_health_admission(
                    Some(&env.graphs),
                    definition,
                )
            })
    });
    let Some(mut vitals) =
        world.get_mut::<crate::room_script_world::components::ScriptVitalsComponent>(entity)
    else {
        return 0.0;
    };
    if vitals.vitals.death().is_some() {
        return 0.0;
    }
    let dealt = vitals.vitals.heal(amount);
    let update = (dealt > 0.0)
        .then(|| {
            crate::game_combat::deployables::take_entity_health(
                wire,
                &mut vitals.vitals,
                wire_vitals,
            )
        })
        .flatten();
    if let Some(update) = update {
        world
            .resource_mut::<super::ecs_resources::RoomEventsOutboxResource>()
            .scripted_health
            .push(update);
    }
    dealt
}

/// The shared observer baseline of one live actor, when its definition
/// authored a presentation.
pub(crate) fn mine_baseline_ecs(
    world: &World,
    wire: u32,
) -> Option<std::sync::Arc<crate::script_snapshot_wire::StaticSceneBaseline>> {
    world
        .iter_entities()
        .find(|e| {
            e.get::<DeployedMineComponent>()
                .is_some_and(|m| m.entity == wire)
        })
        .and_then(|e| e.get::<DeployedMineComponent>()?.baseline.clone())
}

/// The ECS entity carrying the live actor with this room wire.
pub(crate) fn mine_ecs_entity(world: &World, wire: u32) -> Option<Entity> {
    world
        .iter_entities()
        .find(|e| {
            e.get::<DeployedMineComponent>()
                .is_some_and(|m| m.entity == wire)
        })
        .map(|e| e.id())
}

/// Generation check for the room's deployed mine identity block: an entity
/// carrying the actor component under this wire is the current generation.
pub(crate) fn mine_generation_current(world: &World, wire: u32, entity: Entity) -> bool {
    world
        .get::<DeployedMineComponent>(entity)
        .is_some_and(|mine| mine.entity == wire)
}

/// Discard presentation-host requests until a startup relay is validated.
pub(crate) fn drain_mine_outboxes(world: &mut World) {
    let actors: Vec<Entity> = world
        .iter_entities()
        .filter(|e| e.contains::<DeployedMineComponent>())
        .map(|e| e.id())
        .collect();
    for entity in actors {
        if let Some(mut outbox) =
            world.get_mut::<super::super::room_script_world::components::ScriptRequestsOutboxComponent>(
                entity,
            )
        {
            // No authored startup relay contract has been established yet.
            // Discard all effects until a validated message can be selected.
            outbox.script_requests.take();
        }
    }
}

/// One poison settlement entity in flight inside `RoomSimulation.world`.
#[derive(Component, Clone)]
pub(crate) struct MinePoisonComponent {
    pub(crate) owner: u32,
    pub(crate) body: u32,
    pub(crate) target: u32,
    pub(crate) team: u8,
    pub(crate) remaining: f64,
    pub(crate) rate: f64,
    pub(crate) pending: f64,
    pub(crate) tags: DamageTags,
    pub(crate) loadout: Option<u64>,
    pub(crate) spawn_order: u64,
}

/// One live deployed actor: the delivery pass builds the movement create
/// and the team-tag update from this record.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeployedMine {
    pub entity: u32,
    pub(crate) generation: Entity,
    pub definition: u64,
    pub script: u32,
    pub position: [f64; 3],
    /// The unit attach normal carried from the world contact; local up for
    /// the replicated orientation (see [`surface_angles`]).
    pub normal: [f64; 3],
    pub ready: u32,
    pub owner: u32,
    pub team: u8,
    pub skin: SkinTheme,
}

/// A ModifyHealth settlement the room applies through the combat pipeline.
pub(crate) struct MineHit {
    pub source: u32,
    pub team: u8,
    pub target: u32,
    pub distance: f64,
    pub amount: f64,
    pub tags: DamageTags,
    pub loadout: Option<u64>,
}

/// Alive actors hostile to one team, as the room resolved them from this
/// tick's queries: the mine only measures distance and line of sight.
type Targets<'a> = &'a dyn Fn(u8) -> Vec<(u32, HurtPose)>;
/// The nearest scene wall along a ray, or `None` when the line is clear.
type Wall<'a> = &'a dyn Fn([f64; 3], [f64; 3], f64, f64) -> Option<f64>;
/// The current body and team of an owner wire, or `None` once they left.
type Live<'a> = &'a dyn Fn(u32) -> Option<(u32, u8)>;

/// Who deployed the actor: the shooting player, the body the shot came
/// from, that body's team and skin at throw time.
#[derive(Clone, Copy)]
pub(crate) struct MineDeployer {
    pub owner: u32,
    pub body: u32,
    pub team: u8,
    pub skin: SkinTheme,
}

/// Room-level ECS resource tracking mine wire ID allocation and tick deduplication.
#[derive(Resource, Default)]
pub(crate) struct MineTrackerResource {
    last_step: Option<u32>,
    next: u32,
    next_order: u64,
}

impl MineTrackerResource {
    fn alloc_order(&mut self) -> u64 {
        let id = self.next_order;
        self.next_order = self.next_order.wrapping_add(1);
        id
    }
}

fn ensure_tracker(world: &mut World) {
    if !world.contains_resource::<MineTrackerResource>() {
        world.insert_resource(MineTrackerResource::default());
    }
}

fn take_mine_identity(world: &mut World) -> Result<u32, CombatError> {
    ensure_tracker(world);
    let live_wires: BTreeSet<u32> = world
        .iter_entities()
        .filter_map(|e| e.get::<DeployedMineComponent>().map(|m| m.entity))
        .collect();
    let mut tracker = world.resource_mut::<MineTrackerResource>();
    for _ in 0..=DEPLOYED_SPAN {
        let entity = DEPLOYED_FIRST + tracker.next % DEPLOYED_SPAN;
        tracker.next = tracker.next.wrapping_add(1);
        if !live_wires.contains(&entity) {
            return Ok(entity);
        }
    }
    Err(CombatError::MineFault(
        "deployed mine identity pool exhausted".to_owned(),
    ))
}

fn despawn_mine_wire(world: &mut World, wire: u32) {
    let to_despawn: Vec<Entity> = world
        .iter_entities()
        .filter_map(|e| {
            e.get::<DeployedMineComponent>()
                .is_some_and(|m| m.entity == wire)
                .then_some(e.id())
        })
        .collect();
    for entity in to_despawn {
        let _ = world.despawn(entity);
    }
}

/// The world hit of a contract-carrying thrown model: deploy the actor
/// as an ECS entity in `world`. A previous mine of the same deploying
/// body is retired first, so one body never has two live actors.
pub(crate) fn deploy_mine_ecs(
    world: &mut World,
    spawn: &ActorSpawn,
    deployer: MineDeployer,
    point: [f64; 3],
    normal: [f64; 3],
    tick: u32,
) -> Result<u32, CombatError> {
    let wire = take_mine_identity(world)?;
    let MineDeployer {
        owner,
        body,
        team,
        skin,
    } = deployer;
    let old_wire = world
        .iter_entities()
        .filter_map(|e| e.get::<DeployedMineComponent>())
        .find(|mine| mine.body == body)
        .map(|mine| mine.entity);
    if let Some(old) = old_wire {
        despawn_mine_wire(world, old);
    }
    let contract = &spawn.contract;
    let normal = unit_normal(normal).unwrap_or([0.0, 1.0, 0.0]);
    let position = std::array::from_fn(|axis| point[axis] + normal[axis] * SURFACE_OFFSET);
    let ready = tick.saturating_add(arming_frames(contract));
    let spawn_order = world.resource_mut::<MineTrackerResource>().alloc_order();
    let mine_entity = world
        .spawn((
            DeployedMineComponent {
                entity: wire,
                owner,
                body,
                team,
                skin,
                position,
                normal,
                ready,
                definition: spawn.definition,
                script: spawn.script,
                contract: *contract,
                spawn_order,
                host: None,
                baseline: None,
                presentation_pending: true,
                startup_owner: None,
                receiver: None,
                receiver_yaw: 0,
                receiver_pitch: 0,
                solid_wall: false,
                generation: Entity::PLACEHOLDER,
            },
            crate::room_script_world::components::ScriptVitalsComponent {
                // The authored HealthPool value. The presentation VM is
                // deliberately never advanced, so the room's native damage
                // path owns this pool.
                vitals: crate::vitals::Vitals::new(contract.health, 0.0, 0.0),
                death_source: None,
            },
        ))
        .id();
    world
        .get_mut::<DeployedMineComponent>(mine_entity)
        .expect("just-spawned mine actor")
        .generation = mine_entity;
    Ok(wire)
}

/// Arm presentations for every deployed actor whose deploy tick carried no
/// spatial frame. `RoomSimulation::room_script_requests` calls this once per
/// tick before draining outboxes, so a deploy inside the projectile relaunch
/// stage arms on the first tick the settle pipeline runs and never later.
pub(crate) fn pending_presentation_mines(world: &World) -> Vec<u32> {
    let mut wires: Vec<_> = world
        .iter_entities()
        .filter_map(|e| {
            let mine = e.get::<DeployedMineComponent>()?;
            mine.presentation_pending.then_some(mine.entity)
        })
        .collect();
    wires.sort_unstable();
    wires
}

/// One ECS scan pass per room tick: owner guards, arming, the trigger scan
/// and the poison accumulator. Returns the settlements the room applies
/// through the combat pipeline this tick. Detonations record their terminal
/// outcome straight into the events outbox.
pub(crate) fn step_mines_ecs(
    world: &mut World,
    tick: u32,
    targets: Targets<'_>,
    wall: Wall<'_>,
    live: Live<'_>,
) -> Result<Vec<MineHit>, CombatError> {
    ensure_tracker(world);
    if world.resource::<MineTrackerResource>().last_step == Some(tick) {
        return Ok(Vec::new());
    }
    // Outcomes are scoped to the tick that recorded them. The room's damage
    // channels run before and after this step inside one tick (input-stage
    // hitscan precedes it; the mine step and the projectile stage follow), so
    // the queue keeps every record of the current tick — the delivery pass at
    // the end of this tick reads them — and drops anything older. A wire
    // reuse can never misattribute a stale record.
    if let Some(mut events) =
        world.get_resource_mut::<super::ecs_resources::RoomEventsOutboxResource>()
    {
        events.mine_outcomes.retain(|o| o.frame >= tick);
    }
    world.resource_mut::<MineTrackerResource>().last_step = Some(tick);

    // A replaced or departed body and a team change retire the actor;
    // death alone does not, so a mine waits out its owner's death.
    let stale_mines: Vec<Entity> = world
        .iter_entities()
        .filter_map(|e| {
            let mine = e.get::<DeployedMineComponent>()?;
            live(mine.owner)
                .is_none_or(|(body, team)| body != mine.body || team != mine.team)
                .then_some(e.id())
        })
        .collect();
    for entity in stale_mines {
        let _ = world.despawn(entity);
    }

    let stale_poisons: Vec<Entity> = world
        .iter_entities()
        .filter_map(|e| {
            let drop = e.get::<MinePoisonComponent>()?;
            (live(drop.owner) != Some((drop.body, drop.team))).then_some(e.id())
        })
        .collect();
    for entity in stale_poisons {
        let _ = world.despawn(entity);
    }

    let mut mines: Vec<(Entity, DeployedMineComponent)> = world
        .iter_entities()
        .filter_map(|e| Some((e.id(), e.get::<DeployedMineComponent>()?.clone())))
        .collect();
    mines.sort_by_key(|(_, m)| m.spawn_order);

    let detonated: Vec<(Entity, DeployedMineComponent)> = mines
        .into_iter()
        .filter(|(_, mine)| tick >= mine.ready && triggered(mine, targets, wall))
        .collect();

    let mut settlement = Vec::new();
    for (mine_ecs, mine) in detonated {
        record_mine_end(world, &mine, MineEndKind::Triggered, tick);
        let _ = world.despawn(mine_ecs);
        for (target, pose) in targets(mine.team) {
            if target == mine.owner {
                continue;
            }
            if !in_volume(&mine.position, pose, wall, mine.contract.poison_radius) {
                continue;
            }
            let replaced: Vec<Entity> = world
                .iter_entities()
                .filter_map(|e| {
                    let drop = e.get::<MinePoisonComponent>()?;
                    (drop.body == mine.body && drop.target == target).then_some(e.id())
                })
                .collect();
            for entity in replaced {
                let _ = world.despawn(entity);
            }
            let spawn_order = world.resource_mut::<MineTrackerResource>().alloc_order();
            world.spawn(MinePoisonComponent {
                owner: mine.owner,
                body: mine.body,
                target,
                team: mine.team,
                remaining: mine.contract.duration,
                rate: mine.contract.total / mine.contract.duration,
                pending: 0.0,
                tags: mine.contract.tags,
                loadout: mine.contract.loadout,
                spawn_order,
            });
        }
    }

    // The accepted lane's integer-pulse accumulator: the hit notice
    // carries whole numbers, so sub-point increments are held.
    let mut poison_entities: Vec<(u64, Entity)> = world
        .iter_entities()
        .filter_map(|e| Some((e.get::<MinePoisonComponent>()?.spawn_order, e.id())))
        .collect();
    poison_entities.sort_by_key(|(order, _)| *order);

    let mut done = Vec::new();
    for (_, entity) in poison_entities {
        let Some(mut drop) = world.get_mut::<MinePoisonComponent>(entity) else {
            continue;
        };
        if !targets(drop.team)
            .iter()
            .any(|(target_wire, _)| *target_wire == drop.target)
            || live(drop.owner).is_none()
        {
            done.push(entity);
            continue;
        }
        let duration = (FRAME_MS as f64) / 1_000.0;
        let duration = duration.min(drop.remaining);
        drop.pending += drop.rate * duration;
        drop.remaining -= duration;
        let mut amount = (drop.pending + 1e-9).floor();
        if drop.remaining <= 1e-9 {
            amount = drop.pending;
        }
        if amount > 1e-9 {
            drop.pending -= amount;
            settlement.push(MineHit {
                source: drop.owner,
                team: drop.team,
                target: drop.target,
                distance: MIN_SPLASH_DISTANCE,
                amount,
                tags: drop.tags,
                loadout: drop.loadout,
            });
        }
        if drop.remaining <= 1e-9 {
            done.push(entity);
        }
    }
    for entity in done {
        let _ = world.despawn(entity);
    }
    Ok(settlement)
}

/// Live deployed mine entities in deterministic spawn order.
pub(crate) fn live_mines_ecs(world: &World) -> Vec<DeployedMine> {
    let mut mines: Vec<(u64, DeployedMine)> = world
        .iter_entities()
        .filter_map(|e| {
            let mine = e.get::<DeployedMineComponent>()?;
            Some((
                mine.spawn_order,
                DeployedMine {
                    entity: mine.entity,
                    generation: e.id(),
                    definition: mine.definition,
                    script: mine.script,
                    position: mine.position,
                    normal: mine.normal,
                    ready: mine.ready,
                    owner: mine.owner,
                    team: mine.team,
                    skin: mine.skin,
                },
            ))
        })
        .collect();
    mines.sort_by_key(|(order, _)| *order);
    mines.into_iter().map(|(_, mine)| mine).collect()
}

/// Rebind deployed mines and active poison clouds when a body transfers
/// ownership without a hero swap (e.g. MEKA eject / recall).
pub(crate) fn transfer_body_mines_ecs(world: &mut World, old_body: u32, new_body: u32) {
    let entities: Vec<Entity> = world
        .iter_entities()
        .filter_map(|e| {
            let is_mine = e
                .get::<DeployedMineComponent>()
                .is_some_and(|m| m.body == old_body);
            let is_poison = e
                .get::<MinePoisonComponent>()
                .is_some_and(|p| p.body == old_body);
            (is_mine || is_poison).then_some(e.id())
        })
        .collect();
    for entity in entities {
        if let Some(mut mine) = world.get_mut::<DeployedMineComponent>(entity) {
            if mine.body == old_body {
                mine.body = new_body;
            }
            if mine.owner == old_body {
                mine.owner = new_body;
            }
        }
        if let Some(mut poison) = world.get_mut::<MinePoisonComponent>(entity) {
            if poison.body == old_body {
                poison.body = new_body;
            }
        }
    }
}

/// A replaced or removed body retires the mine and poison entities it deployed.
pub(crate) fn retire_body_mines_ecs(world: &mut World, body: u32) {
    let to_despawn: Vec<Entity> = world
        .iter_entities()
        .filter_map(|e| {
            let is_mine = e
                .get::<DeployedMineComponent>()
                .is_some_and(|m| m.body == body);
            let is_poison = e
                .get::<MinePoisonComponent>()
                .is_some_and(|p| p.body == body);
            (is_mine || is_poison).then_some(e.id())
        })
        .collect();
    for entity in to_despawn {
        let _ = world.despawn(entity);
    }
}

/// Clear all deployed mine and poison entities and reset tracker state.
pub(crate) fn clear_mines_ecs(world: &mut World) {
    let to_despawn: Vec<Entity> = world
        .iter_entities()
        .filter_map(|e| {
            (e.get::<DeployedMineComponent>().is_some() || e.get::<MinePoisonComponent>().is_some())
                .then_some(e.id())
        })
        .collect();
    for entity in to_despawn {
        let _ = world.despawn(entity);
    }
    world.insert_resource(MineTrackerResource::default());
}

/// The room's mine-scan clock in simulation milliseconds: the room frame
/// of the last mine step on the command-frame grid the authored timings
/// use (`0` before the first step). Delivery measures the deployable
/// terminal display hold on this clock, never on pass counts.
pub(crate) fn mine_clock_ms(world: &World) -> u64 {
    world
        .get_resource::<MineTrackerResource>()
        .and_then(|tracker| tracker.last_step)
        .unwrap_or(0) as u64
        * FRAME_MS
}

/// Test-support: move the mine-scan clock to an absolute millisecond value
/// without a full room step, so the delivery display window can be driven
/// deterministically (tick-quantised, like the production clock).
#[cfg(test)]
pub(crate) fn fixture_clock(world: &mut World, clock_ms: u32) {
    ensure_tracker(world);
    world.resource_mut::<MineTrackerResource>().last_step = Some(clock_ms / FRAME_MS as u32);
}

/// Behavioural seams for the room's own tests.
#[cfg(test)]
pub(crate) fn mine_census_ecs(world: &World) -> (usize, usize) {
    let mines = world
        .iter_entities()
        .filter(|e| e.get::<DeployedMineComponent>().is_some())
        .count();
    let poisons = world
        .iter_entities()
        .filter(|e| e.get::<MinePoisonComponent>().is_some())
        .count();
    (mines, poisons)
}

/// The authored arming delay, rounded up to whole 16 ms frames.
pub(crate) fn arming_frames(contract: &MineContract) -> u32 {
    ((contract.arm * 1_000.0) / (FRAME_MS as f64)).ceil() as u32
}

/// Any hostile capsule inside the trigger radius on a clear line.
fn triggered(mine: &DeployedMineComponent, targets: Targets<'_>, wall: Wall<'_>) -> bool {
    targets(mine.team).into_iter().any(|(target, pose)| {
        target != mine.owner && in_volume(&mine.position, pose, wall, mine.contract.trigger_radius)
    })
}

/// Capsule surface distance inside `radius` with a clear line from the mine,
/// on the room's own hurt-volume and solid-world primitives (the reference
/// `capsule_visible` shape: surface distance plus a sight reach that already
/// excludes the capsule radius).
fn in_volume(point: &[f64; 3], pose: HurtPose, wall: Wall<'_>, radius: f64) -> bool {
    let Some(surface) = pose.nearest_surface(*point, *point) else {
        return false;
    };
    if surface.distance > radius {
        return false;
    }
    surface
        .visible::<std::convert::Infallible>(|toward, reach| Ok(wall(*point, toward, reach, 0.0)))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_combat::impact_mine::tests::RELOCATED as CONTRACT;

    use crate::game_hitscan::TargetPose;

    fn pose(at: [f64; 3]) -> HurtPose {
        TargetPose {
            feet: at,
            height: 0.64,
            radius: 0.32,
            eye: 1.56,
        }
        .into()
    }

    fn clear_wall(
        _origin: [f64; 3],
        _direction: [f64; 3],
        _reach: f64,
        _radius: f64,
    ) -> Option<f64> {
        None
    }

    fn owner(body: u32, team: u8) -> impl Fn(u32) -> Option<(u32, u8)> {
        move |_| Some((body, team))
    }

    #[derive(Default)]
    struct MineWorld(World);

    impl MineWorld {
        fn deploy(
            &mut self,
            spawn: &ActorSpawn,
            deployer: MineDeployer,
            point: [f64; 3],
            normal: [f64; 3],
            tick: u32,
        ) -> Result<u32, CombatError> {
            deploy_mine_ecs(&mut self.0, spawn, deployer, point, normal, tick)
        }

        fn step(
            &mut self,
            tick: u32,
            targets: Targets<'_>,
            wall: Wall<'_>,
            live: Live<'_>,
        ) -> Result<Vec<MineHit>, CombatError> {
            step_mines_ecs(&mut self.0, tick, targets, wall, live)
        }

        fn live(&self) -> Vec<DeployedMine> {
            live_mines_ecs(&self.0)
        }

        fn retire_body(&mut self, body: u32) {
            retire_body_mines_ecs(&mut self.0, body);
        }

        fn census(&self) -> (usize, usize) {
            mine_census_ecs(&self.0)
        }
    }

    fn deploy(room: &mut MineWorld, body: u32, team: u8, point: [f64; 3], tick: u32) {
        deploy_with_normal(room, body, team, point, [0.0, 1.0, 0.0], tick);
    }

    fn deploy_with_normal(
        room: &mut MineWorld,
        body: u32,
        team: u8,
        point: [f64; 3],
        normal: [f64; 3],
        tick: u32,
    ) {
        room.deploy(
            &ActorSpawn {
                definition: CONTRACT.deploy_definition,
                script: CONTRACT.deploy_script,
                contract: CONTRACT,
            },
            MineDeployer {
                owner: 1,
                body,
                team,
                skin: SkinTheme::default(),
            },
            point,
            normal,
            tick,
        )
        .expect("deploy");
    }

    /// The actor's local up as the movement block's yaw/pitch present it:
    /// the same convention as the repo's `direction_for_angles`, read for
    /// the up axis instead of the forward one.
    fn up_vector(angles: (i32, i32)) -> [f64; 3] {
        let (yaw, pitch) = angles;
        let (y_sin, y_cos) = (f64::from(yaw) * ANGLE_STEP).sin_cos();
        let (p_sin, p_cos) = (f64::from(pitch) * ANGLE_STEP).sin_cos();
        [p_sin * y_sin, p_cos, p_sin * y_cos]
    }

    fn assert_up(angles: (i32, i32), expected: [f64; 3]) {
        let up = up_vector(angles);
        for (axis, want) in up.iter().zip(expected) {
            assert!(
                (axis - want).abs() < 5.0e-4,
                "up {up:?} does not follow the surface normal {expected:?} \
                 within 16-bit angle quantization"
            );
        }
    }

    #[test]
    fn the_flat_floor_keeps_the_accepted_zero_angles() {
        assert_eq!(surface_angles([0.0, 1.0, 0.0]), (0, 0));
        let mut room = MineWorld::default();
        deploy(&mut room, 7, 0, [0.0, 0.0, 0.0], 100);
        assert_eq!(room.live()[0].normal, [0.0, 1.0, 0.0]);
    }

    #[test]
    fn a_wall_normal_maps_to_a_horizontal_local_up() {
        assert_eq!(surface_angles([0.0, 0.0, 1.0]), (0, 16384));
        assert_eq!(surface_angles([1.0, 0.0, 0.0]), (16384, 16384));
        assert_eq!(surface_angles([-1.0, 0.0, 0.0]), (-16384, 16384));
        assert_eq!(surface_angles([0.0, 0.0, -1.0]), (32768, 16384));
        assert_up(surface_angles([1.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
        assert_up(surface_angles([0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]);
        assert_up(surface_angles([-1.0, 0.0, 0.0]), [-1.0, 0.0, 0.0]);
        assert_up(surface_angles([0.0, 0.0, -1.0]), [0.0, 0.0, -1.0]);
    }

    #[test]
    fn an_oblique_normal_maps_stably_across_the_full_tilt_range() {
        for tilt in [0.1, 1.0, 45.0, 89.9_f64] {
            let rad = tilt.to_radians();
            let normal = [0.0, rad.cos(), rad.sin()];
            assert_up(surface_angles(normal), normal);
        }
        let mut room = MineWorld::default();
        deploy_with_normal(&mut room, 7, 0, [1.0, 2.0, 3.0], [0.0, 2.0, 0.0], 100);
        assert_eq!(
            room.live()[0].normal,
            [0.0, 1.0, 0.0],
            "the stored attach normal is unit-length whatever the hit reported"
        );
        assert_eq!(
            room.live()[0].position,
            [1.0, 2.0 + SURFACE_OFFSET, 3.0],
            "the control: a flat floor keeps the accepted 0.02 m offset"
        );
        // Wall and floor use the same authored-reference standoff.
        deploy_with_normal(&mut room, 8, 0, [1.0, 2.0, 3.0], [0.0, 0.0, -1.0], 110);
        assert_eq!(
            room.live().last().expect("wall mine").position,
            [1.0, 2.0, 3.0 - SURFACE_OFFSET],
            "the wall offset runs outward from the struck surface"
        );
        deploy_with_normal(
            &mut room,
            9,
            0,
            [0.0, 0.0, 0.0],
            [
                0.0,
                -std::f64::consts::FRAC_1_SQRT_2,
                std::f64::consts::FRAC_1_SQRT_2,
            ],
            120,
        );
        let slope = room.live().last().expect("slope mine").position;
        // For n = (0, -√2/2, +√2/2): the outward distance is (z − y)·√2/2,
        // the tangential component along the face is (z + y)·√2/2.
        assert!(
            (slope[0]).abs() < 1e-12
                && ((slope[1] + slope[2]) * std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12,
            "the slope placement is purely along the outward normal: {slope:?}"
        );
        let outward = (slope[2] - slope[1]) * std::f64::consts::FRAC_1_SQRT_2;
        assert!(
            (outward - SURFACE_OFFSET).abs() < 1e-12,
            "the slope keeps the reference standoff: {slope:?}"
        );
    }

    #[test]
    fn the_ceiling_flips_upside_down_without_yaw_jitter() {
        let straight = surface_angles([0.0, -1.0, 0.0]);
        assert_eq!(straight.1, 32768, "a full flip is 180 degrees of pitch");
        assert_up(straight, [0.0, -1.0, 0.0]);
        // Normals grazing straight down keep the flip: cos(pitch) saturates,
        // so the orientation stays continuous across the degenerate axis
        // even though the projection-derived yaw itself swings to the
        // perpendicular (up = [sin(pitch)·sin(yaw), cos(pitch),
        // sin(pitch)·cos(yaw)] with sin(pitch) ≈ 0).
        for lean in [-1.0e-3, 1.0e-3] {
            let near = surface_angles([lean, -1.0, 0.0]);
            assert!(
                (f64::from(near.1) - 32768.0).abs() <= 16.0,
                "{near:?} must stay within the tilt's arc of the flip"
            );
            let length = (lean * lean + 1.0).sqrt();
            assert_up(near, [lean / length, -1.0 / length, 0.0]);
        }
        let mut room = MineWorld::default();
        deploy_with_normal(&mut room, 7, 0, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 100);
        assert_eq!(
            room.live()[0].normal,
            [0.0, 1.0, 0.0],
            "a degenerate contact normal falls back to the floor"
        );
        deploy_with_normal(&mut room, 8, 0, [0.0, 4.0, 0.0], [0.0, -1.0, 0.0], 110);
        assert_eq!(
            room.live().last().expect("ceiling mine").position,
            [0.0, 4.0 - SURFACE_OFFSET, 0.0],
            "the ceiling spawn is offset below the struck face"
        );
    }

    #[test]
    fn a_relocated_mine_arms_on_the_authored_wait_and_never_earlier() {
        let mut room = MineWorld::default();
        deploy(&mut room, 7, 0, [0.0, 0.0, 0.0], 100);
        // The contract arms at 1.008 s: 63 frames on the 16 ms grid.
        let hostile = |_: u8| vec![(9, pose([0.0, 0.0, 2.0]))];
        let hits = room
            .step(
                100 + arming_frames(&CONTRACT) - 1,
                &hostile,
                &clear_wall,
                &owner(7, 0),
            )
            .unwrap();
        assert!(hits.is_empty(), "arming gate holds the trigger");
        assert_eq!(room.census(), (1, 0));
        let hits = room
            .step(
                100 + arming_frames(&CONTRACT),
                &hostile,
                &clear_wall,
                &owner(7, 0),
            )
            .unwrap();
        assert!(hits.is_empty(), "the poison starts undrained");
        assert_eq!(room.census(), (0, 1), "trigger removes the actor");
    }

    #[test]
    fn a_triggered_mine_keeps_the_trigger_record_through_later_damage() {
        use crate::game_combat::ecs_resources::RoomEventsOutboxResource;
        use crate::vitals::Death;
        let mut room = MineWorld::default();
        deploy(&mut room, 7, 0, [0.0, 0.0, 0.0], 100);
        let wire = room.live()[0].entity;
        let hostile = |_: u8| vec![(9, pose([0.0, 0.0, 2.0]))];
        let hits = room
            .step(
                100 + arming_frames(&CONTRACT),
                &hostile,
                &clear_wall,
                &owner(7, 0),
            )
            .unwrap();
        assert!(hits.is_empty(), "the trigger step settles nothing yet");
        assert_eq!(room.census(), (0, 1), "trigger retires the actor");
        let recorded = room
            .0
            .resource::<RoomEventsOutboxResource>()
            .mine_outcomes
            .clone();
        assert_eq!(recorded.len(), 1, "the trigger records one terminal");
        assert_eq!(recorded[0].end.kind, MineEndKind::Triggered);
        assert!(
            recorded[0].end_callouts.is_empty(),
            "control: an actor without a presenter records no authored callouts"
        );
        // Trigger removes the actor at once: damage arriving later cannot
        // add (or flip) the terminal record for the same generation.
        let dealt = damage_mine_ecs(
            &mut room.0,
            wire,
            500.0,
            9,
            Some(1),
            false,
            Death {
                time: 0.0,
                frame: 100 + arming_frames(&CONTRACT),
                killer: 9,
            },
        );
        assert_eq!(dealt, 0.0, "the actor is gone before damage can land");
        let after = room
            .0
            .resource::<RoomEventsOutboxResource>()
            .mine_outcomes
            .clone();
        assert_eq!(after.len(), 1, "the late damage adds no second record");
        assert_eq!(
            after[0].end.kind,
            MineEndKind::Triggered,
            "the first terminal record wins for the generation"
        );
    }

    #[test]
    fn the_first_pulse_is_integer_and_the_window_settles_the_total() {
        let mut room = MineWorld::default();
        deploy(&mut room, 7, 0, [0.0, 0.0, 0.0], 100);
        let hostile = |_: u8| vec![(9, pose([0.0, 0.0, 2.0]))];
        let ready = 100 + arming_frames(&CONTRACT);
        room.step(ready, &hostile, &clear_wall, &owner(7, 0))
            .unwrap();
        let mut settled = Vec::new();
        for frame in ready + 1..ready + 400 {
            let hits = room
                .step(frame, &hostile, &clear_wall, &owner(7, 0))
                .unwrap();
            if !hits.is_empty() {
                settled.push((frame, hits[0].amount));
            }
        }
        assert_eq!(settled[0].1, 1.0, "the accumulator reports whole points");
        let settled_total = settled.iter().map(|(_, amount)| amount).sum::<f64>();
        assert!(
            (settled_total - CONTRACT.total).abs() < 1e-6,
            "the window settles the authored total: {settled_total}"
        );
        assert_eq!(room.census(), (0, 0), "the window drains the poison out");
    }

    #[test]
    fn a_replaced_or_reteammed_owner_retires_the_mine_and_its_poison() {
        let mut room = MineWorld::default();
        deploy(&mut room, 7, 0, [0.0, 0.0, 0.0], 100);
        let hostile = |_: u8| vec![(9, pose([0.0, 0.0, 2.0]))];
        let ready = 100 + arming_frames(&CONTRACT);
        room.step(ready, &hostile, &clear_wall, &owner(7, 0))
            .unwrap();
        // A replaced body retires the poison mid-window.
        let hits = room
            .step(ready + 1, &hostile, &clear_wall, &owner(8, 0))
            .unwrap();
        assert!(hits.is_empty());
        assert_eq!(room.census(), (0, 0));
        // A team change retires the actor before it arms.
        deploy(&mut room, 9, 0, [0.0, 0.0, 0.0], 200);
        room.step(201, &hostile, &clear_wall, &owner(9, 1)).unwrap();
        assert_eq!(room.census(), (0, 0));
    }

    #[test]
    fn a_second_throw_replaces_the_first_actor() {
        let mut room = MineWorld::default();
        deploy(&mut room, 7, 0, [0.0, 0.0, 0.0], 100);
        deploy(&mut room, 7, 0, [4.0, 0.0, 4.0], 120);
        assert_eq!(room.census(), (1, 0));
        assert_eq!(room.live().len(), 1);
        assert_eq!(
            room.live()[0].position,
            [4.0, 0.02, 4.0],
            "the surface offset rides the deployed position"
        );
    }

    #[test]
    fn a_wall_between_mine_and_target_blocks_trigger_and_poison() {
        let mut room = MineWorld::default();
        deploy(&mut room, 7, 0, [0.0, 0.0, 0.0], 100);
        let hostile = |_: u8| vec![(9, pose([0.0, 0.0, 2.0]))];
        let blocked = |_: [f64; 3], _: [f64; 3], _: f64, _: f64| Some(1.0);
        room.step(200, &hostile, &blocked, &owner(7, 0)).unwrap();
        assert_eq!(
            room.census(),
            (1, 0),
            "the wall keeps the mine armed and idle"
        );
    }

    #[test]
    fn identities_recycle_the_block_in_order() {
        let mut room = MineWorld::default();
        deploy(&mut room, 7, 0, [0.0, 0.0, 0.0], 100);
        assert_eq!(room.live()[0].entity, DEPLOYED_FIRST);
        room.retire_body(7);
        deploy(&mut room, 7, 0, [0.0, 0.0, 0.0], 120);
        assert_eq!(room.live()[0].entity, DEPLOYED_FIRST + 1);
        assert_eq!(room.live()[0].definition, CONTRACT.deploy_definition);
        assert_eq!(room.live()[0].team, 0);
    }

    #[test]
    fn standalone_actor_wires_are_outside_all_predicted_leases() {
        let mut room = MineWorld::default();
        deploy(&mut room, 7, 0, [0.0; 3], 100);
        let wire = room.live()[0].entity;
        assert_eq!(wire >> 29, 6, "standalone actors use the server namespace");
        assert_eq!((DEPLOYED_FIRST + DEPLOYED_SPAN - 1) >> 29, wire >> 29);
        let leases = crate::game_projectiles::ProjectileLeases::new(0, 0, [1]).unwrap();
        assert_ne!(Some(wire), leases.entity(1, 0, 0));
    }
}
