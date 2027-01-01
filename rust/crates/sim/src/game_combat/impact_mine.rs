//! Authored contract of a projectile-to-actor impact handoff (venom-mine mechanics).
//!
//! Every number is read from the prepared kit at run time; nothing is keyed to
//! a hero, graph or skill identity. Discovery mirrors the accepted Python
//! reference, which reads literal authored values from the actor graph instead
//! of replaying its state machine:
//!
//! - arming delay: the first `STUStatescriptStateWait` in raw-state order (the
//!   deploy chain opens with it), `m_timeout` as a plain positive literal;
//! - mine health: the `STUStatescriptStateHealthPool` node's `m_amount`;
//! - trigger radius: the `STUStatescriptStateTrackTargets` node whose result
//!   variable (`m_1B89EA79`) is gated by an emptiness check (a `STU_3387AB5D`
//!   or BooleanSwitch condition whose expression fetches exactly that
//!   variable), `m_radius`;
//! - detonation radius and damage script: the `STUStatescriptStateTrackTargets`
//!   node whose result variable (`m_8A2905A0`) feeds a
//!   `STUStatescriptActionPlayScript` `m_targets` operand, `m_radius`; the
//!   damage itself lives in the graph that PlayScript plays (one hop), whose
//!   instigator parameter (`m_params[].m_value`, a dynamic fetch of the
//!   creator) must be wired;
//! - damage total/tags/loadout: the `STUStatescriptStateModifyHealth` node of
//!   that damage graph's `m_modifyHealth` (`m_amount` evaluated with the
//!   accepted literal stack: the SetVar duration value and an amplification
//!   of `1`);
//! - damage window: the numeric value written into the duration variable by a
//!   `STUStatescriptActionSetVar` in the damage graph.
//!
//! Any other unbound expression operand fails the contract loudly at the
//! throw. The thrown-model gravity remains an UNKNOWN: the kit carries no
//! entity-component gravity for the thrown definition, so the volley's own
//! authored motion gravity applies (the accepted Python lane used the -30
//! value read from a `.003` XML absent on this machine; the kit's motion
//! channel is +9.8 and is what this pipeline feeds).

use std::collections::BTreeMap;

use serde_json::Value as Json;

use crate::{
    game_hitscan::DamageTags,
    script_expr::{Context, Scope, Value, Variable, dynamic, evaluate},
    script_graph::{Graph, GraphStore, Node},
};

/// One impact handoff's complete authored contract, parsed from the actor
/// graph named by the volley's impact-spawn resource.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MineContract {
    /// Deployed-mine definition GUID from the volley impact spawn.
    pub deploy_definition: u64,
    /// Actor graph index begun when the deployed entity spawns.
    pub deploy_script: u32,
    /// Mine health points (`HealthPool`).
    pub health: f64,
    /// Arming delay in seconds before the trigger scan begins.
    pub arm: f64,
    /// Radius of the post-arm trigger scan.
    pub trigger_radius: f64,
    /// Radius of the detonation scan that applies the damage effect.
    pub poison_radius: f64,
    /// Damage total over the full window (`ModifyHealth m_amount`).
    pub total: f64,
    /// Damage window in seconds.
    pub duration: f64,
    /// Damage tags carried by every pulse.
    pub tags: DamageTags,
    /// Damage loadout naming the effect source.
    pub loadout: Option<u64>,
    /// The authored presenter end states, in lifecycle order: the variable
    /// the graph sets when the actor triggers, and the variable the
    /// presenter reads when the actor was destroyed without triggering.
    /// Derived from the actor graph's own presenter bindings, never from
    /// names: every variable a presenter expression reads dynamically that
    /// the synced-bindings relay exports.
    pub end_states: [crate::game_combat::mine_room::MineEndState; 2],
    /// The actor's authored solid-prop admission (receiver default response).
    pub solid_wall: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MineContractError {
    MissingNode(&'static str),
    Ambiguous(&'static str),
    Malformed(&'static str),
    Unresolved(&'static str),
}

impl std::fmt::Display for MineContractError {
    fn fmt(&self, form: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingNode(what) => write!(form, "actor graph has no {what} node"),
            Self::Ambiguous(what) => write!(form, "actor graph does not resolve {what} uniquely"),
            Self::Malformed(field) => write!(form, "{field} is not a readable value"),
            Self::Unresolved(what) => write!(form, "{what} cannot be resolved from literals"),
        }
    }
}

impl std::error::Error for MineContractError {}

/// Pair an ordinary startup sender with one ordinary receiver in a mounted graph.
/// This identifies a topic only; it does not bind any dynamic target variable.
pub(super) fn startup_message_pair(actor: &Graph, receiver: &Graph) -> Option<u64> {
    let mut matches = Vec::new();
    let mut ambiguous = false;
    for entry in actor
        .nodes
        .iter()
        .filter(|node| node.class == "STUStatescriptEntry" && !node.client_only && node.rid == 0)
    {
        for (target, plug) in entry.links("m_outPlug") {
            let Some(action) = target.and_then(|pos| actor.node(pos)) else {
                continue;
            };
            if plug != "m_inPlug"
                || action.client_only
                || action.class != "STUStatescriptActionSendGameMessage"
                || !action.fields["m_params"].is_null()
            {
                continue;
            }
            let message = &action.fields["m_gameMessage"];
            if message["$"].as_str() != Some("STUConfigVarGameMessage")
                || !message["m_resourceKey"].is_null()
            {
                continue;
            }
            let Some(id) =
                crate::runtime::format::asset_guid(&message["m_gameMessage"]).filter(|id| *id != 0)
            else {
                continue;
            };
            let receivers = receiver
                .nodes
                .iter()
                .filter(|node| {
                    node.class == "STUStatescriptEntryGameMessage"
                        && !node.client_only
                        && node.fields["m_params"].is_null()
                        && node.fields["m_gameMessage"]["$"].as_str()
                            == Some("STUConfigVarGameMessage")
                        && node.fields["m_gameMessage"]["m_resourceKey"].is_null()
                        && crate::runtime::format::asset_guid(
                            &node.fields["m_gameMessage"]["m_gameMessage"],
                        ) == Some(id)
                })
                .count();
            if receivers > 1 {
                ambiguous = true;
            } else if receivers == 1 {
                matches.push(id);
            }
        }
    }
    (!ambiguous && matches.len() == 1).then(|| matches[0])
}

pub(super) fn unique_startup_message<'a>(
    actor: &Graph,
    receivers: impl Iterator<Item = &'a Graph>,
) -> Option<u64> {
    let mut selected = None;
    for receiver in receivers {
        let Some(topic) = startup_message_pair(actor, receiver) else {
            continue;
        };
        if selected.replace(topic).is_some() {
            return None;
        }
    }
    selected
}

/// Author stack values the shared evaluator would otherwise report unbound.
/// Mirrors the accepted reference context exactly: the instance-scope SetVar
/// duration literal and an entity-scope amplification of one.
struct ContractContext<'a> {
    literals: &'a BTreeMap<(u8, u32), f64>,
    amplification: Option<u32>,
}

impl Context for ContractContext<'_> {
    fn variable(&mut self, variable: Variable) -> Value {
        if let Some(value) = self.literals.get(&(variable.scope as u8, variable.id)) {
            return Value::Float(*value);
        }
        if variable.scope == Scope::Entity && Some(variable.id) == self.amplification {
            return Value::Float(1.0);
        }
        Value::Null
    }
}

fn number(config: &Json, literals: &BTreeMap<(u8, u32), f64>) -> Option<f64> {
    number_with_amplification(config, literals, None)
}

fn number_with_amplification(
    config: &Json,
    literals: &BTreeMap<(u8, u32), f64>,
    amplification: Option<u32>,
) -> Option<f64> {
    let mut context = ContractContext {
        literals,
        amplification,
    };
    match evaluate(config, &mut context).ok()? {
        Value::Float(number) => (number.is_finite() && number > 0.0).then_some(number),
        Value::Integer(number) => (number > 0).then_some(number as f64),
        _ => None,
    }
}

fn plain_number(config: &Json) -> Option<f64> {
    number(config, &BTreeMap::new())
}

fn node_number(
    node: &Node,
    field: &str,
    literals: &BTreeMap<(u8, u32), f64>,
    error: &'static str,
) -> Result<f64, MineContractError> {
    node.field(field)
        .filter(|config| !config.is_null())
        .and_then(|config| number(config, literals))
        .ok_or(MineContractError::Malformed(error))
}

impl MineContract {
    /// Parse the contract of an actor graph spawned by a volley impact. The
    /// deploy definition and script index come from the volley itself.
    pub fn from_actor(
        graphs: &GraphStore,
        deploy_definition: u64,
        script_index: u32,
    ) -> Result<Self, MineContractError> {
        let graph = graphs
            .graph(script_index)
            .ok_or(MineContractError::Malformed("actor graph"))?;
        let literals = setvar_literals(graph);
        let arm = first_wait_timeout(graph, &literals)?;
        let health = node_number(
            single_node(graph, "STUStatescriptStateHealthPool", "health pool")?,
            "m_amount",
            &literals,
            "health pool amount",
        )?;
        let trigger_radius = trigger_track(graph, &literals)?;
        let detonation = detonation_scan(graph)?;
        let damage = graphs
            .graph(detonation.damage_script)
            .ok_or(MineContractError::MissingNode("damage graph"))?;
        let literals = setvar_literals(damage);
        let modify = single_node(damage, "STUStatescriptStateModifyHealth", "modify health")?
            .field("m_modifyHealth")
            .filter(|config| config.is_object())
            .ok_or(MineContractError::MissingNode("modify health"))?;
        let (tags, loadout) = damage_identity(modify)?;
        let amplification = damage_amplification(&modify["m_amount"], &literals)?;
        let total = modify
            .get("m_amount")
            .filter(|config| !config.is_null())
            .and_then(|config| number_with_amplification(config, &literals, amplification))
            .ok_or(MineContractError::Malformed("damage amount"))?;
        let duration = duration_literal(modify, &literals)?;
        Ok(Self {
            deploy_definition,
            deploy_script: script_index,
            health,
            arm,
            trigger_radius,
            poison_radius: detonation.radius,
            total,
            duration,
            tags,
            loadout,
            end_states: presenter_end_states(graph)?,
            solid_wall: graphs
                .raycast_receiver(deploy_definition)
                .is_some_and(|receiver| receiver.default_flags & 7 != 0),
        })
    }
}

/// Numeric `SetVar` literals in this graph, keyed by destination variable.
fn setvar_literals(graph: &Graph) -> BTreeMap<(u8, u32), f64> {
    let mut literals = BTreeMap::new();
    for node in &graph.nodes {
        if node.class != "STUStatescriptActionSetVar" {
            continue;
        }
        let (Some(target), Some(value)) = (node.field("m_out_Var"), node.field("m_value")) else {
            continue;
        };
        if target["$"] != "STUConfigVarDynamic" || value["$"] != "STUConfigVarInt" {
            continue;
        }
        let (Some(id), Some(value)) = (
            target.get("m_identifier").and_then(Json::as_u64),
            value.get("m_value").and_then(Json::as_f64),
        ) else {
            continue;
        };
        if value.is_finite() {
            if let Ok(id) = u32::try_from(id) {
                let scope = target
                    .get(crate::schema::fields::MODIFIER_VALUE_EXPR)
                    .and_then(Json::as_u64)
                    .unwrap_or(0)
                    .min(1) as u8;
                literals.insert((scope, id), value);
            }
        }
    }
    literals
}

fn first_wait_timeout(
    graph: &Graph,
    literals: &BTreeMap<(u8, u32), f64>,
) -> Result<f64, MineContractError> {
    let mut waits: Vec<_> = graph
        .nodes
        .iter()
        .filter(|node| node.class == "STUStatescriptStateWait")
        .filter_map(|node| Some((node.state?, node.pos, node.field("m_timeout")?)))
        .collect();
    waits.sort_by(|(left, left_pos, _), (right, right_pos, _)| {
        left.cmp(right).then_with(|| left_pos.cmp(right_pos))
    });
    let (_state, _, timeout) = *waits
        .first()
        .ok_or(MineContractError::MissingNode("arming wait"))?;
    let timeout = number(timeout, literals).ok_or(MineContractError::Unresolved(
        if timeout["$"] == crate::schema::classes::DEPLOYABLE_HEALTH_DESC {
            "arming wait timeout is an expression outside the accepted literal stack"
        } else {
            "arming wait timeout is not a positive literal"
        },
    ))?;
    Ok(timeout)
}

fn single_node<'a>(
    graph: &'a Graph,
    class: &str,
    what: &'static str,
) -> Result<&'a Node, MineContractError> {
    let mut found = graph.nodes.iter().filter(|node| node.class == class);
    let node = found.next().ok_or(MineContractError::MissingNode(what))?;
    if found.next().is_some() {
        return Err(MineContractError::Ambiguous(what));
    }
    Ok(node)
}

/// Every dynamic-variable identifier referenced anywhere inside a config.
fn referenced_variables(value: &Json, out: &mut Vec<u32>) {
    match value {
        Json::Object(map) => {
            if map.get("$").and_then(Json::as_str) == Some("STUConfigVarDynamic") {
                if let Some(id) = map.get("m_identifier").and_then(Json::as_u64) {
                    out.push(u32::try_from(id).unwrap_or(u32::MAX));
                }
            }
            for row in map.values() {
                referenced_variables(row, out);
            }
        }
        Json::Array(rows) => {
            for row in rows {
                referenced_variables(row, out);
            }
        }
        _ => {}
    }
}

fn dynamic_target(config: Option<&Json>) -> Option<u32> {
    let config = config?;
    if config["$"] != "STUConfigVarDynamic" {
        return None;
    }
    u32::try_from(config.get("m_identifier")?.as_u64()?).ok()
}

fn scan_variable(config: Option<&Json>) -> Option<Variable> {
    dynamic(config?).ok().flatten()
}

/// Admit only the hostile actor scan implemented by the room. The trigger's
/// optional authored predicate excludes the current candidate in its ignore
/// list; other candidate predicates cannot be evaluated by the room scan.
fn scan_filter(node: &Node, trigger: bool) -> bool {
    let Some(filter) = node.field("m_filter").and_then(Json::as_object) else {
        return false;
    };
    let get = |name| filter.get(name).unwrap_or(&Json::Null);
    get("$") == "STUConfigVarFilter"
        && get(crate::schema::fields::ENTITY_FILTER_ALIVE_MASK) == 64
        && get(crate::schema::fields::ENTITY_FILTER_INCLUDE_SELF) == 1
        && get(crate::schema::fields::ENTITY_FILTER_TYPE_MASK) == 20
        && get(crate::schema::fields::ENTITY_FILTER_RELATION) == 2
        && filter.iter().all(|(key, value)| match key.as_str() {
            "$"
            | crate::schema::fields::ENTITY_FILTER_ALIVE_MASK
            | crate::schema::fields::ENTITY_FILTER_INCLUDE_SELF
            | crate::schema::fields::ENTITY_FILTER_TYPE_MASK
            | crate::schema::fields::ENTITY_FILTER_RELATION => true,
            crate::schema::fields::ENTITY_FILTER_TAGS
            | crate::schema::fields::ENTITY_FILTER_CATEGORY
            | crate::schema::fields::CONFIG_VAR_MODIFIER => value.is_null() || value == 0,
            "m_condition" if trigger && !value.is_null() => {
                let expr = &value["m_expression"];
                value["$"] == crate::schema::classes::DEPLOYABLE_HEALTH_DESC
                    && value["m_configVars"].is_null()
                    && expr[crate::schema::fields::PREDICATE_CONDITION_EXPR].is_null()
                    && expr["m_fragments"].is_null()
                    && expr["m_opcodes"] == serde_json::json!([13, 0, 7, 1, 15, 30, 0])
                    && expr["m_dynamicVars"].as_array().is_some_and(|vars| {
                        vars.len() == 2
                            && vars.iter().all(|var| {
                                scan_variable(Some(var)).is_some_and(|v| v.scope == Scope::Instance)
                            })
                    })
            }
            _ => value.is_null(),
        })
}

fn track_radius(node: &Node) -> Result<f64, MineContractError> {
    node.field("m_radius")
        .and_then(plain_number)
        .ok_or(MineContractError::Malformed("track radius"))
}

/// The track node gated by an emptiness check on its `m_1B89EA79` result.
fn trigger_track(
    graph: &Graph,
    _literals: &BTreeMap<(u8, u32), f64>,
) -> Result<f64, MineContractError> {
    let mut matches = Vec::new();
    for node in &graph.nodes {
        if node.class != "STUStatescriptStateTrackTargets" {
            continue;
        }
        let Some(result) =
            scan_variable(node.field(crate::schema::fields::TRACK_TARGETS_TRIGGER_VAR))
        else {
            continue;
        };
        let gated = graph.nodes.iter().any(|check| {
            is_switch(check)
                && check
                    .field("m_condition")
                    .is_some_and(|condition| gates_non_empty(condition, result))
        });
        if gated {
            if result.scope != Scope::Instance || !scan_filter(node, true) {
                return Err(MineContractError::Malformed("trigger scan filter or scope"));
            }
            matches.push((node.pos, track_radius(node)?));
        }
    }
    match matches.as_slice() {
        [] => Err(MineContractError::MissingNode("trigger scan")),
        [(_, radius)] => Ok(*radius),
        _ => Err(MineContractError::Ambiguous("trigger scan")),
    }
}

fn is_switch(node: &Node) -> bool {
    matches!(
        node.class.as_str(),
        crate::schema::classes::CONDITION_PREDICATE_WRAPPER | "STUStatescriptStateBooleanSwitch"
    )
}

/// The condition is an emptiness gate when it references exactly the tracked
/// result variable: either a plain dynamic fetch (truthiness) or an expression
/// over that one variable (the reference graphs test `nonempty(result)`).
fn gates_non_empty(condition: &Json, result: Variable) -> bool {
    if condition["$"] == "STUConfigVarDynamic" {
        return scan_variable(Some(condition)) == Some(result);
    }
    if condition["$"] != crate::schema::classes::DEPLOYABLE_HEALTH_DESC {
        return false;
    }
    let expr = &condition["m_expression"];
    condition["m_configVars"].is_null()
        && expr["m_fragments"].is_null()
        && expr[crate::schema::fields::PREDICATE_CONDITION_EXPR]
            .as_array()
            .is_some_and(|values| values.len() == 1 && values[0].as_f64() == Some(0.0))
        && expr["m_opcodes"] == serde_json::json!([8, 0, 6, 0, 36, 0])
        && expr["m_dynamicVars"]
            .as_array()
            .is_some_and(|vars| vars.len() == 1 && scan_variable(vars.first()) == Some(result))
}

/// A discovered detonation scan: radius plus the graph it plays on contact.
struct Detonation {
    radius: f64,
    damage_script: u32,
}

/// The track node whose result variable is consumed by a PlayScript target
/// operand (the detonation scan), plus the damage graph that PlayScript
/// plays. The script resource must be a plain graph identifier with a
/// wired instigator parameter (a dynamic fetch of the creator).
fn detonation_scan(graph: &Graph) -> Result<Detonation, MineContractError> {
    let mut matches = Vec::new();
    for node in &graph.nodes {
        if node.class != "STUStatescriptStateTrackTargets" {
            continue;
        }
        let Some(result) =
            scan_variable(node.field(crate::schema::fields::TRACK_TARGETS_DETONATE_VAR))
        else {
            continue;
        };
        let mut scripts = Vec::new();
        for consumer in &graph.nodes {
            if consumer.class != "STUStatescriptActionPlayScript"
                || scan_variable(consumer.field("m_targets")) != Some(result)
            {
                continue;
            }
            if result.scope != Scope::Instance || !scan_filter(node, false) {
                return Err(MineContractError::Malformed(
                    "detonation scan filter or scope",
                ));
            }
            let script = consumer
                .field("m_script")
                .ok_or(MineContractError::Malformed(
                    "detonation play script resource",
                ))?;
            if script["$"] != crate::schema::classes::IMPACT_SPAWN_DESCRIPTOR
                || !script.get("m_resourceKey").is_none_or(|key| key.is_null())
            {
                return Err(MineContractError::Malformed(
                    "detonation play script resource",
                ));
            }
            let guid = script
                .get("m_graph")
                .and_then(crate::runtime::format::asset_guid)
                .filter(|guid| guid >> 48 == 0x0580 && guid & 0x0000_ffff_ffff_ffff != 0)
                .ok_or(MineContractError::Malformed(
                    "detonation play script identifier",
                ))?;
            let wired = consumer
                .field("m_params")
                .and_then(Json::as_array)
                .is_some_and(|params| {
                    params.iter().any(|param| {
                        param.get("m_value").is_some_and(|value| {
                            value["$"] == "STUConfigVarDynamic"
                                && value.get("m_resourceKey").is_none_or(|key| key.is_null())
                                && value
                                    .get("m_identifier")
                                    .is_some_and(|id| id.as_u64().is_some_and(|id| id != 0))
                        })
                    })
                });
            if !wired {
                return Err(MineContractError::Unresolved(
                    "detonation play script instigator parameter",
                ));
            }
            scripts.push(guid as u32);
        }
        scripts.dedup();
        match scripts.as_slice() {
            [] => {}
            [single] => matches.push((node.pos, track_radius(node)?, *single)),
            _ => return Err(MineContractError::Ambiguous("damage graph")),
        }
    }
    match matches.as_slice() {
        [] => Err(MineContractError::MissingNode("detonation scan")),
        [(_, radius, script)] => Ok(Detonation {
            radius: *radius,
            damage_script: *script,
        }),
        _ => Err(MineContractError::Ambiguous("detonation scan")),
    }
}

fn damage_identity(modify: &Json) -> Result<(DamageTags, Option<u64>), MineContractError> {
    let mut tags = DamageTags::EMPTY;
    if let Some(rows) = modify
        .get(crate::schema::fields::MODIFY_HEALTH_DAMAGE_TAGS)
        .and_then(Json::as_array)
    {
        for row in rows {
            let guid = row
                .get(crate::schema::fields::DAMAGE_TAG_ASSET)
                .filter(|value| {
                    value["$"] == "STUConfigVarIdentifier"
                        && value.get("m_resourceKey").is_some_and(Json::is_null)
                })
                .and_then(|value| value.get("m_identifier"))
                .and_then(crate::runtime::format::asset_guid);
            match guid {
                Some(guid) if guid >> 48 == 0x0D80 => {
                    if !tags.push(guid) {
                        return Err(MineContractError::Malformed("damage tag count"));
                    }
                }
                _ => return Err(MineContractError::Malformed("damage tag identifier")),
            }
        }
    }
    let loadout = match &modify["m_loadout"] {
        Json::Null => None,
        config => Some(
            config
                .get("m_loadout")
                .and_then(crate::runtime::format::asset_guid)
                .filter(|guid| guid >> 48 == 0x0B90)
                .ok_or(MineContractError::Malformed("damage loadout"))?,
        ),
    };
    Ok((tags, loadout))
}

// The accepted contract has at most one unbound entity-scope amount input.
// That input is the neutral amplification; never admit unrelated unbound inputs.
fn damage_amplification(
    amount: &Json,
    literals: &BTreeMap<(u8, u32), f64>,
) -> Result<Option<u32>, MineContractError> {
    fn visit(value: &Json, out: &mut std::collections::BTreeSet<u32>) {
        if value["$"] == "STUConfigVarDynamic"
            && value[crate::schema::fields::MODIFIER_VALUE_EXPR].as_u64() == Some(1)
        {
            if let Some(id) = dynamic_target(Some(value)) {
                out.insert(id);
            }
        }
        match value {
            Json::Object(map) => map.values().for_each(|value| visit(value, out)),
            Json::Array(values) => values.iter().for_each(|value| visit(value, out)),
            _ => {}
        }
    }
    let mut ids = std::collections::BTreeSet::new();
    visit(amount, &mut ids);
    let mut unbound = ids
        .into_iter()
        .filter(|id| !literals.contains_key(&(Scope::Entity as u8, *id)));
    let first = unbound.next();
    if unbound.next().is_some() {
        return Err(MineContractError::Ambiguous("damage amplification"));
    }
    Ok(first)
}

/// The damage window: the SetVar numeric literal written into the variable the
/// amount expression reads.
fn duration_literal(
    modify: &Json,
    literals: &BTreeMap<(u8, u32), f64>,
) -> Result<f64, MineContractError> {
    let mut referenced = Vec::new();
    referenced_variables(&modify["m_amount"], &mut referenced);
    referenced
        .into_iter()
        .find_map(|id| {
            literals
                .iter()
                .find(|(key, _)| key.1 == id)
                .map(|(_, value)| *value)
        })
        .ok_or(MineContractError::Unresolved(
            "damage window has no SetVar literal",
        ))
}

/// A handoff carried from the volley through the flight to the
/// room: the actor definition, the script begun on the spawned actor and
/// the authored contract parsed once at volley build.
#[derive(Clone, Copy, Debug)]
pub struct ActorSpawn {
    pub definition: u64,
    pub script: u32,
    pub contract: MineContract,
}

impl ActorSpawn {
    /// The authored solid-prop admission carried by the actor definition.
    pub fn solid_wall(&self) -> bool {
        self.contract.solid_wall
    }
}

/// The two presenter end states declared by the actor graph's authored
/// synced-bindings relay: every relay-exported variable that a presenter
/// expression reads dynamically. A variable the graph itself assigns the
/// literal `true` marks the trigger end; the other presenter variable — the
/// one only the reference client can flip — marks the destroyed end. The
/// pair is ordered as the relay exports it.
fn presenter_end_states(
    graph: &Graph,
) -> Result<[crate::game_combat::mine_room::MineEndState; 2], MineContractError> {
    use crate::game_combat::mine_room::{MineEndKind, MineEndState};
    let triggered_by = bool_true_variables(graph);
    let consumed = presenter_expression_variables(graph);
    let mut relayed = Vec::new();
    for node in &graph.nodes {
        if node.class != crate::schema::classes::MODE_ASSET_DESCRIPTOR {
            continue;
        }
        let (Some(variables), Some(slots)) = (
            node.field(crate::schema::fields::IMPACT_MINE_CONFIG),
            node.field(crate::schema::fields::PRESENTER_BINDING_VAR),
        ) else {
            continue;
        };
        let (Some(variables), Some(slots)) = (variables.as_array(), slots.as_array()) else {
            continue;
        };
        if variables.len() != slots.len() {
            return Err(MineContractError::Malformed("presenter binding pairs"));
        }
        for variable in variables {
            if variable["$"] != "STUConfigVarDynamic" {
                continue;
            }
            let Some(id) = variable.get("m_identifier").and_then(Json::as_u64) else {
                continue;
            };
            let id = id as u32;
            if !consumed.contains(&id) {
                continue;
            }
            relayed.push(MineEndState {
                variable: id,
                kind: if triggered_by.contains(&id) {
                    MineEndKind::Triggered
                } else {
                    MineEndKind::Destroyed
                },
            });
        }
    }
    order_ends(relayed)
}

/// The presenter variables this graph assigns the literal `true`, by the
/// authored `SetVar` nodes (the shared literal collector keeps numbers only).
/// The pack serializes the authored bool literal either as JSON `true` or as
/// the integer `1` — the same spelling the shared evaluator treats as true —
/// and both spellings of the constant mark the trigger end.
fn bool_true_variables(graph: &Graph) -> Vec<u32> {
    graph
        .nodes
        .iter()
        .filter(|node| node.class == "STUStatescriptActionSetVar")
        .filter_map(|node| {
            let target = node.field("m_out_Var")?;
            let value = node.field("m_value")?;
            let constant = value.get("m_value").is_some_and(|literal| {
                literal.as_bool() == Some(true) || literal.as_u64() == Some(1)
            });
            (target["$"] == "STUConfigVarDynamic" && value["$"] == "STUConfigVarBool" && constant)
                .then(|| {
                    target
                        .get("m_identifier")
                        .and_then(Json::as_u64)
                        .map(|id| id as u32)
                })
                .flatten()
        })
        .collect()
}

/// Every variable the presenter states in this graph read directly. The
/// authored presenter node embeds its expression operands at various depths
/// (not under a top-level `m_expression`), so every `m_dynamicVars` operand
/// list under a presenter state counts; variables referenced only by other
/// nodes (the damage track's health pool item) are not presenter consumers.
fn presenter_expression_variables(graph: &Graph) -> Vec<u32> {
    fn visit(value: &Json, ids: &mut Vec<u32>) {
        match value {
            Json::Object(map) => {
                if let Some(variables) = map.get("m_dynamicVars").and_then(Json::as_array) {
                    for variable in variables {
                        if variable["$"] != "STUConfigVarDynamic" {
                            continue;
                        }
                        if let Some(id) = variable.get("m_identifier").and_then(Json::as_u64) {
                            ids.push(id as u32);
                        }
                    }
                }
                map.values().for_each(|nested| visit(nested, ids));
            }
            Json::Array(values) => values.iter().for_each(|nested| visit(nested, ids)),
            _ => {}
        }
    }
    let mut ids = Vec::new();
    for node in &graph.nodes {
        if node.class == "STUStatescriptStateUXPresenter" {
            visit(&node.fields, &mut ids);
        }
    }
    ids
}

/// Exactly one triggered and one destroyed end, in that lifecycle order.
fn order_ends(
    relayed: Vec<crate::game_combat::mine_room::MineEndState>,
) -> Result<[crate::game_combat::mine_room::MineEndState; 2], MineContractError> {
    use crate::game_combat::mine_room::MineEndKind;
    let malformed = MineContractError::Malformed("presenter end states");
    let triggered: Vec<_> = relayed
        .iter()
        .filter(|end| end.kind == MineEndKind::Triggered)
        .copied()
        .collect();
    let destroyed: Vec<_> = relayed
        .iter()
        .filter(|end| end.kind == MineEndKind::Destroyed)
        .copied()
        .collect();
    if triggered.len() != 1 || destroyed.len() != 1 {
        return Err(malformed);
    }
    Ok([triggered[0], destroyed[0]])
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) const FIXTURE_RELOCATED_MINE: MineContract = MineContract {
    deploy_definition: 0x0400_0000_0000_0900,
    deploy_script: 0x0102,
    health: 1.0,
    // Float configs carry f32 precision through the shared evaluator.
    arm: 1.0080000162124634,
    trigger_radius: 3.0,
    poison_radius: 4.0,
    total: 75.0,
    duration: 5.0,
    tags: DamageTags::EMPTY,
    loadout: Some(0x0B90_0000_0000_0023),
    end_states: [
        crate::game_combat::mine_room::MineEndState {
            variable: 2016,
            kind: crate::game_combat::mine_room::MineEndKind::Triggered,
        },
        crate::game_combat::mine_room::MineEndState {
            variable: 478,
            kind: crate::game_combat::mine_room::MineEndKind::Destroyed,
        },
    ],
    solid_wall: true,
};

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    /// The renumbered synthetic contract shared with the mine-room tests.
    pub const RELOCATED: MineContract = FIXTURE_RELOCATED_MINE;

    const FIXTURE: &str =
        include_str!("../../../../../fixtures/behavior/venom-mine-handoff-v1.json");

    fn fixture() -> Json {
        serde_json::from_str(FIXTURE).unwrap()
    }

    fn guid(text: &Json) -> u64 {
        u64::from_str_radix(text.as_str().unwrap().trim_start_matches("0x"), 16).unwrap()
    }

    fn parse(nodes: Vec<Json>) -> Result<MineContract, MineContractError> {
        let graph = |index: u64, nodes: Vec<Json>| {
            json!({"index": index, "nodes": nodes,
                   "states": [], "entries": [], "remote": [], "sync_vars": [],
                   "containers": {}, "unknown_nodes": [],
                   "items": nodes.iter().filter_map(|row| row["pos"].as_u64()).max().map_or(0, |last| last + 1),
                   "header": {"m_nodesBitCount": 8, "m_statesBitCount": 8,
                       "m_remoteSyncNodesBitCount": 8, "m_syncVarsBitCount": 8},
                   "fields": {}})
        };
        let bundle = json!({"version": 1, "graphs": [
            graph(0x0102, nodes),
            graph(
                0x0201,
                fixture()["damage_nodes"].as_array().unwrap().clone()
            ),
        ], "bodies": {}, "missing": []});
        let graphs = GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap();
        MineContract::from_actor(&graphs, 0x0400_0000_0000_0900, 0x0102)
    }

    fn fixture_nodes() -> Vec<Json> {
        fixture()["actor_nodes"].as_array().unwrap().clone()
    }

    #[test]
    fn startup_pair_requires_unique_connected_parameterless_server_endpoints() {
        let topic = "0x024000000000007C";
        let node = |pos, class: &str, fields| {
            json!({
                "pos":pos,"rid":pos,"uid":pos,"class":class,"state":null,"remote":-1,
                "client_only":false,"server_only":false,"fields":fields
            })
        };
        let graph = |index, nodes: Vec<Json>, entries| {
            json!({
                "index":index,"items":nodes.len(),"nodes":nodes,"states":[],"entries":entries,
                "remote":[],"sync_vars":[],"containers":{},"unknown_nodes":[],"fields":{},
                "header":{"m_nodesBitCount":4,"m_statesBitCount":4,"m_remoteSyncNodesBitCount":4,"m_syncVarsBitCount":4}
            })
        };
        let message =
            json!({"$":"STUConfigVarGameMessage","m_gameMessage":topic,"m_resourceKey":null});
        let entry = node(
            0,
            "STUStatescriptEntry",
            json!({"m_outPlug":{"$":"Plug","links":[[1,"m_inPlug"]]}}),
        );
        let sender = node(
            1,
            "STUStatescriptActionSendGameMessage",
            json!({"m_gameMessage":message,"m_params":null}),
        );
        let receiver = node(
            0,
            "STUStatescriptEntryGameMessage",
            json!({"m_gameMessage":message,"m_params":null}),
        );
        let base = json!({"version":1,"graphs":[graph(1,vec![entry,sender],json!([0])),graph(2,vec![receiver],json!([0]))],"bodies":{},"missing":[]});
        let pair = |value: &Json| {
            let store = GraphStore::from_json(&serde_json::to_vec(value).unwrap()).unwrap();
            startup_message_pair(store.graph(1).unwrap(), store.graph(2).unwrap())
        };
        assert_eq!(pair(&base), Some(0x0240_0000_0000_007C));
        let mut variants = Vec::new();
        let mut disconnected = base.clone();
        disconnected["graphs"][0]["nodes"][0]["fields"]["m_outPlug"]["links"] = json!([]);
        variants.push(disconnected);
        let mut parameterized = base.clone();
        parameterized["graphs"][0]["nodes"][1]["fields"]["m_params"] = json!([{}]);
        variants.push(parameterized);
        let mut wrong_topic = base.clone();
        wrong_topic["graphs"][1]["nodes"][0]["fields"]["m_gameMessage"]["m_gameMessage"] =
            json!("0x024000000000007D");
        variants.push(wrong_topic);
        let mut client_only = base.clone();
        client_only["graphs"][1]["nodes"][0]["client_only"] = json!(true);
        variants.push(client_only);
        let mut duplicate = base.clone();
        let mut second = duplicate["graphs"][0]["nodes"][1].clone();
        second["pos"] = json!(2);
        second["rid"] = json!(2);
        second["uid"] = json!(2);
        duplicate["graphs"][0]["nodes"]
            .as_array_mut()
            .unwrap()
            .push(second);
        duplicate["graphs"][0]["items"] = json!(3);
        duplicate["graphs"][0]["nodes"][0]["fields"]["m_outPlug"]["links"] =
            json!([[1, "m_inPlug"], [2, "m_inPlug"]]);
        variants.push(duplicate);
        for (index, variant) in variants.iter().enumerate() {
            assert_eq!(
                pair(variant),
                None,
                "variant {index} must not produce an ambiguous or unsupported pair"
            );
        }
    }

    #[test]
    fn parses_the_renumbered_fixture_into_the_shared_contract() {
        let fixture = fixture();
        let expected = &fixture["expected"];
        let contract =
            parse(fixture["actor_nodes"].as_array().unwrap().clone()).expect("synthetic contract");
        assert_eq!(contract.health, expected["health"].as_f64().unwrap());
        assert_eq!(
            contract.arm,
            expected["arm"].as_f64().unwrap() as f32 as f64,
            "float configs round-trip through f32 precision, like the reference"
        );
        assert_eq!(
            contract.trigger_radius,
            expected["trigger_radius"].as_f64().unwrap()
        );
        assert_eq!(
            contract.poison_radius,
            expected["poison_radius"].as_f64().unwrap()
        );
        assert_eq!(contract.total, expected["total"].as_f64().unwrap());
        assert_eq!(contract.duration, expected["duration"].as_f64().unwrap());
        assert_eq!(contract.loadout, Some(guid(&expected["loadout"])));
        let tags = expected["tags"]
            .as_array()
            .unwrap()
            .iter()
            .map(guid)
            .collect::<Vec<_>>();
        assert_eq!(contract.tags.as_slice(), tags);
        assert_eq!(
            contract.deploy_definition,
            guid(&fixture["actor"]["definition"])
        );
        assert_eq!(
            u64::from(contract.deploy_script),
            guid_hex_u64(&fixture["actor"]["script"])
        );
        // The shared room contract holds exactly the numbers this parse found.
        assert_eq!(contract.health, RELOCATED.health);
        assert_eq!(contract.arm, RELOCATED.arm);
        assert_eq!(
            (contract.trigger_radius, contract.poison_radius),
            (RELOCATED.trigger_radius, RELOCATED.poison_radius)
        );
        assert_eq!(
            (contract.total, contract.duration),
            (RELOCATED.total, RELOCATED.duration)
        );
        assert_eq!(contract.loadout, RELOCATED.loadout);
    }

    fn guid_hex_u64(text: &Json) -> u64 {
        guid(text)
    }

    #[test]
    fn rejects_other_target_policies_and_mismatched_scopes() {
        for scan in [1, 2] {
            let mut nodes = fixture_nodes();
            nodes[scan]["fields"]["m_filter"]["m_1E14CCA8"] = json!(0);
            assert!(parse(nodes).is_err(), "scan {scan} changed its team policy");
        }
        let mut nodes = fixture_nodes();
        nodes[4]["fields"]["m_condition"]["m_expression"]["m_dynamicVars"][0]["m_60DB8F99"] =
            json!(1);
        assert!(parse(nodes).is_err());
        let mut nodes = fixture_nodes();
        nodes[5]["fields"]["m_targets"]["m_60DB8F99"] = json!(1);
        assert!(parse(nodes).is_err());
    }

    #[test]
    fn rejects_ambiguous_and_unresolved_contracts() {
        // A second detonation consumer makes the scan discovery ambiguous.
        let mut duplicated = fixture_nodes();
        duplicated.push(json!({
            "pos": 8, "class": "STUStatescriptStateTrackTargets", "uid": 64,
            "rid": 8, "remote": -1, "state": 5, "state_behavior": null,
            "action_behavior": null, "host_event_entry": null,
            "client_only": false, "server_only": false,
            "fields": {
                "m_radius": {"$": "STUConfigVarInt", "m_value": 6},
                "m_filter": fixture_nodes()[2]["fields"]["m_filter"],
                "m_1B89EA79": null,
                "m_8A2905A0": {"$": "STUConfigVarDynamic", "m_identifier": 12,
                               "m_60DB8F99": 0}
            }
        }));
        assert_eq!(
            parse(duplicated),
            Err(MineContractError::Ambiguous("detonation scan"))
        );

        // An expression timeout for the arming wait is not an accepted literal.
        let mut expressioned = fixture_nodes();
        expressioned[0]["fields"]["m_timeout"] =
            json!({"$": "STUConfigVarDynamic", "m_identifier": 999, "m_60DB8F99": 0});
        assert!(matches!(
            parse(expressioned),
            Err(MineContractError::Unresolved(_))
        ));

        // A graph without the arming wait has no contract at all.
        let mut missing = fixture_nodes();
        missing.retain(|node| node["class"] != "STUStatescriptStateWait");
        assert_eq!(
            parse(missing),
            Err(MineContractError::MissingNode("arming wait"))
        );

        // A detonation PlayScript whose instigator parameter is not wired to
        // a dynamic variable cannot hand the creator across the hop.
        let mut unwired = fixture_nodes();
        unwired[5]["fields"]["m_params"] = json!([]);
        assert_eq!(
            parse(unwired),
            Err(MineContractError::Unresolved(
                "detonation play script instigator parameter"
            ))
        );
    }
}
