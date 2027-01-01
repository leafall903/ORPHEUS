//! Authored timed-mode registration consumed by the private body roots.

use std::{collections::BTreeSet, io};

use bevy_ecs::world::World as EcsWorld;

use super::{
    MODE_ROOT_INSTANCE, MatchPhase, ObjectiveInput, SECTION, opening_guidance::BATTLE_OPENING,
    state_number,
};
use crate::{
    game_combat::PlayerBodyState,
    pvp_mode::{
        BODY_PHASE_TOPIC, BODY_PUBLICATION_TOPICS, BODY_ROUND_ENDED_TOPIC,
        route_gate_doors::GATE_REQUEST,
    },
    room_script_world::{RoomScriptWorld, components::RoomPublicationSubject},
    script_expr::{Scope, Variable, dynamic, truthy},
    script_graph::{Graph, Node},
    script_init::{Component, Instance, RoomPublication},
    script_wire::Value,
    world::GAME_MODE_ENTITY,
};

const WAITING: u64 = 0x0240_0000_0000_0700;
const SETUP: u64 = 0x0240_0000_0000_0701;
const ACTIVE: u64 = 0x0240_0000_0000_0694;
const COMPLETE: u64 = 0x0240_0000_0000_0695;
const SCOREBOARD_PERMISSION: u64 = 0x0240_0000_0000_06df;

struct Branch {
    root: u16,
    publication: u16,
}

struct MatchResult {
    branch: Branch,
    winner: Variable,
    parameter: Variable,
}

pub(in crate::pvp_mode) struct RoundEndedView {
    pub(in crate::pvp_mode) state: u16,
    pub(in crate::pvp_mode) parameter: Option<(u32, Value)>,
}

pub(super) struct BodyPhase {
    waiting: Branch,
    setup: Branch,
    active: Branch,
    complete: Option<MatchResult>,
    setup_condition: serde_json::Value,
}

impl BodyPhase {
    pub(super) fn active_root(&self) -> u16 {
        self.active.root
    }

    pub(super) fn bind(graph: &Graph, scope: &mut BTreeSet<u16>) -> io::Result<Option<Self>> {
        // Objective registration can run on a graph with no body publication.
        // A graph that declares the topic must provide the full authored chain.
        if !graph.nodes.iter().any(|node| {
            node.class == crate::schema::classes::PRESENTER_BINDING_STATE
                && node.literal_game_message_id() == Some(BODY_PHASE_TOPIC)
        }) {
            return Ok(None);
        }
        let missing = || io::Error::other("missing or ambiguous authored timed body phase");
        let [waiting, setup, active] = [WAITING, SETUP, ACTIVE].map(|topic| {
            unique(graph.nodes.iter().filter_map(|parent| {
                if !publisher(parent, topic) {
                    return None;
                }
                let body = unique(
                    linked_states(graph, parent, "m_subgraphPlug")
                        .filter(|child| publisher(child, BODY_PHASE_TOPIC)),
                )?;
                Some((parent, body))
            }))
            .ok_or_else(missing)
        });
        let (waiting, waiting_body) = waiting?;
        let (setup, setup_body) = setup?;
        let (active, active_body) = active?;
        let (guard, setup_root) = unique(graph.nodes.iter().filter_map(|guard| {
            if !guard.runs_on_server()
                || guard.class != crate::schema::classes::CONDITION_PREDICATE_WRAPPER
            {
                return None;
            }
            let input = dynamic(guard.field("m_condition.m_expression.m_dynamicVars[0]")?)
                .ok()
                .flatten()?;
            if input
                != (Variable {
                    scope: Scope::Entity,
                    id: SECTION,
                })
            {
                return None;
            }
            let root = unique(linked_states(graph, guard, "m_falsePlug").filter(|root| {
                publisher(root, SCOREBOARD_PERMISSION)
                    && linked_states(graph, root, "m_subgraphPlug")
                        .any(|child| child.pos == setup.pos)
            }))?;
            Some((guard, root))
        }))
        .ok_or_else(missing)?;
        scope.extend(
            [
                waiting,
                waiting_body,
                setup_root,
                setup,
                setup_body,
                active,
                active_body,
            ]
            .map(|node| node.pos),
        );
        Ok(Some(Self {
            waiting: Branch {
                root: state_number(waiting)?,
                publication: state_number(waiting_body)?,
            },
            setup: Branch {
                root: state_number(setup_root)?,
                publication: state_number(setup_body)?,
            },
            active: Branch {
                root: state_number(active)?,
                publication: state_number(active_body)?,
            },
            complete: MatchResult::bind(graph, scope)?,
            setup_condition: guard.field("m_condition").ok_or_else(missing)?.clone(),
        }))
    }

    fn branch(&self, phase: MatchPhase) -> Option<&Branch> {
        match phase {
            MatchPhase::Waiting => Some(&self.waiting),
            MatchPhase::Setup => Some(&self.setup),
            MatchPhase::Active => Some(&self.active),
            MatchPhase::Complete => self.complete.as_ref().map(|result| &result.branch),
            _ => None,
        }
    }

    pub(super) fn refresh(
        &self,
        ecs: &mut EcsWorld,
        mode: &mut Component,
        input: ObjectiveInput,
        previous: Option<ObjectiveInput>,
        publication: &mut Option<RoomPublication>,
    ) -> io::Result<()> {
        if previous.is_some_and(|old| {
            old.phase == input.phase
                && (input.phase != MatchPhase::Setup || old.section == input.section)
        }) {
            return Ok(());
        }
        let subject = ecs
            .spawn(RoomPublicationSubject {
                wire: GAME_MODE_ENTITY,
                position: None,
            })
            .id();
        let topic = if input.phase == MatchPhase::Complete {
            BODY_ROUND_ENDED_TOPIC
        } else {
            BODY_PHASE_TOPIC
        };
        let mut dispatches = Vec::new();
        let sampled = self.sample(
            mode,
            &mut RoomScriptWorld::new(ecs, subject)
                .with_synchronized_publication(topic)
                .with_placement_dispatches(&mut dispatches),
            input,
            previous.and_then(|old| self.branch(old.phase)),
            topic,
        );
        ecs.despawn(subject);
        let sampled = sampled?;
        if sampled != *publication {
            let mut players = ecs.query::<&mut PlayerBodyState>();
            for mut player in players.iter_mut(ecs) {
                if let Some(body) = player.runtime.as_mut() {
                    body.reconcile_mode_publications(sampled.as_slice())
                        .map_err(io::Error::other)?;
                }
            }
            *publication = sampled;
        }
        let emitted_ms = mode.snapshot().map(|snapshot| snapshot.now_ms);
        for dispatch in dispatches
            .into_iter()
            .filter(|dispatch| dispatch.target.is_none() && dispatch.message.id == BATTLE_OPENING)
        {
            // This authored broadcast is a one-shot, so only bodies present
            // when the mode emits it receive it on their next script frame.
            let mut players = ecs.query::<&mut PlayerBodyState>();
            for mut player in players.iter_mut(ecs).filter(|player| player.alive()) {
                if let Some(body) = player.runtime.as_mut() {
                    body.receive_authored_room_message(
                        dispatch.source.entity,
                        dispatch.message.clone(),
                        emitted_ms,
                    )
                    .map_err(|err| io::Error::other(err.to_string()))?;
                }
            }
        }
        Ok(())
    }

    fn sample(
        &self,
        mode: &mut Component,
        host: &mut RoomScriptWorld<'_>,
        input: ObjectiveInput,
        previous: Option<&Branch>,
        topic: u64,
    ) -> io::Result<Option<RoomPublication>> {
        if let Some(previous) = previous {
            mode.set_host_state_active(MODE_ROOT_INSTANCE, previous.root, false, host)
                .map_err(io::Error::other)?;
        }
        // Read the original condition in the mode VM. The guard's other
        // outputs are also used by the point and clock scopes.
        let phase = input.phase;
        let branch = match self.branch(phase) {
            Some(branch)
                if phase == MatchPhase::Setup
                    && truthy(
                        &mode
                            .evaluate_state_config(
                                MODE_ROOT_INSTANCE,
                                branch.root,
                                &self.setup_condition,
                                host,
                            )
                            .map_err(io::Error::other)?,
                    ) =>
            {
                None
            }
            branch => branch,
        };
        if let Some(result) = self
            .complete
            .as_ref()
            .filter(|_| phase == MatchPhase::Complete)
        {
            mode.set_instance_variable(
                MODE_ROOT_INSTANCE,
                result.winner.id,
                Value::Integer(input.winner.map_or(-1, i64::from)),
                host,
            )
            .map_err(io::Error::other)?;
        }
        if let Some(branch) = branch {
            mode.set_host_state_active(MODE_ROOT_INSTANCE, branch.root, true, host)
                .map_err(io::Error::other)?;
        }
        mode.run_now(host).map_err(io::Error::other)?;
        let mut publications = mode
            .room_publications_for_topics(&BODY_PUBLICATION_TOPICS, host)
            .map_err(io::Error::other)?;
        let instance = mode
            .snapshot()
            .and_then(|snapshot| snapshot.instances.get(&MODE_ROOT_INSTANCE))
            .ok_or_else(|| io::Error::other("missing timed mode instance"))?;
        let expected = branch.map(|branch| (topic, branch.publication));
        let observed = self
            .active_state(instance)
            .map(|state| (BODY_PHASE_TOPIC, state))
            .into_iter()
            .chain(
                self.active_result(instance)
                    .map(|state| (BODY_ROUND_ENDED_TOPIC, state)),
            );
        if !observed.eq(expected)
            || !publications
                .iter()
                .map(|row| row.message.id)
                .eq(expected.map(|(topic, _)| topic))
        {
            return Err(io::Error::other(
                "inconsistent timed body phase publication",
            ));
        }
        Ok(publications.pop())
    }

    pub(super) fn active_state(&self, instance: &Instance) -> Option<u16> {
        [&self.waiting, &self.setup, &self.active]
            .into_iter()
            .map(|branch| branch.publication)
            .find(|state| instance.states.get(state).is_some_and(|state| state.active))
    }

    fn active_result(&self, instance: &Instance) -> Option<u16> {
        self.complete
            .as_ref()
            .map(|result| result.branch.publication)
            .filter(|state| instance.states.get(state).is_some_and(|row| row.active))
    }

    pub(super) fn round_ended(
        &self,
        mode: &Component,
        instance: &Instance,
    ) -> Option<RoundEndedView> {
        let state = self.active_result(instance)?;
        let input = self.complete.as_ref()?.parameter;
        let parameter = mode
            .resolved_variable(MODE_ROOT_INSTANCE, input)
            .filter(|value| *value != Value::Null)
            .map(|value| (input.id, value));
        Some(RoundEndedView { state, parameter })
    }
}

impl MatchResult {
    fn bind(graph: &Graph, scope: &mut BTreeSet<u16>) -> io::Result<Option<Self>> {
        if !graph.nodes.iter().any(|node| {
            node.class == crate::schema::classes::PRESENTER_BINDING_STATE
                && node.literal_game_message_id() == Some(BODY_ROUND_ENDED_TOPIC)
        }) {
            return Ok(None);
        }
        let missing = || io::Error::other("missing or ambiguous authored timed match result");
        let (root, door, body) = unique(graph.nodes.iter().filter_map(|root| {
            if !publisher(root, COMPLETE) {
                return None;
            }
            let door = unique(linked_states(graph, root, "m_subgraphPlug").filter(|door| {
                door.runs_on_server()
                    && door.class == crate::schema::classes::PRESENTER_BINDING_STATE
                    && door.is_networked()
                    && door.literal_game_message_id() == Some(GATE_REQUEST)
                    && door
                        .field("m_target.m_targets")
                        .is_some_and(|targets| !targets.is_null())
            }))?;
            let body = unique(
                linked_states(graph, door, "m_subgraphPlug")
                    .filter(|body| publisher(body, BODY_ROUND_ENDED_TOPIC)),
            )?;
            Some((root, door, body))
        }))
        .ok_or_else(missing)?;
        let input = |node: &Node| {
            dynamic(node.field("m_params[0].m_value").ok_or_else(missing)?)
                .map_err(io::Error::other)?
                .filter(|var| var.scope == Scope::Instance)
                .ok_or_else(missing)
        };
        let winner = input(root)?;
        let parameter = input(body)?;
        scope.extend([root.pos, door.pos, body.pos]);
        Ok(Some(Self {
            branch: Branch {
                root: state_number(root)?,
                publication: state_number(body)?,
            },
            winner,
            parameter,
        }))
    }
}

fn publisher(node: &Node, topic: u64) -> bool {
    node.class == crate::schema::classes::PRESENTER_BINDING_STATE
        && node.runs_on_server()
        && node.is_networked()
        && node.literal_game_message_id() == Some(topic)
        && node
            .field("m_target")
            .and_then(|target| target.get("$"))
            .and_then(serde_json::Value::as_str)
            == Some(crate::schema::classes::OBJECTIVE_BODY_PHASE)
        && crate::schema::node_field_chain(
            node,
            &["m_target", crate::schema::fields::TARGET_INNER_REF],
        )
        .and_then(serde_json::Value::as_u64)
            == Some(1)
}

fn linked_states<'a>(
    graph: &'a Graph,
    node: &'a Node,
    plug: &str,
) -> impl Iterator<Item = &'a Node> {
    node.links(plug)
        .filter(|&(_, port)| port == "m_beginPlug")
        .filter_map(|(pos, _)| graph.node(pos?))
}

fn unique<T>(mut candidates: impl Iterator<Item = T>) -> Option<T> {
    candidates.next().filter(|_| candidates.next().is_none())
}
