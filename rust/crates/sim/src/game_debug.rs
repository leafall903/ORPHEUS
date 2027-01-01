//! Read-only simulation facts copied by the game worker for local diagnostics.

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Mutex,
};

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
use indexmap::IndexMap;
use serde::Serialize;

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
use crate::{
    game_timing::WorkerTiming,
    script_init::{Issue as ScriptIssue, NodeObservations, Snapshot as ScriptSnapshot, StateKind},
    script_wire::{Value as ScriptValue, Variables},
};

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
pub const MAX_DEBUG_RAYS: usize = 64;
#[cfg(any(test, feature = "inspector", feature = "test-support"))]
pub const MAX_DEBUG_PETS: usize = 64;
#[cfg(any(test, feature = "inspector", feature = "test-support"))]
pub const MAX_DEBUG_BARRIERS: usize = 32;
#[cfg(any(test, feature = "inspector", feature = "test-support"))]
pub const MAX_DEBUG_EXPLOSIONS: usize = 64;
#[cfg(any(test, feature = "inspector", feature = "test-support"))]
pub const MAX_DEBUG_DEFENSE_EVENTS: usize = 64;
#[cfg(any(test, feature = "inspector", feature = "test-support"))]
pub const MAX_DEBUG_CONTACT_NORMALS: usize = 64;
#[cfg(any(test, feature = "inspector", feature = "test-support"))]
pub const MAX_DEBUG_GROUND_PROBES: usize = 64;
#[cfg(any(test, feature = "inspector", feature = "test-support"))]
pub use orpheus_core::{DebugContactNormal, DebugGroundProbe, MAX_DEBUG_MOVER_NORMALS};
#[cfg(any(test, feature = "inspector", feature = "test-support"))]
pub const MAX_DEBUG_ROUTES: usize = 64;
#[cfg(any(test, feature = "inspector", feature = "test-support"))]
pub const MAX_DEBUG_ROUTE_WAYPOINTS: usize = 32;
#[cfg(any(test, feature = "inspector", feature = "test-support"))]
pub const MAX_DEBUG_SPAWN_CANDIDATES: usize = 64;
#[cfg(any(test, feature = "inspector", feature = "test-support"))]
pub const MAX_DEBUG_VM_ENTITIES: usize = 32;
#[cfg(any(test, feature = "inspector", feature = "test-support"))]
pub const MAX_DEBUG_VM_INSTANCES: usize = 32;
#[cfg(any(test, feature = "inspector", feature = "test-support"))]
pub const MAX_DEBUG_VM_STATES: usize = 64;
#[cfg(any(test, feature = "inspector", feature = "test-support"))]
pub const MAX_DEBUG_VM_VARS: usize = 32;
#[cfg(any(test, feature = "inspector", feature = "test-support"))]
const MAX_DEBUG_VM_REJECTION_SITES: usize = 16;
#[cfg(any(test, feature = "inspector", feature = "test-support"))]
pub use orpheus_core::{MAX_DEBUG_STEP_BUDGET, RoomControlCommand, RoomControlStatus};
#[cfg(any(test, feature = "inspector", feature = "test-support"))]
const MAX_DEBUG_STRING_CHARS: usize = 64;

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Serialize)]
pub struct AiPolicy {
    pub generation: u64,
    pub abi_version: u32,
    pub digest: String,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Serialize)]
pub struct Snapshot {
    pub tick: u32,
    pub rooms: Vec<Room>,
    pub truncated: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub control_enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timing: Option<WorkerTiming>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ai_policy: Option<AiPolicy>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub faults: Vec<RoomFault>,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Serialize)]
pub struct ActorsSnapshot {
    pub tick: u32,
    pub rooms: Vec<ActorsRoom>,
    pub truncated: bool,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Serialize)]
pub struct ActorsRoom {
    pub id: String,
    pub map: String,
    pub sim_tick: u32,
    pub actors: Vec<Actor>,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Serialize)]
pub struct RoomFault {
    pub room: String,
    pub stage: &'static str,
    pub connection: Option<u32>,
    pub tick: u32,
    pub reason: &'static str,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Serialize)]
pub struct Room {
    pub id: String,
    pub map: String,
    pub name: String,
    pub actors: Vec<Actor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter: Option<Encounter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ai_generation: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub control: Option<RoomControlStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub physics: Option<PhysicsOverlay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub navigation: Option<NavigationOverlay>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub scripts: Vec<EntityScriptSnapshot>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub scripts_truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workshop: Option<orpheus_workshop::WorkshopStatus>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lua_mods: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pets: Vec<DebugPet>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub barriers: Vec<DebugBarrier>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recent_explosions: Vec<DebugExplosion>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recent_defense_events: Vec<DebugDefenseEvent>,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Copy, Debug, Serialize)]
pub struct DebugPet {
    pub entity: u32,
    pub definition: u64,
    pub owner: u32,
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    pub yaw: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attached_to: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub possessed_by: Option<u32>,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Copy, Debug, Serialize)]
pub struct DebugBarrier {
    pub entity: u32,
    pub owner: u32,
    pub team: u8,
    pub definition: u64,
    pub is_pet: bool,
    pub solid_wall: bool,
    pub attached_barrier: bool,
    pub hidden_by_script: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_entity: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_bone: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_offset: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_pet: Option<u32>,
    pub center: [f64; 3],
    pub normal: [f64; 3],
    pub yaw: i32,
    pub pitch: i32,
    pub shape: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub half_extents: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    pub health: f64,
    pub max_health: f64,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Copy, Debug, Serialize)]
pub struct DebugDeflectState {
    pub reflect: bool,
    pub half_angle_deg: f64,
    pub range: f64,
    pub width: f64,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Copy, Debug, Serialize)]
pub struct DebugDefenseEvent {
    pub kind: &'static str,
    pub tick: u32,
    pub source: u32,
    pub defender: u32,
    pub defender_owner: u32,
    pub damage: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining_health: Option<f64>,
    pub point: [f64; 3],
    pub is_projectile: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub redirected_dir: Option<[f64; 3]>,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Debug, Default)]
pub struct DebugDefenseEventHistory {
    state: Mutex<VecDeque<DebugDefenseEvent>>,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
impl DebugDefenseEventHistory {
    pub fn push(&self, event: DebugDefenseEvent) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if state.len() == MAX_DEBUG_DEFENSE_EVENTS {
            state.pop_front();
        }
        state.push_back(event);
    }

    pub fn snapshot(&self) -> Vec<DebugDefenseEvent> {
        self.state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .iter()
            .copied()
            .collect()
    }
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Copy, Debug, Serialize)]
pub struct DebugExplosion {
    pub tick: u32,
    pub owner: u32,
    pub position: [f64; 3],
    pub radius: f64,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Debug, Default)]
pub struct DebugExplosionHistory {
    state: Mutex<VecDeque<DebugExplosion>>,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
impl DebugExplosionHistory {
    pub fn push(&self, explosion: DebugExplosion) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if state.len() == MAX_DEBUG_EXPLOSIONS {
            state.pop_front();
        }
        state.push_back(explosion);
    }

    pub fn snapshot(&self) -> Vec<DebugExplosion> {
        self.state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .iter()
            .copied()
            .collect()
    }
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Serialize)]
pub struct Encounter {
    pub elapsed_ms: u64,
    pub countdown_started: bool,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Debug, Serialize)]
pub struct PhysicsOverlay {
    pub rays: Vec<DebugRay>,
    pub contact_normals: Vec<DebugContactNormal>,
    pub ground_probes: Vec<DebugGroundProbe>,
    pub truncated: PhysicsTruncation,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PhysicsTruncation {
    pub rays: bool,
    pub contact_normals: bool,
    pub ground_probes: bool,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Copy, Debug, Serialize)]
pub struct DebugRay {
    pub tick: u32,
    pub source: u32,
    pub kind: &'static str,
    pub origin: [f64; 3],
    pub end: [f64; 3],
    pub hit: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<u32>,
    pub critical: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface: Option<DebugRaySurface>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script: Option<DebugScriptRay>,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Copy, Debug, Serialize)]
pub struct DebugRaySurface {
    pub geometry: &'static str,
    pub mask: u16,
    pub surface_flags: u16,
    pub normal: [f64; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_source: Option<crate::collision_scene::StaticRaySource>,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct DebugScriptRay {
    pub graph: u32,
    pub instance: u16,
    pub node: Option<u16>,
    pub vm_frame: u32,
}

/// One bounded history shared by combat and frozen-frame script queries.
#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Debug, Default)]
pub struct DebugRayHistory {
    state: Mutex<DebugRayBuffer>,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Debug, Default)]
struct DebugRayBuffer {
    rays: VecDeque<DebugRay>,
    truncated: bool,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
impl DebugRayHistory {
    pub fn push(&self, ray: DebugRay) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if state.rays.len() == MAX_DEBUG_RAYS {
            state.rays.pop_front();
            state.truncated = true;
        }
        state.rays.push_back(ray);
    }

    pub fn snapshot(&self) -> (Vec<DebugRay>, bool) {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        (state.rays.iter().copied().collect(), state.truncated)
    }

    #[cfg(test)]
    pub fn clear(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        state.rays.clear();
        state.truncated = false;
    }
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Debug, Serialize)]
pub struct NavigationOverlay {
    pub routes: Vec<DebugBotRoute>,
    pub spawn_candidates: Vec<DebugSpawnCandidate>,
    pub truncated: NavigationTruncation,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct NavigationTruncation {
    pub routes: bool,
    pub spawn_candidates: bool,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Debug, Serialize)]
pub struct DebugBotRoute {
    pub entity: u32,
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patrol_index: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub waypoints: Vec<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_entity: Option<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<[f64; 3]>,
    pub truncated: bool,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Copy, Debug, Serialize)]
pub struct DebugSpawnCandidate {
    pub tick: u32,
    pub instance: u16,
    pub state: u16,
    pub origin: [f64; 3],
    pub candidate: [f64; 3],
    pub accepted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub landed: Option<[f64; 3]>,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Debug, Serialize)]
pub struct EntityScriptSnapshot {
    pub entity: u32,
    pub kind: &'static str,
    pub now_ms: u64,
    pub unknowns_policy: crate::script_init::UnknownsPolicy,
    pub diagnostics: usize,
    pub tolerated_unknowns: usize,
    pub registration_rejections: usize,
    pub registration_rejection_sites: Vec<ScriptDiagnosticSite>,
    pub unsupported_nodes: usize,
    pub node_observations: Option<ScriptNodeObservations>,
    pub instances: Vec<ScriptInstanceSummary>,
    pub instances_truncated: bool,
    pub variables: Vec<ScriptVarSummary>,
    pub variables_truncated: bool,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Debug, Serialize)]
pub struct ScriptDiagnosticSite {
    pub graph: u32,
    pub node: Option<u16>,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Debug, Serialize)]
pub struct ScriptNodeObservations {
    pub sites: Vec<ScriptNodeObservation>,
    pub truncated: bool,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Debug, Serialize)]
pub struct ScriptNodeObservation {
    pub graph: u32,
    pub node: u16,
    pub client_scope_skipped: bool,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Debug, Serialize)]
pub struct ScriptInstanceSummary {
    pub id: u16,
    pub graph: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<[u16; 2]>,
    pub active_states: Vec<ScriptStateSummary>,
    pub states_truncated: bool,
    pub variables: Vec<ScriptVarSummary>,
    pub variables_truncated: bool,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Copy, Debug, Serialize)]
pub struct ScriptStateSummary {
    pub raw: u16,
    pub kind: &'static str,
    pub activation: u16,
    pub start_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flags: Option<u8>,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Clone, Debug, Serialize)]
pub struct ScriptVarSummary {
    pub id: u32,
    pub value: String,
    pub resolved: bool,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Serialize)]
pub struct Actor {
    pub entity: u32,
    pub generation: Option<u64>,
    pub kind: ActorKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hero_guid: Option<u64>,
    pub team: u8,
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    pub yaw: i32,
    pub pitch: i32,
    pub alive: bool,
    pub health: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_health: Option<f64>,
    pub armor: f64,
    pub shields: f64,
    pub temporary_shields: f64,
    pub temporary_armor: f64,
    pub incoming_damage_mult: f64,
    pub heal_amp: f64,
    pub stunned: bool,
    pub sleeping: bool,
    pub hacked: bool,
    pub invulnerable: bool,
    pub cc_immune: bool,
    pub rooted: bool,
    pub anti_heal: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deflect: Option<DebugDeflectState>,
    pub damage_blocked: f64,
    pub script_active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ult_charge: Option<f32>,
    #[serde(default)]
    pub buttons: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_contact_clip: Option<ContactClip>,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ContactClip {
    pub tick: u32,
    pub proxy_id: u32,
    pub category: u16,
    pub fraction: f32,
    pub before: [f64; 3],
    pub intended: [f64; 3],
    pub after: [f64; 3],
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActorKind {
    Player,
    Bot,
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
pub fn summarize_script_snapshot(
    entity: u32,
    kind: &'static str,
    snapshot: &ScriptSnapshot,
) -> EntityScriptSnapshot {
    let mut raw_instances: Vec<_> = snapshot.instances.iter().collect();
    raw_instances.sort_unstable_by_key(|&(&id, _)| id);
    let instances_truncated = raw_instances.len() > MAX_DEBUG_VM_INSTANCES;
    let instances = raw_instances
        .into_iter()
        .take(MAX_DEBUG_VM_INSTANCES)
        .map(|(&id, instance)| {
            let mut active: Vec<_> = instance
                .states
                .iter()
                .filter(|(_, state)| state.active)
                .collect();
            active.sort_unstable_by_key(|&(&raw, _)| raw);
            let states_truncated = active.len() > MAX_DEBUG_VM_STATES;
            let active_states = active
                .into_iter()
                .take(MAX_DEBUG_VM_STATES)
                .map(|(&raw, state)| {
                    let (kind, flags) = state_kind_summary(state.kind);
                    ScriptStateSummary {
                        raw,
                        kind,
                        activation: state.activation,
                        start_ms: state.start_ms,
                        flags,
                    }
                })
                .collect();
            let (variables, variables_truncated) =
                collect_variables(&instance.variables, &snapshot.resolved_bindings, id);
            ScriptInstanceSummary {
                id,
                graph: format!("0x{:04X}", instance.graph),
                parent: instance.parent.map(|(parent, state)| [parent, state]),
                active_states,
                states_truncated,
                variables,
                variables_truncated,
            }
        })
        .collect();
    let (variables, variables_truncated) =
        collect_variables(&snapshot.variables, &snapshot.resolved_bindings, 0);
    let mut registration_rejections = 0;
    let mut registration_rejection_sites = Vec::new();
    let mut unsupported_nodes = 0;
    for diagnostic in &snapshot.diagnostics {
        if diagnostic.registration_rejected {
            registration_rejections += 1;
            if registration_rejection_sites.len() < MAX_DEBUG_VM_REJECTION_SITES {
                registration_rejection_sites.push(ScriptDiagnosticSite {
                    graph: diagnostic.site.graph,
                    node: diagnostic.site.node,
                });
            }
        } else if matches!(
            &diagnostic.issue,
            ScriptIssue::UnsupportedAction(_)
                | ScriptIssue::UnsupportedState(_)
                | ScriptIssue::UnsupportedMessageRegistration
        ) {
            unsupported_nodes += 1;
        }
    }
    let node_observations = snapshot.node_observations().map(|observations| {
        let sites = observations.sites();
        let limit = NodeObservations::DEFAULT_SITE_LIMIT;
        ScriptNodeObservations {
            truncated: observations.truncated() || sites.len() > limit,
            sites: sites
                .take(limit)
                .map(
                    |(graph, node, client_scope_skipped)| ScriptNodeObservation {
                        graph,
                        node,
                        client_scope_skipped,
                    },
                )
                .collect(),
        }
    });
    EntityScriptSnapshot {
        entity,
        kind,
        now_ms: snapshot.now_ms,
        unknowns_policy: snapshot.unknowns_policy,
        diagnostics: snapshot.diagnostics.len(),
        tolerated_unknowns: snapshot.tolerated_unknowns.len(),
        registration_rejections,
        registration_rejection_sites,
        unsupported_nodes,
        node_observations,
        instances,
        instances_truncated,
        variables,
        variables_truncated,
    }
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
fn collect_variables(
    base: &Variables,
    resolved_bindings: &IndexMap<(u16, u32), ScriptValue>,
    scope: u16,
) -> (Vec<ScriptVarSummary>, bool) {
    let mut merged: BTreeMap<u32, (String, bool)> = BTreeMap::new();
    for (&id, value) in base {
        merged.insert(id, (format_debug_value(value), false));
    }
    for (&(binding_scope, id), value) in resolved_bindings {
        if binding_scope == scope {
            merged.insert(id, (format_debug_value(value), true));
        }
    }
    let truncated = merged.len() > MAX_DEBUG_VM_VARS;
    let variables = merged
        .into_iter()
        .take(MAX_DEBUG_VM_VARS)
        .map(|(id, (value, resolved))| ScriptVarSummary {
            id,
            value,
            resolved,
        })
        .collect();
    (variables, truncated)
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
fn format_debug_value(value: &ScriptValue) -> String {
    match value {
        ScriptValue::Null => "null".to_owned(),
        ScriptValue::Bool(value) => value.to_string(),
        ScriptValue::Integer(value) => value.to_string(),
        ScriptValue::Float(value) => {
            if value.is_finite() {
                format!("{value:.3}")
            } else {
                format!("{value}")
            }
        }
        ScriptValue::Asset(guid) => format!("0x{guid:016X}"),
        ScriptValue::Entity(entity) => format!("entity:{entity:08X}"),
        ScriptValue::Vector([x, y, z]) => format!("[{x:.3}, {y:.3}, {z:.3}]"),
        ScriptValue::Handle {
            kind,
            instance,
            state,
            extra,
        } => format!("handle({kind},{instance},{state},{extra})"),
        ScriptValue::String(text) => format_debug_string(text),
        ScriptValue::Array(items) => format!("array[{}]", items.len()),
        ScriptValue::Map(items) => format!("map[{}]", items.len()),
        ScriptValue::IdentifierMap(_) => "id_map".to_owned(),
    }
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
fn format_debug_string(text: &str) -> String {
    if text.chars().count() <= MAX_DEBUG_STRING_CHARS {
        return text.to_owned();
    }
    let mut out = String::new();
    for ch in text.chars().take(MAX_DEBUG_STRING_CHARS) {
        out.push(ch);
    }
    out.push_str("...");
    out
}

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
fn state_kind_summary(kind: StateKind) -> (&'static str, Option<u8>) {
    match kind {
        StateKind::RollMovementParameter => ("RollMovementParameter", None),
        StateKind::ExplosionContact => ("ExplosionContact", None),
        StateKind::TrackedTargets => ("TrackedTargets", None),
        StateKind::ViewTargets { .. } => ("ViewTargets", None),
        StateKind::SummonerBeamRay => ("SummonerBeamRay", None),
        StateKind::SummonerBeamDamage => ("SummonerBeamDamage", None),
        StateKind::ModifyHealth => ("ModifyHealth", None),
        StateKind::ShieldRecharge => ("ShieldRecharge", None),
        StateKind::NamedShieldDecay => ("NamedShieldDecay", None),
        StateKind::ForCode => ("ForCode", None),
        StateKind::AiBehavior { .. } => ("AiBehavior", None),
        StateKind::AiControlSetting => ("AiControlSetting", None),
        StateKind::AiControlOverride { .. } => ("AiControlOverride", None),
        StateKind::AiFacing(_) => ("AiFacing", None),
        StateKind::Plain => ("Plain", None),
        StateKind::HealthPool { .. } => ("HealthPool", None),
        StateKind::HealthCapacity => ("HealthCapacity", None),
        StateKind::AiWeaponOverride { .. } => ("AiWeaponOverride", None),
        StateKind::TargetTag { .. } => ("TargetTag", None),
        StateKind::DisplayName { .. } => ("DisplayName", None),
        StateKind::BooleanSwitch(_) => ("BooleanSwitch", None),
        StateKind::DelayedSwitch { .. } => ("DelayedSwitch", None),
        StateKind::Switch { .. } => ("Switch", None),
        StateKind::ActiveQuery => ("ActiveQuery", None),
        StateKind::GamePadVibration => ("GamePadVibration", None),
        StateKind::SubScript { .. } => ("SubScript", None),
        StateKind::PhaseScriptList => ("PhaseScriptList", None),
        StateKind::PhaseScript => ("PhaseScript", None),
        StateKind::PhaseTransition => ("PhaseTransition", None),
        StateKind::MessageIdle => ("MessageIdle", None),
        StateKind::BossPauseReceiver { .. } => ("BossPauseReceiver", None),
        StateKind::Registered { .. } => ("Registered", None),
        StateKind::Wait => ("Wait", None),
        StateKind::WaitFrames { .. } => ("WaitFrames", None),
        StateKind::CinematicTimeScale { .. } => ("CinematicTimeScale", None),
        StateKind::AiCandidate { .. } => ("AiCandidate", None),
        StateKind::AiWeaponFire(_) => ("AiWeaponFire", None),
        StateKind::LogicalButton { .. } => ("LogicalButton", None),
        StateKind::ButtonBlock(_) => ("ButtonBlock", None),
        StateKind::Stack { .. } => ("Stack", None),
        StateKind::Ability { flags } => ("Ability", Some(flags)),
        StateKind::MovementMod => ("MovementMod", None),
        StateKind::Defer => ("Defer", None),
        StateKind::VoiceStimulus => ("VoiceStimulus", None),
        StateKind::BossIntroVoice(_) => ("BossIntroVoice", None),
        StateKind::GateVoice(_) => ("GateVoice", None),
        StateKind::VictoryVoice => ("VictoryVoice", None),
        StateKind::SameTeamContact { .. } => ("SameTeamContact", None),
        StateKind::OutgoingDamageFilter { .. } => ("OutgoingDamageFilter", None),
        StateKind::MovementSample { .. } => ("MovementSample", None),
        StateKind::Anim => ("Anim", None),
        StateKind::Effect => ("Effect", None),
        StateKind::ClientPulse { .. } => ("ClientPulse", None),
        StateKind::EmptyTargets => ("EmptyTargets", None),
        StateKind::SendMessage => ("SendMessage", None),
        StateKind::ProjectedSelfSend => ("ProjectedSelfSend", None),
        StateKind::PersistentSend(_) => ("PersistentSend", None),
        StateKind::PersistentReceive { .. } => ("PersistentReceive", None),
        StateKind::PersistentMessageSend => ("PersistentMessageSend", None),
        StateKind::CosmeticEntity => ("CosmeticEntity", None),
        StateKind::SprayPlacement(_) => ("SprayPlacement", None),
        StateKind::ChaseVar => ("ChaseVar", None),
        StateKind::Watch => ("Watch", None),
        StateKind::Observe { .. } => ("Observe", None),
        StateKind::TrackEntities { .. } => ("TrackEntities", None),
        StateKind::Interval { .. } => ("Interval", None),
        StateKind::SpawnSearch => ("SpawnSearch", None),
        StateKind::RecentInput => ("RecentInput", None),
        StateKind::LivingBodyArray => ("LivingBodyArray", None),
        StateKind::Shockwave { .. } => ("Shockwave", None),
        StateKind::PlacementSelector { .. } => ("PlacementSelector", None),
        StateKind::StaticTrace { .. } => ("StaticTrace", None),
        StateKind::MoveTo { .. } => ("MoveTo", None),
        StateKind::WeaponVolley { .. } => ("WeaponVolley", None),
        StateKind::GroundRay => ("GroundRay", None),
        StateKind::GenericTrackedTargets => ("GenericTrackedTargets", None),
        StateKind::GenericModifyHealth { .. } => ("GenericModifyHealth", None),
        StateKind::Pet { .. } => ("Pet", None),
        StateKind::CombatModFilter { .. } => ("CombatModFilter", None),
        StateKind::DeflectProjectiles { .. } => ("DeflectProjectiles", None),
        StateKind::GenericContactSweep => ("GenericContactSweep", None),
        StateKind::TargetAura { .. } => ("TargetAura", None),
        StateKind::TargetSubScript { .. } => ("TargetSubScript", None),
        StateKind::ConstantAccel => ("ConstantAccel", None),
        StateKind::WallClimb => ("WallClimb", None),
        StateKind::Grapple => ("Grapple", None),
        StateKind::FilterArray => ("FilterArray", None),
        StateKind::RecallHistory => ("RecallHistory", None),
        StateKind::RecallRewind => ("RecallRewind", None),
        StateKind::BallRoll { .. } => ("BallRoll", None),
        StateKind::SpatialQuery => ("SpatialQuery", None),
        StateKind::PhysicsExplosion => ("PhysicsExplosion", None),
        StateKind::HitTracker { .. } => ("HitTracker", None),
        StateKind::RayCast => ("RayCast", None),
        StateKind::EntityAttach { .. } => ("EntityAttach", None),
        StateKind::InputControlLock { .. } => ("InputControlLock", None),
        StateKind::FreeFlight => ("FreeFlight", None),
        StateKind::WallCollisionDetector => ("WallCollisionDetector", None),
        StateKind::DirectionalDash => ("DirectionalDash", None),
        StateKind::SurfaceTargetControl => ("SurfaceTargetControl", None),
        StateKind::MotionCurveControl => ("MotionCurveControl", None),
        StateKind::CameraOrbit(_) => ("CameraOrbit", None),
        StateKind::PlacementCast { .. } => ("PlacementCast", None),
        StateKind::TeleportEffect => ("TeleportEffect", None),
        StateKind::ProximityTrigger { .. } => ("ProximityTrigger", None),
        StateKind::CombatStatusMod => ("CombatStatusMod", None),
        StateKind::ContactEntityLink => ("ContactEntityLink", None),
        StateKind::DynamicValueSync => ("DynamicValueSync", None),
        StateKind::ZeroMotionCurve => ("ZeroMotionCurve", None),
        StateKind::ModelPoseRecord => ("ModelPoseRecord", None),
        StateKind::ServerMotionDrive => ("ServerMotionDrive", None),
        StateKind::StatusVisualEffect => ("StatusVisualEffect", None),
        StateKind::ModifierScale => ("ModifierScale", None),
        StateKind::SubgraphLifecycle => ("SubgraphLifecycle", None),
        StateKind::SyncVars => ("SyncVars", None),
        StateKind::RailDrive => ("RailDrive", None),
        StateKind::YawSteer(_) => ("YawSteer", None),
    }
}
