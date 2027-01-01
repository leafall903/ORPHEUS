//! Load the authorized data needed before the game worker can create a world.

use orpheus_core::parse_guid;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, BufReader},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::SystemTime,
};

use serde::Deserialize;

pub use crate::game_combat::CombatError;

use crate::{
    actor_voice::ActorVoiceCatalog,
    bits::BitWriter,
    collision_cache::{
        CollisionCache, Placement, RayCacheIdentity, chunk_guid, read_movement_cache,
        read_ray_cache,
    },
    collision_index::TriangleIndex,
    collision_scene::{BreakableState, CollisionScene},
    combat_voice::CombatVoiceCatalog,
    contact_world::ContactWorld,
    game_bots::{Bot, BotCatalog, BotWalk},
    game_combat::{ENCOUNTER_INSTANCE, EncounterRegistration, GateState, RoomSimulation},
    game_content::{
        GameMap, JunkensteinCard, PRACTICE_RANGE_MAP, PRACTICE_RANGE_MODE, SceneCollision,
    },
    game_controller::Controller,
    game_heroes::{Hero, HeroCatalog},
    game_hitscan::HurtVolumeCatalog,
    game_pools::PoolCatalog,
    game_replication::{OwnerBodyRuntime, OwnerRoomActivity},
    game_stats::{PlayerStats, StatsCatalog, initial_on_fire},
    map_environment::EnvironmentCatalog,
    match_scene::{
        PlayerAppearance, custom_mode_presentation, initial_world, junkenstein_presentation,
        mode_presentation_for_mode,
    },
    mover::Mover,
    mover_ground::NOT_GROUND,
    mover_settings::MoverCatalog,
    patrol_script::PatrolScript,
    pvp_mode::{CustomMatchStart, MatchPhase},
    runtime::{
        ACTOR_VOICE_CATALOG, COMBAT_HURT_VOLUMES, COMBAT_VOICE_CATALOG, JUNKENSTEIN_MAP_WORLD,
        MAP_ENVIRONMENT,
    },
    script_codecs::CodecTable,
    script_expr::native_shape,
    script_graph::{GraphStore, asset_guid},
    script_init::{self, Root},
    script_player::{OwnerBodyPreparationError, OwnerBodySetup, OwnerBodySpawn, PlayerBodyFactory},
    script_wire::{Value, Variables},
    world::{Component, EntityUpdate},
};

#[cfg(test)]
use crate::{
    game_clock::FIRST_TICK,
    game_combat::script_eye_position,
    game_heroes::{CASSIDY, SOLDIER},
    game_instance::RETAIL_QUANTA,
    match_scene::team_bit,
    pve_encounter::messages::DefenderMessage,
    script_init::Site,
    script_snapshot_wire::{CountdownFrame, ProjectedSnapshot},
    world::GAME_MODE_ENTITY,
    world::player_entity,
};

#[cfg(any(test, feature = "inspector", feature = "test-support"))]
use crate::{debug_geometry::DebugGeometry, game_debug::Actor};

pub const MOVER_CATEGORY: u16 = orpheus_physics::surface_mask::MOVER_CATEGORY;
#[cfg(test)]
const OWNER_PROBE_CONTROLLER: u32 = 0xa000_0100;

pub fn weapon_terrain_category(scene: &CollisionScene) -> u16 {
    scene.weapon_terrain_category().unwrap_or(MOVER_CATEGORY)
}

fn mover_category(map: &GameMap, team: u8) -> u16 {
    mover_category_for_team(map.free_for_all, team)
}

pub fn mover_category_for_team(free_for_all: bool, team: u8) -> u16 {
    orpheus_physics::surface_mask::mover_category_for_team(free_for_all, team)
}

fn is_practice_range(map: &GameMap) -> bool {
    map.map_guid == PRACTICE_RANGE_MAP && map.mode_guid == PRACTICE_RANGE_MODE
}

fn authored_mode_variables(graphs: &GraphStore, mode: u64) -> Option<Variables> {
    Some(
        graphs
            .mode_variables(mode)?
            .iter()
            .map(|(&id, &value)| (id, Value::from(value)))
            .collect(),
    )
}

fn ground_height(
    ground: &TriangleIndex,
    category: u16,
) -> impl Fn(f64, f64, f64, f64) -> Option<f64> + '_ {
    // Reject near-vertical cliff faces (>45 deg, cos(45) ~= 0.7071) and NOT_GROUND surfaces.
    const WALKABLE_MIN_NORMAL_Y: f64 = std::f64::consts::FRAC_1_SQRT_2;
    move |x, z, top, bottom| {
        ground
            .walkable_ground(
                x,
                z,
                top,
                bottom,
                category,
                WALKABLE_MIN_NORMAL_Y,
                NOT_GROUND,
            )
            .map(|hit| hit.y)
    }
}

type OwnerBodyFactory = dyn Fn(&Hero, OwnerBodySpawn, OwnerBodySetup) -> io::Result<Option<Box<dyn OwnerBodyRuntime>>>
    + Send
    + Sync;

fn owner_factory_selector(
    factories: BTreeMap<
        (u64, u64),
        Result<Arc<PlayerBodyFactory>, Arc<SceneOwnerPreparationError>>,
    >,
    graphs: Arc<GraphStore>,
    codecs: Option<Arc<CodecTable>>,
    mode: u64,
    pools: Arc<PoolCatalog>,
    controller_on_fire: Option<bool>,
    anim_timing: Option<Arc<crate::anim_timing::AnimationTiming>>,
) -> Arc<OwnerBodyFactory> {
    let cache = Mutex::new(factories);
    Arc::new(move |hero, spawn, setup| {
        let key = (hero.guid, hero.body);
        let entry = {
            let mut guard = cache
                .lock()
                .map_err(|_| io::Error::other("owner body factory cache poisoned"))?;
            if let Some(existing) = guard.get(&key) {
                existing.clone()
            } else if graphs.entity_body(hero.body).is_some() {
                let compiled = match (codecs.as_ref(), controller_on_fire) {
                    (Some(codecs), Some(on_fire)) => PlayerBodyFactory::from_body(
                        Arc::clone(&graphs),
                        Arc::clone(codecs),
                        mode,
                        hero,
                        pools.hero_pools(hero.guid),
                        on_fire,
                    )
                    .map(|f| Arc::new(f.with_anim_timing(anim_timing.clone())))
                    .map_err(|source| Arc::new(SceneOwnerPreparationError::Body(Box::new(source)))),
                    (None, _) => Err(Arc::new(SceneOwnerPreparationError::Codecs)),
                    (_, None) => Err(Arc::new(SceneOwnerPreparationError::ControllerFlag)),
                };
                guard.insert(key, compiled.clone());
                compiled
            } else {
                return Ok(None);
            }
        };
        let factory = entry
            .as_ref()
            .map_err(|error| io::Error::new(io::ErrorKind::Unsupported, Arc::clone(error)))?;
        let runtime: Box<dyn OwnerBodyRuntime> = Box::new(factory.start_with_setup(spawn, setup)?);
        Ok(Some(runtime))
    })
}

#[derive(Debug, thiserror::Error)]
pub enum SceneOwnerPreparationError {
    #[error("the owner statescript codec table is unavailable")]
    Codecs,
    #[error("the controller's initial on-fire flag is unavailable")]
    ControllerFlag,
    #[cfg(test)]
    #[error(transparent)]
    SpawnMover(io::Error),
    #[cfg(test)]
    #[error(transparent)]
    TeamFilter(io::Error),
    #[error(transparent)]
    Body(Box<OwnerBodyPreparationError>),
}

#[derive(Clone)]
struct MapCollision {
    movement_cache: String,
    ground: Arc<CollisionScene>,
    combat_rays: Arc<CollisionScene>,
    combat_sweeps: Option<Arc<ContactWorld>>,
    contacts: Option<Arc<ContactWorld>>,
    fracture_zones: Arc<BTreeMap<u32, (u16, u8)>>,
}

#[derive(Clone, Eq, PartialEq)]
struct FileStamp {
    len: u64,
    modified: Option<SystemTime>,
}

fn file_stamp(path: &Path) -> Option<FileStamp> {
    let meta = fs::metadata(path).ok()?;
    Some(FileStamp {
        len: meta.len(),
        modified: meta.modified().ok(),
    })
}

#[derive(Clone, PartialEq)]
struct CollisionKey {
    map: u64,
    mode: u64,
    contacts: bool,
    scene: Vec<SceneCollision>,
}

#[derive(Clone, PartialEq)]
struct CollisionCacheEntryKey {
    path: PathBuf,
    key: CollisionKey,
    movement: Option<FileStamp>,
    rays: Option<FileStamp>,
    keys: Option<FileStamp>,
}

#[derive(Clone, Eq, PartialEq)]
struct SceneCacheKey {
    canonical: PathBuf,
    stamps: Vec<(&'static str, Option<FileStamp>)>,
}

const MAX_CACHED_SCENES: usize = 4;
const MAX_CACHED_COLLISIONS: usize = 64;

type SceneCacheEntries = Vec<(SceneCacheKey, Arc<SharedSceneAssets>)>;

fn scene_assets_cache() -> &'static Mutex<SceneCacheEntries> {
    static CACHE: OnceLock<Mutex<SceneCacheEntries>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

fn scene_cache_key(runtime: &Path) -> Option<SceneCacheKey> {
    const WATCHED: &[&str] = &[
        "data/game_graphs_174.json.gz",
        "data/game_maps_174.json",
        "data/statescript_codecs_174.json",
        COMBAT_VOICE_CATALOG,
        "data/game_movers_174.json",
        "data/collision_props_174.json",
        MAP_ENVIRONMENT,
        crate::runtime::STATUS_SCRIPTS,
        "data/ai_spawners_174.json",
        COMBAT_HURT_VOLUMES,
        ACTOR_VOICE_CATALOG,
        "data/emote_durations_174.json",
        "data/emote_aliases_174.json",
        "data/emote_blend_trees_174.json",
        "data/emote_scalar_tracks_174.json",
        "data/greeting_durations_174.json",
        "data/game_stats_174.json",
        "data/game_heroes_174.json",
        "data/game_params_174.json",
        "data/extracted_items.json",
    ];
    let canonical = fs::canonicalize(runtime).ok()?;
    let stamps = WATCHED
        .iter()
        .map(|&rel| (rel, file_stamp(&canonical.join(rel))))
        .collect();
    Some(SceneCacheKey { canonical, stamps })
}

#[doc(hidden)]
pub struct SharedSceneAssets {
    maps: crate::game_content::MapCatalog,
    junkenstein_map_world: PathBuf,
    collisions: Mutex<Vec<(CollisionCacheEntryKey, MapCollision)>>,
    mode_props: BTreeMap<u64, BTreeSet<u64>>,
    environment: EnvironmentCatalog,
    status_scripts: Arc<crate::status_catalog::StatusScriptsCatalog>,
    graphs: Arc<GraphStore>,
    codecs: Option<Arc<CodecTable>>,
    owner_body_factories: Mutex<BTreeMap<u64, Option<Arc<OwnerBodyFactory>>>>,
    bots: BotCatalog,
    movers: Arc<MoverCatalog>,
    hurt_volumes: Arc<HurtVolumeCatalog>,
    actor_voice: Option<Arc<ActorVoiceCatalog>>,
    anim_timing: Option<Arc<crate::anim_timing::AnimationTiming>>,
    combat_voice: Arc<CombatVoiceCatalog>,
    stats: Arc<StatsCatalog>,
    heroes: Arc<HeroCatalog>,
    pools: Arc<PoolCatalog>,
    game_params: Arc<crate::game_params::GameParamsCatalog>,
    skin_resolver: Arc<crate::skin_resolver::SkinResolver>,
}

pub struct SceneAssets {
    junkenstein_validation: Option<crate::pve_encounter::validation::JunkensteinValidation>,
    runtime_root: PathBuf,
    collision: PathBuf,
    trace_contacts: bool,
    shared: Arc<SharedSceneAssets>,
}

impl std::ops::Deref for SceneAssets {
    type Target = SharedSceneAssets;

    fn deref(&self) -> &Self::Target {
        &self.shared
    }
}

mod assembly_controller;
mod assembly_picker;
pub(crate) use assembly_picker::AssemblyPicker;
mod encounter;
mod placed_voice;
mod prepared;
pub(crate) mod queries;
#[cfg(test)]
mod tests;

pub use self::encounter::JunkensteinGate;
use self::encounter::SpawnAnchor;
pub(crate) use self::encounter::SpawnAnchors;
pub use self::prepared::PreparedScene;
pub(crate) use self::queries::BotQueries;

impl SceneAssets {
    /// Fail-fast completeness self-check confirming every playable hero can be
    /// traced to authored graph body, health pool, and mover entries.
    pub fn validate_completeness(&self) -> io::Result<()> {
        if self.heroes.heroes().next().is_none() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "hero catalog is empty",
            ));
        }
        for hero in self.heroes.heroes() {
            if hero.body == 0 || !self.graphs.bodies().contains_key(&hero.body) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "hero 0x{:016x} has no authored graph body 0x{:016x}",
                        hero.guid, hero.body
                    ),
                ));
            }
            let _ = self.pools.require_hero_pools(hero.guid)?;
            let _ = self.movers.require_for_body(hero.body)?;
        }
        Ok(())
    }

    pub fn set_junkenstein_validation(
        &mut self,
        settings: crate::pve_encounter::validation::JunkensteinValidation,
    ) {
        self.junkenstein_validation = Some(settings);
    }

    pub fn load(runtime: impl AsRef<Path>) -> io::Result<Self> {
        let runtime = runtime.as_ref();
        let cache_key = scene_cache_key(runtime);
        if let Some(key) = &cache_key {
            let guard = scene_assets_cache()
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            if let Some((_, shared)) = guard.iter().find(|(k, _)| k == key) {
                return Ok(Self {
                    junkenstein_validation: None,
                    runtime_root: runtime.to_path_buf(),
                    collision: runtime.join("collision"),
                    trace_contacts: false,
                    shared: Arc::clone(shared),
                });
            }
        }
        let data = runtime.join("data");
        let graphs = Arc::new(GraphStore::load(data.join("game_graphs_174.json.gz"))?);
        let codecs = Some(Arc::new(CodecTable::load(
            data.join("statescript_codecs_174.json"),
        )?));
        let pools = Arc::new(PoolCatalog::from_graphs(&graphs)?);
        let mut combat_voice = CombatVoiceCatalog::load(runtime.join(COMBAT_VOICE_CATALOG))?;
        combat_voice.bind_multikill_exclusions(&graphs);
        let pve_voice_path = runtime.join(orpheus_core::PVE_VOICE_REL);
        if pve_voice_path.is_file() {
            crate::pve_encounter::voice::load_voice_table(&pve_voice_path)?;
        }
        let npc_profiles_path = runtime.join(orpheus_core::NPC_PROFILES_REL);
        if npc_profiles_path.is_file() {
            crate::pve_encounter::navigation::load_npc_profiles(&npc_profiles_path)?;
        }
        let mut movers = MoverCatalog::load(data.join("game_movers_174.json"))?;
        movers.bind_model_eye_heights(&graphs);
        let shared = Arc::new(SharedSceneAssets {
            maps: crate::game_content::MapCatalog::load(data.join("game_maps_174.json"))?,
            junkenstein_map_world: runtime.join(JUNKENSTEIN_MAP_WORLD),
            collisions: Mutex::new(Vec::new()),
            mode_props: read_mode_props(&data.join("collision_props_174.json"))?,
            environment: EnvironmentCatalog::load(runtime.join(MAP_ENVIRONMENT))?,
            status_scripts: crate::status_catalog::StatusScriptsCatalog::load(
                runtime.join(crate::runtime::STATUS_SCRIPTS),
            )?,
            graphs,
            codecs,
            owner_body_factories: Mutex::new(BTreeMap::new()),
            bots: BotCatalog::load(data.join("ai_spawners_174.json"))?,
            movers: Arc::new(movers),
            hurt_volumes: Arc::new(HurtVolumeCatalog::load(&runtime.join(COMBAT_HURT_VOLUMES))?),
            actor_voice: ActorVoiceCatalog::load(&runtime.join(ACTOR_VOICE_CATALOG))?.map(Arc::new),
            anim_timing: crate::anim_timing::AnimationTiming::load(&data)?.map(Arc::new),
            combat_voice: Arc::new(combat_voice),
            stats: Arc::new(StatsCatalog::load(data.join("game_stats_174.json"))?),
            heroes: Arc::new(HeroCatalog::load(data.join("game_heroes_174.json"))?),
            pools,
            game_params: Arc::new(crate::game_params::GameParamsCatalog::load_optional(
                data.join("game_params_174.json"),
            )?),
            skin_resolver: Arc::new(
                crate::skin_resolver::SkinResolver::load(&data).unwrap_or_default(),
            ),
        });
        if let Some(key) = cache_key {
            let mut guard = scene_assets_cache()
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            if !guard.iter().any(|(k, _)| k == &key) {
                if guard.len() >= MAX_CACHED_SCENES {
                    guard.remove(0);
                }
                guard.push((key, Arc::clone(&shared)));
            }
        }
        Ok(Self {
            junkenstein_validation: None,
            runtime_root: runtime.to_path_buf(),
            collision: runtime.join("collision"),
            trace_contacts: false,
            shared,
        })
    }

    pub fn enable_contact_trace(&mut self) {
        self.trace_contacts = true;
    }

    pub fn graphs(&self) -> &GraphStore {
        &self.graphs
    }

    pub fn heroes(&self) -> &HeroCatalog {
        &self.heroes
    }

    pub fn prepare_junkenstein(
        &self,
        map: GameMap,
        card: JunkensteinCard,
        admitted_team: u8,
    ) -> io::Result<PreparedScene> {
        if !self
            .graphs
            .mode_scripts(map.mode_guid)
            .is_some_and(|s| s.is_pve_encounter())
            || map.mode_guid != card.mode
            || map.team_sizes.first() != Some(&card.players)
            || admitted_team != 0
        {
            return Err(invalid(
                "Junkenstein queue does not match the admitted map and roster",
            ));
        }
        let mut variables = authored_mode_variables(&self.graphs, card.mode)
            .ok_or_else(|| invalid("Junkenstein mode variables are missing"))?;
        if let Some(challenge) = card.challenge {
            variables.insert(challenge, Value::Bool(true));
            if challenge == 0x7d62 {
                variables.insert(0x7e0f, Value::Float(1.0));
            }
        }
        let mut scene = self.prepare_encounter(map, None, variables, card.difficulty)?;
        scene.junkenstein_validation = self
            .junkenstein_validation
            .and_then(|settings| settings.for_card(card));
        if let Some(capacity) = scene
            .junkenstein_validation
            .and_then(|settings| settings.gate_capacity)
        {
            scene.set_gate_capacity(capacity)?;
        }
        Ok(scene)
    }

    fn prepare_encounter(
        &self,
        map: GameMap,
        custom_slot: Option<i8>,
        variables: Variables,
        difficulty: u64,
    ) -> io::Result<PreparedScene> {
        let mode = map.mode_guid;
        let defender_team = 0;
        let npcs = Arc::new(crate::npc_catalog::NpcCatalog::load(
            self.collision
                .parent()
                .expect("runtime root")
                .join(crate::runtime::JUNKENSTEIN_NPCS),
        )?);
        for hero in npcs.heroes() {
            let pair = self
                .graphs
                .enemy_pair(hero)
                .ok_or_else(|| invalid("missing Junkenstein NPC pair"))?;
            if self.movers.authored_for_body(pair.body).is_none() {
                return Err(invalid(format!(
                    "missing authored NPC mover {:016X}; prepare this runtime with --target-tags-xml and the Junkenstein NPC catalog",
                    pair.body
                )));
            }
        }
        let mut scene = self.prepare_scene(map, custom_slot, None, None)?;
        let gate = scene
            .junkenstein_gate()
            .cloned()
            .ok_or_else(|| invalid("encounter map is missing its authored gate"))?;
        let anchors = scene
            .simulation()
            .spawn_anchors()
            .cloned()
            .unwrap_or_default();
        let (shared, encounter_graph) = self.encounter_roots(mode)?;
        let (ready_message, ready_parameter) = junkenstein_ready_binding(&self.graphs)?;
        let mut gate_state = GateState::default();
        let gate_script = scene
            .simulation_mut()
            .with_gate_script_world(
                Arc::clone(&self.graphs),
                mode,
                gate.entity,
                &mut gate_state,
                Arc::new(variables.clone()),
                |world| {
                    script_init::Component::start(
                        Arc::clone(&self.graphs),
                        gate.entity,
                        Variables::new(),
                        vec![Root::new(1, gate.graph)],
                        0,
                        world,
                        script_init::MAX_INIT_WORK,
                    )
                },
            )
            .map_err(invalid)?;
        let gate_variables = gate_script
            .snapshot()
            .expect("started gate script")
            .variables
            .clone();
        if gate_state.team != Some(2) || gate_variables.get(&8571) != Some(&Value::Integer(1)) {
            return Err(invalid(
                "Junkenstein gate script did not initialize its team and health",
            ));
        }
        let mut result_action = None;
        let mut screens_complete = false;
        let encounter = scene
            .simulation_mut()
            .with_encounter_script_world(
                Arc::clone(&self.graphs),
                mode,
                gate.clone(),
                Arc::clone(&anchors),
                gate_variables,
                defender_team,
                difficulty,
                None,
                &mut result_action,
                &mut screens_complete,
                |startup| {
                    script_init::Component::start(
                        Arc::clone(&self.graphs),
                        crate::world::GAME_MODE_ENTITY,
                        variables,
                        vec![
                            Root::new(1, shared),
                            Root::new(ENCOUNTER_INSTANCE, encounter_graph),
                        ],
                        0,
                        startup,
                        script_init::MAX_INIT_WORK,
                    )
                },
            )
            .map_err(invalid)?;
        let snapshot = encounter.snapshot().expect("newly started encounter");
        scene.mode_ui = junkenstein_presentation(&self.graphs, snapshot)?;
        if snapshot.variables.get(&encounter::DIFFICULTY_SETTING) != Some(&Value::Asset(difficulty))
            || snapshot.variables.get(&8439)
                != Some(&Value::Array(vec![Value::Entity(gate.entity)]))
        {
            return Err(invalid(
                "Junkenstein script did not bind the encounter difficulty and gate",
            ));
        }
        let voice_set = self
            .graphs
            .graph(encounter_graph)
            .into_iter()
            .flat_map(|graph| &graph.nodes)
            .find(|node| {
                node.class == crate::schema::classes::SCENE_VOICE_STIMULUS_NODE
                    && native_shape(
                        &node.fields["m_target"],
                        crate::schema::classes::TARGET_ARRAY_FILTER,
                        None,
                    )
                    && node.fields[crate::schema::fields::SCENE_VOICE_DEF_BLOCK]["$"]
                        == "STUConfigVoiceDefinition"
            })
            .and_then(|node| {
                asset_guid(
                    &node.fields[crate::schema::fields::SCENE_VOICE_DEF_BLOCK]
                        [crate::schema::fields::VOICE_DEFINITION_ASSET],
                )
            })
            .filter(|&guid| guid == crate::pve_encounter::voice::ENCOUNTER_VOICE_SET)
            .ok_or_else(|| invalid("Junkenstein narrator voice-set binding is unavailable"))?;
        let npcs = Some(npcs);
        scene
            .simulation_mut()
            .register_junkenstein_encounter(EncounterRegistration {
                voice_set,
                graphs: Arc::clone(&self.graphs),
                npcs,
                heroes: Arc::clone(&self.heroes),
                movers: Arc::clone(&self.movers),
                mode,
                script: encounter,
                codecs: self.codecs.clone(),
                gate_script,
                gate_state,
                team: defender_team,
                difficulty,
                ready_message,
                ready_parameter,
                result_action,
                screens_complete,
            })
            .map_err(invalid)?;
        Ok(scene)
    }

    /// Load the map before handing it to the worker. The render layouts and
    /// graph requirements are checked without blocking a game tick.
    pub fn prepare(&self, map: GameMap) -> io::Result<PreparedScene> {
        self.prepare_scene(map, None, None, None)
    }

    fn prepare_scene(
        &self,
        mut map: GameMap,
        custom_slot: Option<i8>,
        start_mode: Option<u32>,
        custom_rules: Option<&crate::pvp_rules::CustomModeRules>,
    ) -> io::Result<PreparedScene> {
        self.prepare_voice_placements(&mut map)?;
        let receivers = crate::game_combat::placed_messages::prepare(
            &self.graphs,
            self.maps.area_placements(map.map_guid, map.mode_guid),
            &mut map,
        )?;
        let route_gate_effects =
            crate::pvp_mode::route_gate_effects::prepare(&mut map, &self.maps, &self.graphs)?;
        if map.spawn_room_script_placements.is_empty() {
            if let Some(placements) = self.maps.spawn_room_placements(map.map_guid, map.mode_guid) {
                map.spawn_room_script_placements = placements.to_vec();
            }
        }
        for placement in &map.spawn_room_script_placements {
            for binding in &placement.script_bindings {
                if self.graphs.graph(binding.graph).is_none() {
                    return Err(io::Error::other(format!(
                        "spawn room placement {} references missing graph {:04X}",
                        placement.placeable, binding.graph
                    )));
                }
            }
        }
        let health_packs = self.maps.health_pack_placements(map.map_guid)?;
        for placement in &health_packs {
            for binding in placement.scripts {
                if self.graphs.graph(binding.graph).is_none() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!(
                            "map {:016X} health pack {:?} references missing graph {:04X}",
                            map.map_guid, placement.spec.placeable, binding.graph,
                        ),
                    ));
                }
            }
        }
        // The built-in training room can arrive with a minimal list of map entities.
        for placeable in health_packs
            .iter()
            .filter_map(|placement| placement.spec.placeable)
        {
            if !map.placeables.contains(&placeable) {
                map.placeables.push(placeable);
            }
        }
        if map.mode_guid == crate::game_content::PRACTICE_RANGE_MODE {
            map.practice_health_packs = health_packs
                .iter()
                .filter_map(|placement| placement.spec.placeable)
                .collect();
        }
        map.pve_encounter = self
            .graphs
            .mode_scripts(map.mode_guid)
            .is_some_and(|s| s.is_pve_encounter());
        let (junkenstein_gate, junkenstein_anchors) = if map.pve_encounter {
            let (gate, anchors) =
                read_junkenstein_map(&self.junkenstein_map_world, &map, &self.graphs)?;
            (Some(gate), anchors)
        } else {
            (None, SpawnAnchors::default())
        };
        let mut bots = self.bots.try_make(map.map_guid, |body| {
            let settings = self.movers.require_for_body(body)?;
            Ok::<_, io::Error>(BotWalk::from_settings(settings))
        })?;
        let practice_target_setup = map.hero_target_spawn.and_then(|spawn| {
            let mut heroes: Vec<_> = self
                .heroes
                .heroes()
                .filter_map(|hero| {
                    let pools = self.pools.hero_pools(hero.guid)?;
                    Some((hero.guid, hero.body, hero.name.clone(), pools))
                })
                .collect();
            let default_target = prepared::find_default_practice_target_hero(&self.graphs);
            heroes.sort_by_key(|(guid, _, _, _)| (Some(*guid) != default_target, *guid));
            let (hero, body, name, pools) = heroes.first()?.clone();
            let entity = bots
                .iter()
                .map(|bot| bot.entity)
                .max()
                .unwrap_or(crate::game_bots::BOT_ENTITY.saturating_sub(1))
                .saturating_add(1);
            let settings = self.movers.for_body(body)?;
            let walk = crate::game_bots::BotWalk::from_settings(settings);
            bots.push(crate::game_bots::Bot::practice_target(
                entity,
                hero,
                body,
                name,
                pools.total(),
                spawn.position,
                spawn.yaw,
                walk,
                0,
            ));
            Some((entity, spawn.position, spawn.yaw, heroes))
        });
        let scripted_bots = bots
            .iter()
            .filter(|bot| self.graphs.entity_body(bot.spawn.body).is_some())
            .count();
        let MapCollision {
            movement_cache: _movement_cache,
            ground,
            combat_rays,
            combat_sweeps,
            contacts,
            fracture_zones,
        } = self.map_collision(&map, true)?;
        let breakables = Arc::new(BreakableState::with_zones(&fracture_zones));
        if let Some(world) = &contacts {
            for bot in bots.iter_mut().filter(|bot| !bot.spawn.route.is_empty()) {
                let category = mover_category(&map, bot.spawn.team);
                bot.attach_scene_collision(
                    self.movers.require_for_body(bot.spawn.body)?,
                    Some(ground.as_ref()),
                    Arc::clone(world),
                    category,
                    ground_height(ground.triangles(), category),
                );
                bot.set_breakables(Arc::clone(&breakables));
                if self.trace_contacts {
                    bot.enable_contact_trace();
                }
            }
        }
        let controller = Controller::load(&self.graphs, map.mode_guid)?;
        let encounter = map
            .pve_encounter
            .then(|| {
                self.encounter_roots(map.mode_guid)
                    .map(|(_, encounter)| encounter)
            })
            .transpose()?;
        let pvp = crate::pvp_mode::PvpObjectiveRuntime::from_game_map(&map);
        // Client presenters can read the room mode entity's authored variables.
        let variables = authored_mode_variables(&self.graphs, map.mode_guid).unwrap_or_default();
        let (mode_ui, custom_mode) = if let Some(start_mode) = start_mode {
            let presentation = (MatchPhase::Waiting, 0);
            let mode_ui = custom_mode_presentation(
                &self.graphs,
                map.mode_guid,
                &variables,
                presentation.0,
                presentation.1,
            )?;
            (
                mode_ui,
                Some(prepared::CustomMode {
                    start: CustomMatchStart::new(start_mode),
                    picker_source: None,
                    picker_publisher: None,
                    graphs: Arc::clone(&self.graphs),
                    variables: variables.clone(),
                    presentation,
                    codecs: self.codecs.clone(),
                }),
            )
        } else {
            (
                mode_presentation_for_mode(
                    &self.graphs,
                    map.mode_guid,
                    pvp.as_ref().map(|runtime| runtime.phase()),
                    &variables,
                    encounter,
                )?,
                None,
            )
        };
        let initial_board = crate::game_stats::with_on_fire(
            self.stats
                .component(&PlayerStats::default(), map.mode_guid, None, None),
            Some(0.0),
            Some(crate::game_progression::ON_FIRE_THRESHOLD),
            Some(false),
        );
        let junkenstein_anchors = Arc::new(junkenstein_anchors);
        let mut simulation = RoomSimulation::new(bots).map_err(io::Error::other)?;
        crate::room_script_world::components::mount_scene_placements(
            &mut simulation.world,
            &self.graphs,
            &map,
        )
        .map_err(io::Error::other)?;
        if let Some((entity, position, yaw, heroes)) = practice_target_setup {
            simulation.set_practice_target_bot(entity, position, yaw, heroes);
        }
        simulation.set_free_for_all(map.free_for_all);
        simulation.load_bot_target_tags(&self.graphs);
        simulation.set_combat_voice(Arc::clone(&self.combat_voice));
        simulation.set_body_contact_sets(self.graphs.body_contact_sets());
        simulation.set_stats_catalog(Arc::clone(&self.stats), map.mode_guid);
        simulation.set_status_scripts(Arc::clone(&self.status_scripts));
        simulation.set_game_params(Arc::clone(&self.game_params));
        simulation.set_skin_resolver(Arc::clone(&self.skin_resolver));
        simulation.enable_received_damage_feedback();
        simulation.enable_authored_hit_feedback(1.0);
        simulation.enable_authored_elimination_feedback();
        simulation.set_map(map.map_guid, &map.name);
        let environment = self.environment.for_map(map.map_guid);
        let mut environment = environment;
        environment.ultimate_station = environment
            .ultimate_station
            .filter(|station| station.enabled(map.mode_guid));
        environment.select_health_packs(map.mode_guid);
        // Objective barriers own any placement they reference; a static
        // visual row for the same placeable would fight the barrier's
        // stage- and team-driven visibility, so keep only mode-applicable
        // rows that no objective barrier claims.
        environment.spawn_room_visuals.retain(|visual| {
            visual.applies_to(map.mode_guid)
                && !map
                    .payload_route
                    .iter()
                    .flat_map(|route| &route.barriers)
                    .chain(
                        map.capture_course
                            .iter()
                            .flat_map(|course| &course.barriers),
                    )
                    .chain(&map.practice_barriers)
                    .any(|entry| entry.placeable == visual.placeable)
        });
        // A visual replaces the base map placement of its placeable.
        let replaced: BTreeSet<u32> = environment
            .spawn_room_visuals
            .iter()
            .map(|visual| visual.placeable)
            .collect();
        map.placeables.retain(|id| !replaced.contains(id));
        simulation.set_environment(environment);
        if let Some(pvp) = pvp {
            simulation.mount_pvp_objective(
                &self.graphs,
                &map,
                pvp,
                custom_mode.is_some(),
                custom_rules,
            )?;
        }
        simulation.mount_route_gate_effects(&self.graphs, route_gate_effects)?;
        if let Some(base) = &contacts {
            simulation.set_base_contacts(Arc::clone(base));
        }
        if let (Some(route), Some(base)) = (&map.payload_route, &contacts) {
            simulation.set_payload_contacts(Arc::clone(base), route)?;
        }
        if let (Some(course), Some(base)) = (&map.capture_course, &contacts) {
            simulation.set_capture_contacts(Arc::clone(base), course)?;
        }
        if self.graphs.uses_host_health_events() {
            simulation.enable_host_health_events();
        }
        let membership_facts = simulation
            .pvp_objective()
            .map_or(crate::room_membership::ModeFacts::default(), |round| {
                round.membership_objective()
            });
        let membership = crate::room_membership::RoomMembership::mount(
            &mut simulation.world,
            &self.graphs,
            &map,
            variables.clone(),
            membership_facts,
        )?;
        let routes_membership = membership.is_some();
        simulation.mount_placed_pickups(&self.graphs, map.mode_guid, &health_packs)?;
        simulation.mount_placed_voice(
            &self.graphs,
            map.mode_guid,
            &variables,
            self.maps.voice_placements(map.map_guid, map.mode_guid),
            self.actor_voice.as_ref(),
        )?;
        if let Some(membership) = membership {
            simulation.world.insert_resource(membership);
        }
        if !receivers.is_empty()
            || routes_membership
            || !health_packs.is_empty()
            || self.graphs.uses_room_spatial_frame()
            || self.actor_voice.is_some()
        {
            simulation.enable_spatial_queries(
                map.free_for_all,
                Arc::clone(&combat_rays),
                self.graphs
                    .room_spatial_needs()
                    .max(crate::script_graph::RoomSpatialNeeds::EntityTags),
            );
            simulation.set_breakables(Arc::clone(&breakables));
            if let Some(catalog) = &self.actor_voice {
                simulation.enable_actor_voice(Arc::clone(catalog));
            }
            simulation.enable_spatial_actor_rays(Arc::clone(&self.movers));
        }
        if contacts.is_some() {
            simulation.enable_movement_contacts(map.free_for_all, Arc::clone(&self.movers));
        }
        simulation.set_script_graphs(Arc::clone(&self.graphs), map.mode_guid);
        if start_mode.is_some() && !receivers.is_empty() {
            crate::room_script_world::components::mount_area_rules(
                &mut simulation.world,
                &self.graphs,
                map.mode_guid,
                map.preset_guid,
                custom_rules,
            );
        }
        simulation.mount_placed_messages(receivers)?;
        if let Some(codecs) = self.codecs.as_ref() {
            simulation.set_script_codecs(Arc::clone(codecs));
        }
        if let Some(codecs) = self
            .codecs
            .as_ref()
            .filter(|_| is_practice_range(&map) && scripted_bots > 0)
        {
            simulation.enable_stock_bot_scripts(
                Arc::clone(&self.graphs),
                Arc::clone(codecs),
                map.mode_guid,
            );
        }
        if let Some(timing) = self.anim_timing.as_ref() {
            simulation.set_stock_bot_anim_timing(Arc::clone(timing));
        }
        if let Some(gate) = junkenstein_gate {
            simulation
                .register_junkenstein_gate(gate, Arc::clone(&junkenstein_anchors))
                .map_err(io::Error::other)?;
        }
        let map_hex = format!("{:04X}", map.map_guid & 0xFFFF);
        let navigation = orpheus_physics::nav_pathfinding::NavigationWorld::load_for_map(
            &self.runtime_root,
            &map_hex,
        )
        .ok()
        .map(Arc::new);
        let mut scene = PreparedScene {
            map,
            custom_slot,
            #[cfg(any(test, feature = "inspector", feature = "test-support"))]
            movement_cache: _movement_cache,
            ground,
            combat_rays,
            combat_sweeps,
            contacts,
            navigation,
            breakables,
            fracture_zones,
            controller,
            mode_ui,
            custom_mode,
            junkenstein_validation: None,
            initial_board,
            simulation,
            scripted_bots,
            movers: Arc::clone(&self.movers),
            hurt_volumes: Arc::clone(&self.hurt_volumes),
            heroes: Arc::clone(&self.heroes),
            pools: Arc::clone(&self.pools),
            owner_body_factory: None,
        };
        let _ = custom_slot;
        scene.owner_body_factory = self.cached_owner_body_factory(&scene)?;
        Ok(scene)
    }

    fn map_collision(&self, map: &GameMap, mover_contacts: bool) -> io::Result<MapCollision> {
        let movement_cache = format!("{:04X}.col", map.map_guid as u32);
        let path = self.collision.join(&movement_cache);
        let keys_path = path
            .parent()
            .and_then(Path::parent)
            .map(|root| root.join("data/collision_keys_174.json"));
        let entry_key = CollisionCacheEntryKey {
            path: path.clone(),
            key: CollisionKey {
                map: map.map_guid,
                mode: map.mode_guid,
                contacts: mover_contacts,
                scene: map.scene_collision.clone(),
            },
            movement: file_stamp(&path),
            rays: file_stamp(&path.with_extension("rays.col")),
            keys: keys_path.as_deref().and_then(file_stamp),
        };
        if entry_key.movement.is_some() {
            let guard = self
                .collisions
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            if let Some((_, collision)) = guard.iter().find(|(k, _)| k == &entry_key) {
                return Ok(collision.clone());
            }
        }

        let mut cache = read_movement_cache(BufReader::new(File::open(&path)?)).map_err(invalid)?;
        for (field, expected) in [("map", map.map_guid), ("chunk", chunk_guid(map.map_guid))] {
            if let Some(value) = cache.header.source.get(field) {
                if value.as_str().and_then(parse_guid) != Some(expected) {
                    return Err(invalid("movement cache identifies a different map"));
                }
            }
        }
        let empty = BTreeSet::new();
        let identifiers = self.mode_props.get(&map.mode_guid).unwrap_or(&empty);
        append_scene_collision(&mut cache, &map.scene_collision);
        let ground =
            Arc::new(CollisionScene::movement_probe(&cache, identifiers).map_err(invalid)?);
        let fracture_zones = std::mem::take(&mut cache.header.breakable_zone_ranges);
        let expanded = match load_combat_geometry(&path, map, identifiers) {
            Ok(expanded) => expanded,
            Err(error) => {
                orpheus_core::log_warn!(
                    "scene_assets",
                    "{} expanded combat geometry unavailable: {error}; using movement geometry",
                    map.name
                );
                None
            }
        };
        let movement_contacts = (mover_contacts || expanded.is_none())
            .then(|| ContactWorld::from_movement_cache(cache, identifiers).map(Arc::new))
            .transpose()
            .map_err(invalid)?;
        let (combat_rays, combat_sweeps) = match expanded {
            Some((rays, sweeps)) => (Arc::new(rays), Some(Arc::new(sweeps))),
            None => (Arc::clone(&ground), movement_contacts.clone()),
        };
        let contacts = movement_contacts.filter(|_| mover_contacts);
        let collision = MapCollision {
            movement_cache,
            ground,
            combat_rays,
            combat_sweeps,
            contacts,
            fracture_zones: Arc::new(fracture_zones),
        };
        if entry_key.movement.is_some() {
            let mut guard = self
                .collisions
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            if !guard.iter().any(|(k, _)| k == &entry_key) {
                if guard.len() >= MAX_CACHED_COLLISIONS {
                    guard.remove(0);
                }
                guard.push((entry_key, collision.clone()));
            }
        }
        Ok(collision)
    }

    fn cached_owner_body_factory(
        &self,
        scene: &PreparedScene,
    ) -> io::Result<Option<Arc<OwnerBodyFactory>>> {
        let mode = scene.map.mode_guid;
        let mut cache = self
            .owner_body_factories
            .lock()
            .map_err(|_| io::Error::other("owner body factory cache lock poisoned"))?;
        if let Some(existing) = cache.get(&mode) {
            return Ok(existing.clone());
        }
        let compiled = self.compile_owner_factories(scene);
        cache.insert(mode, compiled.clone());
        Ok(compiled)
    }

    fn compile_owner_factories(&self, scene: &PreparedScene) -> Option<Arc<OwnerBodyFactory>> {
        // A scriptless scene omits the entire owner configuration.
        let bodies = self.graphs.bodies();
        if self.codecs.is_none()
            && bodies.values().all(|body| body.hero.is_none())
            && self
                .heroes
                .heroes()
                .all(|hero| !bodies.contains_key(&hero.body))
        {
            return None;
        }
        // Cache graph layouts only. Each selected body starts with the current room context.
        let factories: BTreeMap<_, _> = self
            .heroes
            .heroes()
            .map(|hero| {
                (
                    (hero.guid, hero.body),
                    self.compile_owner_factory(scene, hero)
                        .map(Arc::new)
                        .map_err(Arc::new),
                )
            })
            .collect();
        let on_fire = initial_on_fire(&scene.initial_board);
        (!factories.is_empty()).then(|| {
            owner_factory_selector(
                factories,
                Arc::clone(&self.graphs),
                self.codecs.clone(),
                scene.map.mode_guid,
                Arc::clone(&self.pools),
                on_fire,
                self.anim_timing.clone(),
            )
        })
    }

    #[cfg(test)]
    pub(crate) fn test_actor_voice(&self) -> Option<Arc<ActorVoiceCatalog>> {
        self.actor_voice.as_ref().map(Arc::clone)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn compile_owner_factory_for_test(
        &self,
        scene: &PreparedScene,
        hero: &Hero,
    ) -> Result<PlayerBodyFactory, SceneOwnerPreparationError> {
        self.compile_owner_factory(scene, hero)
    }

    pub(crate) fn compile_owner_factory(
        &self,
        scene: &PreparedScene,
        hero: &Hero,
    ) -> Result<PlayerBodyFactory, SceneOwnerPreparationError> {
        let codecs = self
            .codecs
            .as_ref()
            .ok_or(SceneOwnerPreparationError::Codecs)?;
        let controller_on_fire = initial_on_fire(&scene.initial_board)
            .ok_or(SceneOwnerPreparationError::ControllerFlag)?;
        PlayerBodyFactory::from_body(
            Arc::clone(&self.graphs),
            Arc::clone(codecs),
            scene.map.mode_guid,
            hero,
            self.pools.hero_pools(hero.guid),
            controller_on_fire,
        )
        .map(|factory| {
            factory
                .with_anim_timing(self.anim_timing.clone())
                .with_status_scripts(Arc::clone(&self.status_scripts))
        })
        .map_err(|source| SceneOwnerPreparationError::Body(Box::new(source)))
    }

    #[cfg(test)]
    fn prepare_owner_factory(
        &self,
        scene: &PreparedScene,
        hero: &Hero,
        setup: OwnerBodySetup,
    ) -> Result<PlayerBodyFactory, SceneOwnerPreparationError> {
        let factory = self.compile_owner_factory(scene, hero)?;
        let mover = scene
            .player_spawn_mover(hero.body, 0)
            .map_err(SceneOwnerPreparationError::SpawnMover)?;
        factory
            .probe_startup(
                OwnerBodySpawn {
                    slot: 0,
                    controller: OWNER_PROBE_CONTROLLER,
                    entity: 0xa000_0101,
                    body_filter: team_bit(0).map_err(SceneOwnerPreparationError::TeamFilter)?,
                    frame: FIRST_TICK,
                    pose: mover.pose(),
                    eye_position: script_eye_position(hero.guid, &mover),
                    skin: 0,
                    quanta: RETAIL_QUANTA,
                },
                setup,
            )
            .map_err(|source| SceneOwnerPreparationError::Body(Box::new(source)))?;
        Ok(factory)
    }
}

mod geometry;
use geometry::{append_scene_collision, load_combat_geometry};

#[derive(Deserialize)]
struct PropCatalog {
    modes: BTreeMap<String, Vec<String>>,
}

fn read_mode_props(path: &Path) -> io::Result<BTreeMap<u64, BTreeSet<u64>>> {
    let bytes = fs::read(path)?;
    let catalog: PropCatalog = serde_json::from_slice(&bytes).map_err(invalid)?;
    let guid = |value: &str| parse_guid(value).ok_or_else(|| invalid("invalid mode prop GUID"));
    catalog
        .modes
        .into_iter()
        .map(|(mode, props)| {
            Ok((
                guid(&mode)?,
                props
                    .iter()
                    .map(|value| guid(value))
                    .collect::<io::Result<_>>()?,
            ))
        })
        .collect()
}

fn junkenstein_ready_binding(graphs: &GraphStore) -> io::Result<(u64, u32)> {
    let mismatch = || invalid("Junkenstein hero-ready sender and receiver do not match");
    let sender = graphs
        .graph(0x0c90)
        .and_then(|graph| graph.node(11))
        .filter(|node| {
            node.class == crate::schema::classes::PRESENTER_BINDING_STATE
                && node
                    .field("m_params[0].m_value.m_identifier")
                    .and_then(serde_json::Value::as_u64)
                    == Some(2114)
        })
        .ok_or_else(mismatch)?;
    let receiver = graphs
        .graph(0x0c8c)
        .and_then(|graph| graph.node(3))
        .filter(|node| {
            node.class == "STUStatescriptStateGameMessageEntry"
                && node
                    .field(crate::schema::fields::SCENE_SUBSCRIBER_FLAG)
                    .and_then(serde_json::Value::as_u64)
                    == Some(1)
        })
        .ok_or_else(mismatch)?;
    let message = sender
        .field("m_gameMessage.m_gameMessage")
        .and_then(asset_guid)
        .filter(|message| message >> 48 == 0x0240)
        .ok_or_else(mismatch)?;
    let parameter = sender
        .field("m_params")
        .and_then(serde_json::Value::as_array)
        .and_then(|rows| rows.first())
        .and_then(|row| row.get(crate::schema::fields::MODE_PLACEMENT_BINDING))
        .and_then(asset_guid)
        .filter(|parameter| parameter >> 48 == 0x0a40)
        .ok_or_else(mismatch)?;
    if receiver
        .field("m_gameMessage.m_gameMessage")
        .and_then(asset_guid)
        != Some(message)
        || receiver
            .field("m_params")
            .and_then(serde_json::Value::as_array)
            .and_then(|rows| rows.first())
            .and_then(|row| row.get(crate::schema::fields::MODE_PLACEMENT_BINDING))
            .and_then(asset_guid)
            != Some(parameter)
    {
        return Err(mismatch());
    }
    Ok((message, u32::from(parameter as u16)))
}

use self::spawn_anchors::read_junkenstein_map;
mod spawn_anchors;

fn invalid(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}
