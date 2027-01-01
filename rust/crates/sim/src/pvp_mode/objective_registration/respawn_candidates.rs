//! Publish spawn candidates and execute the mode's directed spawn selection.

use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

use super::{
    CURRENT_OBJECTIVE, FRAME_MS, MODE_ROOT_INSTANCE, MatchPhase, ObjectiveRegistration,
    objective_stack, receiver_nodes,
};
use crate::{
    game_combat::RoomSimulation,
    game_replication::BodyId,
    pvp_mode::control_hud::SPAWN_CANDIDATES,
    room_primitives::MAP_ENTITY_BIT,
    room_script_world::{RoomScriptWorld, components::RoomPublicationSubject},
    script_expr::{Scope, Variable, dynamic},
    script_graph::{Graph, GraphStore, Node, graph_asset_index},
    script_init::Component,
    script_wire::{Value, Variables},
    world::GAME_MODE_ENTITY,
};

const SPAWN_REQUEST: u64 = 0x0240_0000_0000_0685;
const SPAWN_REPLY: u64 = 0x0240_0000_0000_0687;
const CONTROLLER: u32 = 0x0221;
const RESET_BODY: u32 = 0x0601;
const TRANSITION_SECONDS: u32 = 0x03d9;
const PLACEMENT: u32 = 0x03a1;

const TEAM_TAGS: Variable = Variable {
    scope: Scope::Entity,
    id: 0x20ac,
};

pub(super) struct RespawnCandidates;

impl RoomSimulation {
    pub(crate) fn select_respawn_placement(
        &mut self,
        body: BodyId,
        frame: u32,
    ) -> io::Result<Option<u32>> {
        let Some(player) = self.player_body(body).filter(|player| !player.alive()) else {
            return Ok(None);
        };
        let (controller, team) = (player.owner, usize::from(player.team));
        if !self.world.contains_resource::<ObjectiveRegistration>() {
            return self.select_registered_placement(body.entity, controller, team);
        }
        self.world.resource_scope(
            |ecs, registration: bevy_ecs::change_detection::Mut<'_, ObjectiveRegistration>| {
                let registration = registration.into_inner();
                let Some(candidates) = registration
                    .view
                    .spawn_candidates
                    .as_ref()
                    .and_then(|teams| teams.get(team))
                    .filter(|candidates| !candidates.is_empty())
                    .filter(|_| registration.input.phase == MatchPhase::Active)
                else {
                    return Ok(None);
                };
                let subject = ecs
                    .spawn(RoomPublicationSubject {
                        wire: GAME_MODE_ENTITY,
                        position: None,
                    })
                    .id();
                let result = (|| {
                    let mode = &mut registration.mode;
                    // The mode may have skipped unchanged objective frames since
                    // its last request. The recent-spawn window uses VM time.
                    if mode
                        .snapshot()
                        .is_some_and(|snapshot| snapshot.now_ms < u64::from(frame) * FRAME_MS)
                    {
                        mode.advance_frame(frame, &mut RoomScriptWorld::new(ecs, subject))
                            .map_err(io::Error::other)?;
                    }
                    request_placement(mode, ecs, subject, candidates, body.entity, controller)
                })();
                ecs.despawn(subject);
                result
            },
        )
    }
}

/// Use the mounted selector so successive requests share its recent-placement history.
pub(in crate::pvp_mode) fn request_placement(
    mode: &mut Component,
    ecs: &mut bevy_ecs::world::World,
    subject: bevy_ecs::entity::Entity,
    candidates: &[u32],
    sender: u32,
    controller: u32,
) -> io::Result<Option<u32>> {
    let mut dispatches = Vec::new();
    // The room still owns the deadline for ordinary deaths. Request
    // selection at that deadline with no reset or camera transition.
    let parameters = Variables::from([
        (CONTROLLER, Value::Entity(controller)),
        (RESET_BODY, Value::Bool(false)),
        (TRANSITION_SECONDS, Value::Float(0.0)),
    ]);
    if mode
        .queue_entity_message_from(sender, SPAWN_REQUEST, parameters)
        .map_err(io::Error::other)?
        != 1
    {
        return Err(io::Error::other(
            "expected one authored spawn request entry",
        ));
    }
    mode.run_now(
        &mut RoomScriptWorld::new(ecs, subject).with_placement_dispatches(&mut dispatches),
    )
    .map_err(io::Error::other)?;
    let [reply] = dispatches.as_slice() else {
        return Err(io::Error::other("expected one authored spawn reply"));
    };
    match reply.message.parameters.get(&PLACEMENT) {
        Some(&Value::Entity(placement))
            if reply.target == Some(controller)
                && reply.message.id == SPAWN_REPLY
                && candidates.contains(&placement) =>
        {
            Ok(Some(placement))
        }
        _ => Err(io::Error::other("invalid authored spawn reply")),
    }
}

impl RespawnCandidates {
    pub(super) fn bind(
        graph: &Graph,
        graphs: &GraphStore,
        scope: &mut BTreeSet<u16>,
    ) -> io::Result<Option<Self>> {
        let invalid = || io::Error::other("missing or ambiguous objective respawn candidate path");
        let mut selectors = graph.nodes.iter().filter(|node| {
            node.runs_on_server()
                && node
                    .subscript_graph_asset()
                    .and_then(graph_asset_index)
                    .and_then(|index| graphs.graph(index))
                    .is_some_and(|child| objective_stack(child, SPAWN_CANDIDATES).is_ok())
        });
        let Some(selector) = selectors.next() else {
            return Ok(None);
        };
        if selectors.next().is_some() {
            return Err(invalid());
        }

        let mut paths = graph
            .entries
            .iter()
            .flatten()
            .filter_map(|&pos| graph.node(pos))
            .filter(|entry| entry.runs_on_server() && entry.class == "STUStatescriptEntry")
            .filter(|entry| {
                entry
                    .links("m_outPlug")
                    .any(|link| link == (Some(selector.pos), "m_beginPlug"))
            })
            .flat_map(|entry| {
                linked_watches(graph, entry, "m_outPlug").flat_map(move |round| {
                    linked_watches(graph, round, "m_onBeginPlug")
                        .map(move |objective| (entry, round, objective))
                })
            })
            .filter(|(_, _, objective)| {
                objective
                    .field(crate::schema::fields::RESPAWN_CANDIDATE_PARAM_B)
                    .and_then(|field| dynamic(field).ok().flatten())
                    == Some(CURRENT_OBJECTIVE)
            });
        let (entry, round, objective) = paths.next().ok_or_else(invalid)?;
        if paths.next().is_some() {
            return Err(invalid());
        }
        let tag_branch = team_tag_path(graph, std::iter::once(objective));
        if tag_branch.is_empty() {
            return Err(invalid());
        }
        // The enclosing round's watch also invokes the tag branch on a new attack.
        let round_change = round
            .links(crate::schema::fields::RESPAWN_CANDIDATE_PARAM_A)
            .filter_map(|(pos, _)| graph.node(pos?));
        scope.extend([entry.pos, round.pos, selector.pos]);
        scope.extend(tag_branch);
        scope.extend(team_tag_path(graph, round_change));
        Ok(Some(Self))
    }

    pub(super) fn view(&self, mode: &Component) -> io::Result<[Vec<u32>; 2]> {
        let invalid =
            || io::Error::other("objective respawn selector did not publish two placement lists");
        let Some(Value::Array(teams)) =
            mode.resolved_variable(MODE_ROOT_INSTANCE, SPAWN_CANDIDATES)
        else {
            return Err(invalid());
        };
        let [Value::Array(first), Value::Array(second)] = teams.as_slice() else {
            return Err(invalid());
        };
        let placements = |team: &[Value]| -> io::Result<Vec<u32>> {
            team.iter()
                .map(|value| match value {
                    Value::Entity(entity) if entity & MAP_ENTITY_BIT != 0 => Ok(*entity),
                    _ => Err(invalid()),
                })
                .collect()
        };
        Ok([placements(first)?, placements(second)?])
    }
}

fn team_tag_path<'a>(graph: &Graph, roots: impl Iterator<Item = &'a Node>) -> BTreeSet<u16> {
    let reachable: BTreeSet<_> = roots.flat_map(|root| receiver_nodes(graph, root)).collect();
    let mut predecessors = BTreeMap::<u16, Vec<u16>>::new();
    let mut pending = Vec::new();
    for node in reachable.iter().filter_map(|&pos| graph.node(pos)) {
        if node.class == "STUStatescriptActionSetVar"
            && node
                .field("m_out_Var")
                .and_then(|field| dynamic(field).ok().flatten())
                == Some(TEAM_TAGS)
        {
            pending.push(node.pos);
        }
        for path in node.plugs().keys() {
            for (target, _) in node.links(path) {
                if let Some(target) = target.filter(|pos| reachable.contains(pos)) {
                    predecessors.entry(target).or_default().push(node.pos);
                }
            }
        }
    }
    // The following room-target list actions feed appearance publications.
    // Only the authored paths leading to selector inputs belong in this scope.
    let mut scope = BTreeSet::new();
    while let Some(node) = pending.pop() {
        if scope.insert(node) {
            pending.extend(predecessors.remove(&node).into_iter().flatten());
        }
    }
    scope
}

fn linked_watches<'a>(
    graph: &'a Graph,
    from: &'a Node,
    plug: &'a str,
) -> impl Iterator<Item = &'a Node> {
    from.links(plug)
        .filter(|(_, input)| *input == "m_beginPlug")
        .filter_map(|(pos, _)| graph.node(pos?))
        .filter(|node| {
            node.runs_on_server()
                && node.class == crate::schema::classes::RESPAWN_CANDIDATE_SELECTOR
        })
}
