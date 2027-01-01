use std::io;

use crate::{
    room_primitives::MAP_ENTITY_BIT,
    script_codecs::StatePayload,
    script_graph::{Graph, GraphStore},
    script_snapshot_wire::ProjectedSnapshot,
    script_wire::{Value, Variables},
};

use super::{invalid, plain, practice_console_graph, practice_pedestal_graph};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct TargetConsoleStates {
    pub(crate) graph: u32,
    pub(crate) track_sub: Option<u16>,
    pub(crate) effect: u16,
    pub(crate) sync_vars: u16,
    pub(crate) prompt_ux: u16,
    pub(crate) suppress_h: u16,
    pub(crate) picker_ux: u16,
    pub(crate) picker_lock: u16,
}

fn config_mentions_class(value: &serde_json::Value, class: &str) -> bool {
    match value {
        serde_json::Value::Object(map) => {
            if map.get("$").and_then(serde_json::Value::as_str) == Some(class) {
                return true;
            }
            map.values().any(|v| config_mentions_class(v, class))
        }
        serde_json::Value::Array(items) => items.iter().any(|v| config_mentions_class(v, class)),
        _ => false,
    }
}

pub(crate) fn target_console_states(
    graphs: &GraphStore,
) -> io::Result<(&Graph, TargetConsoleStates)> {
    let graph = practice_console_graph(graphs)?;
    let mut track_sub = None;
    let mut effect = None;
    let mut sync_vars = None;
    let mut prompt_ux = None;
    let mut suppress_h = None;
    let mut picker_ux = None;
    let mut picker_lock = None;
    let remote = graph.remote_positions();
    for raw in 0..graph.states.len() {
        let Some(node) = graph.state(raw) else {
            continue;
        };
        let Ok(index) = u16::try_from(raw) else {
            continue;
        };
        if !remote.contains(&node.pos) {
            continue;
        }
        match node.class.as_str() {
            crate::schema::classes::PRACTICE_CONSOLE_STATE if track_sub.is_none() => {
                if node
                    .field(crate::schema::fields::PRESENTER_BINDING_VAR)
                    .and_then(serde_json::Value::as_array)
                    .is_some_and(|list| {
                        list.iter().any(|entry| {
                            entry
                                .get(crate::schema::fields::HEALTH_POOL_DESCRIPTOR)
                                .and_then(serde_json::Value::as_str)
                                .and_then(orpheus_core::parse_guid)
                                .is_some_and(|guid| (guid & 0xFFFF_FFFF) == 375)
                        })
                    })
                {
                    track_sub = Some(index);
                }
            }
            crate::schema::classes::PRESENTER_EFFECT_STATE if effect.is_none() => {
                effect = Some(index)
            }
            crate::schema::classes::MODE_ASSET_DESCRIPTOR if sync_vars.is_none() => {
                sync_vars = Some(index)
            }
            crate::schema::classes::OBJECTIVE_OVERLAY_STATE => {
                let Some(children) = crate::schema::node_field_chain(
                    node,
                    &[
                        crate::schema::fields::SUBGRAPH_PLUG_WRAPPER,
                        crate::schema::fields::SUBGRAPH_PLUG_GRAPH,
                    ],
                )
                .and_then(serde_json::Value::as_array) else {
                    continue;
                };
                let child_nodes: Vec<_> = children
                    .iter()
                    .filter_map(serde_json::Value::as_u64)
                    .filter_map(|child| graph.state(child as usize))
                    .collect();
                let sends_msg = |msg: u64| {
                    child_nodes.iter().any(|child| {
                        child.class == crate::schema::classes::PRESENTER_BINDING_STATE
                            && child.literal_game_message_id() == Some(msg)
                    })
                };
                if sends_msg(crate::game_parameters::OPEN_TARGET_HERO) {
                    suppress_h = Some(index);
                } else if sends_msg(crate::game_parameters::CLOSE_TARGET_HERO) {
                    picker_lock = Some(index);
                } else if child_nodes
                    .iter()
                    .any(|child| child.class == "STUStatescriptStateUXPresenter")
                {
                    let has_controller_guard = child_nodes.iter().any(|child| {
                        child.class == "STUStatescriptStateBooleanSwitch"
                            && child.field("m_condition").is_some_and(|cond| {
                                config_mentions_class(
                                    cond,
                                    crate::schema::classes::PRACTICE_PICKER_STATE,
                                )
                            })
                    });
                    let has_body_guard = child_nodes.iter().any(|child| {
                        child.class == "STUStatescriptStateBooleanSwitch"
                            && child.field("m_condition").is_some_and(|cond| {
                                config_mentions_class(
                                    cond,
                                    crate::schema::classes::NATIVE_ENTITY_STATE_QUERY,
                                )
                            })
                    });
                    if has_controller_guard {
                        picker_ux = Some(index);
                    } else if has_body_guard {
                        prompt_ux = Some(index);
                    }
                }
            }
            _ => {}
        }
    }
    let states = TargetConsoleStates {
        graph: graph.index,
        track_sub,
        effect: effect
            .ok_or_else(|| invalid("practice target console graph lacks effect state"))?,
        sync_vars: sync_vars
            .ok_or_else(|| invalid("practice target console graph lacks sync-vars state"))?,
        prompt_ux: prompt_ux
            .ok_or_else(|| invalid("practice target console graph lacks prompt UX state"))?,
        suppress_h: suppress_h
            .ok_or_else(|| invalid("practice target console graph lacks H-suppress state"))?,
        picker_ux: picker_ux
            .ok_or_else(|| invalid("practice target console graph lacks picker UX state"))?,
        picker_lock: picker_lock
            .ok_or_else(|| invalid("practice target console graph lacks picker lock state"))?,
    };
    Ok((graph, states))
}

pub(crate) fn practice_target_console(
    graphs: &GraphStore,
    placeable: u32,
    target_hero: Option<u64>,
    picker_body: u32,
    _near_console: bool,
) -> io::Result<ProjectedSnapshot> {
    let (graph, console_states) = target_console_states(graphs)?;
    let vars = Variables::from([
        (25456, Value::Entity(picker_body)),
        (940, Value::Asset(target_hero.unwrap_or(0))),
    ]);
    let mut out = ProjectedSnapshot::scene(MAP_ENTITY_BIT | placeable, vars.clone());
    let mut states: Vec<(u16, StatePayload)> = Vec::with_capacity(3);
    if let Some(track) = console_states.track_sub {
        states.push(plain(track));
    }
    states.push(plain(console_states.effect));
    states.push(plain(console_states.sync_vars));
    out.mount(1, graph, None, vars, states).map_err(invalid)?;
    Ok(out)
}

pub(crate) fn practice_target_pedestal(
    graphs: &GraphStore,
    placeable: u32,
) -> io::Result<ProjectedSnapshot> {
    let graph = practice_pedestal_graph(graphs)?;
    let remote = graph.remote_positions();
    let stack_state = (0..graph.states.len())
        .find_map(|raw| {
            let node = graph.state(raw)?;
            (remote.contains(&node.pos) && node.class == "STUStatescriptStateStack")
                .then(|| u16::try_from(raw).ok())
                .flatten()
        })
        .ok_or_else(|| invalid("practice target pedestal graph lacks stack state"))?;
    let mut out = ProjectedSnapshot::scene(MAP_ENTITY_BIT | placeable, Variables::new());
    out.mount(1, graph, None, Variables::new(), [plain(stack_state)])
        .map_err(invalid)?;
    Ok(out)
}
