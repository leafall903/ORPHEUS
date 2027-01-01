//! Match map selection and spawn transforms for the 104319 runtime catalog.
//!
//! Ported from the map portion of ow174/game/content.py.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs, io,
    path::Path,
    sync::Arc,
};

use indexmap::IndexMap;
use serde::Deserialize;

use crate::collision_cache::{Placement, Shape};
use crate::pvp_mode::{
    MODE_ASSAULT, MODE_CONTROL, MODE_ESCORT, MODE_HYBRID, ModePlaceablesCatalog,
};
use crate::room_primitives::{BarrierEntry, BarrierKind, SplineNode};
use orpheus_core::parse_guid;

pub use orpheus_content::{JUNKENSTEIN_ENDLESS, JUNKENSTEIN_REVENGE, JunkensteinCard};
pub const PRACTICE_RANGE_MAP: u64 = 0x0800_0000_0000_0688;
pub const PRACTICE_RANGE_MODE: u64 = 0x0230_0000_0000_0018;
pub(crate) const WORKSHOP_CHAMBER_MAP: u64 = 0x0800_0000_0000_0c48;
pub(crate) const TUTORIAL_MODE: u64 = 0x0230_0000_0000_0019;
pub const JUNKENSTEIN_MAP: u64 = 0x0800_0000_0000_06c9;
pub const SPAWN_SPACING: f64 = 1.5;

const PRACTICE_RANGE_DISPLAY: &str = "Practice Range";
// The retail loader waits for these modes to publish their own script state.
const SCRIPTED_LOADING_MODES: [u64; 5] = [
    0x0230_0000_0000_0008,
    0x0230_0000_0000_000f,
    0x0230_0000_0000_001a,
    0x0230_0000_0000_0025,
    0x0230_0000_0000_0043,
];

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct Spawn {
    pub team: Option<u8>,
    pub position: [f64; 3],
    #[serde(default)]
    pub yaw: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SpawnPlacement {
    pub(crate) spawn: Spawn,
    pub(crate) tags: Vec<u64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct MapObjective {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub placeable: Option<u32>,
    #[serde(default)]
    pub position: [f64; 3],
    #[serde(default)]
    pub rotation: Option<[f64; 4]>,
    #[serde(default)]
    pub objective: Option<u32>,
    #[serde(default)]
    pub(crate) attack_tag: Option<String>,
    #[serde(default)]
    pub(crate) defense_tag: Option<String>,
    #[serde(default)]
    pub stage: Option<usize>,
    #[serde(default)]
    pub submap_name: Option<String>,
    #[serde(default)]
    pub outlines: Vec<u32>,
    #[serde(default)]
    pub escort_seconds: Option<f64>,
    #[serde(default)]
    pub(crate) initialization_script: Option<PlacementScriptBinding>,
    /// Authored placement attachments alongside the objective registration script.
    #[serde(default)]
    pub(crate) script_bindings: Vec<PlacementScriptBinding>,
    #[serde(default)]
    pub(crate) target_tags: Vec<u64>,
    #[serde(default)]
    pub casual_seconds: Option<f64>,
    #[serde(default)]
    pub unlock_delay: f64,
    #[serde(default)]
    pub unlock_seconds: f64,
    #[serde(default)]
    pub auto_drive: bool,
    #[serde(default)]
    pub speed_multiplier: Option<f64>,
    #[serde(default)]
    pub round_seconds: Option<f64>,
    #[serde(default)]
    pub capture_seconds: Option<f64>,
    #[serde(default)]
    pub decay_seconds: Option<f64>,
    #[serde(default)]
    pub capture_boxes: Vec<[f64; 10]>,
    #[serde(default)]
    pub outline: Option<u32>,
    #[serde(default)]
    pub(crate) outline_script_bindings: Vec<PlacementScriptBinding>,
    #[serde(default)]
    pub collision: Vec<serde_json::Value>,
    #[serde(default = "unit_scale")]
    pub scale: [f32; 3],
}

fn unit_scale() -> [f32; 3] {
    [1.0; 3]
}

#[derive(Clone, Debug, PartialEq)]
pub struct ObjectiveModel {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub shapes: Vec<serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PayloadRoute {
    pub nodes: Vec<SplineNode>,
    /// Script attachments keyed by their index in `nodes`.
    pub waypoints: BTreeMap<usize, RailWaypointPlacement>,
    pub(crate) barrier_scripts: BTreeMap<u32, Vec<PlacementScriptBinding>>,
    pub barriers: Vec<BarrierEntry>,
    pub stage_seconds: Vec<f64>,
    pub later_spawns: Vec<Vec<Spawn>>,
    pub speed_scale: f64,
    pub cart_model: ObjectiveModel,
    pub room_models: BTreeMap<u32, ObjectiveModel>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct RailWaypointPlacement {
    pub placeable: u32,
    pub script_bindings: Vec<PlacementScriptBinding>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CaptureCourse {
    pub(crate) barrier_scripts: BTreeMap<u32, Vec<PlacementScriptBinding>>,
    pub barriers: Vec<BarrierEntry>,
    pub later_spawns: Vec<Vec<Spawn>>,
    pub room_models: BTreeMap<u32, ObjectiveModel>,
    pub speed_scale: f64,
    pub control: Option<ControlCourse>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ControlCourse {
    pub rules: crate::pvp_mode::ControlRuleSettings,
    pub healing_rooms: Vec<ControlHealingRoom>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct ControlHealingRoom {
    pub stage: usize,
    pub team: u8,
    pub boxes: Vec<[f64; 10]>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct TargetConsole {
    pub placeable: u32,
    pub position: [f64; 3],
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub(crate) struct ScenePlacementPose {
    pub(crate) placeable: u32,
    pub(crate) position: [f64; 3],
    pub(crate) rotation: [f64; 4],
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct TaggedPlacementPosition {
    pub(crate) placeable: u32,
    pub(crate) definition: Option<u64>,
    pub(crate) position: [f64; 3],
    pub(crate) rotation: Option<[f64; 4]>,
    // None is unscoped. An explicit empty list has no matching mode.
    mode_guids: Option<Vec<u64>>,
    pub(crate) target_tags: Vec<u64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct AreaScriptPlacement {
    pub placeable: u32,
    pub position: [f64; 3],
    pub trigger_boxes: Vec<[f64; 10]>,
    pub target_tags: Vec<u64>,
    pub script_bindings: Vec<PlacementScriptBinding>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct VoiceScriptPlacement {
    pub(crate) placeable: u32,
    pub(crate) position: [f64; 3],
    pub(crate) voice_set: u64,
    pub(crate) script_bindings: Vec<PlacementScriptBinding>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct RouteGateNotificationPlacement {
    pub(crate) placeable: u32,
    pub(crate) script_bindings: Vec<PlacementScriptBinding>,
}

pub(crate) struct HealthPackPlacement<'a> {
    pub(crate) spec: crate::map_environment::HealthPackSpec,
    pub(crate) scripts: &'a [PlacementScriptBinding],
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct PlacementScriptBinding {
    pub graph: u32,
    pub variables: BTreeMap<u32, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SceneCollision {
    pub(crate) placeable: u32,
    pub(crate) placement: Placement,
    pub(crate) shapes: Arc<[Shape]>,
}

#[derive(Deserialize)]
struct RawSceneCollision {
    placeable: u32,
    #[serde(flatten)]
    placement: Placement,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GameMap {
    pub name: String,
    pub map_guid: u64,
    pub mode_guid: u64,
    pub preset_guid: u64,
    pub placeables: Vec<u32>,
    pub first_entity: Option<u32>,
    pub(crate) scene_placement_poses: Vec<ScenePlacementPose>,
    pub(crate) tagged_placement_positions: Vec<TaggedPlacementPosition>,
    pub(crate) scene_collision: Vec<SceneCollision>,
    pub spawn_room_script_placements: Vec<AreaScriptPlacement>,
    pub(crate) spawn_placements: BTreeMap<u32, SpawnPlacement>,
    pub spawns: Vec<Spawn>,
    pub objectives: Vec<MapObjective>,
    pub payload_route: Option<PayloadRoute>,
    pub capture_course: Option<CaptureCourse>,
    pub mode_name: String,
    pub team_sizes: Vec<u8>,
    pub free_for_all: bool,
    pub practice_barriers: Vec<BarrierEntry>,
    pub practice_health_packs: Vec<u32>,
    pub hero_target_spawn: Option<Spawn>,
    pub hero_target_console: Option<TargetConsole>,
    pub pve_encounter: bool,
}

impl GameMap {
    /// Strongly typed CASC map GUID for all map-level logic and indexing.
    pub fn map_guid_typed(&self) -> orpheus_core::MapGuid {
        orpheus_core::MapGuid::new(self.map_guid)
    }

    /// Strongly typed CASC mode GUID for all mode-level logic and indexing.
    pub fn mode_guid_typed(&self) -> orpheus_core::ModeGuid {
        orpheus_core::ModeGuid::new(self.mode_guid)
    }

    /// Opaque localized map display name for user-facing output only.
    pub fn display_name(&self) -> orpheus_core::LocalizedText {
        orpheus_core::LocalizedText::new(self.name.clone())
    }

    /// The training route has an explicit map, mode, and first spawn.
    pub fn practice_range() -> Self {
        Self {
            name: PRACTICE_RANGE_DISPLAY.into(),
            map_guid: PRACTICE_RANGE_MAP,
            mode_guid: PRACTICE_RANGE_MODE,
            preset_guid: 0,
            placeables: vec![0x88, 0x22e, 0x234, 0x289],
            first_entity: None,
            scene_placement_poses: Vec::new(),
            tagged_placement_positions: Vec::new(),
            scene_collision: Vec::new(),
            spawn_room_script_placements: Vec::new(),
            spawn_placements: BTreeMap::new(),
            spawns: vec![Spawn {
                team: None,
                position: [54.56507, 1.0, 42.14788],
                yaw: -170.3434,
            }],
            objectives: Vec::new(),
            payload_route: None,
            capture_course: None,
            mode_name: PRACTICE_RANGE_DISPLAY.into(),
            team_sizes: vec![1, 0],
            free_for_all: false,
            practice_barriers: Vec::new(),
            practice_health_packs: Vec::new(),
            hero_target_spawn: None,
            hero_target_console: None,
            pve_encounter: false,
        }
    }

    /// Cycle through a team's points (or all points if that team has none).
    /// Players sharing a point alternate along its local right-hand axis.
    pub fn spawn_point(&self, team: u8, number: usize) -> Option<([f64; 3], f64)> {
        spawn_point(&self.spawns, team, number)
    }

    pub(crate) fn spawn_for_stage(
        &self,
        team: u8,
        number: usize,
        stage: usize,
    ) -> Option<([f64; 3], f64)> {
        self.payload_route
            .as_ref()
            .map(|route| &route.later_spawns)
            .or_else(|| {
                self.capture_course
                    .as_ref()
                    .map(|course| &course.later_spawns)
            })
            .and_then(|spawns| spawns.get(stage.checked_sub(1)?))
            .filter(|spawns| spawns.iter().any(|spawn| spawn.team == Some(team)))
            .and_then(|spawns| spawn_point(spawns, team, number))
            .or_else(|| self.spawn_point(team, number))
    }

    pub fn spawns_for_stage(&self, team: u8, stage: usize) -> &[Spawn] {
        self.payload_route
            .as_ref()
            .map(|route| &route.later_spawns)
            .or_else(|| {
                self.capture_course
                    .as_ref()
                    .map(|course| &course.later_spawns)
            })
            .and_then(|spawns| spawns.get(stage.checked_sub(1)?))
            .filter(|spawns| spawns.iter().any(|spawn| spawn.team == Some(team)))
            .map_or(self.spawns.as_slice(), Vec::as_slice)
    }
}

fn spawn_point(spawns: &[Spawn], team: u8, number: usize) -> Option<([f64; 3], f64)> {
    let for_team = |spawn: &&Spawn| spawn.team.is_none() || spawn.team == Some(team);
    let count = spawns.iter().filter(for_team).count();
    let row_size = if count == 0 { spawns.len() } else { count };
    let index = number.checked_rem(row_size)?;
    let spawn = spawns
        .iter()
        .filter(|spawn| count == 0 || for_team(spawn))
        .nth(index)?;
    let row = number / row_size;
    let side = row.div_ceil(2) as f64 * SPAWN_SPACING;
    let side = if row != 0 && row % 2 == 0 {
        -side
    } else {
        side
    };
    let (sin, cos) = spawn.yaw.to_radians().sin_cos();
    let [x, y, z] = spawn.position;
    Some(([x - cos * side, y, z + sin * side], spawn.yaw))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MapListing {
    pub guid: u64,
    pub name: String,
}

#[derive(Debug, Default)]
pub struct MapCatalog {
    entries: IndexMap<u64, MapEntry>,
}

impl MapCatalog {
    pub(crate) fn health_pack_placements(
        &self,
        map: u64,
    ) -> io::Result<Vec<HealthPackPlacement<'_>>> {
        let Some(entry) = self.entries.get(&map) else {
            return Ok(Vec::new());
        };
        let mut ids = BTreeSet::new();
        entry
            .health_packs
            .iter()
            .map(|pack| {
                let invalid = || {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!(
                            "invalid health pack placement {} on map {map:016X}",
                            pack.placeable,
                        ),
                    )
                };
                let position = pack.position.ok_or_else(invalid)?;
                let mega = match pack.kind {
                    Some(HealthPackKind::Large) => true,
                    Some(HealthPackKind::Small) => false,
                    None => return Err(invalid()),
                };
                if !ids.insert(pack.placeable)
                    || !entry.mirrored.contains(&pack.placeable)
                    || pack.script_bindings.is_empty()
                    || !position.into_iter().all(f64::is_finite)
                {
                    return Err(invalid());
                }
                Ok(HealthPackPlacement {
                    spec: crate::map_environment::HealthPackSpec {
                        position,
                        mega,
                        placeable: Some(pack.placeable),
                        modes: None,
                    },
                    scripts: &pack.script_bindings,
                })
            })
            .collect()
    }

    pub(crate) fn spawn_room_placements(
        &self,
        map: u64,
        mode: u64,
    ) -> Option<&[AreaScriptPlacement]> {
        self.entries
            .get(&map)?
            .spawn_room_script_placements_by_mode
            .get(&mode)
            .map(Vec::as_slice)
    }

    pub(crate) fn area_placements(&self, map: u64, mode: u64) -> &[AreaScriptPlacement] {
        self.entries
            .get(&map)
            .and_then(|entry| entry.area_script_placements_by_mode.get(&mode))
            .map_or(&[], Vec::as_slice)
    }

    pub(crate) fn voice_placements(&self, map: u64, mode: u64) -> &[VoiceScriptPlacement] {
        self.entries
            .get(&map)
            .and_then(|entry| entry.voice_script_placements_by_mode.get(&mode))
            .map_or(&[], Vec::as_slice)
    }

    pub(crate) fn route_gate_notification_placements(
        &self,
        map: u64,
        mode: u64,
    ) -> &[RouteGateNotificationPlacement] {
        self.entries
            .get(&map)
            .and_then(|entry| entry.route_gate_notification_placements_by_mode.get(&mode))
            .map_or(&[], Vec::as_slice)
    }

    /// Read game_maps_174.json from the selected runtime. A missing catalog
    /// still leaves the built-in training route available.
    pub fn load(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref();
        match path.metadata() {
            Ok(metadata) if !metadata.is_file() => Ok(Self::default()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
            Ok(_) => Self::from_json(&fs::read_to_string(path)?),
        }
    }

    pub fn from_json(text: &str) -> io::Result<Self> {
        let raw: IndexMap<String, RawMap> = serde_json::from_str(text)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let mut entries = IndexMap::with_capacity(raw.len());
        for (guid, raw) in raw {
            let modes = raw
                .modes
                .iter()
                .map(|mode| hex_guid(mode))
                .collect::<io::Result<_>>()?;
            let placeables_by_mode = raw
                .placeables_by_mode
                .unwrap_or_default()
                .into_iter()
                .map(|(mode, indexes)| Ok((hex_guid(&mode)?, indexes)))
                .collect::<io::Result<_>>()?;
            let scene_placement_poses_by_mode = raw
                .scene_placement_poses_by_mode
                .into_iter()
                .map(|(mode, poses)| Ok((hex_guid(&mode)?, poses)))
                .collect::<io::Result<_>>()?;
            let spawn_room_script_placements_by_mode = raw
                .spawn_room_script_placements_by_mode
                .into_iter()
                .map(|(mode, placements)| Ok((hex_guid(&mode)?, placements)))
                .collect::<io::Result<_>>()?;
            let area_script_placements_by_mode = raw
                .area_script_placements_by_mode
                .into_iter()
                .map(|(mode, placements)| Ok((hex_guid(&mode)?, placements)))
                .collect::<io::Result<_>>()?;

            let voice_script_placements_by_mode = raw
                .voice_script_placements_by_mode
                .into_iter()
                .map(|(mode, placements)| Ok((hex_guid(&mode)?, placements)))
                .collect::<io::Result<_>>()?;
            let route_gate_notification_placements_by_mode = raw
                .route_gate_notification_placements_by_mode
                .into_iter()
                .map(|(mode, placements)| Ok((hex_guid(&mode)?, placements)))
                .collect::<io::Result<_>>()?;
            let scene_models: HashMap<u32, Arc<[Shape]>> = raw
                .scene_collision_models
                .into_iter()
                .map(|(model, shapes)| (model, Arc::from(shapes)))
                .collect();
            let scene_collision_by_mode = raw
                .scene_collision_by_mode
                .into_iter()
                .map(|(mode, rows)| {
                    let props = rows
                        .into_iter()
                        .map(|row| {
                            let shapes = scene_models
                                .get(&row.placement.model)
                                .filter(|shapes| !shapes.is_empty() && row.placement.group == 0)
                                .ok_or_else(|| {
                                    io::Error::new(
                                        io::ErrorKind::InvalidData,
                                        format!(
                                            "invalid fixed scene model for placement {}",
                                            row.placeable
                                        ),
                                    )
                                })?;
                            Ok(SceneCollision {
                                placeable: row.placeable,
                                placement: row.placement,
                                shapes: Arc::clone(shapes),
                            })
                        })
                        .collect::<io::Result<_>>()?;
                    Ok((hex_guid(&mode)?, props))
                })
                .collect::<io::Result<_>>()?;
            let spawns = raw
                .spawns
                .unwrap_or_default()
                .into_iter()
                .map(|entry| SpawnEntry {
                    spawn: entry.spawn,
                    stage: entry.stage,
                    placeable: entry.placeable,
                    free_for_all: entry.ffa.unwrap_or_default(),
                    objectives: entry.objectives.unwrap_or_default(),
                    tags: entry
                        .tags
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|tag| hex_guid(tag).ok())
                        .collect(),
                })
                .collect();
            entries.insert(
                hex_guid(&guid)?,
                MapEntry {
                    name: raw.name,
                    modes,
                    placeables: raw.placeables,
                    placeables_by_mode,
                    tagged_placement_positions: raw.tagged_placement_positions,
                    scene_placement_poses_by_mode,
                    scene_collision_by_mode,
                    spawn_room_script_placements_by_mode,
                    area_script_placements_by_mode,
                    voice_script_placements_by_mode,
                    route_gate_notification_placements_by_mode,
                    mirrored: raw.mirrored,
                    first_entity: raw.first_entity,
                    spawns,
                    objectives: raw.objectives.unwrap_or_default(),
                    escort_rail: raw.escort_rail,
                    escort_scene_placeables: raw.escort_scene_placeables,
                    escort_room_placeables: raw.escort_room_placeables,
                    escort_room_models: raw.escort_room_models,
                    assault_scene_placeables: raw.assault_scene_placeables,
                    assault_room_placeables: raw.assault_room_placeables,
                    assault_room_models: raw.assault_room_models,
                    hybrid_rail: raw.hybrid_rail,
                    hybrid_scene_placeables: raw.hybrid_scene_placeables,
                    hybrid_room_placeables: raw.hybrid_room_placeables,
                    hybrid_room_models: raw.hybrid_room_models,
                    control_scene_placeables: raw.control_scene_placeables,
                    control_room_placeables: raw.control_room_placeables,
                    control_room_models: raw.control_room_models,
                    control_healing_rooms: raw.control_healing_rooms,
                    control_objective_placeables: raw.control_objective_placeables,
                    practice_room_placeables: raw.practice_room_placeables,
                    practice_scene_placeables: raw.practice_scene_placeables,
                    hero_target_console: raw.hero_target_console,
                    health_packs: raw.health_packs,
                },
            );
        }
        Ok(Self { entries })
    }

    /// Catalog order is stable among entries with the same display name.
    pub fn map_catalog(&self) -> Vec<MapListing> {
        let mut maps = vec![MapListing {
            guid: PRACTICE_RANGE_MAP,
            name: PRACTICE_RANGE_DISPLAY.into(),
        }];
        maps.extend(self.entries.iter().filter_map(|(&guid, entry)| {
            if guid == PRACTICE_RANGE_MAP {
                return None;
            }
            let name = match entry.name.as_deref() {
                Some(name) if !name.is_empty() => name.to_owned(),
                _ => format!("0x{guid:X}"),
            };
            Some(MapListing { guid, name })
        }));
        maps.sort_by(|left, right| left.name.cmp(&right.name));
        maps
    }

    pub fn map_name(&self, guid: u64) -> Option<&str> {
        if guid == PRACTICE_RANGE_MAP {
            return Some(PRACTICE_RANGE_DISPLAY);
        }
        self.entries.get(&guid)?.name.as_deref()
    }

    pub fn game_map(
        &self,
        map_guid: u64,
        mode_guid: u64,
        mode_name: &str,
        free_for_all: bool,
        team_sizes: &[u8],
    ) -> Option<GameMap> {
        if map_guid == PRACTICE_RANGE_MAP {
            let Some(entry) = self.entries.get(&map_guid) else {
                return Some(GameMap::practice_range());
            };
            let mut placeables = entry.placeables.clone();
            for id in entry
                .health_packs
                .iter()
                .map(|pack| pack.placeable)
                .chain(
                    entry
                        .practice_room_placeables
                        .iter()
                        .map(|room| room.placeable),
                )
                .chain(entry.practice_scene_placeables.iter().copied())
                .chain(entry.hero_target_console.map(|c| c.placeable))
                .chain([267, 586])
            {
                if entry.mirrored.contains(&id) && !placeables.contains(&id) {
                    placeables.push(id);
                }
            }
            placeables.sort_unstable();
            let spawns: Vec<_> = entry
                .spawns
                .iter()
                .filter(|spawn| spawn.spawn.team != Some(1))
                .map(|spawn| spawn.spawn)
                .collect();
            let hero_target_spawn = entry
                .spawns
                .iter()
                .find(|spawn| spawn.spawn.team == Some(1) || spawn.placeable == Some(649))
                .map(|spawn| spawn.spawn);
            let practice_barriers = entry
                .practice_room_placeables
                .iter()
                .filter_map(RawBarrier::entry)
                .collect();
            let practice_health_packs = entry
                .health_packs
                .iter()
                .map(|pack| pack.placeable)
                .collect();
            let scene_collision = entry
                .scene_collision_by_mode
                .get(&mode_guid)
                .into_iter()
                .flatten()
                .filter(|row| placeables.contains(&row.placeable))
                .cloned()
                .collect();
            return Some(GameMap {
                name: entry
                    .name
                    .clone()
                    .unwrap_or_else(|| PRACTICE_RANGE_DISPLAY.into()),
                map_guid,
                mode_guid,
                preset_guid: 0,
                spawn_placements: entry.spawn_placements(&placeables),
                placeables,
                first_entity: entry.first_entity,
                scene_placement_poses: Vec::new(),
                tagged_placement_positions: entry.tagged_placements(mode_guid),
                scene_collision,
                spawn_room_script_placements: entry.spawn_room_script_placements(mode_guid),
                spawns: if spawns.is_empty() {
                    GameMap::practice_range().spawns
                } else {
                    spawns
                },
                objectives: Vec::new(),
                payload_route: None,
                capture_course: None,
                mode_name: mode_name.into(),
                team_sizes: team_sizes.into(),
                free_for_all,
                practice_barriers,
                practice_health_packs,
                hero_target_spawn,
                hero_target_console: entry.hero_target_console,
                pve_encounter: false,
            });
        }
        let entry = self.entries.get(&map_guid)?;
        if SCRIPTED_LOADING_MODES.contains(&mode_guid) || !entry.modes.contains(&mode_guid) {
            return None;
        }
        let mut spawns = entry.first_round_spawns(free_for_all);
        if spawns.is_empty() {
            return None;
        }
        let mut placeables = entry
            .placeables_by_mode
            .get(&mode_guid)
            .unwrap_or(&entry.placeables)
            .clone();
        let mut objectives = entry.objectives.clone();
        let hybrid = mode_guid == MODE_HYBRID && !free_for_all;
        let control = mode_guid == MODE_CONTROL && !free_for_all;
        let capture_course = if control {
            objectives.retain(|goal| {
                goal.kind == "control point"
                    && goal.placeable.is_some_and(|id| {
                        (entry.mirrored.contains(&id) || placeables.contains(&id))
                            && (entry.control_objective_placeables.is_empty()
                                || entry.control_objective_placeables.contains(&id))
                    })
            });
            objectives.sort_by_key(|goal| goal.stage);
            let by_stage: Vec<_> = objectives
                .iter()
                .enumerate()
                .map(|(stage, goal)| {
                    let tag = goal.stage.unwrap_or(stage);
                    entry
                        .spawns
                        .iter()
                        .filter(|spawn| !spawn.free_for_all && spawn.stage == Some(tag))
                        .collect::<Vec<_>>()
                })
                .collect();
            if let Some(first) = by_stage.first().filter(|first| !first.is_empty()) {
                spawns = first.iter().map(|entry| entry.spawn).collect();
            }
            (!objectives.is_empty()).then(|| CaptureCourse {
                barrier_scripts: room_bindings(entry.control_room_placeables.iter()),
                barriers: entry
                    .control_room_placeables
                    .iter()
                    .filter_map(RawBarrier::entry)
                    .collect(),
                later_spawns: by_stage
                    .iter()
                    .skip(1)
                    .map(|entries| entries.iter().map(|entry| entry.spawn).collect())
                    .collect(),
                room_models: room_models(
                    &entry.control_room_placeables,
                    &entry.control_room_models,
                ),
                speed_scale: 1.0,
                control: Some(ControlCourse {
                    rules: Default::default(),
                    healing_rooms: entry.control_healing_rooms.clone(),
                }),
            })
        } else if (mode_guid == MODE_ASSAULT && !free_for_all)
            || (hybrid && !entry.hybrid_rail.is_empty())
        {
            objectives.retain(|goal| {
                (goal.kind == "point" || hybrid)
                    && goal
                        .placeable
                        .is_some_and(|id| entry.mirrored.contains(&id))
            });
            objectives.sort_by_key(|goal| goal.objective);
            let goals: Vec<_> = objectives
                .iter()
                .filter(|goal| goal.kind != "payload")
                .collect();
            let outlines: Vec<_> = objectives.iter().filter_map(|goal| goal.outline).collect();
            placeables.retain(|id| !outlines.contains(id));
            goals
                .iter()
                .any(|goal| goal.kind == "point")
                .then(|| CaptureCourse {
                    barrier_scripts: room_bindings(
                        entry
                            .assault_room_placeables
                            .iter()
                            .filter(|row| entry.mirrored.contains(&row.placeable)),
                    ),
                    barriers: entry
                        .assault_room_placeables
                        .iter()
                        .filter(|placement| entry.mirrored.contains(&placement.placeable))
                        .filter_map(RawBarrier::entry)
                        .collect(),
                    later_spawns: entry.later_objective_spawns(goals.iter().copied()),
                    room_models: room_models(
                        &entry.assault_room_placeables,
                        &entry.assault_room_models,
                    ),
                    speed_scale: 1.0,
                    control: None,
                })
        } else {
            None
        };
        let objective_scene = match (mode_guid, free_for_all) {
            (MODE_CONTROL, false) => Some((
                &entry.control_scene_placeables,
                &entry.control_room_placeables[..],
                &["control point"][..],
            )),
            (MODE_ESCORT, false) => Some((
                &entry.escort_scene_placeables,
                &[][..],
                &["payload", "checkpoint"][..],
            )),
            (MODE_ASSAULT, false) => Some((
                &entry.assault_scene_placeables,
                &entry.assault_room_placeables[..],
                &["point"][..],
            )),
            (MODE_HYBRID, false) if capture_course.is_some() => Some((
                &entry.hybrid_scene_placeables,
                &entry.hybrid_room_placeables[..],
                &["point", "payload", "checkpoint"][..],
            )),
            _ => None,
        };
        if let Some((scene, rooms, kinds)) = objective_scene {
            use std::collections::BTreeSet;
            let outlines: BTreeSet<_> = objectives
                .iter()
                .flat_map(|goal| {
                    goal.outline
                        .into_iter()
                        .chain(goal.outlines.iter().copied())
                })
                .collect();
            if control {
                let dynamic: BTreeSet<_> = rooms
                    .iter()
                    .filter(|room| room.kind != "door")
                    .map(|room| room.placeable)
                    .chain(outlines.iter().copied())
                    .collect();
                placeables.retain(|id| !dynamic.contains(id));
            }
            placeables = ModePlaceablesCatalog {
                base_placeables: placeables,
                placeables_by_mode: BTreeMap::new(),
                mirrored: entry.mirrored.iter().copied().collect::<BTreeSet<_>>(),
                objective_placeables: objectives
                    .iter()
                    .filter(|goal| kinds.contains(&goal.kind.as_str()))
                    .filter_map(|goal| goal.placeable)
                    .collect(),
                health_pack_placeables: entry
                    .health_packs
                    .iter()
                    .map(|pack| pack.placeable)
                    .collect(),
                scene_placeables: scene
                    .iter()
                    .copied()
                    .chain(
                        rooms
                            .iter()
                            .filter_map(|room| (room.kind == "door").then_some(room.placeable)),
                    )
                    .filter(|id| {
                        !outlines.contains(id)
                            && (!control
                                || !rooms
                                    .iter()
                                    .any(|room| room.placeable == *id && room.kind != "door"))
                    })
                    .collect(),
            }
            .resolve(mode_guid, true);
        }
        let payload_route = ((mode_guid == MODE_ESCORT && !free_for_all)
            || (hybrid && capture_course.is_some()))
        .then(|| entry.payload_route(&placeables, hybrid))
        .flatten();
        let capture_course = capture_course.filter(|_| !hybrid || payload_route.is_some());
        let scene_collision = entry
            .scene_collision_by_mode
            .get(&mode_guid)
            .into_iter()
            .flatten()
            .filter(|row| placeables.contains(&row.placeable))
            .cloned()
            .collect();
        Some(GameMap {
            name: entry.name.clone()?,
            map_guid,
            mode_guid,
            preset_guid: 0,
            spawn_placements: entry.spawn_placements(&placeables),
            placeables,
            first_entity: entry.first_entity,
            scene_placement_poses: entry
                .scene_placement_poses_by_mode
                .get(&mode_guid)
                .cloned()
                .unwrap_or_default(),
            scene_collision,
            tagged_placement_positions: entry.tagged_placements(mode_guid),
            spawn_room_script_placements: entry.spawn_room_script_placements(mode_guid),
            spawns,
            objectives,
            payload_route,
            capture_course,
            mode_name: mode_name.into(),
            team_sizes: team_sizes.into(),
            free_for_all,
            practice_barriers: Vec::new(),
            practice_health_packs: Vec::new(),
            hero_target_spawn: None,
            hero_target_console: None,
            pve_encounter: false,
        })
    }
}

#[derive(Debug)]
struct MapEntry {
    name: Option<String>,
    modes: Vec<u64>,
    placeables: Vec<u32>,
    placeables_by_mode: HashMap<u64, Vec<u32>>,
    tagged_placement_positions: Vec<TaggedPlacementPosition>,
    scene_placement_poses_by_mode: HashMap<u64, Vec<ScenePlacementPose>>,
    scene_collision_by_mode: HashMap<u64, Vec<SceneCollision>>,
    spawn_room_script_placements_by_mode: HashMap<u64, Vec<AreaScriptPlacement>>,
    area_script_placements_by_mode: HashMap<u64, Vec<AreaScriptPlacement>>,
    voice_script_placements_by_mode: HashMap<u64, Vec<VoiceScriptPlacement>>,
    route_gate_notification_placements_by_mode: HashMap<u64, Vec<RouteGateNotificationPlacement>>,
    mirrored: Vec<u32>,
    first_entity: Option<u32>,
    spawns: Vec<SpawnEntry>,
    objectives: Vec<MapObjective>,
    escort_rail: Vec<RawRailNode>,
    escort_scene_placeables: Vec<u32>,
    escort_room_placeables: Vec<RawBarrier>,
    escort_room_models: HashMap<u32, Vec<serde_json::Value>>,
    assault_scene_placeables: Vec<u32>,
    assault_room_placeables: Vec<RawBarrier>,
    assault_room_models: HashMap<u32, Vec<serde_json::Value>>,
    hybrid_rail: Vec<RawRailNode>,
    hybrid_scene_placeables: Vec<u32>,
    hybrid_room_placeables: Vec<RawBarrier>,
    hybrid_room_models: HashMap<u32, Vec<serde_json::Value>>,
    control_scene_placeables: Vec<u32>,
    control_room_placeables: Vec<RawBarrier>,
    control_room_models: HashMap<u32, Vec<serde_json::Value>>,
    control_healing_rooms: Vec<ControlHealingRoom>,
    control_objective_placeables: Vec<u32>,
    practice_room_placeables: Vec<RawBarrier>,
    practice_scene_placeables: Vec<u32>,
    hero_target_console: Option<TargetConsole>,
    health_packs: Vec<RawPlacement>,
}

impl MapEntry {
    fn tagged_placements(&self, mode: u64) -> Vec<TaggedPlacementPosition> {
        self.tagged_placement_positions
            .iter()
            .filter(|row| {
                row.mode_guids
                    .as_ref()
                    .is_none_or(|modes| modes.contains(&mode))
            })
            .cloned()
            .collect()
    }

    fn spawn_placements(&self, placeables: &[u32]) -> BTreeMap<u32, SpawnPlacement> {
        self.spawns
            .iter()
            .filter(|entry| !entry.free_for_all && !entry.tags.is_empty())
            .filter_map(|entry| {
                let id = entry.placeable.filter(|id| placeables.contains(id))?;
                Some((
                    id,
                    SpawnPlacement {
                        spawn: entry.spawn,
                        tags: entry.tags.clone(),
                    },
                ))
            })
            .collect()
    }

    fn spawn_room_script_placements(&self, mode: u64) -> Vec<AreaScriptPlacement> {
        self.spawn_room_script_placements_by_mode
            .get(&mode)
            .cloned()
            .unwrap_or_default()
    }

    fn objective_spawns(&self, goal: &MapObjective, team: u8) -> impl Iterator<Item = &SpawnEntry> {
        let stage = goal.objective;
        let role = if team == 0 { "defense" } else { "attack" };
        self.spawns.iter().filter(move |entry| {
            entry.spawn.team == Some(team)
                && !entry.free_for_all
                && entry
                    .objectives
                    .iter()
                    .any(|(index, name)| Some(*index) == stage && name == role)
        })
    }

    fn later_objective_spawns<'a>(
        &self,
        goals: impl IntoIterator<Item = &'a MapObjective>,
    ) -> Vec<Vec<Spawn>> {
        goals
            .into_iter()
            .skip(1)
            .map(|goal| {
                [0, 1]
                    .into_iter()
                    .flat_map(|team| self.objective_spawns(goal, team))
                    .map(|entry| entry.spawn)
                    .collect()
            })
            .collect()
    }

    fn first_round_spawns(&self, free_for_all: bool) -> Vec<Spawn> {
        if free_for_all {
            return self
                .spawns
                .iter()
                .filter(|entry| entry.free_for_all || entry.spawn.team.is_none())
                .map(|entry| entry.spawn)
                .collect();
        }
        let mut chosen = Vec::new();
        for team in [0, 1] {
            let mine = self
                .spawns
                .iter()
                .filter(|entry| !entry.free_for_all && entry.spawn.team == Some(team));
            let has_first = mine
                .clone()
                .any(|entry| entry.objectives.iter().any(|(stage, _)| *stage == 0));
            chosen.extend(
                mine.filter(|entry| {
                    !has_first || entry.objectives.iter().any(|(stage, _)| *stage == 0)
                })
                .map(|entry| entry.spawn),
            );
        }
        chosen
    }

    fn payload_route(&self, placeables: &[u32], capture_first: bool) -> Option<PayloadRoute> {
        let mut carts = self.objectives.iter().filter(|goal| goal.kind == "payload");
        let cart = carts.next()?;
        if carts.next().is_some() || !placeables.contains(&cart.placeable?) {
            return None;
        }
        let mut checkpoints: Vec<_> = self
            .objectives
            .iter()
            .filter(|goal| goal.kind == "checkpoint")
            .collect();
        checkpoints.sort_by_key(|goal| goal.objective);
        let goals = checkpoints
            .iter()
            .map(|goal| goal.placeable)
            .collect::<Option<Vec<_>>>()?;
        let (rail, rooms, models) = if capture_first {
            (
                &self.hybrid_rail,
                &self.hybrid_room_placeables,
                &self.hybrid_room_models,
            )
        } else {
            (
                &self.escort_rail,
                &self.escort_room_placeables,
                &self.escort_room_models,
            )
        };
        if goals.is_empty()
            || rail.first()?.node.checkpoint.is_some()
            || rail.last()?.node.checkpoint != goals.last().copied()
            || rail
                .iter()
                .filter_map(|row| row.node.checkpoint)
                .ne(goals.iter().copied())
            || goals.iter().any(|goal| !placeables.contains(goal))
            || !rail.iter().enumerate().all(|(index, row)| {
                let node = &row.node;
                node.position.iter().all(|v| v.is_finite())
                    && node.wait_seconds.is_finite()
                    && node.wait_seconds >= 0.0
                    && node
                        .auto_drive_to
                        .is_none_or(|next| index < next && next < rail.len())
            })
            || !rail.windows(2).all(|pair| {
                let [from, to] = pair else { unreachable!() };
                let (from, to) = (&from.node, &to.node);
                from.position != to.position
                    && from.curve.is_some_and(|curve| {
                        curve.iter().flatten().all(|v| v.is_finite())
                            && (0..3).all(|axis| {
                                let end = from.position[axis]
                                    + curve.iter().map(|term| term[axis]).sum::<f64>();
                                (end - to.position[axis]).abs() < 0.01
                            })
                    })
            })
        {
            return None;
        }
        let mut placement_ids = BTreeSet::new();
        let mut waypoints = BTreeMap::new();
        for (index, row) in rail.iter().enumerate() {
            if let Some(waypoint) = &row.waypoint {
                if waypoint.script_bindings.is_empty()
                    || !placement_ids.insert(waypoint.placeable)
                    || row
                        .node
                        .checkpoint
                        .is_some_and(|id| id != waypoint.placeable)
                    || (row.node.checkpoint.is_none() && goals.contains(&waypoint.placeable))
                {
                    return None;
                }
                waypoints.insert(index, waypoint.clone());
            }
        }
        let default_seconds = [240.0, 150.0, 90.0];
        let stage_seconds: Vec<_> = checkpoints
            .iter()
            .enumerate()
            .map(|(index, goal)| {
                (if capture_first {
                    goal.casual_seconds
                } else {
                    goal.escort_seconds
                })
                .unwrap_or(default_seconds[index.min(default_seconds.len() - 1)])
            })
            .collect();
        if stage_seconds
            .iter()
            .any(|seconds| !seconds.is_finite() || *seconds <= 0.0)
        {
            return None;
        }
        let later_spawns = if capture_first {
            self.later_objective_spawns(
                self.objectives
                    .iter()
                    .filter(|goal| goal.kind == "point")
                    .chain(checkpoints),
            )
        } else {
            self.later_objective_spawns(checkpoints)
        };
        let nodes = rail
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let mut node = row.node.clone();
                // The map stores the cubic, quadratic, and linear coefficients.
                // Preserve the exact authored anchor at the end of each segment.
                if let (Some([_, quadratic, linear]), Some(next)) =
                    (node.curve, rail.get(index + 1).map(|row| &row.node))
                {
                    node.curve = Some([
                        linear.map(|value| value / 3.0),
                        std::array::from_fn(|axis| (2.0 * linear[axis] + quadratic[axis]) / 3.0),
                        std::array::from_fn(|axis| next.position[axis] - node.position[axis]),
                    ]);
                }
                node
            })
            .collect();
        Some(PayloadRoute {
            nodes,
            waypoints,
            barrier_scripts: room_bindings(rooms.iter()),
            barriers: rooms.iter().filter_map(RawBarrier::entry).collect(),
            stage_seconds,
            later_spawns,
            speed_scale: 1.0,
            cart_model: ObjectiveModel {
                position: cart.position.map(|axis| axis as f32),
                rotation: cart
                    .rotation
                    .unwrap_or([0.0, 0.0, 0.0, 1.0])
                    .map(|axis| axis as f32),
                scale: cart.scale,
                shapes: cart.collision.clone(),
            },
            room_models: room_models(rooms, models),
        })
    }
}

fn room_bindings<'a>(
    rooms: impl Iterator<Item = &'a RawBarrier>,
) -> BTreeMap<u32, Vec<PlacementScriptBinding>> {
    rooms
        .filter(|room| !room.script_bindings.is_empty())
        .map(|room| (room.placeable, room.script_bindings.clone()))
        .collect()
}

fn room_models(
    rooms: &[RawBarrier],
    models: &HashMap<u32, Vec<serde_json::Value>>,
) -> BTreeMap<u32, ObjectiveModel> {
    rooms
        .iter()
        .filter_map(|placement| {
            Some((
                placement.placeable,
                ObjectiveModel {
                    position: placement.position?.map(|axis| axis as f32),
                    rotation: placement.rotation?,
                    scale: placement.scale,
                    shapes: models.get(&placement.model?)?.clone(),
                },
            ))
        })
        .collect()
}

#[derive(Debug)]
struct SpawnEntry {
    spawn: Spawn,
    stage: Option<usize>,
    placeable: Option<u32>,
    free_for_all: bool,
    objectives: Vec<(u32, String)>,
    tags: Vec<u64>,
}

#[derive(Debug, Deserialize)]
struct RawRailNode {
    #[serde(flatten)]
    node: SplineNode,
    waypoint: Option<RailWaypointPlacement>,
}

#[derive(Deserialize)]
struct RawMap {
    name: Option<String>,
    #[serde(default)]
    modes: Vec<String>,
    #[serde(default)]
    placeables: Vec<u32>,
    #[serde(default)]
    mirrored: Vec<u32>,
    first_entity: Option<u32>,
    placeables_by_mode: Option<IndexMap<String, Vec<u32>>>,
    #[serde(default)]
    tagged_placement_positions: Vec<TaggedPlacementPosition>,
    #[serde(default)]
    scene_placement_poses_by_mode: HashMap<String, Vec<ScenePlacementPose>>,
    #[serde(default)]
    scene_collision_by_mode: HashMap<String, Vec<RawSceneCollision>>,
    #[serde(default)]
    scene_collision_models: HashMap<u32, Vec<Shape>>,
    #[serde(default)]
    spawn_room_script_placements_by_mode: HashMap<String, Vec<AreaScriptPlacement>>,
    #[serde(default)]
    area_script_placements_by_mode: HashMap<String, Vec<AreaScriptPlacement>>,
    #[serde(default)]
    voice_script_placements_by_mode: HashMap<String, Vec<VoiceScriptPlacement>>,
    #[serde(default)]
    route_gate_notification_placements_by_mode:
        HashMap<String, Vec<RouteGateNotificationPlacement>>,
    spawns: Option<Vec<RawSpawn>>,
    objectives: Option<Vec<MapObjective>>,
    #[serde(default)]
    escort_rail: Vec<RawRailNode>,
    #[serde(default)]
    escort_scene_placeables: Vec<u32>,
    #[serde(default)]
    escort_room_placeables: Vec<RawBarrier>,
    #[serde(default)]
    escort_room_models: HashMap<u32, Vec<serde_json::Value>>,
    #[serde(default)]
    assault_scene_placeables: Vec<u32>,
    #[serde(default)]
    assault_room_placeables: Vec<RawBarrier>,
    #[serde(default)]
    assault_room_models: HashMap<u32, Vec<serde_json::Value>>,
    #[serde(default)]
    hybrid_rail: Vec<RawRailNode>,
    #[serde(default)]
    hybrid_scene_placeables: Vec<u32>,
    #[serde(default)]
    hybrid_room_placeables: Vec<RawBarrier>,
    #[serde(default)]
    hybrid_room_models: HashMap<u32, Vec<serde_json::Value>>,
    #[serde(default)]
    control_scene_placeables: Vec<u32>,
    #[serde(default)]
    control_room_placeables: Vec<RawBarrier>,
    #[serde(default)]
    control_room_models: HashMap<u32, Vec<serde_json::Value>>,
    #[serde(default)]
    control_healing_rooms: Vec<ControlHealingRoom>,
    #[serde(default)]
    control_objective_placeables: Vec<u32>,
    #[serde(default)]
    practice_room_placeables: Vec<RawBarrier>,
    #[serde(default)]
    practice_scene_placeables: Vec<u32>,
    #[serde(default)]
    hero_target_console: Option<TargetConsole>,
    #[serde(default)]
    health_packs: Vec<RawPlacement>,
}

#[derive(Debug, Deserialize)]
struct RawPlacement {
    placeable: u32,
    kind: Option<HealthPackKind>,
    position: Option<[f64; 3]>,
    #[serde(default)]
    script_bindings: Vec<PlacementScriptBinding>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum HealthPackKind {
    Large,
    Small,
}

#[derive(Debug, Deserialize)]
struct RawBarrier {
    placeable: u32,
    kind: String,
    rooms: Vec<(usize, u8)>,
    position: Option<[f64; 3]>,
    rotation: Option<[f32; 4]>,
    #[serde(default = "unit_scale")]
    scale: [f32; 3],
    model: Option<u32>,
    #[serde(default)]
    viewers: Vec<u8>,
    open_seconds: Option<f64>,
    close_seconds: Option<f64>,
    open_delay: Option<f64>,
    close_delay: Option<f64>,
    gate_tag: Option<u32>,
    debris_rail_node: Option<usize>,
    #[serde(default)]
    payload_unlock: bool,
    #[serde(default)]
    script_bindings: Vec<PlacementScriptBinding>,
}

impl RawBarrier {
    fn entry(&self) -> Option<BarrierEntry> {
        let kind = match self.kind.as_str() {
            "door" => BarrierKind::Door,
            "checkpoint_gate" => BarrierKind::CheckpointGate,
            "gate_debris" => BarrierKind::GateDebris,
            "barrier" => BarrierKind::TeamBarrier,
            "overlay" => BarrierKind::Overlay,
            "restricted_sign" => BarrierKind::RestrictedSign,
            _ => return None,
        };
        let mut entry = BarrierEntry::new(self.placeable, kind, self.rooms.clone());
        entry.position = self.position.unwrap_or_default();
        entry.rotation = self.rotation.map(|rotation| rotation.map(f64::from));
        entry.viewers.clone_from(&self.viewers);
        entry.open_seconds = self.open_seconds.unwrap_or(entry.open_seconds);
        entry.close_seconds = self.close_seconds.unwrap_or(entry.close_seconds);
        entry.open_delay = self.open_delay.unwrap_or_default();
        entry.close_delay = self.close_delay.unwrap_or_default();
        entry.gate_tag = self.gate_tag;
        entry.debris_rail_node = self.debris_rail_node;
        entry.gate_debris = kind == BarrierKind::GateDebris;
        entry.payload_unlock = self.payload_unlock;
        Some(entry)
    }
}

#[derive(Deserialize)]
struct RawSpawn {
    #[serde(flatten)]
    spawn: Spawn,
    stage: Option<usize>,
    placeable: Option<u32>,
    ffa: Option<bool>,
    objectives: Option<Vec<(u32, String)>>,
    tags: Option<Vec<String>>,
}

fn hex_guid(text: &str) -> io::Result<u64> {
    let trimmed = text.trim();
    let digits = trimmed.strip_prefix('+').unwrap_or(trimmed);
    let parsed = match digits.as_bytes() {
        [b'0', b'x' | b'X', ..] => parse_guid(digits),
        [b'_', ..] => None,
        _ => parse_guid(&format!("0x{digits}")),
    };
    parsed.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid map or mode GUID {text:?}"),
        )
    })
}

mod skirmish;
#[cfg(test)]
mod tests;
