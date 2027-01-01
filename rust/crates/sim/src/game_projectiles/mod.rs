//! Predicted projectile leases and owner delivery for build 104319.
//!
//! Ported from ow174/game/projectiles.py. A report comes from the exact
//! datagram that carried an owner frame. Cumulative script acknowledgements
//! alone do not confirm a projectile.

pub(crate) use crate::script_expr::authored_number;

use std::{collections::HashSet, io};

use indexmap::IndexMap;
use serde_json::Value as Json;

use crate::{
    game_clock::MAX_LEASE_FRAME,
    projectile_wire,
    script_expr::EvalError,
    script_graph::{GraphStore, Node, asset_guid},
    script_init::{ShotEvent, Snapshot},
    script_wire::Value,
    world::{EntityUpdate, LeaseBlock, Operation},
};

const LEASE_FIRST: u32 = 0x0010_0000;
const LEASE_SPAN: u32 = 1 << 22;
const LEASE_WINDOWS: u32 = 2;
const DEFINITIONS_PER_BODY: usize = 4;
const PREDICTED_ID: u32 = 0xa000_0000;
const ID_LIMIT: u32 = 0x2000_0000;
const REPORT_WINDOW: u32 = 64;
const UNREPORTED_TICKS: u32 = 32;
const IMPACT_RELEASE_MARGIN: u32 = 2;
const RELEASE_MARGIN: u32 = 6;
pub const DELIVERY_GRACE: u32 = 64;
const MAX_PROJECTILES: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImpactSpawn {
    pub definition: u64,
    pub on_spawn_graph: Option<u64>,
}

impl ImpactSpawn {
    /// A shared definition normally keeps its controller during flight. A
    /// delayed target query with armed effects belongs to a separate body.
    pub(crate) fn arms_on_impact(self, graphs: &GraphStore, flight_definition: u64) -> bool {
        self.definition == flight_definition
            && graphs
                .persistent_projectile(self.definition)
                .and_then(|body| {
                    crate::script_snapshot_wire::ArmingEffects::from_definition(graphs, body)
                })
                .is_some()
    }

    pub fn scripted_handoff(
        self,
        graphs: &GraphStore,
    ) -> Option<crate::game_combat::impact_mine::ActorSpawn> {
        let script = crate::script_graph::graph_asset_index(self.on_spawn_graph?)?;
        let contract = crate::game_combat::impact_mine::MineContract::from_actor(
            graphs,
            self.definition,
            script,
        )
        .ok()?;
        Some(crate::game_combat::impact_mine::ActorSpawn {
            definition: self.definition,
            script,
            contract,
        })
    }

    /// Read the entity resource and optional script on the landed actor.
    pub fn from_volley(
        node: &Node,
        mut evaluate: impl FnMut(&Json) -> Result<Value, EvalError>,
    ) -> Result<Option<Self>, EvalError> {
        let Some(config) = node
            .field(crate::schema::fields::VOLLEY_IMPACT_SPAWN)
            .filter(|value| !value.is_null())
        else {
            return Ok(None);
        };
        if config["$"] != crate::schema::classes::VOLLEY_IMPACT_SPAWN {
            return Err(EvalError::UnsupportedConfig(
                "projectile impact spawn class".into(),
            ));
        }
        let resource = |value, kind, name| match value {
            Value::Asset(asset) if asset >> 48 == kind && asset & 0x0000_ffff_ffff_ffff != 0 => {
                Ok(asset)
            }
            _ => Err(EvalError::MalformedConfig(name)),
        };
        let definition = resource(
            evaluate(&config["m_entityDefinition"])?,
            0x0400,
            "projectile impact entity",
        )?;
        let on_spawn_graph = config
            .get(crate::schema::fields::IMPACT_SPAWN_GRAPH)
            .filter(|value| !value.is_null() && !names_no_script(value))
            .map(|graph| resource(evaluate(graph)?, 0x0580, "projectile impact script"))
            .transpose()?;
        Ok(Some(Self {
            definition,
            on_spawn_graph,
        }))
    }
}

/// A literal script reference with nothing in it: the landed actor brings its
/// own graphs (Torbjörn's turret).
fn names_no_script(config: &Json) -> bool {
    config["$"] == crate::schema::classes::IMPACT_SPAWN_DESCRIPTOR
        && config["m_graph"].is_null()
        && config["m_resourceKey"].is_null()
}

#[derive(Clone, Debug, Default)]
pub struct ProjectileLeases {
    blocks: Vec<LeaseBlock>,
}

impl ProjectileLeases {
    pub fn new(
        slot: u8,
        frame: u32,
        definitions: impl IntoIterator<Item = u64>,
    ) -> io::Result<Self> {
        if frame > MAX_LEASE_FRAME {
            return Err(invalid("projectile leases cannot cross the command epoch"));
        }
        let mut blocks = Vec::new();
        let start = frame - frame % LEASE_SPAN;
        for definition in definitions {
            if blocks.len() == DEFINITIONS_PER_BODY * LEASE_WINDOWS as usize {
                break;
            }
            if definition == 0
                || blocks
                    .iter()
                    .any(|block: &LeaseBlock| block.definition == definition)
            {
                continue;
            }
            let index = blocks.len() / LEASE_WINDOWS as usize;
            let body = u32::from(slot) * DEFINITIONS_PER_BODY as u32 + index as u32;
            let first_id = LEASE_FIRST + body * LEASE_SPAN;
            if first_id > ID_LIMIT - LEASE_SPAN {
                return Err(invalid("projectile leases exceed the body slot range"));
            }
            for window in 0..LEASE_WINDOWS {
                let start = start + window * LEASE_SPAN;
                blocks.push(LeaseBlock {
                    definition,
                    start,
                    stop: start + LEASE_SPAN,
                    first_id,
                    per_frame: 1,
                });
            }
        }
        Ok(Self { blocks })
    }

    /// Inspect authored volley candidates in instance, state and field order.
    /// A conditional projectile field can name several predicted definitions.
    pub fn from_authored(
        graphs: &GraphStore,
        snapshot: &Snapshot,
        slot: u8,
        frame: u32,
        mut evaluate: impl FnMut(u16, u16, &Json) -> Result<Value, EvalError>,
    ) -> io::Result<Self> {
        let mut definitions = Vec::new();
        let mut visited_graphs = HashSet::new();
        let mut subgraph_queue = Vec::new();
        for (&instance, state) in &snapshot.instances {
            visited_graphs.insert(state.graph);
            let graph = graphs
                .graph(state.graph)
                .ok_or_else(|| invalid("missing volley graph"))?;
            for raw in 0..graph.states.len() {
                let Some(node) = graph.state(raw) else {
                    continue;
                };
                if node.class != "STUStatescriptStateWeaponVolley" || !local_prediction(node) {
                    continue;
                }
                let raw = u16::try_from(raw).map_err(io::Error::other)?;
                if predicted_sync(node, |config| evaluate(instance, raw, config))
                    .map_err(io::Error::other)?
                {
                    if let Some(field) = node.field("m_projectileEntity") {
                        projectile_definitions(field, &mut definitions);
                    }
                }
            }
            collect_subgraph_indices(graph, &mut visited_graphs, &mut subgraph_queue);
        }
        // Also collect locally-predicted projectile definitions from lazily mounted
        // hero subgraphs (e.g. Echo Sticky Bombs, Ashe Dynamite/B.O.B., Roadhog RMB)
        // so their leases exist when the ability activates mid-life.
        while let Some(gid) = subgraph_queue.pop() {
            let Some(graph) = graphs.graph(gid) else {
                continue;
            };
            for raw in 0..graph.states.len() {
                let Some(node) = graph.state(raw) else {
                    continue;
                };
                if node.class == "STUStatescriptStateWeaponVolley" && local_prediction(node) {
                    if let Some(field) = node.field("m_projectileEntity") {
                        projectile_definitions(field, &mut definitions);
                    }
                }
            }
            collect_subgraph_indices(graph, &mut visited_graphs, &mut subgraph_queue);
        }
        Self::new(slot, frame, definitions)
    }

    pub fn blocks(&self) -> &[LeaseBlock] {
        &self.blocks
    }

    pub fn entity(&self, definition: u64, frame: u32, index: u8) -> Option<u32> {
        let block = self.blocks.iter().find(|block| {
            block.definition == definition
                && (block.start..block.stop).contains(&frame)
                && index < block.per_frame
        })?;
        Some(
            PREDICTED_ID
                | (block.first_id
                    + (frame - block.start) * u32::from(block.per_frame)
                    + u32::from(index)),
        )
    }
}

pub fn local_prediction(node: &Node) -> bool {
    node.field(crate::schema::fields::IMPACT_SPAWN_OPTIONS)
        .is_some_and(|value| {
            value
                .as_bool()
                .unwrap_or_else(|| value.as_i64().is_some_and(|value| value != 0))
        })
}

pub fn predicted_sync(
    node: &Node,
    mut evaluate: impl FnMut(&Json) -> Result<Value, EvalError>,
) -> Result<bool, EvalError> {
    let mut field = |name, default| authored_number(node.field(name), default, &mut evaluate);
    let explicit = field(crate::schema::fields::VOLLEY_EXPLICIT_BURST_FLAG, 0.0)? as i64;
    if explicit != 0 {
        return Ok(explicit == 1);
    }
    if field(crate::schema::fields::VOLLEY_BURST_COUNT, 1.0)? >= 2.0
        && field("m_numShotsPerSecond", 0.0)? >= 5.5
    {
        return Ok(false);
    }
    Ok(field("m_projectileLifetime", 0.0)? >= 1.19e-5
        && field("m_numProjectilesPerShot", 1.0)? <= 7.0)
}

fn collect_subgraph_indices(
    graph: &crate::script_graph::Graph,
    visited: &mut HashSet<u32>,
    queue: &mut Vec<u32>,
) {
    fn scan(value: &Json, visited: &mut HashSet<u32>, queue: &mut Vec<u32>) {
        match value {
            Json::String(_) => {
                if let Some(gid) =
                    asset_guid(value).and_then(crate::script_graph::graph_asset_index)
                {
                    if visited.insert(gid) {
                        queue.push(gid);
                    }
                }
            }
            Json::Object(map) => {
                for v in map.values() {
                    scan(v, visited, queue);
                }
            }
            Json::Array(items) => {
                for v in items {
                    scan(v, visited, queue);
                }
            }
            _ => {}
        }
    }
    for node in &graph.nodes {
        scan(&node.fields, visited, queue);
    }
}

fn projectile_definitions(value: &Json, out: &mut Vec<u64>) {
    match value {
        Json::Object(fields) => {
            if fields.get("$").and_then(Json::as_str)
                == Some(crate::schema::classes::VOLLEY_ENTITY_DEF_WRAPPER)
            {
                if let Some(definition) = fields.get("m_entityDef").and_then(asset_guid) {
                    if !out.contains(&definition) {
                        out.push(definition);
                    }
                }
            }
            for value in fields.values() {
                projectile_definitions(value, out);
            }
        }
        Json::Array(values) => {
            for value in values {
                projectile_definitions(value, out);
            }
        }
        _ => {}
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectileToken {
    Predicted(u64),
    ServerOnly(u64),
    Continuation(u64),
}

impl ProjectileToken {
    pub const fn continuation(seq: u64) -> Self {
        Self::Continuation(seq)
    }

    /// Allocate a non-predicted server-authoritative token outside the predicted counter range.
    pub const fn server_only(seq: u64) -> Self {
        Self::ServerOnly(seq)
    }
}

#[derive(Clone, Copy, Debug)]
struct OwnerReport {
    frame: u32,
    introduces: bool,
    arrived: Option<bool>,
}

struct PendingProjectile {
    token: ProjectileToken,
    shot: ShotEvent,
    definition: u64,
    bound: u32,
    reports: IndexMap<u32, OwnerReport>,
    creates: IndexMap<u32, Confirmation>,
    created_at: Option<u32>,
    release_at: Option<(u32, bool)>,
    release_point: Option<[f32; 3]>,
    authoritative_explosion: bool,
    impact_count: u32,
    requires_report: bool,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Confirmation {
    Pending,
    Arrived,
    Released,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProjectileDelivery {
    Confirm {
        token: ProjectileToken,
        entity: u32,
        definition: u64,
    },
    Destroy {
        token: ProjectileToken,
        entity: u32,
        explosion_frame: Option<u32>,
        impact_point: Option<[f32; 3]>,
        authoritative_explosion: bool,
        impact_count: u32,
    },
}

impl ProjectileDelivery {
    pub fn update(self) -> Result<EntityUpdate, crate::bits::BitError> {
        match self {
            Self::Confirm {
                entity, definition, ..
            } => Ok(projectile_wire::confirmation_at(
                entity, definition, [0.0; 3],
            )),
            Self::Destroy {
                entity,
                explosion_frame,
                impact_point,
                authoritative_explosion,
                impact_count,
                ..
            } => Ok(EntityUpdate {
                entity,
                operation: Some(Operation::Destroy),
                // Predicted owner copies own their impact point; remote observers
                // use `release_at` in `observed_projectiles.rs`. Only send world
                // coordinates when the blast was server-authoritative (e.g.
                // post-bounce fuse expiry or rebounded explosion).
                ch2: explosion_frame
                    .map(|frame| {
                        let impacts = impact_count.max(1);
                        if authoritative_explosion {
                            if let Some(pos) = impact_point {
                                return projectile_wire::release_at(frame, pos, impacts);
                            }
                        }
                        projectile_wire::release_suppressed(frame, impacts)
                    })
                    .transpose()?,
                ..EntityUpdate::default()
            }),
        }
    }
}

/// One owner body generation's confirmation state. Keep it with the body
/// stream and retire it when that body is replaced or loses authority.
pub struct OwnerProjectiles {
    body: u32,
    leases: ProjectileLeases,
    pending: Vec<PendingProjectile>,
    occupied: HashSet<u32>,
    next: u64,
}

impl OwnerProjectiles {
    pub fn new(body: u32, leases: ProjectileLeases) -> Self {
        Self {
            body,
            leases,
            pending: Vec::new(),
            occupied: HashSet::new(),
            next: 0,
        }
    }

    pub fn admit(
        &mut self,
        shot: ShotEvent,
        definition: u64,
        flight_bound_ticks: u32,
    ) -> Option<ProjectileToken> {
        self.admit_with_report_policy(shot, definition, flight_bound_ticks, false)
    }

    pub fn admit_with_report_policy(
        &mut self,
        shot: ShotEvent,
        definition: u64,
        flight_bound_ticks: u32,
        requires_report: bool,
    ) -> Option<ProjectileToken> {
        if shot.entity != self.body || self.pending.len() == MAX_PROJECTILES {
            return None;
        }
        self.leases.entity(definition, shot.frame, 0)?;
        if self
            .pending
            .iter()
            .any(|active| active.definition == definition && active.shot.frame == shot.frame)
        {
            return None; // the advertised lease has one projectile ID per definition and frame
        }
        self.next = self.next.checked_add(1)?;
        let token = ProjectileToken::Predicted(self.next);
        self.pending.push(PendingProjectile {
            token,
            shot,
            definition,
            bound: flight_bound_ticks,
            reports: IndexMap::new(),
            creates: IndexMap::new(),
            created_at: None,
            release_at: None,
            release_point: None,
            authoritative_explosion: false,
            impact_count: 1,
            requires_report,
        });
        Some(token)
    }

    /// Call only for the first successful send of a logical owner report.
    pub fn owner_sent(
        &mut self,
        last: u32,
        frame: u32,
        identity: impl Fn(u16, u16) -> Option<(u16, u64)>,
        introduces: impl Fn(u16, u16) -> bool,
    ) {
        for pending in &mut self.pending {
            let shot = &pending.shot;
            if (shot.frame..=shot.frame.saturating_add(REPORT_WINDOW)).contains(&frame)
                && identity(shot.instance, shot.raw_state)
                    == Some((shot.activation, shot.activation_ms))
            {
                pending.reports.entry(last).or_insert(OwnerReport {
                    frame,
                    introduces: introduces(shot.instance, shot.raw_state),
                    arrived: None,
                });
            }
        }
    }

    pub fn owner_arrival(&mut self, last: u32, arrived: bool) {
        for pending in &mut self.pending {
            if let Some(report) = pending.reports.get_mut(&last) {
                if report.arrived.is_none() {
                    report.arrived = Some(arrived);
                }
            }
        }
    }

    pub fn create_arrived(&mut self, token: ProjectileToken, entity: u32) {
        if let Some(pending) = self
            .pending
            .iter_mut()
            .find(|pending| pending.token == token)
        {
            if let Some(state @ Confirmation::Pending) = pending.creates.get_mut(&entity) {
                *state = Confirmation::Arrived;
            }
        }
    }

    pub fn confirmed_entities(&self, token: ProjectileToken) -> impl Iterator<Item = u32> + '_ {
        self.pending
            .iter()
            .find(|pending| pending.token == token)
            .into_iter()
            .flat_map(|pending| pending.creates.iter())
            .filter_map(|(&entity, &state)| (state == Confirmation::Arrived).then_some(entity))
    }

    pub fn contains(&self, token: ProjectileToken) -> bool {
        self.pending.iter().any(|pending| pending.token == token)
    }

    pub fn original_entity(&self, token: ProjectileToken) -> Option<u32> {
        let pending = self.pending.iter().find(|pending| pending.token == token)?;
        self.leases
            .entity(pending.definition, pending.shot.frame, 0)
    }

    pub(crate) fn confirmed_entity(&self, entity: u32) -> bool {
        self.pending
            .iter()
            .any(|pending| pending.creates.get(&entity) == Some(&Confirmation::Arrived))
    }

    pub fn confirmation_current(&self, token: ProjectileToken, entity: u32) -> bool {
        self.pending.iter().any(|pending| {
            pending.token == token
                && pending
                    .creates
                    .get(&entity)
                    .is_some_and(|&state| state != Confirmation::Released)
        })
    }

    /// keep confirmed aliases alive while a room script owns the grenade's end
    pub(crate) fn retain_scripted_flight(&mut self, token: ProjectileToken, tick: u32) {
        if let Some(pending) = self
            .pending
            .iter_mut()
            .find(|pending| pending.token == token && pending.release_at.is_none())
        {
            if let Some(created) = pending.created_at {
                pending.bound = pending
                    .bound
                    .max(tick.saturating_sub(created).saturating_add(DELIVERY_GRACE));
            }
        }
    }

    pub fn flight_ended(
        &mut self,
        token: ProjectileToken,
        travelled_ticks: u32,
        tick: u32,
        impact: bool,
    ) {
        self.flight_ended_at(token, travelled_ticks, tick, impact, None);
    }

    /// keep the authoritative terminal pose with the reliable impact record
    pub(crate) fn flight_ended_at(
        &mut self,
        token: ProjectileToken,
        travelled_ticks: u32,
        tick: u32,
        impact: bool,
        point: Option<[f32; 3]>,
    ) {
        self.flight_ended_at_with_explosion(token, travelled_ticks, tick, impact, point, false);
    }

    pub(crate) fn flight_ended_at_with_explosion(
        &mut self,
        token: ProjectileToken,
        travelled_ticks: u32,
        tick: u32,
        impact: bool,
        point: Option<[f32; 3]>,
        authoritative_explosion: bool,
    ) {
        self.flight_ended_at_with_explosion_and_impacts(
            token,
            travelled_ticks,
            tick,
            impact,
            point,
            authoritative_explosion,
            1,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn flight_ended_at_with_explosion_and_impacts(
        &mut self,
        token: ProjectileToken,
        travelled_ticks: u32,
        tick: u32,
        impact: bool,
        point: Option<[f32; 3]>,
        authoritative_explosion: bool,
        impact_count: u32,
    ) {
        let Some(pending) = self
            .pending
            .iter_mut()
            .find(|pending| pending.token == token)
        else {
            return;
        };
        if pending.release_at.is_none() {
            pending.release_point =
                point.filter(|point| impact && point.iter().all(|axis| axis.is_finite()));
            pending.authoritative_explosion =
                authoritative_explosion && pending.release_point.is_some();
            pending.impact_count = impact_count.max(1);
            pending.release_at = Some((
                pending
                    .shot
                    .frame
                    .saturating_add(travelled_ticks)
                    .saturating_add(IMPACT_RELEASE_MARGIN)
                    .max(tick),
                impact,
            ));
        }
    }

    pub fn advance(&mut self, tick: u32) -> Vec<ProjectileDelivery> {
        let mut out = Vec::new();
        self.pending.retain_mut(|pending| {
            pending
                .reports
                .retain(|_, report| report.arrived != Some(false));
            let release = pending.release_at.or_else(|| {
                pending.created_at.map(|created| {
                    (
                        created
                            .saturating_add(pending.bound)
                            .saturating_add(RELEASE_MARGIN),
                        true,
                    )
                })
            });
            let impact_frame = release.filter(|&(_, impact)| impact).map(|_| {
                projectile_wire::release_frame(
                    tick,
                    projectile_wire::BUILD_104319_RELEASE_FRAME_WINDOW,
                )
            });
            if release.is_some_and(|(due, _)| tick >= due.saturating_add(DELIVERY_GRACE)) {
                retire(pending, &mut self.occupied, impact_frame, &mut out);
                return false;
            }
            let reports = pending
                .reports
                .values()
                .filter(|report| report.arrived == Some(true));
            let has_report = reports.clone().next().is_some();
            let fallback = !pending.requires_report
                && pending.reports.is_empty()
                && pending.creates.is_empty()
                && tick >= pending.shot.frame.saturating_add(UNREPORTED_TICKS);
            if has_report || fallback {
                let frames = std::iter::once(pending.shot.frame).chain(
                    reports
                        .filter(|report| !pending.requires_report && report.introduces)
                        .map(|report| report.frame),
                );
                for frame in frames {
                    let Some(entity) = self.leases.entity(pending.definition, frame, 0) else {
                        continue;
                    };
                    if self.occupied.insert(entity) {
                        pending.creates.insert(entity, Confirmation::Pending);
                        pending.created_at.get_or_insert(tick);
                        out.push(ProjectileDelivery::Confirm {
                            token: pending.token,
                            entity,
                            definition: pending.definition,
                        });
                    }
                }
            }
            if release.is_some_and(|(due, _)| tick >= due) {
                // Each alias has its own create receipt. A missing alias
                // must not hold a confirmed prediction past the impact.
                for (&entity, state) in &mut pending.creates {
                    if *state == Confirmation::Arrived {
                        out.push(ProjectileDelivery::Destroy {
                            token: pending.token,
                            entity,
                            explosion_frame: impact_frame,
                            impact_point: impact_frame.and(pending.release_point),
                            authoritative_explosion: pending.authoritative_explosion,
                            impact_count: pending.impact_count,
                        });
                        *state = Confirmation::Released;
                    }
                }
                if !pending.creates.is_empty()
                    && pending
                        .creates
                        .values()
                        .all(|&state| state == Confirmation::Released)
                    // An earlier receipt may have exposed only the original ID.
                    // A later introduction can still name another prediction.
                    && !pending.reports.values().any(|report| {
                        !pending.requires_report &&
                        report.introduces
                            && report.arrived.is_none()
                            && self
                                .leases
                                .entity(pending.definition, report.frame, 0)
                                .is_some_and(|entity| !pending.creates.contains_key(&entity))
                    })
                {
                    retire(pending, &mut self.occupied, None, &mut out);
                    return false;
                }
            }
            true
        });
        out
    }

    pub fn retire(&mut self) -> Vec<ProjectileDelivery> {
        let mut out = Vec::new();
        for pending in &self.pending {
            retire(pending, &mut self.occupied, None, &mut out);
        }
        self.pending.clear();
        out
    }

    pub fn cancel(&mut self, token: ProjectileToken, out: &mut Vec<ProjectileDelivery>) {
        if let Some(index) = self
            .pending
            .iter()
            .position(|pending| pending.token == token)
        {
            let pending = self.pending.remove(index);
            retire(&pending, &mut self.occupied, None, out);
        }
    }
}

fn retire(
    pending: &PendingProjectile,
    occupied: &mut HashSet<u32>,
    impact_frame: Option<u32>,
    out: &mut Vec<ProjectileDelivery>,
) {
    for (&entity, &state) in &pending.creates {
        occupied.remove(&entity);
        if state != Confirmation::Released {
            let arrived = state == Confirmation::Arrived;
            out.push(ProjectileDelivery::Destroy {
                token: pending.token,
                entity,
                explosion_frame: impact_frame.filter(|_| arrived),
                impact_point: impact_frame.filter(|_| arrived).and(pending.release_point),
                authoritative_explosion: pending.authoritative_explosion && arrived,
                impact_count: pending.impact_count,
            });
        }
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests;
