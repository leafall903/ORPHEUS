//! Structural derivation of PvP objective presentation bindings from [`GraphStore`].
//!
//! Replaces the static `payload_presentation.json` and `control_presentation.json`
//! index tables so presentation states, attachments, animations, headings, and
//! sound/effect actions are discovered directly from the authored StateScript graphs.

use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

use serde_json::Value as Json;

use super::{
    MatchPhase, child, invalid, is_room_overlay_graph, is_room_sign_graph, mode_root,
    result_intro_graph,
};
use crate::script_graph::{Graph, GraphStore, Node, asset_guid};

#[path = "presentation_phase_bindings.rs"]
mod phase_bindings;

const TEXT_ASSET_PREFIX: u64 = 0x0DE0_0000_0000_0000;
const EFFECT_ASSET_PREFIX: u64 = 0x0300_0000_0000_0000;
const IDENTIFIER_ASSET_PREFIX: u64 = 0x0D80_0000_0000_0000;
const ASSET_TYPE_MASK: u64 = 0xFFFF_0000_0000_0000;

const TOPIC_WAITING: u64 = 0x0240_0000_0000_0700;
const TOPIC_ASSEMBLE: u64 = 0x0240_0000_0000_0692;
const TOPIC_SETUP: u64 = 0x0240_0000_0000_0701;
const TOPIC_ACTIVE: u64 = 0x0240_0000_0000_0694;
const TOPIC_COMPLETE: u64 = 0x0240_0000_0000_0695;
const TOPIC_SCOREBOARD_PERMISSION: u64 = 0x0240_0000_0000_06DF;

const HEADING_VAR: u32 = 0x0783;
const OVERTIME_ACTIVE_VAR: u32 = 0x0D40;
const OVERTIME_REMAINING_VAR: u32 = 0x1B3B;
const DOOR_OPEN_SECONDS_VAR: u32 = 0x07F0;
const DOOR_CLOSE_SECONDS_VAR: u32 = 0x07F3;
const DOOR_OPENED_VAR: u32 = 0x22A5;
const DOOR_SETTLED_OPEN_VAR: u32 = 0x3DF1;
const DOOR_SETTLED_CLOSED_VAR: u32 = 0x3DF2;
const WAYPOINT_ASSET_VAR: u32 = 0x3F75;
const POINT_WAYPOINT_FLAG_VAR: u32 = 0x2DA4;
const EFFECT_VAR_ID: u64 = 0x6EDE;

pub(super) struct AnimationBinding {
    pub(super) clip: u16,
    pub(super) alias: Option<u16>,
    pub(super) duration: f64,
}

pub(super) struct CaptureBindings {
    pub(super) active_headings: [u64; 2],
    pub(super) scoreboard: u16,
    pub(super) progress_bindings: Vec<u16>,
}

pub(super) struct SoundBindings {
    pub(super) action: u16,
    pub(super) effects: [u64; 2],
}

pub(super) struct ModeBindings {
    pub(super) receiver_attachment: u16,
    pub(super) hud_values_attachment: u16,
    pub(super) hud_values: Vec<u16>,
    pub(super) common: Vec<u16>,
    pub(super) receiver_common: Vec<u16>,
    pub(super) phases: BTreeMap<String, PhaseBindings>,
    pub(super) waiting_hud_attachment: u16,
    pub(super) waiting_hud_states: Vec<u16>,
    pub(super) overtime: Vec<u16>,
    pub(super) overtime_countdown: u16,
    pub(super) progress_bindings: Vec<u16>,
    pub(super) cart_changed_action: u16,
}

pub(super) struct PhaseBindings {
    pub(super) mode: Vec<u16>,
    pub(super) receiver: Vec<u16>,
    pub(super) heading: u64,
    pub(super) defend_heading: Option<u64>,
}

pub(super) struct CartBindings {
    pub(super) reverse: u16,
    pub(super) waypoint: u16,
}

pub(super) struct DoorBindings {
    pub(super) open_clip: u16,
    pub(super) close_clip: u16,
    pub(super) open_alias: u16,
    pub(super) close_alias: u16,
}

pub(super) struct ControlPhase {
    pub(super) heading: u64,
    pub(super) mode: Vec<u16>,
    pub(super) receivers: Vec<u16>,
}

pub(super) struct ControlBindings {
    pub(super) waiting: ControlPhase,
    pub(super) assemble: ControlPhase,
    pub(super) setup: ControlPhase,
    pub(super) unlock: ControlPhase,
    pub(super) active: ControlPhase,
    pub(super) round_result: ControlPhase,
    pub(super) match_result: ControlPhase,
    pub(super) summary_attachment: u16,
    pub(super) overtime: Vec<u16>,
    pub(super) overtime_countdown: u16,
    pub(super) result_intro_state: u16,
    pub(super) assembly_music: u16,
    pub(super) setup_countdown: [u16; 5],
    pub(super) unlock_sound: u16,
    pub(super) score_sounds: [u16; 2],
    pub(super) round_result_actions: [u16; 2],
    pub(super) intermission_setup_music: u64,
}

fn has_sync(graph: &Graph, id: u32) -> bool {
    graph.sync_vars.iter().any(|var| var.0 == Some(id))
}

fn state_pos(node: &Node) -> Option<u16> {
    node.state
}

fn is_plain_observer_state(node: &Node) -> bool {
    matches!(
        node.class.as_str(),
        crate::schema::classes::PRESENTER_BINDING_STATE
            | crate::schema::classes::PRESENTATION_CLIP_STATE
    )
}

fn collect_guids_with_prefix(value: &Json, prefix: u64, out: &mut BTreeSet<u64>) {
    match value {
        Json::Object(map) => {
            if let Some(g) = asset_guid(value) {
                if (g & ASSET_TYPE_MASK) == prefix && g != prefix {
                    out.insert(g);
                }
            }
            for v in map.values() {
                collect_guids_with_prefix(v, prefix, out);
            }
        }
        Json::Array(items) => {
            for item in items {
                collect_guids_with_prefix(item, prefix, out);
            }
        }
        Json::String(_) => {
            if let Some(g) = asset_guid(value) {
                if (g & ASSET_TYPE_MASK) == prefix && g != prefix {
                    out.insert(g);
                }
            }
        }
        _ => {}
    }
}

fn collect_dynamic_ids(value: &Json, out: &mut BTreeSet<u32>) {
    match value {
        Json::Object(map) => {
            if map.get("$").and_then(Json::as_str) == Some("STUConfigVarDynamic") {
                if let Some(id) = map
                    .get("m_identifier")
                    .and_then(Json::as_u64)
                    .and_then(|v| u32::try_from(v).ok())
                {
                    out.insert(id);
                }
            }
            for v in map.values() {
                collect_dynamic_ids(v, out);
            }
        }
        Json::Array(items) => {
            for item in items {
                collect_dynamic_ids(item, out);
            }
        }
        _ => {}
    }
}

fn node_refs_var(node: &Node, id: u32) -> bool {
    let mut ids = BTreeSet::new();
    collect_dynamic_ids(&node.fields, &mut ids);
    ids.contains(&id)
}

fn collect_floats(value: &Json, out: &mut Vec<f64>) {
    match value {
        Json::Object(map) => {
            if let Some(v) = map.get("m_value").and_then(Json::as_f64) {
                if v.is_finite() && v > 0.0 {
                    out.push(v);
                }
            }
            for v in map.values() {
                collect_floats(v, out);
            }
        }
        Json::Array(items) => {
            for item in items {
                collect_floats(item, out);
            }
        }
        _ => {}
    }
}

fn find_state_by_class(graph: &Graph, class: &str) -> Option<u16> {
    let remote = graph.remote_positions();
    graph
        .nodes
        .iter()
        .find(|n| n.class == class && n.state.is_some() && remote.contains(&n.pos))
        .and_then(state_pos)
}

pub(super) fn checkpoint_sound_bindings(
    graphs: &GraphStore,
) -> io::Result<(&Graph, SoundBindings)> {
    let graph = graphs
        .find_graph(|g| {
            g.nodes.iter().any(|node| {
                node.class == "STUStatescriptActionEffect"
                    && node.field("m_effect.m_identifier").and_then(Json::as_u64)
                        == Some(EFFECT_VAR_ID)
            })
        })
        .ok_or_else(|| invalid("missing checkpoint sound effect graph"))?;
    let action = graph
        .nodes
        .iter()
        .find(|node| {
            node.class == "STUStatescriptActionEffect"
                && node.field("m_effect.m_identifier").and_then(Json::as_u64) == Some(EFFECT_VAR_ID)
        })
        .map(|node| node.pos)
        .ok_or_else(|| invalid("checkpoint sound graph missing effect action node"))?;

    let mut effects = BTreeSet::new();
    for node in &graph.nodes {
        collect_guids_with_prefix(&node.fields, EFFECT_ASSET_PREFIX, &mut effects);
    }
    if effects.len() < 2 {
        let collected = std::cell::RefCell::new(effects);
        graphs.find_graph(|g| {
            let mut set = collected.borrow_mut();
            for node in &g.nodes {
                collect_guids_with_prefix(&node.fields, EFFECT_ASSET_PREFIX, &mut set);
            }
            false
        });
        effects = collected.into_inner();
    }
    let mut iter = effects.into_iter();
    let (Some(first), Some(second)) = (iter.next(), iter.next()) else {
        return Err(invalid(
            "checkpoint sound effect graph missing authored effect GUIDs",
        ));
    };
    Ok((
        graph,
        SoundBindings {
            action,
            effects: [first, second],
        },
    ))
}

pub(super) fn gate_impact_binding(graph: &Graph) -> io::Result<AnimationBinding> {
    let clip = find_state_by_class(graph, "STUStatescriptStateAnim")
        .ok_or_else(|| invalid("gate impact graph missing animation state"))?;
    let mut durations = Vec::new();
    for node in &graph.nodes {
        if node.class.contains("Timer")
            || node.class.contains("Wait")
            || node.class == "STUStatescriptStateAnim"
        {
            collect_floats(&node.fields, &mut durations);
        }
    }
    let duration = durations
        .into_iter()
        .find(|&d| (0.5..=60.0).contains(&d))
        .ok_or_else(|| invalid("gate impact graph missing authored duration"))?;
    Ok(AnimationBinding {
        clip,
        alias: None,
        duration,
    })
}

pub(super) fn gate_debris_binding(graph: &Graph) -> io::Result<AnimationBinding> {
    let remote = graph.remote_positions();
    let clip = find_state_by_class(graph, "STUStatescriptStateAnim")
        .ok_or_else(|| invalid("gate debris graph missing animation state"))?;
    let alias = graph
        .nodes
        .iter()
        .find(|n| {
            n.state.is_some()
                && remote.contains(&n.pos)
                && n.state != Some(clip)
                && (n.class.contains("AnimAlias") || n.class.contains("Anim"))
        })
        .and_then(state_pos);
    Ok(AnimationBinding {
        clip,
        alias,
        duration: 0.0,
    })
}

pub(super) fn door_bindings(graph: &Graph) -> io::Result<DoorBindings> {
    let remote = graph.remote_positions();
    let anim_states: Vec<&Node> = graph
        .nodes
        .iter()
        .filter(|n| {
            n.class == "STUStatescriptStateAnim" && n.state.is_some() && remote.contains(&n.pos)
        })
        .collect();
    if anim_states.len() < 2 {
        return Err(invalid(
            "spawn door graph missing open/close animation states",
        ));
    }
    let open_clip = anim_states
        .iter()
        .find(|n| node_refs_var(n, DOOR_OPEN_SECONDS_VAR) || node_refs_var(n, DOOR_OPENED_VAR))
        .copied()
        .unwrap_or(anim_states[0])
        .state
        .ok_or_else(|| invalid("spawn door open clip missing state index"))?;
    let close_clip = anim_states
        .iter()
        .find(|n| {
            n.state != Some(open_clip)
                && (node_refs_var(n, DOOR_CLOSE_SECONDS_VAR)
                    || !node_refs_var(n, DOOR_OPEN_SECONDS_VAR))
        })
        .copied()
        .unwrap_or(anim_states[1])
        .state
        .ok_or_else(|| invalid("spawn door close clip missing state index"))?;

    let other_anim: Vec<&Node> = graph
        .nodes
        .iter()
        .filter(|n| {
            n.state.is_some()
                && remote.contains(&n.pos)
                && n.state != Some(open_clip)
                && n.state != Some(close_clip)
                && (n.class.contains("AnimAlias")
                    || n.class.contains("Anim")
                    || n.class == crate::schema::classes::ROUTE_GATE_DOOR_STATE
                    || node_refs_var(n, DOOR_SETTLED_OPEN_VAR)
                    || node_refs_var(n, DOOR_SETTLED_CLOSED_VAR))
        })
        .collect();
    let open_alias = other_anim
        .iter()
        .find(|n| node_refs_var(n, DOOR_SETTLED_OPEN_VAR))
        .or_else(|| other_anim.first())
        .and_then(|n| n.state)
        .ok_or_else(|| invalid("spawn door graph missing open alias state"))?;
    let close_alias = other_anim
        .iter()
        .find(|n| n.state != Some(open_alias) && node_refs_var(n, DOOR_SETTLED_CLOSED_VAR))
        .or_else(|| other_anim.iter().find(|n| n.state != Some(open_alias)))
        .and_then(|n| n.state)
        .ok_or_else(|| invalid("spawn door graph missing close alias state"))?;
    Ok(DoorBindings {
        open_clip,
        close_clip,
        open_alias,
        close_alias,
    })
}

pub(super) fn room_visual_state(graph: &Graph, is_sign: bool) -> io::Result<u16> {
    let remote = graph.remote_positions();
    let target_var = if is_sign { 0x0786 } else { 0x0878 };
    let candidate = graph
        .nodes
        .iter()
        .find(|n| {
            n.state.is_some()
                && remote.contains(&n.pos)
                && !n.class.contains("GameMessage")
                && (node_refs_var(n, target_var) || n.class.contains("Visibility"))
        })
        .or_else(|| {
            graph.nodes.iter().find(|n| {
                n.state.is_some()
                    && remote.contains(&n.pos)
                    && (n.class == crate::schema::classes::PRESENTER_MODEL_ATTACHMENT
                        || n.class.contains("Anim")
                        || n.class.contains("Effect")
                        || n.class.contains("Model"))
            })
        })
        .or_else(|| {
            graph
                .nodes
                .iter()
                .find(|n| n.state.is_some() && remote.contains(&n.pos))
        })
        .and_then(state_pos)
        .ok_or_else(|| invalid("room visual graph missing active display state"))?;
    Ok(candidate)
}

pub(super) fn cart_bindings(graph: &Graph) -> io::Result<CartBindings> {
    let remote = graph.remote_positions();
    let reverse = graph
        .nodes
        .iter()
        .find(|n| {
            n.class == "STUStatescriptStateAnim" && n.state.is_some() && remote.contains(&n.pos)
        })
        .and_then(state_pos)
        .ok_or_else(|| invalid("cart graph missing reverse animation state"))?;
    let waypoint = graph
        .nodes
        .iter()
        .find(|n| {
            n.state.is_some()
                && remote.contains(&n.pos)
                && n.state != Some(reverse)
                && (n.class.contains("Waypoint")
                    || n.class.contains("HUD")
                    || n.class.contains("Objective")
                    || node_refs_var(n, WAYPOINT_ASSET_VAR))
        })
        .or_else(|| {
            graph.nodes.iter().rev().find(|n| {
                n.state.is_some()
                    && remote.contains(&n.pos)
                    && n.state != Some(reverse)
                    && n.class == crate::schema::classes::OBJECTIVE_OVERLAY_STATE
            })
        })
        .or_else(|| {
            graph
                .nodes
                .iter()
                .find(|n| n.state.is_some() && remote.contains(&n.pos) && n.state != Some(reverse))
        })
        .and_then(state_pos)
        .ok_or_else(|| invalid("cart graph missing waypoint state"))?;
    Ok(CartBindings { reverse, waypoint })
}

pub(super) fn capture_point_bindings(graph: &Graph) -> io::Result<(u16, u16, u64)> {
    capture_point_bindings_at(graph, 0)
}

pub(super) fn control_point_bindings(graph: &Graph) -> io::Result<(u16, u16, u64)> {
    capture_point_bindings_at(graph, 1)
}

fn capture_point_bindings_at(graph: &Graph, waypoint_index: usize) -> io::Result<(u16, u16, u64)> {
    let remote = graph.remote_positions();
    let point_presenter = graph
        .nodes
        .iter()
        .find(|n| {
            n.state.is_some()
                && remote.contains(&n.pos)
                && (n.class.contains("Capture")
                    || n.class.contains("Objective")
                    || node_refs_var(n, 0x268B))
        })
        .or_else(|| {
            graph
                .nodes
                .iter()
                .find(|n| n.state.is_some() && remote.contains(&n.pos))
        })
        .and_then(state_pos)
        .ok_or_else(|| invalid("capture point graph missing point presenter state"))?;
    let local_ui = graph
        .nodes
        .iter()
        .find(|n| {
            n.state.is_some()
                && remote.contains(&n.pos)
                && n.state != Some(point_presenter)
                && (node_refs_var(n, WAYPOINT_ASSET_VAR)
                    || node_refs_var(n, POINT_WAYPOINT_FLAG_VAR)
                    || n.class.contains("Waypoint")
                    || n.class.contains("HUD"))
        })
        .or_else(|| {
            graph.nodes.iter().find(|n| {
                n.state.is_some() && remote.contains(&n.pos) && n.state != Some(point_presenter)
            })
        })
        .and_then(state_pos)
        .ok_or_else(|| invalid("capture point graph missing local UI state"))?;
    let mut waypoint_enum = 0u64;
    for node in &graph.nodes {
        if node.class == crate::schema::classes::SOUND_EFFECT_CALLOUT
            && node_refs_var(node, WAYPOINT_ASSET_VAR)
        {
            if let Some(items) = node
                .fields
                .get(crate::schema::fields::OBJECTIVE_HEADING_ASSET)
                .and_then(Json::as_array)
            {
                let ordered = items.get(waypoint_index).into_iter().chain(items.iter());
                for item in ordered {
                    let Some(val) = item.get("m_value") else {
                        continue;
                    };
                    if val.get("$").and_then(Json::as_str)
                        != Some(crate::schema::classes::PRESENTATION_AUDIO_STATE)
                    {
                        continue;
                    }
                    let id = val.get("m_id").and_then(asset_guid).unwrap_or(0);
                    let ty = val.get("m_type").and_then(asset_guid).unwrap_or(0);
                    if id != 0 && ty != 0 {
                        waypoint_enum = ((ty & 0xFFFF) << 16) | (id & 0xFFFF);
                        break;
                    }
                }
            }
            if waypoint_enum != 0 {
                break;
            }
        }
    }
    if waypoint_enum == 0 {
        let mut ids = BTreeSet::new();
        for node in &graph.nodes {
            if node_refs_var(node, WAYPOINT_ASSET_VAR) || node.class.contains("Waypoint") {
                collect_guids_with_prefix(&node.fields, IDENTIFIER_ASSET_PREFIX, &mut ids);
            }
        }
        if ids.is_empty() {
            for node in &graph.nodes {
                collect_guids_with_prefix(&node.fields, IDENTIFIER_ASSET_PREFIX, &mut ids);
            }
        }
        waypoint_enum = ids
            .into_iter()
            .next()
            .ok_or_else(|| invalid("capture point graph missing waypoint identifier asset"))?;
    }
    Ok((point_presenter, local_ui, waypoint_enum))
}

pub(super) fn capture_outline_state(graph: &Graph) -> io::Result<u16> {
    let remote = graph.remote_positions();
    graph
        .nodes
        .iter()
        .find(|n| {
            n.state.is_some()
                && remote.contains(&n.pos)
                && !n.class.contains("GameMessage")
                && (node_refs_var(n, 0x2EC4) || node_refs_var(n, 0x27AC))
        })
        .or_else(|| {
            graph.nodes.iter().find(|n| {
                n.state.is_some() && remote.contains(&n.pos) && !n.class.contains("GameMessage")
            })
        })
        .and_then(state_pos)
        .ok_or_else(|| invalid("capture outline graph missing appearance state"))
}

pub(super) fn capture_bindings(
    _graphs: &GraphStore,
    root: Option<&Graph>,
) -> io::Result<CaptureBindings> {
    let mut scoreboard = 0u16;
    let mut progress_bindings = Vec::new();
    let mut active_headings = [0u64; 2];
    if let Some(root) = root {
        let remote = root.remote_positions();
        if let Some(node) = root.nodes.iter().find(|n| {
            n.class == crate::schema::classes::PRESENTER_BINDING_STATE
                && n.literal_game_message_id() == Some(TOPIC_SCOREBOARD_PERMISSION)
                && n.state.is_some()
                && remote.contains(&n.pos)
        }) {
            scoreboard = node.state.unwrap_or(0);
        }
        progress_bindings = collect_progress_binding_states(root);
        active_headings = collect_active_headings(root);
    }
    Ok(CaptureBindings {
        active_headings,
        scoreboard,
        progress_bindings,
    })
}

fn collect_progress_binding_states(root: &Graph) -> Vec<u16> {
    let mut states: Vec<u16> = root
        .nodes
        .iter()
        .filter(|n| {
            n.state.is_some()
                && n.is_networked()
                && n.class == crate::schema::classes::OBJECTIVE_GOAL_BINDING
                && (node_refs_var(n, 0x349C) || node_refs_var(n, 0x34F3))
        })
        .filter_map(state_pos)
        .collect();
    states.sort_unstable();
    states.dedup();
    states
}

fn collect_active_headings(root: &Graph) -> [u64; 2] {
    let mut texts = BTreeSet::new();
    for node in &root.nodes {
        if node.literal_game_message_id() == Some(TOPIC_ACTIVE) || node_refs_var(node, HEADING_VAR)
        {
            collect_guids_with_prefix(&node.fields, TEXT_ASSET_PREFIX, &mut texts);
        }
    }
    let mut iter = texts.into_iter().map(|g| g & !ASSET_TYPE_MASK);
    let first = iter.next().unwrap_or(0);
    let second = iter.next().unwrap_or(first);
    [first, second]
}

fn collect_overtime_states(root: &Graph) -> io::Result<(Vec<u16>, u16)> {
    let remote = root.remote_positions();
    let mut overtime: Vec<u16> = root
        .nodes
        .iter()
        .filter(|n| {
            n.state.is_some()
                && remote.contains(&n.pos)
                && (is_plain_observer_state(n) || n.class == "STUStatescriptStateStack")
                && (node_refs_var(n, OVERTIME_ACTIVE_VAR)
                    || node_refs_var(n, OVERTIME_REMAINING_VAR))
        })
        .filter_map(state_pos)
        .collect();
    const TOPIC_OVERTIME: u64 = 0x0240_0000_0000_075E;
    let overtime_states_any: BTreeSet<u16> = root
        .nodes
        .iter()
        .filter(|n| {
            n.state.is_some()
                && (node_refs_var(n, OVERTIME_ACTIVE_VAR)
                    || node_refs_var(n, OVERTIME_REMAINING_VAR)
                    || n.literal_game_message_id() == Some(TOPIC_OVERTIME))
        })
        .filter_map(state_pos)
        .collect();
    for n in &root.nodes {
        if n.class == crate::schema::classes::OBJECTIVE_OVERLAY_STATE && remote.contains(&n.pos) {
            if let Some(pos) = state_pos(n) {
                let wraps_overtime = crate::schema::node_field_chain(
                    n,
                    &[
                        crate::schema::fields::SUBGRAPH_PLUG_WRAPPER,
                        crate::schema::fields::SUBGRAPH_PLUG_GRAPH,
                    ],
                )
                .and_then(Json::as_array)
                .is_some_and(|items| {
                    items.iter().any(|v| {
                        v.as_u64()
                            .and_then(|u| u16::try_from(u).ok())
                            .is_some_and(|s| {
                                overtime_states_any.contains(&s)
                                    || overtime_states_any.contains(&s.saturating_add(1))
                            })
                    })
                });
                if wraps_overtime {
                    overtime.push(pos);
                }
            }
        }
    }
    overtime.sort_unstable();
    overtime.dedup();
    let is_overtime_chase = |n: &&Node| {
        n.state.is_some()
            && remote.contains(&n.pos)
            && n.class == "STUStatescriptStateChaseVar"
            && (node_refs_var(n, OVERTIME_REMAINING_VAR) || node_refs_var(n, OVERTIME_ACTIVE_VAR))
    };
    let overtime_countdown = root
        .nodes
        .iter()
        .find(|n| {
            is_overtime_chase(n)
                && n.field("m_destination.m_value")
                    .and_then(Json::as_f64)
                    .is_some_and(|v| v == 0.0)
        })
        .or_else(|| root.nodes.iter().find(is_overtime_chase))
        .and_then(state_pos)
        .or_else(|| overtime.last().copied())
        .ok_or_else(|| invalid("mode graph missing overtime countdown state"))?;
    Ok((overtime, overtime_countdown))
}

fn find_receiver_attachment<'a>(
    graphs: &'a GraphStore,
    root: &Graph,
) -> io::Result<(u16, &'a Graph)> {
    const GUIDANCE: u64 = 0x0240_0000_0000_0120;
    const BATTLE_OPENING: u64 = 0x0240_0000_0000_00D3;

    let mut fallback: Option<(u16, &'a Graph)> = None;
    for node in &root.nodes {
        let Some(state) = node.state else {
            continue;
        };
        let Some(_guid) = crate::schema::nested_subgraph_field(node).and_then(asset_guid) else {
            continue;
        };
        let Ok(attached) = child(graphs, root, state) else {
            continue;
        };
        let has_phase_entries = attached.nodes.iter().any(|n| {
            matches!(
                n.class.as_str(),
                "STUStatescriptStateGameMessageEntry" | "STUStatescriptEntryGameMessage"
            ) && matches!(
                n.literal_game_message_id(),
                Some(TOPIC_WAITING | TOPIC_ASSEMBLE | TOPIC_SETUP | TOPIC_ACTIVE | TOPIC_COMPLETE)
            )
        });
        if !has_phase_entries {
            continue;
        }
        let has_announcer_child = attached.nodes.iter().any(|inner| {
            if inner.class != crate::schema::classes::CHARGE_VOLLEY_STATE {
                return false;
            }
            let Some(sub_guid) = inner.subscript_graph_asset() else {
                return false;
            };
            let Some(sub_index) = crate::script_graph::graph_asset_index(sub_guid) else {
                return false;
            };
            graphs.graph(sub_index).is_some_and(|sub| {
                sub.nodes.iter().any(|n| {
                    matches!(
                        n.class.as_str(),
                        "STUStatescriptStateGameMessageEntry" | "STUStatescriptEntryGameMessage"
                    ) && matches!(n.literal_game_message_id(), Some(GUIDANCE | BATTLE_OPENING))
                })
            })
        });
        if has_announcer_child {
            return Ok((state, attached));
        }
        if fallback.is_none() {
            fallback = Some((state, attached));
        }
    }
    fallback.ok_or_else(|| invalid("mode graph missing phase receiver subgraph attachment"))
}

fn find_waiting_hud_attachment(graphs: &GraphStore, root: &Graph) -> io::Result<(u16, Vec<u16>)> {
    for node in &root.nodes {
        let Some(state) = node.state else {
            continue;
        };
        let Ok(attached) = child(graphs, root, state) else {
            continue;
        };
        if has_sync(attached, HEADING_VAR) && has_sync(attached, 0x4C49) {
            let remote = attached.remote_positions();
            let states: Vec<u16> = attached
                .nodes
                .iter()
                .filter(|n| remote.contains(&n.pos) && is_plain_observer_state(n))
                .filter_map(state_pos)
                .collect();
            return Ok((state, states));
        }
    }
    Err(invalid(
        "mode graph missing waiting HUD subgraph attachment",
    ))
}

fn find_hud_values_attachment(
    graphs: &GraphStore,
    receiver: &Graph,
) -> io::Result<(u16, Vec<u16>)> {
    let mut fallback: Option<(u16, Vec<u16>)> = None;
    for node in &receiver.nodes {
        let Some(state) = node.state else {
            continue;
        };
        let Ok(attached) = child(graphs, receiver, state) else {
            continue;
        };
        let remote = attached.remote_positions();
        let plain_states: Vec<u16> = attached
            .nodes
            .iter()
            .filter(|n| remote.contains(&n.pos) && is_plain_observer_state(n))
            .filter_map(state_pos)
            .collect();
        if !plain_states.is_empty() {
            return Ok((state, plain_states));
        }
        if fallback.is_none() && !attached.states.is_empty() {
            fallback = Some((state, Vec::new()));
        }
    }
    fallback.ok_or_else(|| invalid("receiver graph missing HUD values subgraph attachment"))
}

fn phase_topic(phase: MatchPhase) -> Option<u64> {
    match phase {
        MatchPhase::Waiting => Some(TOPIC_WAITING),
        MatchPhase::Assemble => Some(TOPIC_ASSEMBLE),
        MatchPhase::Setup => Some(TOPIC_SETUP),
        MatchPhase::Active => Some(TOPIC_ACTIVE),
        MatchPhase::Complete => Some(TOPIC_COMPLETE),
        _ => None,
    }
}

fn states_for_topic(graph: &Graph, topic: u64, allow_message_entry: bool) -> Vec<u16> {
    let remote = graph.remote_positions();
    let mut out: Vec<u16> = graph
        .nodes
        .iter()
        .filter(|n| {
            n.state.is_some()
                && remote.contains(&n.pos)
                && n.literal_game_message_id() == Some(topic)
                && (is_plain_observer_state(n)
                    || (allow_message_entry && n.class == "STUStatescriptStateGameMessageEntry"))
        })
        .filter_map(state_pos)
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn collect_guids_in_order(value: &Json, prefix: u64, out: &mut Vec<u64>) {
    match value {
        Json::String(s) => {
            if let Some(g) = orpheus_core::parse_guid(s) {
                if (g & ASSET_TYPE_MASK) == prefix {
                    let stripped = g & !ASSET_TYPE_MASK;
                    if !out.contains(&stripped) {
                        out.push(stripped);
                    }
                }
            }
        }
        Json::Array(items) => {
            for item in items {
                collect_guids_in_order(item, prefix, out);
            }
        }
        Json::Object(map) => {
            for v in map.values() {
                collect_guids_in_order(v, prefix, out);
            }
        }
        _ => {}
    }
}

fn headings_for_topic(graph: &Graph, topic: u64) -> (u64, Option<u64>) {
    let mut texts = Vec::new();
    let mut fallback_texts = Vec::new();
    let mut visited = BTreeSet::new();
    let mut queue = std::collections::VecDeque::new();
    let mut topic_positions = BTreeSet::new();
    for node in &graph.nodes {
        if node.literal_game_message_id() == Some(topic) {
            topic_positions.insert(node.pos);
            collect_guids_in_order(&node.fields, TEXT_ASSET_PREFIX, &mut texts);
            queue.push_back((node.pos, 0u8));
            visited.insert(node.pos);
        }
    }
    if !topic_positions.is_empty() {
        // Also collect display-text vars authored on `STUStatescriptActionSetVar` nodes
        // that feed directly into the topic entry (e.g. `0x1FEB[31]` -> `0x1FEB[7]`).
        for node in &graph.nodes {
            if node.class != "STUStatescriptActionSetVar" {
                continue;
            }
            let feeds_topic = node
                .field("m_outPlug.links")
                .and_then(Json::as_array)
                .is_some_and(|links| {
                    links.iter().any(|link| {
                        link.get(0)
                            .and_then(Json::as_u64)
                            .and_then(|n| u16::try_from(n).ok())
                            .is_some_and(|dst| topic_positions.contains(&dst))
                    })
                });
            if feeds_topic {
                if let Some(val) = node.field("m_value") {
                    collect_guids_in_order(val, TEXT_ASSET_PREFIX, &mut fallback_texts);
                }
            }
        }
    }
    while let Some((pos, depth)) = queue.pop_front() {
        if depth >= 3 {
            continue;
        }
        let Some(node) = graph.node(pos) else {
            continue;
        };
        if node.class == "STUStatescriptStateStack"
            && node.field("m_out_Var.m_identifier").and_then(Json::as_u64)
                == Some(u64::from(HEADING_VAR))
        {
            if let Some(val) = node.field("m_value") {
                collect_guids_in_order(val, TEXT_ASSET_PREFIX, &mut texts);
            }
        } else if node.class == "STUStatescriptActionSetVar" {
            if let Some(val) = node.field("m_value") {
                collect_guids_in_order(val, TEXT_ASSET_PREFIX, &mut fallback_texts);
            }
        }
        if let Some(obj) = node.fields.as_object() {
            for v in obj.values() {
                if let Some(links) = v.get("links").and_then(Json::as_array) {
                    for link in links {
                        if let Some(next_pos) = link
                            .get(0)
                            .and_then(Json::as_u64)
                            .and_then(|n| u16::try_from(n).ok())
                        {
                            if visited.insert(next_pos) {
                                queue.push_back((next_pos, depth + 1));
                            }
                        }
                    }
                }
            }
        }
    }
    if texts.is_empty() {
        texts = fallback_texts;
    }
    if texts.len() >= 2 {
        let len = texts.len();
        (texts[len - 2], Some(texts[len - 1]))
    } else {
        (texts.first().copied().unwrap_or(0), None)
    }
}

fn find_headings_for_topic(graphs: &GraphStore, root: &Graph, topic: u64) -> (u64, Option<u64>) {
    let direct = headings_for_topic(root, topic);
    if direct.0 != 0 {
        return direct;
    }
    for node in &root.nodes {
        if node.class != crate::schema::classes::CHARGE_VOLLEY_STATE {
            continue;
        }
        let Some(sub_guid) = node.subscript_graph_asset() else {
            continue;
        };
        let Some(sub_index) = crate::script_graph::graph_asset_index(sub_guid) else {
            continue;
        };
        let Some(sub) = graphs.graph(sub_index) else {
            continue;
        };
        let found = headings_for_topic(sub, topic);
        if found.0 != 0 {
            return found;
        }
    }
    (0, None)
}

pub(super) fn mode_bindings(graphs: &GraphStore, root: &Graph) -> io::Result<ModeBindings> {
    mode_bindings_inner(graphs, root, true)
}

pub(super) fn control_mode_bindings(graphs: &GraphStore, root: &Graph) -> io::Result<ModeBindings> {
    mode_bindings_inner(graphs, root, false)
}

fn mode_bindings_inner(
    graphs: &GraphStore,
    root: &Graph,
    require_waiting_hud: bool,
) -> io::Result<ModeBindings> {
    let (receiver_attachment, receiver) = find_receiver_attachment(graphs, root)?;
    let (hud_values_attachment, hud_values) = find_hud_values_attachment(graphs, receiver)?;
    let (waiting_hud_attachment, waiting_hud_states) = if require_waiting_hud {
        find_waiting_hud_attachment(graphs, root)?
    } else {
        find_waiting_hud_attachment(graphs, root).unwrap_or((0, Vec::new()))
    };
    let (overtime, overtime_countdown) = collect_overtime_states(root)?;
    let progress_bindings = collect_progress_binding_states(root);

    let cart_changed_action = root
        .nodes
        .iter()
        .find(|n| {
            n.is_action()
                && n.is_networked()
                && n.remote >= 0
                && n.class == crate::schema::classes::PRESENTATION_SUMMARY_STATE
        })
        .or_else(|| {
            root.nodes.iter().find(|n| {
                n.is_action()
                    && n.is_networked()
                    && n.remote >= 0
                    && matches!(
                        n.class.as_str(),
                        crate::schema::classes::CART_DWELL_FEEDBACK
                            | crate::schema::classes::OBJECTIVE_HEADING_STATE
                    )
                    && (node_refs_var(n, 0x088E) || node_refs_var(n, 0x4F21))
            })
        })
        .map(|n| n.pos);
    let cart_changed_action = if require_waiting_hud {
        cart_changed_action
            .ok_or_else(|| invalid("mode graph missing networked cart_changed_action node"))?
    } else {
        cart_changed_action.unwrap_or(0)
    };

    let mut phases = BTreeMap::new();
    for phase in [
        MatchPhase::Waiting,
        MatchPhase::Assemble,
        MatchPhase::Setup,
        MatchPhase::Active,
        MatchPhase::Complete,
    ] {
        let topic = phase_topic(phase).ok_or_else(|| invalid("unsupported payload phase"))?;
        let mut mode_states = states_for_topic(root, topic, false);
        phase_bindings::extend_mode_phase_states(root, phase, &mut mode_states);
        let receiver_states = phase_bindings::receiver_phase_states(receiver, topic);
        let (heading, defend_heading) = find_headings_for_topic(graphs, root, topic);
        phases.insert(
            phase.name().to_owned(),
            PhaseBindings {
                mode: mode_states,
                receiver: receiver_states,
                heading,
                defend_heading,
            },
        );
    }

    let common = phase_bindings::mode_common_states(root);
    let receiver_common = phase_bindings::receiver_common_states(receiver);

    Ok(ModeBindings {
        receiver_attachment,
        hud_values_attachment,
        hud_values,
        common,
        receiver_common,
        phases,
        waiting_hud_attachment,
        waiting_hud_states,
        overtime,
        overtime_countdown,
        progress_bindings,
        cart_changed_action,
    })
}

pub(super) fn control_bindings(graphs: &GraphStore, mode_guid: u64) -> io::Result<ControlBindings> {
    let root = mode_root(graphs, mode_guid)?;
    let receiver = find_receiver_attachment(graphs, root).ok().map(|(_, g)| g);
    let (overtime, overtime_countdown) = collect_overtime_states(root)?;
    let summary_attachment = root
        .nodes
        .iter()
        .filter_map(|n| n.state)
        .find(|&state| {
            child(graphs, root, state)
                .is_ok_and(|g| has_sync(g, 0x1330) && has_sync(g, 0x1331) && has_sync(g, 0x1F8D))
        })
        .or_else(|| {
            // In 104319 Control (`0x0EC2`), the round summary graph (`0x11A6`) is attached
            // one level deeper under the receiver/round subgraph (`0x0CBB`).
            root.nodes.iter().filter_map(|n| n.state).find_map(|state| {
                let mid = child(graphs, root, state).ok()?;
                mid.nodes.iter().filter_map(|n| n.state).find(|&sub_state| {
                    child(graphs, mid, sub_state).is_ok_and(|g| {
                        has_sync(g, 0x1330) && has_sync(g, 0x1331) && has_sync(g, 0x1F8D)
                    })
                })
            })
        })
        .ok_or_else(|| invalid("control mode graph missing round summary attachment"))?;
    let intro_graph = result_intro_graph(graphs)?;
    let result_intro_state =
        find_state_by_class(intro_graph, crate::schema::classes::OPENING_GUIDANCE_STATE)
            .ok_or_else(|| {
                invalid("result intro graph missing networked opening guidance state")
            })?;

    const TOPIC_ROUND_ENDED: u64 = 0x0240_0000_0000_0713;
    const TOPIC_MATCH_COMPLETE: u64 = 0x0240_0000_0000_0717;
    let phase_for = |topic: u64| -> ControlPhase {
        let (heading, _) = headings_for_topic(root, topic);
        ControlPhase {
            heading,
            mode: states_for_topic(root, topic, false),
            receivers: receiver
                .map(|r| states_for_topic(r, topic, true))
                .unwrap_or_default(),
        }
    };
    let active_states = states_for_topic(root, TOPIC_ACTIVE, false);
    let round_ended_states = states_for_topic(root, TOPIC_ROUND_ENDED, false);
    let active_receivers = receiver
        .map(|r| states_for_topic(r, TOPIC_ACTIVE, true))
        .unwrap_or_default();
    let complete_receivers = receiver
        .map(|r| states_for_topic(r, TOPIC_COMPLETE, true))
        .unwrap_or_default();
    let mut match_complete_receivers = complete_receivers.clone();
    if let Some(r) = receiver {
        match_complete_receivers.extend(states_for_topic(r, TOPIC_MATCH_COMPLETE, true));
        match_complete_receivers.sort_unstable();
        match_complete_receivers.dedup();
    }
    let (active_heading, _) = headings_for_topic(root, TOPIC_ACTIVE);
    let (complete_heading, _) = headings_for_topic(root, TOPIC_COMPLETE);
    let phase_bindings::ControlPhaseStates {
        assemble_mode,
        unlock_mode: derived_unlock_mode,
        active_mode: derived_active_mode,
        round_result_mode: derived_round_result_mode,
        match_result_mode: derived_match_result_mode,
        match_result_receivers: derived_match_result_receivers,
    } = phase_bindings::control_phase_states(root, receiver);
    let _ = round_ended_states;
    let unlock = ControlPhase {
        heading: active_heading,
        mode: if derived_unlock_mode.is_empty() {
            active_states.first().copied().into_iter().collect()
        } else {
            derived_unlock_mode
        },
        receivers: active_receivers.clone(),
    };
    let active = ControlPhase {
        heading: active_heading,
        mode: if derived_active_mode.is_empty() {
            active_states.first().copied().into_iter().collect()
        } else {
            derived_active_mode
        },
        receivers: active_receivers,
    };
    let round_result = ControlPhase {
        heading: complete_heading,
        mode: derived_round_result_mode,
        receivers: complete_receivers.clone(),
    };
    let match_result = ControlPhase {
        heading: complete_heading,
        mode: derived_match_result_mode,
        receivers: if derived_match_result_receivers.is_empty() {
            match_complete_receivers
        } else {
            derived_match_result_receivers
        },
    };
    let _ = assemble_mode;

    let score_effect_actions: Vec<u16> = root
        .nodes
        .iter()
        .filter(|n| {
            n.is_action()
                && n.is_networked()
                && n.remote >= 0
                && n.class == "STUStatescriptActionEffect"
                && n.fields
                    .get("m_effect")
                    .and_then(|e| e.get("m_configVars"))
                    .and_then(Json::as_array)
                    .is_some_and(|vars| {
                        vars.iter().any(|v| {
                            v.get("$").and_then(Json::as_str)
                                == Some(crate::schema::classes::PRESENTATION_HUD_ATTACHMENT)
                        })
                    })
        })
        .map(|n| n.pos)
        .collect();
    let round_result_effect = root
        .nodes
        .iter()
        .find(|n| {
            n.is_action()
                && n.is_networked()
                && n.remote >= 0
                && n.class == crate::schema::classes::CART_DWELL_FEEDBACK
                && n.fields.get("m_condition").is_some_and(|v| !v.is_null())
                && n.fields
                    .get(crate::schema::fields::PRESENTER_BINDING_VAR)
                    .is_some_and(|v| !v.is_null())
        })
        .map(|n| n.pos);
    let sound_gate_actions: Vec<u16> = root
        .nodes
        .iter()
        .filter(|n| {
            n.is_action()
                && n.is_networked()
                && n.remote >= 0
                && n.class == crate::schema::classes::OBJECTIVE_HEADING_STATE
        })
        .map(|n| n.pos)
        .collect();
    let setup_music_from_graphs = std::cell::Cell::new(None);
    graphs.find_graph(|g| {
        for node in &g.nodes {
            if node.class == "STUStatescriptActionSetVar"
                && node.field("m_out_Var.m_identifier").and_then(Json::as_u64) == Some(19816)
            {
                if let Some(effect) = node
                    .field("m_value.m_effect")
                    .and_then(asset_guid)
                    .filter(|&guid| (guid & ASSET_TYPE_MASK) == EFFECT_ASSET_PREFIX)
                {
                    setup_music_from_graphs.set(Some(effect));
                    return true;
                }
            }
        }
        false
    });
    let intermission_setup_music = match setup_music_from_graphs.get() {
        Some(effect) => effect,
        None => {
            let mut music_effects = BTreeSet::new();
            for node in &root.nodes {
                collect_guids_with_prefix(&node.fields, EFFECT_ASSET_PREFIX, &mut music_effects);
            }
            music_effects.into_iter().next().ok_or_else(|| {
                invalid("control mode missing intermission setup music effect GUID")
            })?
        }
    };

    if score_effect_actions.len() < 2 || sound_gate_actions.len() < 7 {
        return Err(invalid(
            "control mode missing authored networked sound action nodes",
        ));
    }
    let round_result_first = round_result_effect
        .or_else(|| {
            root.nodes
                .iter()
                .find(|n| {
                    n.is_action()
                        && n.is_networked()
                        && n.remote >= 0
                        && n.class == crate::schema::classes::CART_DWELL_FEEDBACK
                })
                .map(|n| n.pos)
        })
        .ok_or_else(|| invalid("control mode missing round result action node"))?;
    let tail_start = sound_gate_actions.len() - 5;
    Ok(ControlBindings {
        waiting: phase_for(TOPIC_WAITING),
        assemble: phase_for(TOPIC_ASSEMBLE),
        setup: phase_for(TOPIC_SETUP),
        unlock,
        active,
        round_result,
        match_result,
        summary_attachment,
        overtime,
        overtime_countdown,
        result_intro_state,
        assembly_music: sound_gate_actions[0],
        setup_countdown: [
            sound_gate_actions[tail_start],
            sound_gate_actions[tail_start + 1],
            sound_gate_actions[tail_start + 2],
            sound_gate_actions[tail_start + 3],
            sound_gate_actions[tail_start + 4],
        ],
        unlock_sound: sound_gate_actions[1],
        score_sounds: [score_effect_actions[0], score_effect_actions[1]],
        round_result_actions: [round_result_first, sound_gate_actions[0]],
        intermission_setup_music,
    })
}

pub(super) fn room_visual_graph_binding(_graphs: &GraphStore, graph: &Graph) -> io::Result<u16> {
    match (is_room_sign_graph(graph), is_room_overlay_graph(graph)) {
        (true, false) => room_visual_state(graph, true),
        (false, true) => room_visual_state(graph, false),
        (true, true) => Err(invalid("ambiguous spawn room visibility graph")),
        (false, false) => Err(invalid("unsupported spawn room visibility graph")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_graph_store(value: Json) -> GraphStore {
        let bundle = serde_json::json!({
            "version": 1,
            "graphs": [value],
            "bodies": {},
            "missing": []
        });
        GraphStore::from_json(&serde_json::to_vec(&bundle).expect("serialize synthetic graph"))
            .expect("valid synthetic graph store")
    }

    #[test]
    fn door_and_gate_bindings_derive_from_graph_structure() {
        let store = test_graph_store(serde_json::json!({
            "index": 1,
            "fields": {},
            "items": 4,
            "containers": {},
            "unknown_nodes": [],
            "header": {
                "m_nodesBitCount": 4,
                "m_statesBitCount": 4,
                "m_remoteSyncNodesBitCount": 4,
                "m_syncVarsBitCount": 0
            },
            "nodes": [
                {
                    "pos": 0, "class": "STUStatescriptStateAnim", "uid": 1, "rid": 0, "remote": 0,
                    "state": 0, "client_only": false, "server_only": false,
                    "fields": {"m_2BBEEAB8": 1, "duration": {"$": "STUConfigVarDynamic", "m_identifier": 0x07f0}}
                },
                {
                    "pos": 1, "class": "STUStatescriptStateAnim", "uid": 2, "rid": 0, "remote": 1,
                    "state": 1, "client_only": false, "server_only": false,
                    "fields": {"m_2BBEEAB8": 1, "duration": {"$": "STUConfigVarDynamic", "m_identifier": 0x07f3}}
                },
                {
                    "pos": 2, "class": "STUStatescriptStateAnimAlias", "uid": 3, "rid": 0, "remote": 2,
                    "state": 5, "client_only": false, "server_only": false,
                    "fields": {"m_2BBEEAB8": 1, "flag": {"$": "STUConfigVarDynamic", "m_identifier": 0x3df1}}
                },
                {
                    "pos": 3, "class": "STUStatescriptStateAnimAlias", "uid": 4, "rid": 0, "remote": 3,
                    "state": 8, "client_only": false, "server_only": false,
                    "fields": {"m_2BBEEAB8": 1, "flag": {"$": "STUConfigVarDynamic", "m_identifier": 0x3df2}}
                }
            ],
            "states": [0, 1, 2, 3],
            "entries": [],
            "remote": [0, 1, 2, 3],
            "sync_vars": []
        }));
        let door = store.graph(1).expect("door graph");
        let derived = door_bindings(door).expect("derived door bindings");
        assert_eq!(derived.open_clip, 0);
        assert_eq!(derived.close_clip, 1);
        assert_eq!(derived.open_alias, 5);
        assert_eq!(derived.close_alias, 8);
    }

    #[test]
    fn missing_bindings_return_invalid_data() {
        let store = test_graph_store(serde_json::json!({
            "index": 2,
            "fields": {},
            "items": 0,
            "containers": {},
            "unknown_nodes": [],
            "header": {
                "m_nodesBitCount": 1,
                "m_statesBitCount": 1,
                "m_remoteSyncNodesBitCount": 0,
                "m_syncVarsBitCount": 0
            },
            "nodes": [],
            "states": [],
            "entries": [],
            "remote": [],
            "sync_vars": []
        }));
        let empty = store.graph(2).expect("empty graph");
        let err = gate_impact_binding(empty).err().expect("must fail");
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        let err = door_bindings(empty).err().expect("must fail");
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        let err = capture_point_bindings(empty).expect_err("must fail");
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }
}
