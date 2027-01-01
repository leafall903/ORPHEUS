//! Data-driven body transform (duplicate) contract derived strictly from the
//! original body's authored StateScript graphs.

use crate::{
    script_expr::{self, EmptyContext},
    script_graph::{Graph, GraphStore, asset_guid, graph_asset_index},
    script_wire::Value,
};

const ULT_CHARGE_RATE_VAR: u64 = 342;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::game_combat) struct DuplicateTransformContract {
    pub(in crate::game_combat) duration_ticks: u32,
    pub(in crate::game_combat) ult_charge_scale: Option<f64>,
    pub(in crate::game_combat) revert_hp_floor_ratio: Option<f64>,
    pub(in crate::game_combat) revert_invuln_ticks: u32,
}

impl DuplicateTransformContract {
    /// Extract the transform duration, ult charge multiplier, revert HP floor
    /// ratio, and revert invulnerability duration from `original_body`'s
    /// authored `STUStatescriptStateCreateEntity` graph. Returns `None` when
    /// no authored transform graph or duration is present.
    pub(in crate::game_combat) fn from_body(
        graphs: &GraphStore,
        original_body: u64,
    ) -> Option<Self> {
        let body = graphs.bodies().get(&original_body)?;
        for binding in &body.graphs {
            let Some(graph) = binding.graph.and_then(|gid| graphs.graph(gid)) else {
                continue;
            };
            if !graph
                .nodes
                .iter()
                .any(|n| n.class == "STUStatescriptStateCreateEntity")
            {
                continue;
            }
            let Some(duration_secs) = extract_duration_secs(graph) else {
                continue;
            };
            let duration_ticks = secs_to_ticks(duration_secs);
            if duration_ticks == 0 {
                continue;
            }
            let ult_charge_scale = extract_ult_charge_scale(graphs, graph);
            let revert_hp_floor_ratio = extract_revert_hp_floor_ratio(graph);
            let revert_invuln_ticks = extract_revert_invuln_ticks(graph).unwrap_or(0);
            return Some(Self {
                duration_ticks,
                ult_charge_scale,
                revert_hp_floor_ratio,
                revert_invuln_ticks,
            });
        }
        None
    }
}

fn secs_to_ticks(secs: f64) -> u32 {
    if !secs.is_finite() || secs <= 0.0 {
        return 0;
    }
    (secs * 1000.0 / crate::script_runtime::FRAME_MS as f64).ceil() as u32
}

fn extract_duration_secs(graph: &Graph) -> Option<f64> {
    let mut visited = std::collections::BTreeSet::new();
    let mut queue = std::collections::VecDeque::new();
    for node in &graph.nodes {
        if node.class == "STUStatescriptStateCreateEntity" && visited.insert(node.pos) {
            queue.push_back(node.pos);
        }
    }
    while let Some(pos) = queue.pop_front() {
        let Some(node) = graph.node(pos) else {
            continue;
        };
        if node.class == "STUStatescriptStateWait" {
            if let Some(secs) = node
                .field("m_timeout")
                .and_then(|v| script_expr::evaluate(v, &mut EmptyContext).ok())
                .and_then(as_positive_float)
            {
                return Some(secs);
            }
            if let Some(var_id) = node
                .field("m_timeout.m_identifier")
                .and_then(|v| v.as_u64())
            {
                if let Some(secs) = graph.nodes.iter().find_map(|setter| {
                    if setter.class != "STUStatescriptActionSetVar" {
                        return None;
                    }
                    if setter
                        .field("m_out_Var.m_identifier")
                        .and_then(|v| v.as_u64())
                        != Some(var_id)
                    {
                        return None;
                    }
                    setter
                        .field("m_value")
                        .and_then(|v| script_expr::evaluate(v, &mut EmptyContext).ok())
                        .and_then(as_positive_float)
                }) {
                    return Some(secs);
                }
            }
        }
        for plug in node.plugs().into_values() {
            if let Some(links) = plug.get("links").and_then(serde_json::Value::as_array) {
                for link in links {
                    if let Some(next) = link
                        .as_array()
                        .and_then(|pair| pair.first())
                        .and_then(serde_json::Value::as_u64)
                    {
                        let next = next as u16;
                        if visited.insert(next) {
                            queue.push_back(next);
                        }
                    }
                }
            }
        }
    }
    graph
        .nodes
        .iter()
        .filter(|n| n.class == "STUStatescriptStateWait")
        .filter_map(|n| {
            n.field("m_timeout")
                .and_then(|v| script_expr::evaluate(v, &mut EmptyContext).ok())
                .and_then(as_positive_float)
        })
        .reduce(f64::max)
}

fn extract_ult_charge_scale(graphs: &GraphStore, graph: &Graph) -> Option<f64> {
    if let Some(scale) = graph_ult_charge_scale(graph) {
        return Some(scale);
    }
    for node in &graph.nodes {
        if node.class != "STUStatescriptActionPlayScript" {
            continue;
        }
        let child_index = node
            .field("m_script.m_graph")
            .or_else(|| {
                crate::schema::node_field_chain(
                    node,
                    &[
                        crate::schema::fields::HEALTH_SPEC_WRAPPER,
                        crate::schema::fields::HEALTH_SPEC_INNER,
                        "m_graph",
                    ],
                )
            })
            .and_then(asset_guid)
            .and_then(graph_asset_index);
        if let Some(child) = child_index.and_then(|idx| graphs.graph(idx)) {
            if let Some(scale) = graph_ult_charge_scale(child) {
                return Some(scale);
            }
        }
    }
    None
}

fn graph_ult_charge_scale(graph: &Graph) -> Option<f64> {
    for node in &graph.nodes {
        if node.class == "STUStatescriptStateModifyUltChargeRate" {
            if let Some(scale) = node
                .field("m_rate")
                .or_else(|| node.field("m_multiplier"))
                .and_then(|v| script_expr::evaluate(v, &mut EmptyContext).ok())
                .and_then(as_positive_float)
            {
                return Some(scale);
            }
        }
        if node.class == "STUStatescriptActionSetVar"
            && node
                .field("m_out_Var.m_identifier")
                .and_then(|v| v.as_u64())
                == Some(ULT_CHARGE_RATE_VAR)
        {
            if let Some(scale) = crate::schema::node_field_chain(
                node,
                &[
                    "m_value",
                    "m_expression",
                    crate::schema::fields::PREDICATE_CONDITION_EXPR,
                ],
            )
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|v| v.as_f64())
            .filter(|&f| f.is_finite() && f > 0.0)
            {
                return Some(scale);
            }
        }
    }
    None
}

fn extract_revert_hp_floor_ratio(graph: &Graph) -> Option<f64> {
    for node in &graph.nodes {
        if node.class != "STUStatescriptStateModifyHealth" {
            continue;
        }
        let Some(amount) = node.field("m_modifyHealth.m_amount") else {
            continue;
        };
        let Some(config_vars) = amount.get("m_configVars").and_then(|v| v.as_array()) else {
            continue;
        };
        let has_max_hp = config_vars.iter().any(|v| {
            v.get("$").and_then(|s| s.as_str())
                == Some(crate::schema::classes::DUPLICATE_LIFECYCLE_STATE)
        });
        let has_cur_hp = config_vars.iter().any(|v| {
            v.get("$").and_then(|s| s.as_str())
                == Some(crate::schema::classes::DUPLICATE_TARGET_STATE)
        });
        if !has_max_hp || !has_cur_hp {
            continue;
        }
        if let Some(divisor) = crate::schema::json_field_chain(
            amount,
            &[
                "m_expression",
                crate::schema::fields::PREDICATE_CONDITION_EXPR,
            ],
        )
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|v| v.as_f64())
        .filter(|&d| d.is_finite() && d > 0.0)
        {
            return Some((1.0 / divisor).clamp(0.0, 1.0));
        }
    }
    None
}

fn extract_revert_invuln_ticks(graph: &Graph) -> Option<u32> {
    let mut visited = std::collections::BTreeSet::new();
    let mut queue = std::collections::VecDeque::new();
    for node in &graph.nodes {
        if node.class == "STUStatescriptStateModifyHealth" && visited.insert(node.pos) {
            queue.push_back(node.pos);
        }
    }
    while let Some(pos) = queue.pop_front() {
        let Some(node) = graph.node(pos) else {
            continue;
        };
        if node.class == "STUStatescriptStateWait" {
            if let Some(secs) = node
                .field("m_timeout")
                .and_then(|v| script_expr::evaluate(v, &mut EmptyContext).ok())
                .and_then(as_positive_float)
            {
                return Some(secs_to_ticks(secs));
            }
        }
        for plug in node.plugs().into_values() {
            if let Some(links) = plug.get("links").and_then(serde_json::Value::as_array) {
                for link in links {
                    if let Some(next) = link
                        .as_array()
                        .and_then(|pair| pair.first())
                        .and_then(serde_json::Value::as_u64)
                    {
                        let next = next as u16;
                        if visited.insert(next) {
                            queue.push_back(next);
                        }
                    }
                }
            }
        }
    }
    let mut waits: Vec<f64> = graph
        .nodes
        .iter()
        .filter(|n| n.class == "STUStatescriptStateWait")
        .filter_map(|n| {
            n.field("m_timeout")
                .and_then(|v| script_expr::evaluate(v, &mut EmptyContext).ok())
                .and_then(as_positive_float)
        })
        .collect();
    if waits.len() >= 2 {
        waits.sort_by(f64::total_cmp);
        if let Some(&last) = waits.last() {
            if waits[0] < last {
                return Some(secs_to_ticks(waits[0]));
            }
        }
    }
    None
}

fn as_positive_float(value: Value) -> Option<f64> {
    match value {
        Value::Float(f) if f.is_finite() && f > 0.0 => Some(f),
        Value::Integer(i) if i > 0 => Some(i as f64),
        _ => None,
    }
}
