use std::io;

use super::{
    ROOT_INSTANCE,
    push_block::{initial_assignment, instance_var, linked},
};
use crate::{
    script_expr::Variable,
    script_graph::{Graph, Node},
    script_init::Component,
    script_wire::{Value, Variables},
};

pub(super) struct CartTracking {
    pub(super) state: u16,
    pub(super) nodes: [u16; 12],
    pub(super) initial: Variables,
    pub(super) attackers: Variable,
    pub(super) defenders: Variable,
    pub(super) eligible_attackers: Variable,
    pub(super) eligible_defenders: Variable,
}

pub(crate) struct CartTargets {
    pub(crate) attackers: Vec<u32>,
    pub(crate) defenders: Vec<u32>,
}

impl CartTracking {
    pub(super) fn bind(graph: &Graph, defenders: Variable, block: u16) -> io::Result<Self> {
        let mut matches = graph
            .nodes
            .iter()
            .filter_map(|node| bind(graph, node, defenders, block));
        matches
            .next()
            .filter(|_| matches.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique authored payload target tracking"))
    }

    fn active(&self, vm: &Component) -> bool {
        vm.snapshot()
            .and_then(|snapshot| snapshot.instances.get(&ROOT_INSTANCE))
            .and_then(|instance| instance.states.get(&self.state))
            .is_some_and(|state| state.active)
    }

    pub(super) fn active_list(&self, vm: &Component, variable: Variable) -> io::Result<Vec<u32>> {
        if !self.active(vm) {
            return Ok(Vec::new());
        }
        match vm.resolved_variable(ROOT_INSTANCE, variable) {
            Some(Value::Array(values)) => values
                .into_iter()
                .map(|value| match value {
                    Value::Entity(entity) => Ok(entity),
                    _ => Err(io::Error::other("non-entity in cart target list")),
                })
                .collect(),
            _ => Err(io::Error::other(format!(
                "missing cart target list {variable:?}"
            ))),
        }
    }
}

fn bind(graph: &Graph, selector: &Node, defenders: Variable, block: u16) -> Option<CartTracking> {
    if !selector.runs_on_server() || selector.class != "STUStatescriptStateBooleanSwitch" {
        return None;
    }
    let [(attack, defend), (other_attack, other_defend)] = [
        branch(graph, selector, "m_trueSubgraphPlug")?,
        branch(graph, selector, "m_falseSubgraphPlug")?,
    ];
    let attackers = instance_var(attack.field(crate::schema::fields::TRACK_TARGETS_DETONATE_VAR)?)?;
    let attacker_radius = instance_var(attack.field("m_radius")?)?;
    let defender_radius = instance_var(defend.field("m_radius")?)?;
    if attackers == defenders
        || instance_var(defend.field(crate::schema::fields::TRACK_TARGETS_DETONATE_VAR)?)?
            != defenders
        || instance_var(other_attack.field(crate::schema::fields::TRACK_TARGETS_DETONATE_VAR)?)?
            != attackers
        || instance_var(other_defend.field(crate::schema::fields::TRACK_TARGETS_DETONATE_VAR)?)?
            != defenders
        || instance_var(other_attack.field("m_radius")?)? != attacker_radius
        || instance_var(other_defend.field("m_radius")?)? != defender_radius
    {
        return None;
    }
    let (attack_filter, eligible_attackers) = filter(graph, selector, attackers)?;
    let (defend_filter, eligible_defenders) = filter(graph, selector, defenders)?;
    if linked(graph, defend_filter, "m_subgraphPlug", "m_beginPlug")?.pos != block {
        return None;
    }
    let healing = linked(graph, attack_filter, "m_subgraphPlug", "m_beginPlug")?;
    if healing.class != "STUStatescriptStateModifyHealth"
        || healing
            .field(crate::schema::fields::CART_TRACKING_PARAM_A)?
            .as_u64()
            != Some(1)
        || crate::schema::node_field_chain(
            healing,
            &["m_modifyHealth", crate::schema::fields::MODIFY_HEALTH_TYPE],
        )?
        .as_u64()
            != Some(0)
    {
        return None;
    }
    let healing_targets = crate::schema::node_field_chain(
        healing,
        &[
            crate::schema::fields::PROXIMITY_PARAM_C,
            "m_expression",
            "m_dynamicVars",
        ],
    )?
    .as_array()?;
    let [nearby, additional] = healing_targets.as_slice() else {
        return None;
    };
    if instance_var(nearby)? != attackers {
        return None;
    }
    let additional = instance_var(additional)?;
    let [
        (defender_support, healing_track),
        (other_support, other_healing_track),
    ] = [
        healing_tracker(graph, defend, additional, attacker_radius)?,
        healing_tracker(graph, other_defend, additional, attacker_radius)?,
    ];
    let support_radius = instance_var(defender_support.field("m_radius")?)?;
    if instance_var(other_support.field("m_radius")?)? != support_radius {
        return None;
    }
    let initial = Variables::from([
        (
            attacker_radius.id,
            initial_assignment(graph, attacker_radius)?,
        ),
        (
            defender_radius.id,
            initial_assignment(graph, defender_radius)?,
        ),
        (
            support_radius.id,
            initial_assignment(graph, support_radius)?,
        ),
        (attackers.id, Value::Array(Vec::new())),
        (additional.id, Value::Array(Vec::new())),
    ]);
    Some(CartTracking {
        state: selector.state?,
        nodes: [
            selector.pos,
            attack.pos,
            defend.pos,
            other_attack.pos,
            other_defend.pos,
            attack_filter.pos,
            defend_filter.pos,
            healing.pos,
            defender_support.pos,
            healing_track.pos,
            other_support.pos,
            other_healing_track.pos,
        ],
        initial,
        attackers,
        defenders,
        eligible_attackers,
        eligible_defenders,
    })
}

fn healing_tracker<'a>(
    graph: &'a Graph,
    defender: &Node,
    targets: Variable,
    radius: Variable,
) -> Option<(&'a Node, &'a Node)> {
    let support = linked(graph, defender, "m_subgraphPlug", "m_beginPlug")?;
    let node = linked(graph, support, "m_subgraphPlug", "m_beginPlug")?;
    (support.radius_sight_profile().is_some()
        && node.radius_sight_profile().is_some()
        && node
            .field(crate::schema::fields::TRACK_TARGETS_DETONATE_VAR)
            .and_then(instance_var)
            == Some(targets)
        && node.field("m_radius").and_then(instance_var) == Some(radius))
    .then_some((support, node))
}

fn branch<'a>(graph: &'a Graph, selector: &Node, plug: &str) -> Option<(&'a Node, &'a Node)> {
    let attack = linked(graph, selector, plug, "m_beginPlug")?;
    let defend = linked(graph, attack, "m_subgraphPlug", "m_beginPlug")?;
    [attack, defend]
        .into_iter()
        .all(|node| node.radius_sight_profile().is_some())
        .then_some((attack, defend))
}

fn filter<'a>(graph: &'a Graph, parent: &Node, input: Variable) -> Option<(&'a Node, Variable)> {
    let mut filters = parent.links("m_subgraphPlug").filter_map(|(pos, plug)| {
        let node = graph.node(pos?)?;
        (plug == "m_beginPlug"
            && node.runs_on_server()
            && node.class == crate::schema::classes::CART_TRACKING_STATE
            && node
                .field(crate::schema::fields::CART_TRACKING_PARAM_B)
                .and_then(instance_var)
                == Some(input))
        .then_some((
            node,
            instance_var(node.field(crate::schema::fields::CART_TRACKING_PARAM_C)?)?,
        ))
    });
    filters.next().filter(|_| filters.next().is_none())
}
