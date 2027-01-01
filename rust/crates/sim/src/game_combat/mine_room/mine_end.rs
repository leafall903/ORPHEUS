//! Authored end-chain execution for retired deployable actors.
//!
//! Split from `mine_room`: when a deployed actor is retired, its presenter
//! host (if mounted) runs the author's end chain through the statescript VM
//! exactly once; the resulting networked callouts ride the terminal
//! projection beside the `Destroy`. Presentation only — the room's mine
//! scan owns trigger, poison and the health pool, and the chain's request
//! outbox is taken away for the run so nothing can settle gameplay twice.

use super::{
    DeployedMineComponent, MineContract, MineEndKind, MineEndState, MineOutcome, ScriptEnvResource,
    mine_ecs_entity,
};
use bevy_ecs::world::World;
use orpheus_core::{log_debug, log_info, log_warn};

/// The authored end-state variable of a terminal kind: index 0 is the
/// trigger flag, index 1 the destroyed flag. A one-slot contract (impact
/// deployables) ends only destroyed.
pub(in crate::game_combat) fn end_state_variable(
    contract: &MineContract,
    kind: MineEndKind,
) -> u32 {
    let pick = match kind {
        MineEndKind::Triggered => contract.end_states.first(),
        MineEndKind::Destroyed => contract.end_states.get(1).or(contract.end_states.first()),
    };
    pick.map_or(478, |end| end.variable)
}

/// Record one retirement of a deployed actor, keyed by (actor, generation):
/// trigger and pool death inside one step share the single record, and the
/// first record wins (a terminal never flips kind within a generation).
/// While the actor still mounts a presenter, the authored end chain runs
/// through the host VM first: the resulting networked action callouts are
/// stored on the record and ride to delivery beside the `Destroy`. The
/// event is logged with the data that decided it.
pub(in crate::game_combat) fn record_mine_end(
    world: &mut World,
    mine: &DeployedMineComponent,
    kind: MineEndKind,
    tick: u32,
) {
    use crate::game_combat::ecs_resources::RoomEventsOutboxResource;
    if !world.contains_resource::<RoomEventsOutboxResource>() {
        world.insert_resource(RoomEventsOutboxResource::default());
    }
    if world
        .resource::<RoomEventsOutboxResource>()
        .mine_outcomes
        .iter()
        .any(|outcome| outcome.actor == mine.entity && outcome.generation == mine.generation)
    {
        return;
    }
    let end = end_state_variable(&mine.contract, kind);
    let callouts = project_mine_end(world, mine.entity, end);
    log_info!(
        "mine",
        "deployable mine retired kind={} actor={:08X} frame={} variable={} end_callouts={}",
        match kind {
            MineEndKind::Triggered => "triggered",
            MineEndKind::Destroyed => "destroyed",
        },
        mine.entity,
        tick,
        end,
        callouts.as_ref().map_or(-1i64, |callouts| {
            i64::try_from(callouts.len()).unwrap_or(i64::MAX)
        }),
    );
    world
        .resource_mut::<RoomEventsOutboxResource>()
        .mine_outcomes
        .push(MineOutcome {
            actor: mine.entity,
            generation: mine.generation,
            frame: tick,
            end: MineEndState {
                variable: end,
                kind,
            },
            baseline: mine.baseline.clone(),
            end_callouts: callouts.unwrap_or_default(),
        });
}

/// Run one retired actor's authored end chain through its presenter host and
/// return the networked action callouts it produced (empty when the chain
/// produced none; `None` only when the actor mounts no presenter — the
/// no-presentation lane that existed before the chain).
///
/// Chain selection is data-driven from the presenter graph the host runs:
/// every node whose authored fields reference the end flag (the gating
/// branch or the authored `SetVar`) is a chain head; the walk follows the
/// author's plug links. Non-actions — waits, tracks, sync nodes, client-only
/// helpers — are descended; every server-run action reached this way that
/// owns a wire slot executes through the host VM exactly once, in the
/// author's order. `SetVar` writes only the VM's own entity variable and
/// effect actions only append callout records (trigger, poison and the
/// health pool belong to this room's mine scan, never to the presentation
/// VM); the VM's request outbox is removed for the run, so the chain cannot
/// settle gameplay twice. The callouts ride the terminal projection beside
/// the `Destroy`.
pub(in crate::game_combat) fn project_mine_end(
    world: &mut World,
    wire: u32,
    flag: u32,
) -> Option<Vec<crate::script_init::FrameCallout>> {
    let ecs = mine_ecs_entity(world, wire)?;
    let mut host = world
        .get::<DeployedMineComponent>(ecs)
        .and_then(|mine| mine.host.clone())?;
    let graphs = world
        .get_resource::<ScriptEnvResource>()
        .map(|env| &env.graphs)?;
    let mut chain: Vec<(u16, u16)> = Vec::new();
    {
        let snapshot = host.snapshot()?;
        for (instance, state) in &snapshot.instances {
            let Some(graph) = graphs.graph(state.graph) else {
                continue;
            };
            let mut seen = std::collections::BTreeSet::new();
            let mut queue: Vec<u16> = Vec::new();
            for node in graph
                .nodes
                .iter()
                .filter(|node| json_references_variable(&node.fields, flag))
            {
                queue.extend(consumer_positions(node));
                // An end-state *writer* (the `SetVar` behind the UX notice
                // flag) has no wire slot of its own: follow the authored
                // edge up into the branch that set it and take that
                // branch's consumers — the authored trigger effects the
                // author fires beside the flag, not the flag writer itself
                // and not the UX sync nodes that only read it.
                if node.remote < 0 {
                    for producer in graph
                        .nodes
                        .iter()
                        .filter(|producer| feeds_node(producer, node.pos))
                    {
                        queue.extend(consumer_positions(producer));
                    }
                }
            }
            while let Some(position) = queue.pop() {
                if !seen.insert(position) {
                    continue;
                }
                let Some(node) = graph.node(position) else {
                    continue;
                };
                // Execute server-run actions with a wire slot (they produce
                // the callout the client turns into the authored effect);
                // everything else — waits, tracks, presenters, unnumbered
                // helpers — is only descended for further actions.
                if node.remote >= 0 && node.state.is_none() && node.runs_on_server() {
                    chain.push((*instance, position));
                }
                queue.extend(consumer_positions(node));
            }
        }
    }
    if chain.is_empty() {
        log_debug!(
            "mine",
            "mine end chain empty: no networked presenter actions under variable {flag} (actor {wire:#010X})"
        );
        return Some(Vec::new());
    }
    // The host's request outbox is taken away while the chain runs, so any
    // request the chain queues is simply gone: presentation can never
    // settle gameplay here. The outbox comes back exactly as it was taken.
    let outbox = world
        .entity_mut(ecs)
        .take::<crate::room_script_world::components::ScriptRequestsOutboxComponent>();
    let mut room = crate::room_script_world::RoomScriptWorld::new(world, ecs);
    let mut refused = None;
    for (instance, position) in &chain {
        if host
            .run_host_action(*instance, *position, &mut room)
            .is_err()
        {
            refused = Some(*position);
            break;
        }
    }
    if let Some(outbox) = outbox {
        world.entity_mut(ecs).insert(outbox);
    }
    if let Some(position) = refused {
        log_warn!(
            "mine",
            "mine end chain action refused by the VM (actor {wire:#010X}, variable {flag}, node {position})"
        );
        return Some(Vec::new());
    }
    let callouts = host
        .snapshot()
        .map(|snapshot| {
            snapshot
                .frame_actions
                .iter()
                .map(|action| action.callout)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Some(callouts)
}

/// True when the node's authored fields reference the entity variable `flag`
/// through a dynamic variable (`STUConfigVarDynamic` with this id — the
/// format the pack uses for branch conditions, set targets, and expression
/// operands alike).
fn json_references_variable(value: &serde_json::Value, flag: u32) -> bool {
    match value {
        serde_json::Value::Object(entries) => {
            if entries.get("$").and_then(serde_json::Value::as_str) == Some("STUConfigVarDynamic")
                && entries
                    .get("m_identifier")
                    .and_then(serde_json::Value::as_u64)
                    == Some(u64::from(flag))
            {
                return true;
            }
            entries
                .values()
                .any(|value| json_references_variable(value, flag))
        }
        serde_json::Value::Array(items) => items
            .iter()
            .any(|item| json_references_variable(item, flag)),
        _ => false,
    }
}

/// True when the node's authored plug links feed the target node: the
/// author's edge into it (any output plug, any named input plug).
fn feeds_node(node: &crate::script_graph::Node, target: u16) -> bool {
    fn collect(value: &serde_json::Value, target: u16, hit: &mut bool) {
        match value {
            serde_json::Value::Object(entries) => {
                if let Some(links) = entries.get("links").and_then(serde_json::Value::as_array) {
                    for link in links {
                        if link.as_array().is_some_and(|pair| {
                            pair.first().and_then(serde_json::Value::as_u64)
                                == Some(u64::from(target))
                        }) {
                            *hit = true;
                        }
                    }
                }
                for value in entries.values() {
                    collect(value, target, hit);
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    collect(item, target, hit);
                }
            }
            _ => {}
        }
    }
    let mut hit = false;
    collect(&node.fields, target, &mut hit);
    hit
}

/// The authored continuation consumers of one node: every plug-link target
/// (`[pos, "m_inPlug"]` pairs under any `*Plug` field), plus the numeric
/// `m_ADEB6E05` consumer the pack carries on some action nodes.
fn consumer_positions(node: &crate::script_graph::Node) -> Vec<u16> {
    fn collect(value: &serde_json::Value, out: &mut Vec<u16>) {
        match value {
            serde_json::Value::Object(entries) => {
                if let Some(links) = entries.get("links").and_then(serde_json::Value::as_array) {
                    for link in links {
                        if let Some(pos) = link
                            .as_array()
                            .and_then(|pair| pair.first())
                            .and_then(serde_json::Value::as_u64)
                        {
                            if let Ok(pos) = u16::try_from(pos) {
                                out.push(pos);
                            }
                        }
                    }
                }
                for value in entries.values() {
                    collect(value, out);
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    collect(item, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    if let Some(pos) = node
        .fields
        .get(crate::schema::fields::MINE_END_STATE_FIELD)
        .and_then(serde_json::Value::as_u64)
        .and_then(|pos| u16::try_from(pos).ok())
    {
        if pos != 0 {
            out.push(pos);
        }
    }
    collect(&node.fields, &mut out);
    out
}
