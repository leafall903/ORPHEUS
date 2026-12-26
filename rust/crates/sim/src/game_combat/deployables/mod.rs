//! Generic room-authoritative pets (`STUStatescriptStatePet`) and projectile
//! impact deployables (`ImpactSpawn` / `m_49CBA3BC`) driven directly by retail
//! 1.74 entity definitions and StateScript graphs.

pub(super) use super::{BotState, DuplicateStateComponent, PlayerBodyState, SoulAnchorComponent};

use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

mod amplification;
mod barriers;
mod burn_zones;
mod companion;
pub(crate) mod receivers;

#[cfg(test)]
pub use burn_zones::PersistentBurnZone;
mod fuse;
mod motion;
mod pet_model_attachment;
mod proximity;
mod remote_control;
mod sight_queries;

use bevy_ecs::entity::Entity;
use serde_json::Value as Json;

use super::{RoomScriptRequest, RoomSimulation, RoomSpatialFrame, Stun, Vec3};
use crate::{
    game_body::yaw_rotation,
    game_projectiles::ImpactSpawn,
    match_scene::{HERO_BIT, team_filter_component},
    script_expr::{self, EmptyContext, valid_entity},
    script_graph::{GraphStore, asset_guid, graph_asset_index},
    script_init::{Component, MAX_INIT_WORK, PlayScript, ReportedShot, Root, Site},
    script_wire::{Value, Variables},
    vitals::{Death, Vitals},
    world::{Create, EntityUpdate, Movement, Operation},
};

pub(super) const FIRST_PET_WIRE: u32 = 0xc008_0000;
const PET_WIRE_SPAN: u32 = 0x0008_0000;
const FIRST_DEPLOYABLE_WIRE: u32 = 0xc010_0000;
const DEPLOYABLE_WIRE_SPAN: u32 = 0x0008_0000;
const MAX_DEPLOYABLES_PER_OWNER: usize = 24;
const SCRIPTLESS_DEPLOYABLE_TICKS: u32 = 62 * 20; // 20s default lifetime when no script expires it
const SCRIPTED_DEPLOYABLE_MAX_TICKS: u32 = 62 * 600; // 10m safety cap so permanent deployables stay active until destroyed/replaced
const STUN_DURATION_VAR: u64 = 0x0d80_0000_0000_00d7;

static NEXT_PET_WIRE: AtomicU32 = AtomicU32::new(0);
static NEXT_DEPLOYABLE_WIRE: AtomicU32 = AtomicU32::new(0);

pub fn next_pet_wire_id() -> u32 {
    let seq = NEXT_PET_WIRE.fetch_add(1, Ordering::Relaxed) % PET_WIRE_SPAN;
    FIRST_PET_WIRE | seq
}

pub(super) fn next_deployable_wire_id() -> u32 {
    let seq = NEXT_DEPLOYABLE_WIRE.fetch_add(1, Ordering::Relaxed) % DEPLOYABLE_WIRE_SPAN;
    FIRST_DEPLOYABLE_WIRE | seq
}

pub(crate) fn request_retirement(world: &mut bevy_ecs::world::World, subject: Entity) -> bool {
    if let Some(mut pet) = world.get_mut::<RoomPet>(subject) {
        pet.retirement_requested = true;
        return true;
    }
    if let Some(mut dep) = world.get_mut::<RoomDeployable>(subject) {
        dep.retirement_requested = true;
        return true;
    }
    false
}

pub(crate) fn pet_wire_and_team(
    world: &bevy_ecs::world::World,
    subject: Entity,
) -> Option<(u32, u8)> {
    let pet = world.get::<RoomPet>(subject)?;
    let actors =
        world.get_resource::<crate::game_combat::ecs_resources::RoomActorsIndexResource>()?;
    let wire = actors
        .pet_entities
        .iter()
        .find_map(|(&wire, &entity)| (entity == subject).then_some(wire))?;
    Some((wire, pet.team))
}

/// Extract an authored stun duration in simulation ticks from a `PlayScript`
/// invocation targeting a stun control graph declaring `STUN_DURATION_VAR`.
pub fn extract_play_script_stun_ticks(graphs: &GraphStore, request: &PlayScript) -> Option<u32> {
    let entries = graphs
        .graph(request.graph)?
        .fields
        .get("m_publicSchema")?
        .get("m_entries")?
        .as_array()?;
    let schema_row = entries
        .iter()
        .find(|row| row.get("m_0D09D2D9").and_then(asset_guid) == Some(STUN_DURATION_VAR))?;
    let override_seconds = request
        .overrides
        .iter()
        .find(|(id, _)| *id == STUN_DURATION_VAR)
        .and_then(|(_, val)| match *val {
            Value::Float(v) => Some(v),
            Value::Integer(v) => Some(v as f64),
            _ => None,
        });
    let seconds = override_seconds.or_else(|| {
        let val = script_expr::evaluate(schema_row.get("m_value")?, &mut EmptyContext).ok()?;
        match val {
            Value::Float(v) => Some(v),
            Value::Integer(v) => Some(v as f64),
            _ => None,
        }
    })?;
    Stun::from_seconds(seconds).map(|stun| stun.ticks)
}

#[derive(Clone)]
pub struct BarrierProbeEntry {
    pub(super) wire: u32,
    pub(super) definition: u64,
    pub(super) is_pet: bool,
    pub(super) team: u8,
    pub(super) solid_wall: bool,
    pub(super) attached_barrier: bool,
    pub(super) has_proximity: bool,
    pub(super) max_health: f64,
    pub(super) position: Vec3,
    pub(super) yaw: i32,
    pub(super) pitch: i32,
    pub(super) local_offset: Option<Vec3>,
    pub(super) receiver: Option<Arc<receivers::ReceiverShape>>,
}

#[derive(bevy_ecs::component::Component)]
pub(crate) struct RoomPet {
    pub(super) owner: u32,
    pub(super) authored_owner: Option<u32>,
    pub(super) owner_component: bool,
    pub(super) actor_flags: u64,
    pub(super) ecs_entity: Entity,
    pub(super) team: u8,
    pub(super) definition: u64,
    pub(super) attach: Option<u32>,
    pub(super) local_offset: Option<Vec3>,
    pub(super) position: Vec3,
    pub(super) velocity: Vec3,
    pub(super) yaw: i32,
    pub(super) pitch: i32,
    pub(crate) vitals: Option<Vitals>,
    pub(super) create_components: (bool, bool),
    pub(super) with_create_movement: bool,
    pub(super) published_movement: bool,
    pub(super) hidden_by_script: bool,
    /// Solid world obstacle (e.g. Mei Ice Wall pillar) that blocks movement & shots for both teams.
    pub(super) solid_wall: bool,
    /// Optional parent pet wire ID for multi-pillar structures (e.g. Mei Ice Wall flanks).
    pub(super) parent_pet: Option<u32>,
    /// Autonomous combat turret / companion (Torbj?rn Turret / Ashe B.O.B.) fire cooldown in ticks.
    pub(super) ai_fire_cooldown: u16,
    /// Opening charge ticks remaining for high-HP autonomous companions (B.O.B.).
    pub(super) charge_ticks: u16,
    pub(super) receiver: Option<Arc<receivers::ReceiverShape>>,
    pub(super) control_mover: Option<crate::mover::Mover>,
    pub(super) control_frame_offset: Option<i64>,
    pub(super) companion: Option<companion::Companion>,
    pub(super) relative_model_pose: Option<Movement>,
    pub(super) spawn_model_pose: Option<Movement>,
    pub(crate) component: Option<Component>,
    pub(super) retirement_requested: bool,
}

impl RoomPet {
    pub(in crate::game_combat) fn pet_owner(&self) -> Option<u32> {
        self.owner_component
            .then_some(self.authored_owner.unwrap_or(self.owner))
    }

    pub(super) fn presentation_movement(&self) -> Movement {
        self.control_mover
            .as_ref()
            .map(crate::mover::Mover::pose)
            .or_else(|| self.companion.as_ref().and_then(companion::Companion::pose))
            .or(self.relative_model_pose)
            .or(self.spawn_model_pose)
            .unwrap_or(Movement {
                position: self.position,
                yaw: self.yaw,
                ..Movement::default()
            })
    }

    pub(super) fn create(&self, wire: u32) -> Option<EntityUpdate> {
        let mut update = entity_create_update_ext(
            wire,
            self.team,
            self.actor_flags,
            self.definition,
            self.attach,
            self.position,
            self.yaw,
            self.local_offset,
            self.vitals.as_ref(),
            self.create_components,
            self.pet_owner(),
            self.with_create_movement && !self.hidden_by_script,
        )?;
        if self.hidden_by_script {
            if let Some(Operation::Create(create)) = &mut update.operation {
                create.flags &= !crate::world::WITH_TRANSFORM;
            }
        }
        if let Some(pose) = self
            .relative_model_pose
            .or(self.spawn_model_pose)
            .filter(|_| !self.hidden_by_script)
        {
            if let Some(Operation::Create(create)) = &mut update.operation {
                create.position = pose.position.map(|axis| axis as f32);
                create.rotation = [0.0, 0.0, 0.0, 1.0];
                create.movement_parent = pose.parent.map(|(entity, _)| entity);
                create.movement = Some(pose);
            }
        }
        Some(update)
    }

    fn observe_script_hidden(&mut self, hidden: bool) {
        if self.hidden_by_script && !hidden && self.attach.is_none() {
            self.published_movement = true;
        }
        self.hidden_by_script = hidden;
    }
}

fn resolve_entity_vitals(
    graphs: Option<&GraphStore>,
    definition: u64,
    max_health: Option<f64>,
) -> (Option<Vitals>, bool) {
    if let Some(pools) = graphs
        .and_then(|g| {
            g.entity_body(definition)
                .or_else(|| g.bodies().get(&definition))
        })
        .and_then(|body| {
            crate::game_pools::authored_pools(graphs?, body)
                .ok()
                .flatten()
        })
        .filter(|pools| pools.total() > 0.0)
    {
        return (Some(pools.vitals()), true);
    }
    (
        max_health
            .filter(|hp| hp.is_finite() && *hp > 0.0)
            .map(|hp| Vitals::new(hp, 0.0, 0.0)),
        false,
    )
}

impl RoomSimulation {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn start_entity_vm_ecs(
        &mut self,
        ecs_entity: Entity,
        graphs: Arc<GraphStore>,
        mode: u64,
        entity: u32,
        owner: u32,
        team: u8,
        definition: u64,
        position: Vec3,
        tick: u32,
        spatial_frame: Option<Arc<RoomSpatialFrame>>,
        extra_graph: Option<u64>,
        allow_empty: bool,
        initial_vitals: Option<&Vitals>,
    ) -> Option<Component> {
        let mut graph_ids = Vec::new();
        let body_opt = graphs
            .entity_body(definition)
            .or_else(|| graphs.bodies().get(&definition));
        let mut has_script_comp = false;
        let mut hero = 0u64;
        if let Some(body) = body_opt {
            has_script_comp = body.components.contains("STUStatescriptComponent");
            if let Some(h) = body.hero.as_deref().and_then(orpheus_core::parse_guid) {
                hero = h;
            }
            for binding in &body.graphs {
                if let Some(gid) = binding.graph {
                    if graphs.graph(gid).is_some() && !graph_ids.contains(&gid) {
                        graph_ids.push(gid);
                    }
                }
            }
        } else if let Some(proj) = graphs.persistent_projectile(definition) {
            has_script_comp = proj.components.contains("STUStatescriptComponent");
            for binding in &proj.graphs {
                if let Some(gid) = binding.graph {
                    if graphs.graph(gid).is_some() && !graph_ids.contains(&gid) {
                        graph_ids.push(gid);
                    }
                }
            }
        }
        if hero == 0 {
            hero = self
                .actors_index()
                .players_by_wire
                .get(&owner)
                .and_then(|&e| self.world.get::<PlayerBodyState>(e))
                .map(|p| p.hero)
                .or_else(|| {
                    self.actors_index()
                        .by_wire
                        .get(&owner)
                        .and_then(|&e| self.world.get::<BotState>(e))
                        .map(|b| b.bot.spawn.hero)
                })
                .unwrap_or(0);
        }
        let extra_idx = extra_graph
            .and_then(graph_asset_index)
            .filter(|&gid| graphs.graph(gid).is_some());
        let extra_is_play_entry = extra_idx.is_some_and(|gid| {
            graphs.graph(gid).is_some_and(|g| {
                g.entries.iter().flatten().any(|&pos| {
                    g.node(pos)
                        .is_some_and(|n| n.runs_on_server() && n.class == "STU_BB4AC733")
                })
            })
        });
        if let Some(extra) = extra_idx.filter(|_| !extra_is_play_entry) {
            if !graph_ids.contains(&extra) {
                graph_ids.push(extra);
            }
        }
        if graph_ids.is_empty() && !has_script_comp && !allow_empty && !extra_is_play_entry {
            return None;
        }
        let roots: Vec<Root> = graph_ids
            .into_iter()
            .enumerate()
            .map(|(idx, gid)| Root::new((idx + 1) as u16, gid))
            .collect();
        let mut env =
            crate::room_script_world::components::ScriptEnvResource::new(Arc::clone(&graphs), mode);
        env.spatial_frame = spatial_frame;
        env.frame = tick;
        env.free_for_all = self.config().free_for_all;
        self.world.insert_resource(env);
        // An on-demand start must not reset the room's authoritative components
        // for an entity that was already admitted (its script subject, pose
        // and synced vitals survive from the spawn).
        if self
            .world
            .get::<crate::room_script_world::components::ScriptSubjectComponent>(ecs_entity)
            .is_none()
        {
            self.world.entity_mut(ecs_entity).insert((
                crate::room_script_world::components::ScriptSubjectComponent {
                    entity,
                    controller: 0,
                    owner,
                    hero,
                    body_definition: definition,
                    team: Some(team),
                    body_filter: 0,
                    pool_types_known: true,
                    dead: false,
                    placement_graphs: Vec::new(),
                    admits_velocity_ops: false,
                    admits_generic_runtime: true,
                    admits_generic_beam: true,
                    admits_dynamic_rigid_bodies_query: false,
                    admits_local_command_query: false,
                    in_transfer_startup: false,
                    controller_on_fire: false,
                    voice_variant_counter: 0,
                    voice_cooldowns: std::collections::BTreeMap::new(),
                },
                crate::room_script_world::components::ScriptPoseComponent {
                    position,
                    model_hardpoints: graphs
                        .entity_body(definition)
                        .and_then(|b| b.model_geometry(0)),
                    ..Default::default()
                },
                crate::room_script_world::components::ScriptVitalsComponent {
                    vitals: initial_vitals
                        .cloned()
                        .unwrap_or_else(|| Vitals::new(0.0, 0.0, 0.0)),
                    death_source: None,
                },
                crate::room_script_world::components::ScriptRequestsOutboxComponent::default(),
            ));
        } else if let Some(v) = initial_vitals.filter(|v| v.maximum() > 0.0) {
            if let Some(mut sv) = self
                .world
                .get_mut::<crate::room_script_world::components::ScriptVitalsComponent>(
                ecs_entity,
            ) {
                sv.vitals = v.clone();
            }
        }
        if self
            .world
            .get::<crate::room_script_world::components::ScriptTagsAndModsComponent>(ecs_entity)
            .is_none()
        {
            self.world.entity_mut(ecs_entity).insert(
                crate::room_script_world::components::ScriptTagsAndModsComponent::default(),
            );
        }
        let mut startup_vars = Variables::new();
        if let Some(v) = initial_vitals.filter(|v| v.maximum() > 0.0) {
            startup_vars.insert(
                crate::script_init::OWNER_HEALTH,
                crate::script_wire::Value::Float(v.total()),
            );
            startup_vars.insert(
                crate::script_init::HUD_HEALTH,
                crate::script_wire::Value::Float(v.total()),
            );
            startup_vars.insert(
                crate::script_init::HUD_MAX_HEALTH,
                crate::script_wire::Value::Float(v.maximum()),
            );
            startup_vars.insert(
                crate::script_init::ENTITY_MAX_HEALTH,
                crate::script_wire::Value::Float(v.maximum()),
            );
        }
        let mut host = crate::room_script_world::RoomScriptWorld::new(&mut self.world, ecs_entity);
        let mut comp = Component::start_with_public_schema(
            graphs,
            entity,
            startup_vars,
            roots,
            tick,
            &mut host,
            MAX_INIT_WORK,
        )
        .ok()?;
        if let Some(extra) = extra_idx.filter(|_| extra_is_play_entry) {
            let _ = comp.attach_target_subscript(extra, owner, &[], &mut host);
        }
        Some(comp)
    }

    /// A summoned pet whose body declares no authored script roots keeps no VM
    /// at spawn; a later play on the entity starts one on demand so the script
    /// still lands, mirroring the shared placement probe flow in 104319.
    pub(in crate::game_combat) fn start_pet_vm_on_demand(
        &mut self,
        wire: u32,
    ) -> Option<Component> {
        let &ecs_entity = self.actors_index().pet_entities.get(&wire)?;
        let (owner, team, definition, position, initial_vitals) = {
            let pet = self.world.get::<RoomPet>(ecs_entity)?;
            (
                pet.owner,
                pet.team,
                pet.definition,
                pet.position,
                pet.vitals.clone(),
            )
        };
        let tick = self
            .world
            .get_resource::<crate::room_script_world::components::ScriptEnvResource>()
            .map_or(0, |env| env.frame);
        let (graphs, mode) = self.deployable_graphs()?;
        let spatial_frame = self
            .spatial()
            .spatial_frame
            .as_ref()
            .map(|(_, frame)| Arc::clone(frame));
        self.start_entity_vm_ecs(
            ecs_entity,
            graphs,
            mode,
            wire,
            owner,
            team,
            definition,
            position,
            tick,
            spatial_frame,
            None,
            true,
            initial_vitals.as_ref(),
        )
    }

    /// Start the authored presentation host of one deployed mine actor.
    ///
    /// The roots come from the definition's own entity record plus the volley
    /// on-spawn script the handoff carries. Target variables are not inferred
    /// from sender nodes; they must come from an authored startup binding.
    /// The started VM then freezes into the actor's shared observer baseline
    /// and is retained for the one outbox drain: the room's own mine scan,
    /// not the VM, owns arming, trigger and poison.
    pub(in crate::game_combat) fn arm_mine_actor_presentation(&mut self, wire: u32, tick: u32) {
        use super::mine_room;
        let Some(ecs_entity) = mine_room::mine_ecs_entity(&self.world, wire) else {
            return;
        };
        let (definition, script, creator, team, position, pending, projected) = self
            .world
            .get::<mine_room::DeployedMineComponent>(ecs_entity)
            .map(|mine| {
                (
                    mine.definition,
                    mine.script,
                    mine.body,
                    mine.team,
                    mine.position,
                    mine.presentation_pending,
                    mine.baseline.is_some(),
                )
            })
            .expect("live mine record");
        if projected || !pending {
            return;
        }
        // The attempt consumes the pending flag once, whether or not this
        // pack authored a presentation for the definition.
        self.world
            .get_mut::<mine_room::DeployedMineComponent>(ecs_entity)
            .expect("live mine record")
            .presentation_pending = false;
        let Some((graphs, mode)) = self.deployable_graphs() else {
            return;
        };
        let spatial_frame = self
            .spatial()
            .spatial_frame
            .as_ref()
            .map(|(_, frame)| Arc::clone(frame));
        let body_opt = graphs
            .entity_body(definition)
            .or_else(|| graphs.bodies().get(&definition));
        let mut graph_ids = Vec::new();
        if let Some(body) = body_opt {
            for binding in &body.graphs {
                if let Some(gid) = binding.graph {
                    if graphs.graph(gid).is_some() && !graph_ids.contains(&gid) {
                        graph_ids.push(gid);
                    }
                }
            }
        }
        if graph_ids.is_empty() {
            // No entity record for the definition means no authored
            // presentation: the actor deploys as plain gameplay, exactly as
            // before this lane existed.
            return;
        }
        if graphs.graph(script).is_some() && !graph_ids.contains(&script) {
            graph_ids.push(script);
        }
        let roots: Vec<Root> = graph_ids
            .into_iter()
            .enumerate()
            .map(|(idx, gid)| Root::new((idx + 1) as u16, gid))
            .collect();
        let hero = body_opt
            .and_then(|body| body.hero.as_deref())
            .and_then(orpheus_core::parse_guid)
            .or_else(|| {
                self.actors_index()
                    .players_by_wire
                    .get(&creator)
                    .and_then(|&e| self.world.get::<PlayerBodyState>(e))
                    .map(|p| p.hero)
            })
            .unwrap_or(0);
        let mut env =
            crate::room_script_world::components::ScriptEnvResource::new(Arc::clone(&graphs), mode);
        env.spatial_frame = spatial_frame;
        env.frame = tick;
        env.free_for_all = self.config().free_for_all;
        self.world.insert_resource(env);
        self.world.entity_mut(ecs_entity).insert((
            crate::room_script_world::components::ScriptSubjectComponent {
                entity: wire,
                controller: 0,
                owner: creator,
                hero,
                body_definition: definition,
                team: Some(team),
                body_filter: 0,
                pool_types_known: true,
                dead: false,
                placement_graphs: Vec::new(),
                admits_velocity_ops: false,
                admits_generic_runtime: true,
                admits_generic_beam: true,
                admits_dynamic_rigid_bodies_query: false,
                admits_local_command_query: false,
                in_transfer_startup: false,
                controller_on_fire: false,
                voice_variant_counter: 0,
                voice_cooldowns: std::collections::BTreeMap::new(),
            },
            crate::room_script_world::components::ScriptPoseComponent {
                position,
                model_hardpoints: graphs
                    .entity_body(definition)
                    .and_then(|b| b.model_geometry(0)),
                ..Default::default()
            },
            crate::room_script_world::components::ScriptVitalsComponent {
                vitals: Vitals::new(0.0, 0.0, 0.0),
                death_source: None,
            },
            crate::room_script_world::components::ScriptRequestsOutboxComponent::default(),
        ));
        let started = {
            let mut host =
                crate::room_script_world::RoomScriptWorld::new(&mut self.world, ecs_entity);
            Component::start_with_public_schema(
                graphs,
                wire,
                Variables::new(),
                roots,
                tick,
                &mut host,
                MAX_INIT_WORK,
            )
        };
        let mut component = match started {
            Ok(component) => component,
            Err(error) => {
                eprintln!(
                    "mine actor {wire:08X}: authored presentation VM refused to start: {error}"
                );
                return;
            }
        };
        // Run startup once to capture the presentation state; host requests
        // are discarded separately and the validated relay is independent.
        {
            let mut host =
                crate::room_script_world::RoomScriptWorld::new(&mut self.world, ecs_entity);
            if let Err(error) = component.run_now(&mut host) {
                eprintln!("mine actor {wire:08X}: deploy-time action chain failed: {error}");
            }
        }
        let Some(snapshot) = component.snapshot() else {
            eprintln!("mine actor {wire:08X}: presentation VM lost its snapshot",);
            return;
        };
        let Some((store, codecs)) = self.script_graphs_and_codecs() else {
            eprintln!("mine actor {wire:08X}: no codec table for the presentation projection",);
            return;
        };
        let encoder = crate::script_snapshot_wire::SnapshotEncoder::new(store, codecs);
        let projected = match encoder.project(snapshot, crate::script_snapshot_wire::View::Observer)
        {
            Ok(projected) => projected,
            Err(error) => {
                eprintln!("mine actor {wire:08X}: idle baseline does not project: {error}");
                return;
            }
        };
        let payload = match encoder.full(&projected) {
            Ok(payload) => payload,
            Err(error) => {
                eprintln!("mine actor {wire:08X}: idle baseline does not encode: {error}");
                return;
            }
        };
        let graphs = self
            .world
            .resource::<crate::room_script_world::components::ScriptEnvResource>()
            .graphs
            .clone();
        mine_room::set_mine_baseline(
            &mut self.world,
            wire,
            component,
            crate::script_snapshot_wire::StaticSceneBaseline {
                snapshot: projected,
                payload,
            },
            &graphs,
        );
    }
}

/// CASC-derived (`0x003` entity blueprint) support for Mirror components:
/// `(has_target_tag_filter_26, has_health_51)`.
///
/// Queries `GraphStore::entity_mirror_components` derived directly from retail
/// 1.74 `.003` STU definitions so every barrier, turret, wall, and companion
/// gets exact retail component admission without hardcoded GUID tables.
fn resolve_entity_mirror_components(
    graphs: Option<&GraphStore>,
    definition: u64,
    authored_body_vitals: bool,
) -> (bool, bool) {
    if authored_body_vitals {
        return (true, true);
    }
    graphs
        .and_then(|g| g.entity_mirror_components(definition))
        .unwrap_or((false, false))
}

fn resolve_entity_create_components(
    graphs: Option<&GraphStore>,
    definition: u64,
) -> crate::script_graph::EntityCreateComponents {
    graphs
        .map(|g| g.entity_create_components(definition))
        .unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn entity_create_update_ext(
    wire: u32,
    team: u8,
    actor_flags: u64,
    definition: u64,
    attach: Option<u32>,
    position: Vec3,
    yaw: i32,
    local_offset: Option<Vec3>,
    vitals: Option<&Vitals>,
    supported: (bool, bool),
    pet_owner: Option<u32>,
    with_movement: bool,
) -> Option<EntityUpdate> {
    if definition >> 48 != 0x0400 || !position.into_iter().all(f64::is_finite) {
        return None;
    }
    let mut components = Vec::new();
    let (has_filter_26, has_health_51) = supported;
    if has_filter_26 {
        components.push(team_filter_component(team, actor_flags).ok()?);
    }
    if has_health_51 {
        if let Some(vitals) = vitals {
            components.push(vitals.component());
        }
    }
    if let Some(owner) = pet_owner.filter(|&e| e == 0 || valid_entity(e)) {
        components.push(crate::world::Component {
            index: 72,
            fields: vec![Some(crate::world::ComponentValue::Entity(owner))],
        });
    }
    let mut create = Create::new(definition, components);
    if let Some(parent) = attach {
        create.movement_parent = Some(parent);
        let offset = local_offset
            .filter(|v| v.iter().all(|a| a.is_finite()))
            .unwrap_or([0.0; 3]);
        // Attached pets (e.g. Reinhardt/Brigitte barriers) use local transforms
        // relative to `movement_parent`: setting world `yaw` here double-rotates
        // the shield (180? backwards when facing South).
        create.position = offset.map(|v| v as f32);
        create.rotation = [0.0, 0.0, 0.0, 1.0];
        create.movement = Some(Movement {
            flags: 0,
            position: offset,
            yaw: 0,
            ..Movement::default()
        });
        create.frame_lead = Some(0);
    } else {
        create.position = position.map(|v| v as f32);
        create.rotation = yaw_rotation(f64::from(yaw));
        if with_movement {
            // Entities carrying `STU_50BA775C` or `STUCharacterMoverComponent`
            // require `OP_CREATE` `WITH_MOVEMENT` anchored to `current_tick`
            // (`frame_lead = Some(0)`) so the retail client initializes their
            // mover timeline at the spawn transform rather than `(0, 0, 0)`.
            create.movement = Some(Movement {
                flags: crate::world::KEEP_MOVEMENT_ROTATION,
                position,
                yaw,
                ..Movement::default()
            });
            create.frame_lead = Some(0);
        }
    }
    Some(EntityUpdate {
        entity: wire,
        operation: Some(Operation::Create(Box::new(create))),
        ..EntityUpdate::default()
    })
}

impl RoomSimulation {
    pub(super) fn apply_body_presentation(
        &self,
        owner: u32,
        definition: u64,
        update: &mut EntityUpdate,
    ) {
        let Some(body) = self.script_graphs().and_then(|g| g.entity_body(definition)) else {
            return;
        };
        let Some(Operation::Create(create)) = update.operation.as_mut() else {
            return;
        };
        if let Some(scale) = body.default_scale {
            if scale.is_finite() && scale > 0.0 {
                create.scale = Some([scale as f32; 3]);
            }
        }
        if body.skin_override_supported {
            if let Some(skin_guid) = self
                .actors_index()
                .players_by_wire
                .get(&owner)
                .and_then(|&entity| self.world.get::<PlayerBodyState>(entity))
                .and_then(|state| state.selected_model.map(|(_, skin)| skin))
                .filter(|&guid| guid != 0)
            {
                create.skin = crate::world::SkinTheme {
                    guid: skin_guid,
                    golden: false,
                };
            }
        }
    }
}

fn pet_owner_component_update(wire: u32, pet_owner: u32) -> EntityUpdate {
    EntityUpdate {
        entity: wire,
        operation: Some(Operation::Update(vec![crate::world::Component {
            index: 72,
            fields: vec![Some(crate::world::ComponentValue::Entity(pet_owner))],
        }])),
        ..EntityUpdate::default()
    }
}
pub(in crate::game_combat) fn take_entity_health(
    wire: u32,
    vitals: &mut Vitals,
    wire_vitals: bool,
) -> Option<EntityUpdate> {
    if !wire_vitals {
        vitals.clear_changed();
        return None;
    }
    let health = vitals.take_cumulative_update()?;
    Some(EntityUpdate {
        entity: wire,
        operation: Some(Operation::Update(vec![health])),
        ..EntityUpdate::default()
    })
}

/// Health-pool wire admission from the pack's `.003` Mirror table.
pub(in crate::game_combat) fn entity_mirror_health_admission(
    graphs: Option<&crate::script_graph::GraphStore>,
    definition: u64,
) -> bool {
    resolve_entity_mirror_components(graphs, definition, false).1
}

#[derive(bevy_ecs::component::Component)]
pub(crate) struct RoomDeployable {
    pub(super) owner: u32,
    pub(super) ecs_entity: Entity,
    pub(super) team: u8,
    pub(super) definition: u64,
    pub(super) position: Vec3,
    pub(super) yaw: i32,
    pub(crate) vitals: Option<Vitals>,
    create_components: (bool, bool),
    pub(super) pet_owner: Option<u32>,
    with_create_movement: bool,
    proximity: Option<proximity::Proximity>,
    spawned_tick: u32,
    max_ticks: u32,
    armed_effects: Option<crate::script_snapshot_wire::ArmingEffects>,
    observer_baseline: Option<crate::script_snapshot_wire::StaticSceneBaseline>,
    pub(super) receiver: Option<Arc<receivers::ReceiverShape>>,
    pub(super) native_projectile_token: Option<crate::game_projectiles::ProjectileToken>,
    pub(super) projectile_controller_stopped: bool,
    pub(super) retain_while_remote_active: bool,
    pub(super) projectile_velocity: Vec3,
    pub(super) pull: Option<super::projectile_controllers::FlightPull>,
    fuse: Option<fuse::Fuse>,
    pub(super) script_motion: motion::ScriptMotion,
    pub(crate) component: Option<Component>,
    pub(super) retirement_requested: bool,
}

impl RoomDeployable {
    fn is_expired(&self, tick: u32) -> bool {
        if let Some(fuse) = &self.fuse {
            return self.vitals.as_ref().is_some_and(|v| v.death().is_some())
                || (fuse.shot && self.component.is_none());
        }
        if self.vitals.as_ref().is_some_and(|v| v.death().is_some()) {
            return true;
        }
        if tick.saturating_sub(self.spawned_tick) >= self.max_ticks {
            return true;
        }
        if self.pull.is_some()
            || (self.retain_while_remote_active && self.projectile_controller_stopped)
        {
            return false;
        }
        if let Some(component) = &self.component {
            match component.snapshot() {
                None => return true,
                Some(snapshot) => {
                    let any_active = snapshot
                        .instances
                        .values()
                        .any(|inst| inst.states.values().any(|state| state.active));
                    if !any_active && tick > self.spawned_tick.saturating_add(4) {
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// Whether an entity definition record binds at least one loadable root
/// graph, mirroring `start_entity_vm_ecs`: the entity table, then the body
/// table, then the persistent-projectile table, and a binding counts only
/// when its graph index resolves in the store. A truly empty binding list
/// and a record whose references point at graphs this pack lacks both mean
/// "no mountable roots": the former has no authored scripts at all, the
/// latter has the authoring without graph data, and either way the VM of a
/// native flight controller would idle with no active state and the sweep
/// would read that as a finished script and retire it mid-flight. Keeping
/// such a controller scriptless at creation preserves the flight; a record
/// that does resolve a root graph still mounts its VM exactly as before.
pub(in crate::game_combat) fn definition_has_root_graphs(
    graphs: &GraphStore,
    definition: u64,
) -> bool {
    let bindings = match graphs
        .entity_body(definition)
        .or_else(|| graphs.bodies().get(&definition))
    {
        Some(body) => &body.graphs,
        None => match graphs.persistent_projectile(definition) {
            Some(projectile) => &projectile.graphs,
            None => return false,
        },
    };
    bindings.iter().any(|binding| {
        binding
            .graph
            .is_some_and(|index| graphs.graph(index).is_some())
    })
}

impl RoomSimulation {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn spawn_scripted_projectile_actor(
        &mut self,
        owner: u32,
        team: u8,
        definition: u64,
        position: Vec3,
        velocity: Vec3,
        yaw: i32,
        tick: u32,
        token: crate::game_projectiles::ProjectileToken,
        pull: Option<super::projectile_controllers::FlightPull>,
    ) -> Option<u32> {
        let wire = next_deployable_wire_id();
        let ecs_entity = self.world.spawn_empty().id();
        let spatial_frame = self
            .spatial()
            .spatial_frame
            .as_ref()
            .map(|(_, f)| Arc::clone(f));
        let (vitals, pet_owner) = if let Some((graphs, _)) = self.deployable_graphs() {
            let (v, _) = resolve_entity_vitals(Some(&graphs), definition, None);
            let has_pet = graphs
                .entity_body(definition)
                .is_some_and(|b| b.components.contains("STUPetComponent"))
                || graphs
                    .persistent_projectile(definition)
                    .is_some_and(|p| p.components.contains("STUPetComponent"))
                || resolve_entity_create_components(Some(&graphs), definition).has_pet;
            let po = has_pet
                .then(|| {
                    spatial_frame
                        .as_deref()
                        .and_then(|f| f.primary_possessor(owner))
                })
                .flatten();
            (v, po)
        } else {
            (None, None)
        };
        if let Some(po) = pet_owner {
            self.world
                .entity_mut(ecs_entity)
                .insert(crate::room_script_world::components::AuthoredPetOwner(po));
        }
        let component = if let Some((graphs, mode)) = self.deployable_graphs() {
            if definition_has_root_graphs(&graphs, definition) {
                self.start_entity_vm_ecs(
                    ecs_entity,
                    graphs,
                    mode,
                    wire,
                    owner,
                    team,
                    definition,
                    position,
                    tick,
                    spatial_frame,
                    None,
                    false,
                    vitals.as_ref(),
                )
            } else {
                None
            }
        } else {
            None
        };
        let vitals = vitals.or_else(|| {
            self.world
                .get::<crate::room_script_world::components::ScriptVitalsComponent>(ecs_entity)
                .filter(|sv| sv.vitals.maximum() > 0.0)
                .map(|sv| sv.vitals.clone())
        });
        let max_ticks = if component.is_some() {
            SCRIPTED_DEPLOYABLE_MAX_TICKS
        } else {
            SCRIPTLESS_DEPLOYABLE_TICKS
        };
        let create_components = self
            .deployable_graphs()
            .map_or((false, false), |(graphs, _)| {
                resolve_entity_mirror_components(Some(&graphs), definition, false)
            });
        self.insert_deployable_entity(
            wire,
            RoomDeployable {
                owner,
                ecs_entity,
                team,
                definition,
                position,
                yaw,
                vitals,
                create_components,
                pet_owner,
                with_create_movement: false,
                proximity: None,
                spawned_tick: tick,
                max_ticks,
                armed_effects: None,
                observer_baseline: None,
                receiver: None,
                native_projectile_token: Some(token),
                projectile_controller_stopped: false,
                retain_while_remote_active: false,
                projectile_velocity: velocity,
                pull,
                fuse: None,
                script_motion: motion::ScriptMotion::default(),
                component,
                retirement_requested: false,
            },
        );
        Some(wire)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn spawn_room_pet(
        &mut self,
        owner: u32,
        team: u8,
        pet_id: u32,
        definition: u64,
        attach: Option<u32>,
        position: Vec3,
        yaw: i32,
        max_health: Option<f64>,
        local_offset: Option<Vec3>,
        tick: u32,
    ) {
        self.spawn_room_pet_with_owner(
            owner,
            team,
            pet_id,
            definition,
            attach,
            position,
            yaw,
            max_health,
            local_offset,
            tick,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn spawn_room_pet_with_owner(
        &mut self,
        owner: u32,
        team: u8,
        pet_id: u32,
        definition: u64,
        attach: Option<u32>,
        position: Vec3,
        yaw: i32,
        max_health: Option<f64>,
        local_offset: Option<Vec3>,
        tick: u32,
        pet_owner: Option<u32>,
    ) {
        self.spawn_room_pet_with_native_pose(
            owner,
            team,
            pet_id,
            definition,
            attach,
            position,
            yaw,
            max_health,
            local_offset,
            tick,
            pet_owner,
            None,
        )
    }

    #[allow(dead_code)]
    pub(in crate::game_combat) fn has_projectile_fuse(&self, definition: u64) -> bool {
        self.deployable_graphs().is_some_and(|(graphs, _)| {
            graphs
                .persistent_projectile(definition)
                .and_then(|body| fuse::script(&graphs, body))
                .is_some()
        })
    }

    #[allow(dead_code)]
    pub(in crate::game_combat) fn start_landed_fuse(&mut self, wire: u32, tick: u32) {
        let Some(ecs_entity) = self.actors_index().deployable_entities.get(&wire).copied() else {
            return;
        };
        if let Some(mut dep) = self.world.get_mut::<RoomDeployable>(ecs_entity) {
            let dep = &mut *dep;
            let owner = dep.owner;
            let (fuse, vm) = (dep.fuse.as_mut(), dep.component.as_mut());
            if let (Some(fuse), Some(vm)) = (fuse, vm) {
                if !fuse.shot && !fuse.landed {
                    fuse.landed = vm
                        .queue_frame_message_from(
                            tick.saturating_add(1),
                            owner,
                            fuse::LANDED,
                            Variables::new(),
                        )
                        .is_ok_and(|queued| queued > 0);
                }
            }
        }
    }

    pub(in crate::game_combat) fn despawn_room_pet(&mut self, pet_id: u32) {
        let mut stack = vec![pet_id];
        let mut seen = std::collections::HashSet::new();
        while let Some(current) = stack.pop() {
            if !seen.insert(current) {
                continue;
            }
            let children: Vec<u32> = self
                .iter_pets()
                .filter(|(_, p)| p.parent_pet == Some(current) || p.owner == current)
                .map(|(id, _)| id)
                .collect();
            stack.extend(children);
            let child_deployables: Vec<u32> = self
                .iter_deployables()
                .filter(|(_, d)| d.owner == current)
                .map(|(id, _)| id)
                .collect();
            for dep_id in child_deployables {
                if self.remove_deployable_entity(dep_id).is_some() {
                    Arc::make_mut(&mut self.actors_index_mut().retired_entity_ids).insert(dep_id);
                    self.events_mut().retired_enemies.push(dep_id);
                }
            }
            if self.remove_pet_entity(current).is_some() {
                Arc::make_mut(&mut self.actors_index_mut().retired_entity_ids).insert(current);
                self.events_mut().retired_enemies.push(current);
            }
        }
    }

    pub(in crate::game_combat) fn retire_requested_deployables(&mut self) {
        let retired_pets: Vec<u32> = self
            .iter_pets()
            .filter(|(_, p)| p.retirement_requested)
            .map(|(id, _)| id)
            .collect();
        for id in retired_pets {
            self.despawn_room_pet(id);
        }
        let retired_deps: Vec<u32> = self
            .iter_deployables()
            .filter(|(_, d)| d.retirement_requested)
            .map(|(id, _)| id)
            .collect();
        for id in retired_deps {
            if self.remove_deployable_entity(id).is_some() {
                Arc::make_mut(&mut self.actors_index_mut().retired_entity_ids).insert(id);
                self.events_mut().retired_enemies.push(id);
            }
        }
    }

    pub(in crate::game_combat) fn retire_owner_pets_and_deployables(&mut self, owner: u32) {
        let dead_pets: Vec<u32> = self
            .iter_pets()
            .filter(|(_, p)| p.owner == owner || p.authored_owner == Some(owner))
            .map(|(id, _)| id)
            .collect();
        for id in dead_pets {
            self.despawn_room_pet(id);
        }
        let dead_deps: Vec<u32> = self
            .iter_deployables()
            .filter(|(_, d)| d.owner == owner)
            .map(|(id, _)| id)
            .collect();
        for id in dead_deps {
            if self.remove_deployable_entity(id).is_some() {
                Arc::make_mut(&mut self.actors_index_mut().retired_entity_ids).insert(id);
                self.events_mut().retired_enemies.push(id);
            }
        }
    }

    pub(in crate::game_combat) fn transfer_owner_pets_and_deployables(
        &mut self,
        old_owner: u32,
        new_owner: u32,
    ) {
        let pet_pairs: Vec<(u32, Entity)> = self
            .actors_index()
            .pet_entities
            .iter()
            .map(|(&wire, &entity)| (wire, entity))
            .collect();
        for (wire, entity) in pet_pairs {
            let mut updated_owner = false;
            let mut effective_pet_owner = None;
            let mut previous_pet_owner = None;
            if let Some(mut pet) = self.world.get_mut::<RoomPet>(entity) {
                previous_pet_owner = pet.pet_owner();
                if pet.owner == old_owner {
                    pet.owner = new_owner;
                    updated_owner = true;
                    effective_pet_owner = pet.pet_owner();
                }
                if pet.attach == Some(old_owner) {
                    pet.attach = Some(new_owner);
                }
            }
            if updated_owner {
                if let Some(pet_owner) = effective_pet_owner {
                    if let Some(mut component) =
                        self.world
                            .get_mut::<crate::room_script_world::components::AuthoredPetOwner>(
                                entity,
                            )
                    {
                        component.0 = pet_owner;
                    }
                    if previous_pet_owner != Some(pet_owner)
                        && (pet_owner == 0 || valid_entity(pet_owner))
                    {
                        self.events_mut()
                            .scripted_health
                            .push(pet_owner_component_update(wire, pet_owner));
                    }
                }
                if let Some(mut sub) = self
                    .world
                    .get_mut::<crate::room_script_world::components::ScriptSubjectComponent>(
                    entity,
                ) {
                    sub.owner = new_owner;
                }
            }
        }
        let dep_pairs: Vec<(u32, Entity)> = self
            .actors_index()
            .deployable_entities
            .iter()
            .map(|(&wire, &entity)| (wire, entity))
            .collect();
        for (_wire, entity) in dep_pairs {
            let mut updated_owner = false;
            if let Some(mut dep) = self.world.get_mut::<RoomDeployable>(entity) {
                if dep.owner == old_owner {
                    dep.owner = new_owner;
                    updated_owner = true;
                }
            }
            if updated_owner {
                if let Some(mut sub) = self
                    .world
                    .get_mut::<crate::room_script_world::components::ScriptSubjectComponent>(
                    entity,
                ) {
                    sub.owner = new_owner;
                }
            }
        }
    }
}

#[cfg(test)]
mod owner_wire;
mod spawning;
mod stepping;
#[cfg(test)]
mod tests;

fn queue_deployable_volley_hits(
    component: &Component,
    host: &mut crate::room_script_world::RoomScriptWorld<'_>,
    shots: &[ReportedShot],
    tick: u32,
) {
    let Some(frame) = host
        .world
        .get_resource::<crate::room_script_world::components::ScriptEnvResource>()
        .and_then(|env| env.spatial_frame.clone())
    else {
        return;
    };
    let Some((wire_entity, owner, team)) = host
        .world
        .get::<crate::room_script_world::components::ScriptSubjectComponent>(host.subject)
        .map(|s| (s.entity, s.owner, s.team))
    else {
        return;
    };
    let Some(position) = host
        .world
        .get::<crate::room_script_world::components::ScriptPoseComponent>(host.subject)
        .map(|p| p.position)
    else {
        return;
    };
    let default_origin = [position[0], position[1] + 0.85, position[2]];
    for report in shots {
        let shot = report.event;
        let Some(node) = component.shot_node(&shot) else {
            continue;
        };
        let hp_guid = node.field("m_hardPoint").and_then(|v| {
            crate::script_graph::asset_guid(v).or_else(|| {
                component
                    .evaluate_shot_config(&shot, v, host)
                    .ok()
                    .and_then(|val| match val {
                        Value::Asset(id) => Some(id),
                        _ => None,
                    })
            })
        });
        let origin = hp_guid
            .and_then(|hp| {
                <crate::room_script_world::RoomScriptWorld<'_> as crate::script_init::World>::body_bone_point(
                    host,
                    wire_entity,
                    hp,
                    [0.0; 3],
                )
            })
            .unwrap_or(default_origin);
        let amount = node
            .field("m_6396149F")
            .and_then(|v| v.get("m_modifyHealth"))
            .and_then(|v| v.get("m_amount"))
            .or_else(|| node.field("m_modifyHealth").and_then(|v| v.get("m_amount")))
            .and_then(|expr| component.evaluate_shot_config(&shot, expr, host).ok())
            .and_then(|v| match v {
                Value::Float(n) if n.is_finite() => Some(n),
                Value::Integer(n) => Some(n as f64),
                _ => None,
            })
            .unwrap_or(0.0);
        if amount == 0.0 {
            continue;
        }
        let max_range = node
            .field("m_range")
            .or_else(|| node.field("m_244723D6"))
            .and_then(|expr| component.evaluate_shot_config(&shot, expr, host).ok())
            .and_then(|v| match v {
                Value::Float(n) if n.is_finite() && n > 0.0 => Some(n),
                Value::Integer(n) if n > 0 => Some(n as f64),
                _ => None,
            })
            .unwrap_or(40.0);
        let filter = node.field("m_filter");
        let team_mode = filter
            .and_then(|f| f.get("m_66747E7D"))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let hostile_flag = filter
            .and_then(|f| f.get("m_89831602"))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let site = Site {
            entity: wire_entity,
            instance: shot.instance,
            graph: shot.graph,
            node: Some(shot.raw_state),
        };
        let mut best: Option<(f64, u32)> = None;
        for candidate in frame.candidates() {
            if candidate.entity == wire_entity || candidate.entity == owner {
                continue;
            }
            let team_ok = match (team_mode, hostile_flag) {
                (1, 0) => candidate.team == team,
                (2, _) | (_, 1) => candidate.team != team,
                _ if amount > 0.0 => candidate.team == team,
                _ => candidate.team != team,
            };
            if !team_ok {
                continue;
            }
            let target_pos = [
                candidate.position[0],
                candidate.position[1] + 1.0,
                candidate.position[2],
            ];
            let dx = target_pos[0] - origin[0];
            let dy = target_pos[1] - origin[1];
            let dz = target_pos[2] - origin[2];
            let dist = dx.hypot(dy).hypot(dz);
            if dist <= 1e-4 || dist > max_range {
                continue;
            }
            if best.is_some_and(|(prev, _)| dist >= prev) {
                continue;
            }
            let dir = [dx / dist, dy / dist, dz / dist];
            if let Some(Some(hit)) = frame.ray_cast(site, tick, origin, dir, dist) {
                if hit.distance + 0.35 < dist {
                    continue;
                }
            }
            best = Some((dist, candidate.entity));
        }
        if let Some((_, target)) = best {
            if let Some(mut outbox) =
                host.world
                    .get_mut::<crate::room_script_world::components::ScriptRequestsOutboxComponent>(
                        host.subject,
                    )
            {
                if amount < 0.0 {
                    let _ = outbox.script_requests.queue_contact_damage(
                        &frame,
                        tick,
                        -amount,
                        &[(target, None)],
                    );
                } else {
                    let _ = outbox.script_requests.queue_health(&frame, target, amount);
                }
            }
        }
    }
}
