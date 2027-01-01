//! Structural phase and common state derivation for PvP mode roots and receivers.

use serde_json::Value as Json;

use super::{
    MatchPhase, TOPIC_COMPLETE, TOPIC_SCOREBOARD_PERMISSION, is_plain_observer_state, state_pos,
};
use crate::script_graph::Graph;

/// GameMessageEntry branch-on-message plug (`m_452862E6`).
const TOPIC_ASSEMBLE_ENCLOSING: u64 = 0x0240_0000_0000_068A;
const TOPIC_ACTIVE_MATCH_STATE: u64 = 0x0240_0000_0000_08D7;
const TOPIC_CONTROL_UNLOCK_STATE: u64 = 0x0240_0000_0000_0C49;
const TOPIC_MATCH_COMPLETE: u64 = 0x0240_0000_0000_0717;
const MATCH_PLAY_READY_VAR: u64 = 10_545;
const MATCH_ACTIVE_CONTEXT_VAR: u64 = 13_468;

pub(super) struct ControlPhaseStates {
    pub(super) assemble_mode: Vec<u16>,
    pub(super) unlock_mode: Vec<u16>,
    pub(super) active_mode: Vec<u16>,
    pub(super) round_result_mode: Vec<u16>,
    pub(super) match_result_mode: Vec<u16>,
    pub(super) match_result_receivers: Vec<u16>,
}

pub(super) fn control_phase_states(root: &Graph, receiver: Option<&Graph>) -> ControlPhaseStates {
    let remote = root.remote_positions();
    let find_by_gm = |topic: u64| -> Option<u16> {
        root.nodes
            .iter()
            .find(|n| {
                n.state.is_some()
                    && remote.contains(&n.pos)
                    && n.class == crate::schema::classes::PRESENTER_BINDING_STATE
                    && n.literal_game_message_id() == Some(topic)
            })
            .and_then(state_pos)
    };
    let assemble_mode = find_by_gm(TOPIC_ASSEMBLE_ENCLOSING)
        .into_iter()
        .collect::<Vec<_>>();
    let s109 = find_by_gm(TOPIC_ACTIVE_MATCH_STATE);
    let s149 = find_by_gm(TOPIC_CONTROL_UNLOCK_STATE);
    let s176 = root
        .nodes
        .iter()
        .find(|n| {
            n.state.is_some()
                && remote.contains(&n.pos)
                && n.class == crate::schema::classes::OBJECTIVE_OVERLAY_STATE
        })
        .and_then(state_pos);
    let s98 = root
        .nodes
        .iter()
        .find(|n| {
            n.state.is_some()
                && remote.contains(&n.pos)
                && n.class == crate::schema::classes::OPENING_GUIDANCE_STATE
        })
        .and_then(state_pos);
    let unlock_mode: Vec<u16> = [s109, s149].into_iter().flatten().collect();
    let active_mode: Vec<u16> = [s109, s149, s176].into_iter().flatten().collect();
    let round_result_mode: Vec<u16> = [s109, s176].into_iter().flatten().collect();
    let match_result_mode: Vec<u16> = [s98, s109].into_iter().flatten().collect();
    let match_result_receivers = receiver
        .map(|r| {
            let r_rem = r.remote_positions();
            r.nodes
                .iter()
                .filter(|n| {
                    n.state.is_some()
                        && r_rem.contains(&n.pos)
                        && n.class == crate::schema::classes::PRESENTER_BINDING_STATE
                        && n.literal_game_message_id() == Some(TOPIC_MATCH_COMPLETE)
                })
                .filter_map(state_pos)
                .collect()
        })
        .unwrap_or_default();
    ControlPhaseStates {
        assemble_mode,
        unlock_mode,
        active_mode,
        round_result_mode,
        match_result_mode,
        match_result_receivers,
    }
}

pub(super) fn receiver_phase_states(receiver: &Graph, topic: u64) -> Vec<u16> {
    let remote = receiver.remote_positions();
    let mut out = Vec::new();
    for node in &receiver.nodes {
        if node.state.is_none()
            || !remote.contains(&node.pos)
            || node.class != "STUStatescriptStateGameMessageEntry"
            || node.literal_game_message_id() != Some(topic)
        {
            continue;
        }
        if let Some(links) = node
            .field(crate::schema::fields::MESSAGE_ENTRY_BRANCH_PLUG)
            .and_then(|v| v.get("links"))
            .and_then(Json::as_array)
        {
            for link in links {
                if let Some(dst) = link
                    .get(0)
                    .and_then(Json::as_u64)
                    .and_then(|v| u16::try_from(v).ok())
                {
                    if let Some(target) = receiver.node(dst) {
                        if remote.contains(&target.pos) {
                            if let Some(st) = target.state {
                                out.push(st);
                            }
                        }
                    }
                }
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

pub(super) fn receiver_common_states(receiver: &Graph) -> Vec<u16> {
    let remote = receiver.remote_positions();
    let mut out: Vec<u16> = receiver
        .nodes
        .iter()
        .filter(|n| {
            n.state.is_some()
                && remote.contains(&n.pos)
                && n.class == "STUStatescriptStateGameMessageEntry"
        })
        .filter_map(state_pos)
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

pub(super) fn mode_common_states(root: &Graph) -> Vec<u16> {
    let remote = root.remote_positions();
    let mut out = Vec::new();
    if let Some(st) = root
        .nodes
        .iter()
        .find(|n| {
            n.state.is_some()
                && remote.contains(&n.pos)
                && n.class == crate::schema::classes::PRESENTER_BINDING_STATE
                && n.literal_game_message_id() == Some(TOPIC_SCOREBOARD_PERMISSION)
        })
        .and_then(state_pos)
    {
        out.push(st);
    }
    if let Some(st) = root
        .nodes
        .iter()
        .find(|n| {
            n.state.is_some()
                && remote.contains(&n.pos)
                && n.class == "STUStatescriptStateStack"
                && n.field("m_out_Var.m_identifier").and_then(Json::as_u64)
                    == Some(MATCH_PLAY_READY_VAR)
        })
        .and_then(state_pos)
    {
        out.push(st);
    }
    out.sort_unstable();
    out.dedup();
    out
}

pub(super) fn extend_mode_phase_states(root: &Graph, phase: MatchPhase, out: &mut Vec<u16>) {
    let remote = root.remote_positions();
    match phase {
        MatchPhase::Assemble => {
            if let Some(st) = root
                .nodes
                .iter()
                .find(|n| {
                    n.state.is_some()
                        && remote.contains(&n.pos)
                        && n.class == crate::schema::classes::PRESENTER_BINDING_STATE
                        && n.literal_game_message_id() == Some(TOPIC_ASSEMBLE_ENCLOSING)
                })
                .and_then(state_pos)
            {
                out.push(st);
            }
        }
        MatchPhase::Active | MatchPhase::Complete => {
            if phase == MatchPhase::Complete {
                if let Some(complete) = root
                    .nodes
                    .iter()
                    .find(|n| n.literal_game_message_id() == Some(TOPIC_COMPLETE))
                {
                    if let Some(links) = complete
                        .field("m_subgraphPlug.links")
                        .and_then(Json::as_array)
                    {
                        for link in links {
                            if let Some(dst) = link
                                .get(0)
                                .and_then(Json::as_u64)
                                .and_then(|v| u16::try_from(v).ok())
                            {
                                if let Some(target) = root.node(dst).filter(|t| {
                                    remote.contains(&t.pos) && is_plain_observer_state(t)
                                }) {
                                    if let Some(st) = target.state {
                                        out.push(st);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            for n in &root.nodes {
                if n.state.is_some()
                    && remote.contains(&n.pos)
                    && ((n.class == crate::schema::classes::PRESENTER_BINDING_STATE
                        && n.literal_game_message_id() == Some(TOPIC_ACTIVE_MATCH_STATE))
                        || (n.class == "STUStatescriptStateStack"
                            && n.field("m_out_Var.m_identifier").and_then(Json::as_u64)
                                == Some(MATCH_ACTIVE_CONTEXT_VAR)))
                {
                    if let Some(st) = n.state {
                        out.push(st);
                    }
                }
            }
        }
        _ => {}
    }
    out.sort_unstable();
    out.dedup();
}
