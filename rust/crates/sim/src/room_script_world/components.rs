//! Orthogonal `bevy_ecs` components and resources backing [`super::RoomScriptWorld`].
//!
//! Every scripted entity in a room (`Player`, `StockBot`, `EncounterEnemy`, `RoomPet`,
//! `RoomDeployable`, `Gate`, `Encounter`) attaches only the orthogonal components it
//! actually possesses. There is zero actor-kind or actor-flavor dispatch enum.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    sync::Arc,
};

use bevy_ecs::{component::Component, resource::Resource};
use indexmap::IndexMap;

use crate::{
    anim_timing::AnimationTiming,
    deadeye::DeadeyeScene,
    game_combat::{DeathSourceFacts, RoomScriptRequests, RoomSpatialFrame},
    game_content::{AreaScriptPlacement, SpawnPlacement, TaggedPlacementPosition},
    game_heroes::HeroCatalog,
    game_instance::TeamMemberCounts,
    game_replication::OwnerRoomActivity,
    match_scene::WheelCosmetics,
    mover::VelocityChange,
    mover_settings::{MoverCatalog, MoverSettings},
    npc_catalog::NpcCatalog,
    pve_encounter::{
        messages::{DefenderSighting, SightingSource},
        voice::VoiceRequest,
    },
    room_primitives::{MAP_ENTITY_BIT, ObbTrigger, ObbZone},
    scene_assets::{JunkensteinGate, SpawnAnchors},
    script_codecs::CodecTable,
    script_enemy::SceneMessage,
    script_graph::{GraphStore, ModelHardpoints},
    script_init::{
        AiControlOverride, AiFacing, AiWeaponOverride, BeamContact, CombatModEntry, DeflectState,
        MovementSample, PlayScript, RoomMessage, ScriptedMotion, Site, SurfaceTargetMode,
        TargetTagEffects,
    },
    script_wire::Variables,
    static_ray::Vec3,
    vitals::Vitals,
    world::Movement,
};

/// A room-owned StateScript subject that does not represent a combat actor.
#[derive(Component)]
pub(crate) struct RoomPublicationSubject {
    pub(crate) wire: u32,
    pub(crate) position: Option<[f64; 3]>,
}

/// Frozen room inputs for subjects whose clock uses elapsed match time.
#[derive(Component)]
pub(crate) struct RoomPublicationSample {
    pub(crate) time_ms: u64,
    pub(crate) spatial: Arc<crate::game_combat::RoomSpatialFrame>,
}

/// Mode facts visible to a mounted placement through the mode entity.
#[derive(Component)]
pub(crate) struct RoomPublicationModeInputs(pub(crate) Variables);

/// Last authoritative loading sample. Lobby seats and live bodies can differ
/// from the clients that have finished loading a playing slot.
#[derive(Resource)]
pub(crate) struct RoomLoadingSample {
    pub(crate) loaded: [usize; 2],
    pub(crate) capacities: [Option<u8>; 2],
}

/// Complete shared inputs of the room's authored area mode. Partial
/// publication overrides cannot establish that a rule is absent.
#[derive(Resource)]
pub(crate) struct AreaModeRules(pub(crate) Variables);

/// Effective ruleset values for a room-owned StateScript subject.
#[derive(Component)]
pub(crate) struct RoomPublicationRules(pub(crate) Variables);

/// The authored command sources attached to the bound track mover.
#[derive(Component)]
pub(crate) struct RoomRailDrive {
    pub(crate) player: RailDriveSource,
    pub(crate) automatic: RailDriveSource,
    pub(crate) hold: RailDriveSource,
    pub(crate) retreat: RailDriveSource,
}

pub(crate) struct RailDriveSource {
    pub(crate) source: Site,
    pub(crate) command: Option<(u64, f64)>,
}

pub(crate) fn mount_scene_placements(
    world: &mut bevy_ecs::world::World,
    graphs: &Arc<GraphStore>,
    map: &crate::game_content::GameMap,
) -> Result<(), String> {
    let wires = map
        .placeables
        .iter()
        .map(|&id| MAP_ENTITY_BIT | id)
        .collect();
    world.insert_resource(RoomPlacementIdentities(wires));
    world.insert_resource(PlacementAreas::new(&map.spawn_room_script_placements));
    world.insert_resource(RoomSpawnTags::new(&map.spawn_placements));
    super::dynamic_definitions::mount_placements(world, graphs, &map.tagged_placement_positions)
}

/// Static placement identities admitted by the prepared room.
#[derive(Resource)]
pub(crate) struct RoomPlacementIdentities(pub(crate) BTreeSet<u32>);

/// Team assignments written by static placement StateScript components.
#[derive(Resource, Default)]
pub(crate) struct RoomPlacementTeams(pub(crate) BTreeMap<u32, i8>);

pub(super) struct TaggedPose {
    pub position: [f64; 3],
    pub forward: Option<[f64; 3]>,
}

/// Positions and target tags of the room's authored static placements.
#[derive(Resource, Clone)]
pub(crate) struct RoomTaggedPlacements {
    pub(super) by_tag: Arc<BTreeMap<u64, BTreeSet<u32>>>,
    pub(super) poses: Arc<BTreeMap<u32, TaggedPose>>,
}

impl RoomTaggedPlacements {
    pub(crate) fn new<'a>(
        placements: impl IntoIterator<Item = &'a TaggedPlacementPosition>,
    ) -> Self {
        let mut by_tag = BTreeMap::<_, BTreeSet<_>>::new();
        let mut poses = BTreeMap::new();
        for placement in placements {
            if placement.target_tags.is_empty() {
                continue;
            }
            let forward = placement.rotation.and_then(|[x, y, z, w]| {
                let norm = x * x + y * y + z * z + w * w;
                ((norm - 1.0).abs() < 0.001).then(|| {
                    [
                        2.0 * (x * z + w * y),
                        2.0 * (y * z - w * x),
                        1.0 - 2.0 * (x * x + y * y),
                    ]
                    .map(|axis| f64::from(axis as f32))
                })
            });
            poses.insert(
                MAP_ENTITY_BIT | placement.placeable,
                TaggedPose {
                    position: placement.position,
                    forward,
                },
            );
            for &tag in &placement.target_tags {
                by_tag
                    .entry(tag)
                    .or_default()
                    .insert(MAP_ENTITY_BIT | placement.placeable);
            }
        }
        Self {
            by_tag: Arc::new(by_tag),
            poses: Arc::new(poses),
        }
    }
}

/// Shared variables initialized by placed scripts and read by other room VMs.
#[derive(Resource, Default)]
pub(crate) struct RoomPlacementScriptVariables(pub(crate) BTreeMap<u32, Variables>);

/// Messages exchanged while the placed startup graphs are mounted.
#[derive(Resource, Default)]
pub(crate) struct RoomStartupScripts {
    pub(crate) mode_inbox: Vec<(u32, RoomMessage)>,
}

#[derive(Component)]
pub(crate) struct PlacedVoiceEmitter {
    pub(crate) catalog: Arc<crate::actor_voice::ActorVoiceCatalog>,
    pub(crate) voice_set: u64,
    pub(crate) selection: usize,
    pub(crate) busy_until: f64,
    pub(crate) duration: f64,
    pub(crate) pending: Option<VoiceRequest>,
}

#[derive(Resource)]
pub(crate) struct PlacementAreas(
    pub(super) BTreeMap<u32, ObbZone>,
    pub(super) BTreeMap<u64, Vec<u32>>,
);

/// Tagged spawn markers admitted by the room's selected placement catalog.
#[derive(Resource, Default)]
pub(crate) struct RoomSpawnTags(pub(super) BTreeMap<u64, Vec<u32>>);

impl RoomSpawnTags {
    pub(crate) fn new(placements: &BTreeMap<u32, SpawnPlacement>) -> Self {
        let mut tags = BTreeMap::<_, Vec<_>>::new();
        for (&placement, marker) in placements {
            for &label in &marker.tags {
                let placements = tags.entry(label).or_default();
                let wire = MAP_ENTITY_BIT | placement;
                if placements.last() != Some(&wire) {
                    placements.push(wire);
                }
            }
        }
        Self(tags)
    }
}

impl PlacementAreas {
    pub(crate) fn new(placements: &[AreaScriptPlacement]) -> Self {
        let mut areas = Self(
            placements
                .iter()
                .map(|row| {
                    let boxes = row.trigger_boxes.iter().copied().map(ObbTrigger::from_raw);
                    (
                        MAP_ENTITY_BIT | row.placeable,
                        ObbZone::new(boxes.collect()),
                    )
                })
                .collect(),
            BTreeMap::new(),
        );
        for row in placements {
            areas.add_tags(MAP_ENTITY_BIT | row.placeable, &row.target_tags);
        }
        areas
    }

    pub(crate) fn add_tags(&mut self, entity: u32, tags: &[u64]) {
        for &tag in tags {
            let targets = self.1.entry(tag).or_default();
            if !targets.contains(&entity) {
                targets.push(entity);
            }
        }
    }
}

/// Recent owner command view snapshot used for frame-aligned spray/ray queries.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ScriptCommandView {
    pub(crate) frame: u32,
    pub(crate) eye: Vec3,
    pub(crate) direction: Vec3,
}

/// Shared per-world StateScript environment stored as a `bevy_ecs::Resource`.
#[derive(Resource, Clone)]
pub(crate) struct ScriptEnvResource {
    pub(crate) graphs: Arc<GraphStore>,
    pub(crate) mode: u64,
    pub(crate) spatial_frame: Option<Arc<RoomSpatialFrame>>,
    pub(crate) anim_timing: Option<Arc<AnimationTiming>>,
    pub(crate) team_member_counts: Option<TeamMemberCounts>,
    pub(crate) mode_voice_set: Option<u64>,
    pub(crate) mode_variables: Arc<Variables>,
    pub(crate) retired_entities: Arc<BTreeSet<u32>>,
    pub(crate) unpossess_messages: Arc<BTreeSet<u64>>,
    pub(crate) frame: u32,
    pub(crate) now_secs: f64,
    pub(crate) room_activity: Option<OwnerRoomActivity>,
    pub(crate) free_for_all: bool,
    pub(crate) status_scripts: Arc<crate::status_catalog::StatusScriptsCatalog>,
}

impl ScriptEnvResource {
    pub(crate) fn new(graphs: Arc<GraphStore>, mode: u64) -> Self {
        Self {
            graphs,
            mode,
            spatial_frame: None,
            anim_timing: None,
            team_member_counts: None,
            mode_voice_set: None,
            mode_variables: Arc::default(),
            retired_entities: Arc::default(),
            unpossess_messages: Arc::default(),
            frame: 0,
            now_secs: 0.0,
            room_activity: None,
            free_for_all: false,
            status_scripts: crate::status_catalog::StatusScriptsCatalog::empty_shared(),
        }
    }
}

/// Structural identity and capability flags for any scripted ECS entity.
///
/// Contains pure structural facts and capability booleans — zero actor-kind enums.
#[derive(Component, Clone, Default)]
pub(crate) struct ScriptSubjectComponent {
    pub(crate) entity: u32,
    pub(crate) controller: u32,
    pub(crate) owner: u32,
    pub(crate) hero: u64,
    pub(crate) body_definition: u64,
    pub(crate) team: Option<u8>,
    /// Explicit body filter bitmask when authored (0 => derive from `team` and `dead`).
    pub(crate) body_filter: u64,
    pub(crate) pool_types_known: bool,
    pub(crate) dead: bool,
    /// Placement graphs excluded from generic body runtime on this subject.
    pub(crate) placement_graphs: Vec<u32>,
    pub(crate) in_transfer_startup: bool,
    pub(crate) controller_on_fire: bool,
    pub(crate) voice_variant_counter: usize,
    pub(crate) voice_cooldowns: BTreeMap<(u64, u64), u32>,
}

impl ScriptSubjectComponent {
    pub(crate) fn filter_flags(&self) -> u64 {
        if self.body_filter != 0 {
            self.body_filter
        } else if let Some(team) = self.team {
            crate::entity_script_host::EntityScriptHost::encode_body_filter_flags(team, self.dead)
        } else {
            0
        }
    }

    pub(crate) fn matches_site_entity(&self, entity: u32) -> bool {
        entity == self.entity || (self.controller != 0 && entity == self.controller)
    }
}

/// Spatial pose, kinematics, mover settings, and view history for a scripted entity.
#[derive(Clone, Debug)]
pub(crate) struct BlinkSweepState {
    pub(crate) step_delta: [f64; 3],
    pub(crate) remaining_ticks: u32,
    pub(crate) next_frame: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct RecallRewindState {
    pub(crate) trail: Vec<(u32, [f64; 3])>,
    pub(crate) target_hp: f64,
    pub(crate) elapsed_ticks: u32,
    pub(crate) total_ticks: u32,
    pub(crate) entry_ticks: u32,
    pub(crate) exit_ticks: u32,
}

#[derive(Component, Clone)]
pub(crate) struct ScriptPoseComponent {
    pub(crate) position: [f64; 3],
    pub(crate) eye_position: Option<[f64; 3]>,
    pub(crate) velocity: [f64; 3],
    pub(crate) forward: [f64; 3],
    pub(crate) movement: Movement,
    pub(crate) movement_sample: Option<MovementSample>,
    pub(crate) throttles: [i8; 2],
    pub(crate) walk_speed: f64,
    pub(crate) collision_category: u16,
    pub(crate) mover_settings: MoverSettings,
    pub(crate) model_hardpoints: Option<Arc<ModelHardpoints>>,
    pub(crate) recall_history: VecDeque<(u32, [f64; 3], f64)>,
    pub(crate) recall_rewind: Option<RecallRewindState>,
    pub(crate) blink_sweep: Option<BlinkSweepState>,
    pub(crate) command_views: VecDeque<ScriptCommandView>,
    pub(crate) wall_contacts: BTreeSet<Site>,
}

impl Default for ScriptPoseComponent {
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            eye_position: None,
            velocity: [0.0; 3],
            forward: [0.0, 0.0, 1.0],
            movement: Movement::default(),
            movement_sample: None,
            throttles: [0; 2],
            walk_speed: 5.5,
            collision_category: 0,
            mover_settings: MoverSettings::default(),
            model_hardpoints: None,
            recall_history: VecDeque::new(),
            recall_rewind: None,
            blink_sweep: None,
            command_views: VecDeque::new(),
            wall_contacts: BTreeSet::new(),
        }
    }
}

/// Authoritative vitals and death source facts.
#[derive(Component, Clone)]
pub(crate) struct ScriptVitalsComponent {
    pub(crate) vitals: Vitals,
    pub(crate) death_source: Option<DeathSourceFacts>,
}

#[derive(Component, Clone, Copy)]
pub(crate) struct AuthoredPetOwner(pub(crate) u32);

/// Target tags, combat modifiers, deflect state, display names, auras, and pet/swap state.
#[derive(Component, Clone, Default)]
pub(crate) struct ScriptTagsAndModsComponent {
    pub(crate) base_target_tags: Option<BTreeSet<u64>>,
    pub(crate) target_tag_effects: TargetTagEffects,
    pub(crate) combat_mods: BTreeMap<Site, CombatModEntry>,
    pub(crate) deflect: BTreeMap<Site, DeflectState>,
    pub(crate) display_names: HashMap<Site, u64>,
    pub(crate) active_auras: BTreeMap<Site, (Vec<u32>, u64, Option<f64>)>,
    pub(crate) pet_positions: BTreeMap<u32, ([f64; 3], f64)>,
    pub(crate) bound_projectiles: BTreeSet<u32>,
    pub(crate) spawned_possessables: BTreeMap<u32, u64>,
    pub(crate) pending_body_swap: Option<u64>,
    pub(crate) knockback_scale: Option<f64>,
    pub(crate) model_suppressed: bool,
}

/// Maximum queued scripted motions per entity before backpressure rejects new entries.
pub(crate) const MAX_SCRIPTED_MOTION_QUEUE: usize = 8;

/// Shared combat modifier aggregation enforcing OW1's `-50%` cap on stacked
/// non-invulnerable incoming damage reduction while keeping invulnerability and
/// incoming damage amplification (e.g. Discord) intact.
pub fn aggregate_combat_modifiers<'a>(
    entries: impl IntoIterator<Item = &'a CombatModEntry>,
) -> (f64, f64, f64, f64, bool) {
    const OUT_DMG: u64 = 0x0d80_0000_0000_0317;
    const IN_DMG: u64 = 0x0d80_0000_0000_0318;
    const OUT_HEAL: u64 = 0x0d80_0000_0000_0319;
    const IN_HEAL: u64 = 0x0d80_0000_0000_031a;
    const MAX_DAMAGE_REDUCTION: f64 = 0.5;
    let (mut out_d, mut out_h, mut in_h, mut cc_immune) = (1.0_f64, 1.0_f64, 1.0_f64, false);
    let mut dr_reduction = 0.0_f64;
    let mut in_d_amp = 1.0_f64;
    let mut invulnerable = false;
    for entry in entries {
        cc_immune |= entry.cc_immune;
        let apply = |slot: &mut f64| {
            if entry.multiplicative {
                *slot *= entry.value.max(0.0);
            } else {
                *slot = (*slot + entry.value).max(0.0);
            }
        };
        match entry.stat {
            OUT_DMG => apply(&mut out_d),
            IN_DMG => {
                if (entry.multiplicative && entry.value <= 0.001)
                    || (!entry.multiplicative && entry.value <= -0.999)
                {
                    invulnerable = true;
                } else if entry.multiplicative {
                    if entry.value < 1.0 {
                        dr_reduction += 1.0 - entry.value.max(0.0);
                    } else {
                        in_d_amp *= entry.value;
                    }
                } else if entry.value < 0.0 {
                    dr_reduction += -entry.value;
                } else {
                    in_d_amp += entry.value;
                }
            }
            OUT_HEAL => apply(&mut out_h),
            IN_HEAL => apply(&mut in_h),
            _ => {}
        }
    }
    let in_d = if invulnerable {
        0.0
    } else {
        (1.0 - dr_reduction.min(MAX_DAMAGE_REDUCTION)) * in_d_amp
    };
    (
        out_d.clamp(0.0, 5.0),
        in_d.clamp(0.0, 5.0),
        out_h.clamp(0.0, 5.0),
        in_h.clamp(0.0, 5.0),
        cc_immune,
    )
}

/// Script-emitted velocity changes, scripted motion, aim locks, and facing claims.
#[derive(Component, Clone, Default)]
pub(crate) struct ScriptMotionOutboxComponent {
    /// `(frame, change, cap_horizontal)`
    pub(crate) velocity_changes: Vec<(u32, VelocityChange, bool)>,
    pub(crate) scripted_motion: VecDeque<(u32, ScriptedMotion)>,
    pub(crate) cinematic_aim: IndexMap<Site, [i32; 2]>,
    pub(crate) pitch_lock: IndexMap<Site, i32>,
    pub(crate) surface_target_mode: IndexMap<Site, SurfaceTargetMode>,
    pub(crate) facing_claims: IndexMap<Site, AiFacing>,
}

/// Owner-driven cosmetics, PvE defender sighting state, and Deadeye target scene.
#[derive(Component, Clone, Default)]
pub(crate) struct ScriptOwnerInputComponent {
    pub(crate) wheel_cosmetics: WheelCosmetics,
    pub(crate) defenders: Arc<[u32]>,
    pub(crate) sightings: Vec<DefenderSighting>,
    pub(crate) sighting_source: Option<SightingSource>,
    pub(crate) deadeye_scene: DeadeyeScene,
    pub(crate) has_deadeye: bool,
}

/// AI overrides, beam contacts, and pending self play-script queue.
#[derive(Component, Clone, Default)]
pub(crate) struct ScriptAiControlComponent {
    pub(crate) ai_control_overrides: BTreeMap<(u16, u16), AiControlOverride>,
    pub(crate) ai_weapon_overrides: BTreeMap<(u16, u16), AiWeaponOverride>,
    pub(crate) ai_facing: BTreeMap<(u16, u16), AiFacing>,
    pub(crate) summoner_rays: [BeamContact; 2],
    pub(crate) objective_route_active: Option<bool>,
    pub(crate) retirement_requested: bool,
    pub(crate) body_display_names: BTreeMap<u32, String>,
    pub(crate) pending_self_play_scripts: Vec<(Site, PlayScript)>,
}

/// Outbox of cross-actor room script requests (`RoomScriptRequests`).
#[derive(Component, Clone, Default)]
pub(crate) struct ScriptRequestsOutboxComponent {
    pub(crate) script_requests: RoomScriptRequests,
    pub(crate) projectile_amplification: Option<Arc<crate::game_hitscan::RayAmplification>>,
    pub(crate) projectile_combat_owner: Option<u32>,
}

/// Services needed by an objective director (`Encounter`) to spawn authored enemies directly
/// into the room's `bevy_ecs::World`.
#[derive(Clone)]
pub(crate) struct DirectorEnemySpawner {
    pub(crate) graphs: Arc<GraphStore>,
    pub(crate) codecs: Arc<CodecTable>,
    pub(crate) catalog: Option<Arc<NpcCatalog>>,
    pub(crate) heroes: Arc<HeroCatalog>,
    pub(crate) movers: Arc<MoverCatalog>,
    pub(crate) mode: u64,
    pub(crate) mode_variables: Arc<Variables>,
    pub(crate) tick: u32,
}

/// Destructible objective state attached to a map gate/objective entity.
#[derive(Component, Clone, Default)]
pub(crate) struct ScriptGateComponent {
    pub(crate) entity: u32,
    pub(crate) team: Option<i8>,
    pub(crate) messages: Vec<SceneMessage>,
    pub(crate) voice_requests: Vec<VoiceRequest>,
    pub(crate) voice_variation: u64,
}

/// Encounter director state attached to the room's mode entity (`GAME_MODE_ENTITY`).
#[derive(Component, Clone)]
pub(crate) struct ScriptEncounterComponent {
    pub(crate) gate: JunkensteinGate,
    pub(crate) anchors: Arc<SpawnAnchors>,
    pub(crate) gate_variables: Variables,
    pub(crate) director_team: u8,
    pub(crate) difficulty: u64,
    pub(crate) result_action: Option<Site>,
    pub(crate) screens_complete: bool,
    pub(crate) spawner: Option<DirectorEnemySpawner>,
}

/// Dual-entity NPC (body + controller) script state attached to encounter NPCs.
#[derive(Component, Clone)]
pub(crate) struct ScriptNpcPairComponent {
    pub(crate) controller_definition: u64,
    pub(crate) skin: Option<u64>,
    pub(crate) gate: Option<crate::script_enemy::EnemyGate>,
    pub(crate) roster: Option<Arc<Vec<crate::script_enemy::EnemyTarget>>>,
    pub(crate) spawn_anchors: Option<Arc<SpawnAnchors>>,
    pub(crate) game_params: Option<Arc<crate::game_params::GameParamsCatalog>>,
    pub(crate) body_variables: Variables,
    pub(crate) controller_variables: Variables,
    pub(crate) control_records: crate::script_enemy::AiControlRecords,
    pub(crate) behavior_records: IndexMap<(u32, u16, u16), crate::script_init::AiBehaviorRequest>,
    pub(crate) messages: VecDeque<crate::script_enemy::PairDelivery>,
    pub(crate) retirement_requested: bool,
}

pub(crate) fn mount_area_rules(
    world: &mut bevy_ecs::world::World,
    graphs: &crate::script_graph::GraphStore,
    mode: u64,
    preset: u64,
    overrides: Option<&crate::pvp_rules::CustomModeRules>,
) {
    let Some(mut seed) = graphs.area_mode_variables(mode, preset) else {
        return;
    };
    if let Some(rules) = overrides {
        rules.apply_mode_variables(&mut seed);
    }
    // The opening owns this setting once the first playing seat loads.
    seed.shift_remove(&crate::pvp_mode::SETTING_START_MODE);
    world.insert_resource(AreaModeRules(seed));
}

#[cfg(test)]
mod tests {
    use super::*;

    const IN_DMG: u64 = 0x0d80_0000_0000_0318;
    const OUT_DMG: u64 = 0x0d80_0000_0000_0317;

    fn mod_entry(stat: u64, multiplicative: bool, value: f64, cc_immune: bool) -> CombatModEntry {
        CombatModEntry {
            stat,
            multiplicative,
            value,
            cc_immune,
            critical_profile: None,
        }
    }

    #[test]
    fn aggregate_combat_modifiers_caps_stacked_dr_at_fifty_percent() {
        let nano = mod_entry(IN_DMG, false, -0.5, false);
        let fortify = mod_entry(IN_DMG, false, -0.4, true);
        let ironclad = mod_entry(IN_DMG, true, 0.8, false);
        let discord = mod_entry(IN_DMG, true, 1.25, false);
        let nano_out = mod_entry(OUT_DMG, false, 0.5, false);

        // Single Nano = -50% DR (0.5x incoming).
        let (out_d, in_d, _, _, _) = aggregate_combat_modifiers([&nano, &nano_out]);
        assert!((out_d - 1.5).abs() < 1e-9);
        assert!((in_d - 0.5).abs() < 1e-9);

        // Nano (-50%) + Fortify (-40%) MUST cap at -50% DR (0.5x incoming, NOT 0.1x).
        let (_, in_d, _, _, cc_immune) = aggregate_combat_modifiers([&nano, &fortify]);
        assert!((in_d - 0.5).abs() < 1e-9, "expected 0.5, got {in_d}");
        assert!(cc_immune);

        // Ironclad (0.8x = -20%) + Nano (-50%) MUST cap at -50% DR (0.5x).
        let (_, in_d, _, _, _) = aggregate_combat_modifiers([&ironclad, &nano]);
        assert!((in_d - 0.5).abs() < 1e-9, "expected 0.5, got {in_d}");

        // Fortify (-40% -> 0.6x) + Discord (1.25x) = 0.75x.
        let (_, in_d, _, _, _) = aggregate_combat_modifiers([&fortify, &discord]);
        assert!((in_d - 0.75).abs() < 1e-9, "expected 0.75, got {in_d}");

        // Invulnerability (0.0x) overrides everything.
        let invuln = mod_entry(IN_DMG, true, 0.0, false);
        let (_, in_d, _, _, _) = aggregate_combat_modifiers([&invuln, &discord]);
        assert_eq!(in_d, 0.0);
    }
}
