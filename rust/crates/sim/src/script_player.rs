//! Prepared owner statescript for a live body in build 104319.

use orpheus_core::parse_guid;
mod charge;
mod death_hud;
mod lifecycle;
mod owner_walk;
mod shots;
mod weapon_clip;

#[cfg(test)]
mod tests;

use std::{collections::BTreeSet, io, sync::Arc};

#[cfg(test)]
use serde_json::Value as Json;

pub(crate) use self::lifecycle::PlayerBodyRuntime;
pub(crate) use crate::deadeye::{DeadeyeScene, DeadeyeTarget, ViewSubject};
#[cfg(test)]
use crate::game_content::PRACTICE_RANGE_MODE;
use crate::{
    game_combat::RoomSpatialFrame,
    game_heroes::Hero,
    game_instance::{RETAIL_QUANTA, TeamMemberCounts},
    game_pools::HealthPools,
    game_projectiles::ProjectileLeases,
    game_replication::OwnerRoomActivity,
    script_codecs::CodecTable,
    script_graph::{Graph, GraphStore, Node},
    script_init::{Component, InitFault, MAX_INIT_WORK, Root, TargetTagEffects},
    script_wire::Variables,
    vitals::Vitals,
    world::Movement,
};
#[cfg(any(test, feature = "test-support"))]
use crate::{
    game_heroes::SOLDIER, game_replication::OwnerBodyRuntime, script_snapshot_wire::SnapshotError,
};
#[cfg(test)]
use crate::{script_runtime::FRAME_MS, script_snapshot_wire::View};

#[derive(Clone, Copy)]
pub struct OwnerBodySpawn {
    pub controller: u32,
    pub entity: u32,
    pub body_filter: u64,
    pub slot: u8,
    pub frame: u32,
    pub pose: Movement,
    pub eye_position: Option<[f64; 3]>,
    pub quanta: u32,
    /// The selected skin asset. Zero selects the stock model.
    pub skin: u64,
}

#[derive(Clone, Default)]
pub struct OwnerBodySetup {
    pub team_member_counts: Option<TeamMemberCounts>,
    pub spatial_frame: Option<Arc<RoomSpatialFrame>>,
    pub room_activity: Option<OwnerRoomActivity>,
    /// The body's mover values: the hook promotion measures the lip with
    /// these and no other numbers.
    pub mover_settings: crate::mover_settings::MoverSettings,
    /// True when spawning via a mid-life possession transfer (e.g. MEKA -> Pilot eject).
    pub is_transfer_spawn: bool,
}

pub struct PlayerBodyFactory {
    graphs: Arc<GraphStore>,
    codecs: Arc<CodecTable>,
    mode: u64,
    hero: u64,
    body: u64,
    roots: Vec<Root>,
    variables: Variables,
    pools: Option<HealthPools>,
    target_tags: Option<BTreeSet<u64>>,
    controller_on_fire: bool,
    /// The reference component policy (`Component.strict`); the owner
    /// stream may be prepared under the normal policy (see
    /// `script_expr::Context::strict`).
    strict: bool,
    movement_blockers: Arc<BTreeSet<(u32, u16)>>,
    charge_route: charge::ChargeRoute,
    anim_timing: Option<Arc<crate::anim_timing::AnimationTiming>>,
    status_scripts: Arc<crate::status_catalog::StatusScriptsCatalog>,
    unpossess_messages: Arc<BTreeSet<u64>>,
}

/// Structurally collect local game messages that abort a primary hero body's
/// `STU_CA861E44` possession state (or its immediate subgraph parent), so an
/// active possessed alternate body (e.g. D.Va MEKA) can unpossess immediately
/// when its authored script sends that message locally.
fn authored_unpossess_messages(
    graphs: &GraphStore,
    hero_guid: u64,
    body_guid: u64,
) -> Arc<BTreeSet<u64>> {
    if graphs.bodies().contains_key(&body_guid) {
        return Arc::default();
    }
    let Some(primary) = graphs
        .bodies()
        .values()
        .find(|body| body.hero.as_deref().and_then(parse_guid) == Some(hero_guid))
    else {
        return Arc::default();
    };
    let mut messages = BTreeSet::new();
    let root_graphs = primary
        .graphs
        .iter()
        .chain(primary.server_graphs.iter())
        .filter_map(|binding| binding.graph)
        .chain(primary.manager)
        .chain(primary.weapons.iter().flatten().copied());
    for graph_id in root_graphs {
        let Some(graph) = graphs.graph(graph_id) else {
            continue;
        };
        let possess_nodes: BTreeSet<u16> = graph
            .nodes
            .iter()
            .filter(|node| node.class == crate::schema::classes::PLAYER_ABILITY_TRIGGER_STATE)
            .map(|node| node.pos)
            .collect();
        if possess_nodes.is_empty() {
            continue;
        }
        let mut abort_targets = possess_nodes.clone();
        for node in &graph.nodes {
            for plug_name in [
                "m_subgraphPlug",
                "m_trueSubgraphPlug",
                "m_falseSubgraphPlug",
            ] {
                let Some(links) = node
                    .fields
                    .get(plug_name)
                    .and_then(|plug| plug.get("links"))
                    .and_then(serde_json::Value::as_array)
                else {
                    continue;
                };
                let mounts_possess = links.iter().any(|link| {
                    link.get(1).and_then(serde_json::Value::as_str) == Some("m_beginPlug")
                        && link
                            .get(0)
                            .and_then(serde_json::Value::as_u64)
                            .and_then(|pos| u16::try_from(pos).ok())
                            .is_some_and(|pos| possess_nodes.contains(&pos))
                });
                if mounts_possess {
                    abort_targets.insert(node.pos);
                }
            }
        }
        for node in &graph.nodes {
            if node.class != "STUStatescriptEntryGameMessage" {
                continue;
            }
            let Some(links) = node
                .fields
                .get("m_outPlug")
                .and_then(|plug| plug.get("links"))
                .and_then(serde_json::Value::as_array)
            else {
                continue;
            };
            let aborts_possess = links.iter().any(|link| {
                link.get(1).and_then(serde_json::Value::as_str)
                    == Some(crate::schema::fields::PROJECTILE_CONTROLLER_LINK)
                    && link
                        .get(0)
                        .and_then(serde_json::Value::as_u64)
                        .and_then(|pos| u16::try_from(pos).ok())
                        .is_some_and(|pos| abort_targets.contains(&pos))
            });
            if aborts_possess {
                if let Some(message) = node
                    .fields
                    .get("m_gameMessage")
                    .and_then(|msg| msg.get("m_gameMessage"))
                    .and_then(serde_json::Value::as_str)
                    .and_then(parse_guid)
                {
                    if message != 0 {
                        messages.insert(message);
                    }
                }
            }
        }
    }
    Arc::new(messages)
}

/// Collect the `(graph, raw)` sites of states whose class conflicts with
/// per-tick `ch3` owner corrections while the state is *active*: client
/// predicted movement drives (mobility states and the camera-aim action
/// variant).
///
/// Computed once when the kit mounts, never consulted as a kit-wide veto:
/// `PlayerBodyRuntime::refresh_movement_eligibility` intersects this set with
/// the VM's active state indices, so dormant mobility and plain action
/// variants of these classes keep the owner eligible.
fn mount_movement_blockers(graphs: &GraphStore, roots: &[Root]) -> BTreeSet<(u32, u16)> {
    const BLOCKER_CLASSES: [&str; 9] = [
        crate::schema::classes::SPECIAL_HEALTH_MODIFIER_STATE,
        "STUStatescriptStateMoveTo",
        crate::schema::classes::PLAYER_MODIFIER_STATE_D,
        crate::schema::classes::PLAYER_MODIFIER_STATE_A,
        crate::schema::classes::PLAYER_MODIFIER_STATE_C,
        crate::schema::classes::PLAYER_MODIFIER_STATE_F,
        crate::schema::classes::PLAYER_MODIFIER_STATE_G,
        crate::schema::classes::PLAYER_MODIFIER_STATE_B,
        crate::schema::classes::PLAYER_MODIFIER_STATE_E,
    ];
    let mut blockers = BTreeSet::new();
    for root in roots {
        let Some(graph) = graphs.graph(root.graph) else {
            continue;
        };
        for node in &graph.nodes {
            let conflict = BLOCKER_CLASSES.contains(&node.class.as_str())
                || (node.class == crate::schema::classes::MOVEMENT_MODIFIER_STATE
                    && node
                        .fields
                        .get(crate::schema::fields::DEPLOYABLE_STEP_PARAM_B)
                        .and_then(serde_json::Value::as_array)
                        .is_some_and(|rows| {
                            rows.iter().any(|row| {
                                row.get("$").and_then(serde_json::Value::as_str)
                                    == Some(crate::schema::classes::MODIFY_KNOCKBACK_STATE)
                            })
                        }));
            // Only real states can conflict with movement; action nodes of
            // these classes (including camera-aim variants) never veto plain
            // walking.
            if let (true, Some(raw)) = (conflict, node.state) {
                blockers.insert((graph.index, raw));
            }
        }
    }
    blockers
}

#[derive(Debug, thiserror::Error)]
pub enum OwnerBodyPreparationError {
    #[error("the hero body definition is absent from the graph bundle")]
    MissingBody,
    #[error(transparent)]
    RootLayout(InitFault),
    #[error("defender body graph instance ID exhausted")]
    ModeRootId,
    #[error("Junkenstein defender body graph is absent")]
    MissingModeRoot,
    #[error("authored charge graph {0:04X} must remain a single private root after room setup")]
    AuthoredChargeRoot(u32),
    #[error("compatibility charge graph {0:04X} must remain a single public root after room setup")]
    CompatibilityChargeRoot(u32),
    #[error(transparent)]
    Start(#[from] OwnerBodyStartupError),
    #[cfg(any(test, feature = "test-support"))]
    #[error(transparent)]
    Projection(SnapshotError),
    #[cfg(any(test, feature = "test-support"))]
    #[error(transparent)]
    Encoding(SnapshotError),
}

#[derive(Debug, thiserror::Error)]
pub enum OwnerBodyStartupError {
    #[error("the owner VM requires the 16 ms retail clock")]
    Clock,
    #[error(transparent)]
    VmInitialize(InitFault),
    #[error(transparent)]
    FirstFrame(InitFault),
    #[error(transparent)]
    MovementModifiers(InitFault),
    #[error(transparent)]
    ProjectileLeases(io::Error),
    #[error(transparent)]
    ChargeAdmission(io::Error),
}

fn mode_body_listener(graph: &Graph) -> Option<Root> {
    use crate::pvp_mode::cart_progress::{PLAYER_ADVANCE, PLAYER_RETREAT};

    let linked = |node: &Node, output, input| {
        let mut links = node.links(output);
        let (position, port) = links.next()?;
        if port != input || links.next().is_some() {
            return None;
        }
        graph.node(position?).filter(|node| node.server_only)
    };
    let mut nodes = BTreeSet::new();
    for topic in [PLAYER_ADVANCE, PLAYER_RETREAT] {
        let mut listeners = graph.nodes.iter().filter_map(|entry| {
            if !entry.server_only
                || entry.class != "STUStatescriptEntryGameMessage"
                || entry.literal_game_message_id() != Some(topic)
            {
                return None;
            }
            let wait = linked(entry, "m_outPlug", "m_beginPlug")?;
            let criterion = linked(wait, "m_onFinishedPlug", "m_inPlug")?;
            (wait.class == "STUStatescriptStateWait"
                && criterion.class == "STUStatescriptActionCriteria")
                .then_some([entry.pos, wait.pos, criterion.pos])
        });
        if let Some(path) = listeners.next().filter(|_| listeners.next().is_none()) {
            nodes.extend(path);
        }
    }
    for entry in graph
        .entries
        .iter()
        .flatten()
        .filter_map(|&pos| graph.node(pos))
    {
        if entry.class != "STUStatescriptEntry" || !entry.runs_on_server() {
            continue;
        }
        let children = |node: &Node, output| {
            node.links(output)
                .filter(|&(_, port)| port == "m_beginPlug")
                .filter_map(|(pos, _)| graph.node(pos?))
                .filter(|node| node.runs_on_server())
                .collect::<Vec<_>>()
        };
        for listener in children(entry, "m_outPlug") {
            if listener.class != "STUStatescriptStateGameMessageEntry" {
                continue;
            }
            match listener.literal_game_message_id() {
                Some(crate::pvp_mode::BODY_PHASE_TOPIC) => {
                    nodes.extend([entry.pos, listener.pos]);
                    nodes.extend(
                        children(listener, crate::schema::fields::PRESENTER_BINDING_OUTPUT)
                            .into_iter()
                            .map(|node| node.pos),
                    );
                }
                Some(crate::pvp_mode::BODY_ROUND_ENDED_TOPIC)
                    if entry.server_only && listener.server_only =>
                {
                    let actions = [
                        crate::schema::fields::PRESENTER_BINDING_OUTPUT,
                        crate::schema::fields::ASSEMBLY_PICKER_OPTION,
                    ]
                    .map(|plug| {
                        linked(listener, plug, "m_inPlug")
                            .filter(|node| node.class == "STUStatescriptActionSetVar")
                    });
                    if let [Some(present), Some(absent)] = actions {
                        nodes.extend([entry.pos, listener.pos, present.pos, absent.pos]);
                    }
                }
                _ => {}
            }
        }
    }
    (!nodes.is_empty()).then(|| Root::scoped_server_only(graph.index, Arc::new(nodes)))
}

impl PlayerBodyFactory {
    pub(crate) fn from_body(
        graphs: Arc<GraphStore>,
        codecs: Arc<CodecTable>,
        mode: u64,
        hero: &Hero,
        pools: Option<HealthPools>,
        controller_on_fire: bool,
    ) -> Result<Self, OwnerBodyPreparationError> {
        let body = graphs
            .bodies()
            .get(&hero.body)
            .filter(|body| body.hero.as_deref().and_then(parse_guid) == Some(hero.guid))
            .or_else(|| {
                graphs.entity_body(hero.body).filter(|body| {
                    body.hero.is_none()
                        || body.hero.as_deref().and_then(parse_guid) == Some(hero.guid)
                })
            })
            .ok_or(OwnerBodyPreparationError::MissingBody)?;
        let mut roots = crate::script_init::player_roots(body, &graphs)
            .map_err(OwnerBodyPreparationError::RootLayout)?;
        if graphs
            .mode_scripts(mode)
            .is_some_and(|s| s.is_pve_encounter())
        {
            let defender_body_graph = graphs
                .mode_scripts(mode)
                .and_then(|scripts| scripts.teams.get(&0))
                .and_then(|team| team.body)
                .or_else(|| {
                    graphs
                        .find_graph(|graph| {
                            graph.nodes.iter().any(|node| {
                                node.class == crate::schema::classes::PRESENTER_MODEL_ATTACHMENT
                                    && crate::schema::node_field_chain(
                                        node,
                                        &[crate::schema::fields::PET_ATTACH_PARAM_C, "m_value"],
                                    )
                                    .and_then(|v| v.as_u64().or_else(|| v.as_bool().map(u64::from)))
                                        == Some(0)
                                    && crate::schema::node_field_chain(
                                        node,
                                        &[
                                            crate::schema::fields::PLAYER_ABILITY_SCALAR_B,
                                            "m_value",
                                        ],
                                    )
                                    .and_then(|v| v.as_u64().or_else(|| v.as_bool().map(u64::from)))
                                        == Some(0)
                            })
                        })
                        .map(|graph| graph.index)
                })
                .filter(|&graph| graphs.graph(graph).is_some())
                .ok_or(OwnerBodyPreparationError::MissingModeRoot)?;
            let public_roots = roots
                .iter()
                .position(Root::is_server_only)
                .unwrap_or(roots.len());
            let id = roots[..public_roots]
                .last()
                .map_or(0, |root| root.id)
                .checked_add(1)
                .ok_or(OwnerBodyPreparationError::ModeRootId)?;
            roots.insert(public_roots, Root::new(id, defender_body_graph));
        }
        if let Some(graph) = body.authored_charge_graph {
            let mut mounted = roots.iter().filter(|root| root.graph == graph);
            if !mounted.next().is_some_and(Root::is_server_only) || mounted.next().is_some() {
                return Err(OwnerBodyPreparationError::AuthoredChargeRoot(graph));
            }
        }
        let pools = if body.hero.is_none() || pools.is_none() {
            crate::game_pools::authored_pools(&graphs, body)
                .ok()
                .flatten()
                .or(pools)
        } else {
            pools
        };
        let health = pools.map_or(0.0, HealthPools::total);
        let variables = crate::script_init::player_entity_variables(body, health, health);
        let target_tags = body.target_tags.clone().or_else(|| {
            if body.hero.is_some() {
                return None;
            }
            graphs
                .bodies()
                .values()
                .find(|primary| primary.hero.as_deref().and_then(parse_guid) == Some(hero.guid))
                .and_then(|primary| primary.target_tags.clone())
        });
        let charge_route = charge::ChargeRoute::prepare(&graphs, body, mode, &roots)?;
        let movement_blockers = Arc::new(mount_movement_blockers(&graphs, &roots));
        let unpossess_messages = authored_unpossess_messages(&graphs, hero.guid, hero.body);
        Ok(Self {
            graphs,
            codecs,
            mode,
            hero: hero.guid,
            body: hero.body,
            roots,
            variables,
            pools,
            target_tags,
            controller_on_fire,
            // The reference production default: `Component.__init__` keeps
            // the compatibility (normal) policy, and strict is the opt-in
            // for mission reconstruction. The owner stream follows the
            // reference production policy; harnesses that must fail loud
            // opt in with `with_strict(true)`.
            strict: false,
            movement_blockers,
            charge_route,
            anim_timing: None,
            status_scripts: crate::status_catalog::StatusScriptsCatalog::empty_shared(),
            unpossess_messages,
        })
    }

    /// Chooses the reference component policy for the owner stream: `strict`
    /// true keeps unresolved natives and unmodeled state classes loud reports
    /// (the reference mission-reconstruction opt-in); `strict` false (the
    /// reference production default, `Component.__init__`) applies its
    /// fallbacks: typed-null natives and plain base lifecycle. See
    /// `script_expr::Context::strict`. Test lanes pin either side; the
    /// production stream uses the reference default.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn with_strict(mut self, strict: bool) -> Self {
        self.strict = strict;
        self
    }

    pub(crate) fn with_anim_timing(
        mut self,
        anim_timing: Option<Arc<crate::anim_timing::AnimationTiming>>,
    ) -> Self {
        self.anim_timing = anim_timing;
        self
    }

    pub(crate) fn with_status_scripts(
        mut self,
        status_scripts: Arc<crate::status_catalog::StatusScriptsCatalog>,
    ) -> Self {
        self.status_scripts = status_scripts;
        self
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn probe_startup(
        &self,
        spawn: OwnerBodySpawn,
        setup: OwnerBodySetup,
    ) -> Result<(), OwnerBodyPreparationError> {
        let runtime = self.start_runtime(spawn, setup)?;
        let encoder = runtime.encoder();
        let snapshot = runtime
            .snapshot()
            .expect("successful body startup has a snapshot");
        let projected = encoder
            .project(snapshot, crate::script_snapshot_wire::View::Owner)
            .map_err(OwnerBodyPreparationError::Projection)?;
        encoder
            .full(&projected)
            .map_err(OwnerBodyPreparationError::Encoding)?;
        Ok(())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn prepare(
        graphs: Arc<GraphStore>,
        codecs: Arc<CodecTable>,
        mode: u64,
        hero: &Hero,
        pools: Option<HealthPools>,
        controller_on_fire: bool,
        probe: (OwnerBodySpawn, OwnerBodySetup),
    ) -> Result<Self, OwnerBodyPreparationError> {
        // Test preparation exercises the reference's strict reconstruction
        // mode; lanes that want the production policy build their factory
        // from `from_body` directly and opt in explicitly.
        let factory = Self::from_body(graphs, codecs, mode, hero, pools, controller_on_fire)?
            .with_strict(true);
        factory.probe_startup(probe.0, probe.1)?;
        Ok(factory)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn start(&self, spawn: OwnerBodySpawn) -> io::Result<PlayerBodyRuntime> {
        self.start_with_setup(spawn, OwnerBodySetup::default())
    }

    pub fn start_with_setup(
        &self,
        spawn: OwnerBodySpawn,
        setup: OwnerBodySetup,
    ) -> io::Result<PlayerBodyRuntime> {
        self.start_runtime(spawn, setup)
            .map_err(|error| match error {
                OwnerBodyStartupError::ProjectileLeases(source)
                | OwnerBodyStartupError::ChargeAdmission(source) => source,
                other => io::Error::new(io::ErrorKind::Unsupported, other),
            })
    }

    fn start_runtime(
        &self,
        spawn: OwnerBodySpawn,
        setup: OwnerBodySetup,
    ) -> Result<PlayerBodyRuntime, OwnerBodyStartupError> {
        if spawn.quanta != RETAIL_QUANTA {
            return Err(OwnerBodyStartupError::Clock);
        }
        let has_authored_pools = self
            .graphs
            .common_body_health_graph()
            .is_some_and(|body_graph| {
                self.roots
                    .iter()
                    .any(|root| !root.is_server_only() && root.graph == body_graph)
            });
        use crate::room_script_world::components::*;
        let mut ecs = bevy_ecs::world::World::new();
        let mut env = ScriptEnvResource::new(Arc::clone(&self.graphs), self.mode);
        env.spatial_frame = setup.spatial_frame;
        env.team_member_counts = setup.team_member_counts;
        env.room_activity = setup.room_activity;
        env.anim_timing = self.anim_timing.clone();
        env.status_scripts = Arc::clone(&self.status_scripts);
        env.unpossess_messages = Arc::clone(&self.unpossess_messages);
        ecs.insert_resource(env);
        let vitals = if has_authored_pools {
            Vitals::empty()
        } else {
            self.pools.map_or_else(Vitals::empty, HealthPools::vitals)
        };
        let model_hardpoints = self
            .graphs
            .bodies()
            .get(&self.body)
            .or_else(|| self.graphs.entity_body(self.body))
            .and_then(|body| {
                body.model_geometry(spawn.skin)
                    .or_else(|| {
                        body.has_only_stock_model_hardpoints()
                            .then(|| body.model_geometry(0))
                            .flatten()
                    })
                    .or_else(|| (!body.has_model_hardpoints()).then(Arc::default))
            });
        let has_deadeye = self.roots.iter().any(|root| {
            self.graphs.graph(root.graph).is_some_and(|graph| {
                graph.nodes.iter().any(|node| {
                    !node.server_only
                        && node.class == crate::schema::classes::PROXIMITY_TRIGGER_STATE
                        && node
                            .field(crate::schema::fields::PLAYER_ABILITY_EXTRA_CFG)
                            .is_some_and(|v| !v.is_null())
                })
            })
        });
        let subject = ecs
            .spawn((
                ScriptSubjectComponent {
                    entity: spawn.entity,
                    controller: spawn.controller,
                    owner: 0,
                    hero: self.hero,
                    body_definition: self.body,
                    team: crate::match_scene::team_from_spawn_filter(spawn.body_filter),
                    body_filter: spawn.body_filter,
                    pool_types_known: self.pools.is_some() || has_authored_pools,
                    dead: false,
                    placement_graphs: Vec::new(),
                    in_transfer_startup: setup.is_transfer_spawn,
                    controller_on_fire: self.controller_on_fire,
                    voice_variant_counter: 0,
                    voice_cooldowns: Default::default(),
                },
                ScriptPoseComponent {
                    position: spawn.pose.position,
                    eye_position: spawn.eye_position,
                    velocity: spawn.pose.velocity,
                    movement: spawn.pose,
                    mover_settings: setup.mover_settings,
                    model_hardpoints,
                    ..Default::default()
                },
                ScriptVitalsComponent {
                    vitals,
                    death_source: None,
                },
                ScriptTagsAndModsComponent {
                    base_target_tags: self.target_tags.clone(),
                    target_tag_effects: TargetTagEffects::default(),
                    ..Default::default()
                },
                ScriptMotionOutboxComponent::default(),
                ScriptOwnerInputComponent {
                    has_deadeye,
                    ..Default::default()
                },
                ScriptRequestsOutboxComponent::default(),
            ))
            .id();
        let mut roots = self.roots.clone();
        if let Some(listener) = crate::match_scene::team_from_spawn_filter(spawn.body_filter)
            .and_then(|team| self.graphs.mode_scripts(self.mode)?.teams.get(&team)?.body)
            .filter(|&graph| !roots.iter().any(|root| root.graph == graph))
            .and_then(|graph| self.graphs.graph(graph))
            .and_then(mode_body_listener)
        {
            roots.push(listener);
        }
        let mut component = Component::start_with_public_schema_policy(
            Arc::clone(&self.graphs),
            spawn.entity,
            self.variables.clone(),
            roots,
            spawn.frame,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject),
            (MAX_INIT_WORK, self.strict),
        )
        .map_err(OwnerBodyStartupError::VmInitialize)?;
        component
            .advance_frame(
                spawn.frame,
                &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject),
            )
            .map_err(OwnerBodyStartupError::FirstFrame)?;
        if let Some(mut sub) = ecs.get_mut::<ScriptSubjectComponent>(subject) {
            sub.in_transfer_startup = false;
        }
        if let Some(mut v) = ecs.get_mut::<ScriptVitalsComponent>(subject) {
            v.vitals.clear_changed();
        }
        let modifiers = component
            .movement_modifiers(&mut crate::room_script_world::RoomScriptWorld::new(
                &mut ecs, subject,
            ))
            .map_err(OwnerBodyStartupError::MovementModifiers)?;
        if let Some(mut tags) = ecs.get_mut::<ScriptTagsAndModsComponent>(subject) {
            tags.knockback_scale = modifiers
                .as_ref()
                .map(crate::mover_modifiers::knockback_scale_for);
        }
        let leases = ProjectileLeases::from_authored(
            &self.graphs,
            component.snapshot().expect("body startup has a snapshot"),
            spawn.slot,
            spawn.frame,
            |instance, raw, config| {
                component.evaluate_state_config(
                    instance,
                    raw,
                    config,
                    &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject),
                )
            },
        )
        .map_err(OwnerBodyStartupError::ProjectileLeases)?;
        let mut runtime = PlayerBodyRuntime {
            component,
            room_membership: None,
            ecs,
            subject,
            codecs: Arc::clone(&self.codecs),
            modifiers,
            leases,
            frame: spawn.frame,
            wheel_delivery_frame: spawn.frame,
            charge_binding: self.charge_route.bind(self.mode, self.hero),
            continuous_corrections: true,
            movement_blockers: Arc::clone(&self.movement_blockers),
            drive_jump_cancelled: None,
            ult_charge_scale: 1.0,
            ult_charge_inhibited: false,
            diagnostics: Vec::new(),
            foreign_var_cache: std::collections::BTreeMap::new(),
        };
        runtime
            .sync_charge_admission(true)
            .map_err(OwnerBodyStartupError::ChargeAdmission)?;
        // Spawn verdict on the mounted VM: a blocker already active at mount
        // (initially-driven root) must not stream voluntary corrections.
        runtime.refresh_movement_eligibility();
        Ok(runtime)
    }
}

impl PlayerBodyRuntime {
    fn advance_room_membership(
        &mut self,
        publications: &[crate::script_init::RoomPublication],
        frame: u32,
        healing_allowed: bool,
    ) -> Result<(), InitFault> {
        if self.subject_comp().dead {
            self.room_membership = None;
            return Ok(());
        }
        if self.room_membership.is_none() {
            let Some(team) = self.subject_comp().team else {
                return Ok(());
            };
            let entity = self.subject_comp().entity;
            let mode = self.env().mode;
            let graphs = self.env().graphs.clone();
            self.room_membership = crate::room_membership::BodyMembership::start(
                &graphs,
                mode,
                team,
                entity,
                frame,
                &mut crate::room_script_world::RoomScriptWorld::new(&mut self.ecs, self.subject),
            )?;
        }
        if let Some(membership) = self.room_membership.as_mut() {
            membership.advance(
                publications,
                frame,
                &mut crate::room_script_world::RoomScriptWorld::new(&mut self.ecs, self.subject)
                    .with_healing_allowed(healing_allowed),
            )?;
        }
        Ok(())
    }
}

pub(super) fn unsupported(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, error.to_string())
}

#[cfg(any(test, feature = "test-support"))]
pub fn fixture_body_factory() -> (PlayerBodyFactory, OwnerBodySpawn) {
    fixture_body_factory_with_nodes(Vec::new())
}

#[cfg(any(test, feature = "test-support"))]
pub fn fixture_body_factory_with_nodes(
    nodes: Vec<serde_json::Value>,
) -> (PlayerBodyFactory, OwnerBodySpawn) {
    use crate::game_content::PRACTICE_RANGE_MODE;
    use serde_json::json;

    let body = 0x0400_0000_0000_0001;
    let hero = Hero {
        guid: SOLDIER,
        name: "Fixture".into(),
        en_name: None,
        role: "Damage".into(),
        body,
    };
    let graph = |index, nodes: Vec<serde_json::Value>| {
        json!({
            "index":index,"items":nodes.len(),"nodes":nodes,"states":[],"entries":[],"remote":[],
            "sync_vars":[],"containers":{},"unknown_nodes":[],"fields":{},
            "header":{"m_nodesBitCount":4,"m_statesBitCount":4,
                "m_remoteSyncNodesBitCount":4,"m_syncVarsBitCount":4}
        })
    };
    let mut graphs = vec![graph(42, Vec::new())];
    let body_graph = if nodes.is_empty() {
        42
    } else {
        // Keep the fixture listener on one body root. The manager and weapon
        // still use the empty graph and each subscribe only to their own data.
        graphs.push(graph(43, nodes));
        43
    };
    let bundle = json!({"version":1,"missing":[],"graphs":graphs,"bodies":{
        format!("0x{body:016X}"): {"hero": format!("0x{SOLDIER:016X}"), "name":"Fixture",
            "graphs":[{"graph":body_graph,"m_75408640":0}],"manager":42,"weapons":[null,42]}
    }});
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    let codecs = Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap());
    let spawn = OwnerBodySpawn {
        controller: 0xa000_0100,
        entity: 0xa000_0101,
        body_filter: crate::match_scene::team_bit(0).unwrap(),
        slot: 0,
        frame: 100,
        pose: Movement {
            position: [1.0, 2.0, 3.0],
            ..Movement::default()
        },
        eye_position: None,
        skin: 0,
        quanta: RETAIL_QUANTA,
    };
    let factory = PlayerBodyFactory::prepare(
        graphs,
        codecs,
        PRACTICE_RANGE_MODE,
        &hero,
        Some(HealthPools {
            health: 200.0,
            armour: 0.0,
            shields: 0.0,
        }),
        false,
        (spawn, OwnerBodySetup::default()),
    )
    .unwrap();
    (factory, spawn)
}

#[cfg(any(test, feature = "test-support"))]
pub fn fixture_hitscan_factory(damage: f64) -> PlayerBodyFactory {
    use serde_json::json;

    fixture_volley_factory(
        20,
        false,
        json!({
            "m_A17BE89B":2,"m_numShotsPerSecond":9,"m_FEC435C6":180,
            "m_6396149F":{"m_modifyHealth":{"m_amount":damage},"m_A872C70E":2}
        }),
    )
}

#[cfg(any(test, feature = "test-support"))]
pub const FIXTURE_PROJECTILE_DEFINITION: u64 = 0x0400_0000_0000_072c;

#[cfg(any(test, feature = "test-support"))]
pub fn fixture_projectile_factory(damage: f64) -> PlayerBodyFactory {
    fixture_volley_factory(29, true, fixture_projectile_fields(damage))
}

#[cfg(any(test, feature = "test-support"))]
fn fixture_projectile_fields(damage: f64) -> serde_json::Value {
    serde_json::json!({
        "m_A17BE89B":1,"m_numShotsPerSecond":1,"m_FEC435C6":100,
        "m_45271E8C":true,"m_numProjectilesPerShot":1,
        "m_projectileSpeed":50,"m_projectileLifetime":2,
        "m_projectileEntity":{"$":"STUStatescriptWeaponProjectileEntity","m_A9A62FD0":1,
            "m_entityDef":{"$":"STU_8556841E","m_EE729DCB":0,"m_resourceKey":null,
                "m_entityDef":format!("0x{FIXTURE_PROJECTILE_DEFINITION:016X}")}},
        "m_6396149F":{"m_modifyHealth":{"m_amount":damage}},
        "m_D2D11CE9":{"m_modifyHealth":{"m_amount":80.0},"m_0D30E40C":[
            {"m_radius":1,"m_B399CACB":1},
            {"m_radius":3,"m_B399CACB":0.5}]}
    })
}

#[cfg(any(test, feature = "test-support"))]
fn fixture_volley_factory(
    button: u8,
    networked: bool,
    mut volley: serde_json::Value,
) -> PlayerBodyFactory {
    use serde_json::json;

    volley["m_2BBEEAB8"] = json!(true);
    let remote = if networked { json!([2]) } else { json!([]) };
    let graph = json!({
        "index":42,"items":3,"states":[1,2],"entries":[0],"remote":remote,
        "sync_vars":[],"containers":{},"unknown_nodes":[],"fields":{"m_680A2CB2":[0]},
        "header":{"m_nodesBitCount":4,"m_statesBitCount":4,
            "m_remoteSyncNodesBitCount":4,"m_syncVarsBitCount":4},
        "nodes":[
            {"pos":0,"class":"STUStatescriptEntry","uid":0,"rid":0,"remote":-1,
                "state":null,"client_only":false,"server_only":false,"fields":{
                "m_outPlug":{"$":"Plug","links":[[1,"m_beginPlug"]],"m_FF3DAF1E":[]}}},
            {"pos":1,"class":"STUStatescriptStateLogicalButton","uid":1,"rid":1,"remote":-1,
                "state":0,"client_only":false,"server_only":true,"fields":{
                "m_2BBEEAB8":true,"m_logicalButton":button,
                "m_onGoingDownPlug":{"$":"Plug","links":[[2,"m_beginPlug"]],"m_FF3DAF1E":[]}}},
            {"pos":2,"class":"STUStatescriptStateWeaponVolley","uid":2,"rid":2,
                "remote":if networked { 0 } else { -1 },
                "state":1,"client_only":false,"server_only":!networked,"fields":volley}
        ]
    });
    let controller = format!("0x{:016X}", crate::match_scene::PLAYER_DEFINITION);
    let bundle = json!({"version":1,"missing":[],"graphs":[graph],"bodies":{},"entities":{
        controller: {"name":"Player Controller","graphs":[],"weapons":[],"component92_present":false}
    }});
    let mut factory = fixture_body_factory().0;
    factory.graphs =
        Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    if networked {
        factory.codecs =
            Arc::new(CodecTable::from_json(crate::script_snapshot_wire::FIXTURE_CODECS).unwrap());
    }
    factory.roots = vec![Root::new(1, 42)];
    factory
}
