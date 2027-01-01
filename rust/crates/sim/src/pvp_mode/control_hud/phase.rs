//! Scoped publication and reception of the authored mode phase HUD.

use std::{collections::BTreeSet, io, sync::Arc};

use super::{Inputs, MODE_ROOT_INSTANCE, active_stack, synced_stack_binding};
use crate::{
    pvp_mode::{
        BODY_PHASE_TOPIC, BODY_ROUND_ENDED_TOPIC, MatchPhase,
        objective_registration::ObjectiveStack,
    },
    room_script_world::RoomScriptWorld,
    script_expr::{Scope, Variable, dynamic},
    script_graph::{Graph, GraphStore, Node, graph_asset_index},
    script_init::{Component, RoomPublication, Root, StateKind},
    script_wire::{Value, Variables},
};

const RECEIVER: u16 = 2;
const WAITING: u64 = 0x0240_0000_0000_0700;
const ASSEMBLE: u64 = 0x0240_0000_0000_0692;
const SETUP: u64 = 0x0240_0000_0000_0701;
const ACTIVE: u64 = 0x0240_0000_0000_0694;
const COMPLETE: u64 = 0x0240_0000_0000_0695;
const DOOR_PHASE: u64 = 0x0240_0000_0000_0702;
const SCOREBOARD_PERMISSION: u64 = 0x0240_0000_0000_06df;

const PROVIDERS: [(u64, Option<u64>); 6] = [
    (WAITING, Some(BODY_PHASE_TOPIC)),
    (ASSEMBLE, None),
    (SETUP, None),
    (ACTIVE, Some(BODY_PHASE_TOPIC)),
    (ACTIVE, Some(BODY_ROUND_ENDED_TOPIC)),
    (COMPLETE, Some(BODY_ROUND_ENDED_TOPIC)),
];
const CLOCK: u32 = 0x0517;
const WINNER: u32 = 0x1d65;
pub(in crate::pvp_mode) const ROUND_END_SCALE: Variable = Variable {
    scope: Scope::Instance,
    id: 0x22fc,
};
pub(in crate::pvp_mode) const MODE_PHASE: Variable = Variable {
    scope: Scope::Entity,
    id: 0x003b,
};
const MODE_PHASE_INPUT: Variable = Variable {
    scope: Scope::Instance,
    id: MODE_PHASE.id,
};

const FLAGS: [(u64, u32); 5] = [
    (WAITING, 0x4c49),
    (ASSEMBLE, 0x4c48),
    (SETUP, 0x2f51),
    (ACTIVE, 0x4c47),
    (COMPLETE, 0x4c46),
];

pub(super) struct PhaseHud {
    publishers: [PhasePublisher; 6],
    receivers: PhaseReceivers,
    attachment: u16,
    phase_stack: u16,
    pub(super) slow_state: u16,
    pub(super) slow_wait: u16,
    active: Option<usize>,
}

#[derive(Clone, Copy, Default)]
struct PhasePublisher {
    entry: u16,
    provider: u16,
    scoreboard_permission: Option<u16>,
    body: Option<(u64, u16)>,
}

pub(super) struct PhasePublications {
    pub(super) hud: Vec<RoomPublication>,
    pub(super) body: Option<RoomPublication>,
}

pub(in crate::pvp_mode) struct PhaseHudView {
    pub(in crate::pvp_mode) attachment: u16,
    pub(in crate::pvp_mode) provider: u16,
    pub(in crate::pvp_mode) body_publication: Option<u16>,
    pub(in crate::pvp_mode) slow_state: u16,
    pub(in crate::pvp_mode) slowing: bool,
    pub(in crate::pvp_mode) round_end_scale: Value,
    pub(in crate::pvp_mode) scoreboard_permission: Option<u16>,
    pub(in crate::pvp_mode) registration: u16,
    pub(in crate::pvp_mode) stack: ObjectiveStack,
    pub(in crate::pvp_mode) phase_stack: ObjectiveStack,
    pub(in crate::pvp_mode) mode_phase: Value,
    pub(in crate::pvp_mode) mode_phase_input: Value,
    pub(in crate::pvp_mode) flags: Variables,
    pub(in crate::pvp_mode) receiver_inputs: Variables,
}

fn phase_publications(
    mode: &mut Component,
    host: &mut RoomScriptWorld<'_>,
) -> io::Result<Vec<RoomPublication>> {
    let [waiting, assemble, setup, active, complete] = FLAGS.map(|(topic, _)| topic);
    mode.room_publications_for_topics(
        &[
            waiting,
            assemble,
            setup,
            active,
            complete,
            BODY_PHASE_TOPIC,
            BODY_ROUND_ENDED_TOPIC,
        ],
        host,
    )
    .map_err(io::Error::other)
}

impl PhaseHud {
    pub(super) fn bind(
        graph: &Graph,
        graphs: &GraphStore,
        mode_scope: &mut BTreeSet<u16>,
    ) -> io::Result<(Self, Root)> {
        let missing = || io::Error::other("missing or ambiguous authored Control phase HUD");
        let (phase_stack, phase_state) =
            synced_stack_binding(graph, MODE_PHASE, &[MODE_PHASE_INPUT.id])?;
        if phase_stack
            .field("m_value")
            .and_then(|value| dynamic(value).ok().flatten())
            != Some(MODE_PHASE_INPUT)
        {
            return Err(missing());
        }
        mode_scope.insert(phase_stack.pos);
        let (entry, initializer) = unique(graph.entries.iter().flatten().filter_map(|&pos| {
            let entry = graph
                .node(pos)
                .filter(|node| node.class == "STUStatescriptEntry" && node.runs_on_server())?;
            let initializer = unique(
                entry
                    .links("m_outPlug")
                    .filter(|&(_, port)| port == "m_inPlug")
                    .filter_map(|(pos, _)| graph.node(pos?))
                    .filter(|node| {
                        node.class == "STUStatescriptActionSetVar"
                            && node.runs_on_server()
                            && node
                                .field("m_out_Var")
                                .and_then(|value| dynamic(value).ok().flatten())
                                == Some(ROUND_END_SCALE)
                    }),
            )?;
            Some((entry, initializer))
        }))
        .ok_or_else(missing)?;
        mode_scope.extend([entry.pos, initializer.pos]);
        let (slow_wait, slow) = unique(
            graph
                .nodes
                .iter()
                .filter(|node| node.runs_on_server() && node.class == "STUStatescriptStateWait")
                .flat_map(|wait| {
                    linked_states(graph, wait, "m_subgraphPlug").map(move |node| (wait, node))
                })
                .filter(|(_, node)| {
                    node.class == crate::schema::classes::CONTROL_HUD_PHASE
                        && node.is_networked()
                        && node
                            .field(crate::schema::fields::CONTROL_HUD_PHASE_PARAM)
                            .and_then(|value| dynamic(value).ok().flatten())
                            == Some(ROUND_END_SCALE)
                }),
        )
        .ok_or_else(missing)?;
        mode_scope.extend([slow_wait.pos, slow.pos]);
        let mut publishers = [PhasePublisher::default(); PROVIDERS.len()];
        for (binding, (topic, child_topic)) in publishers.iter_mut().zip(PROVIDERS) {
            let publisher = unique(graph.nodes.iter().filter(|node| {
                node.class == crate::schema::classes::PRESENTER_BINDING_STATE
                    && node.runs_on_server()
                    && node.is_networked()
                    && node.literal_game_message_id() == Some(topic)
                    && node
                        .field(crate::schema::fields::PHASE_VOICE_PARAM)
                        .and_then(serde_json::Value::as_u64)
                        == Some(1)
                    && child_topic.is_none_or(|topic| body_publisher(graph, node, topic).is_some())
            }))
            .ok_or_else(missing)?;
            *binding =
                bind_publisher(graph, publisher, child_topic, mode_scope).ok_or_else(missing)?;
        }
        let (attachment, receiver, receivers, scope) =
            unique(graph.nodes.iter().filter_map(|node| {
                if !node.runs_on_server() {
                    return None;
                }
                let receiver = node
                    .subscript_graph_asset()
                    .and_then(graph_asset_index)
                    .and_then(|index| graphs.graph(index))?;
                let (receivers, scope) = receiver_scope(receiver)?;
                Some((node.state?, receiver, receivers, scope))
            }))
            .ok_or_else(missing)?;
        Ok((
            Self {
                publishers,
                receivers,
                attachment,
                phase_stack: phase_state,
                slow_state: slow.state.ok_or_else(missing)?,
                slow_wait: slow_wait.state.ok_or_else(missing)?,
                active: None,
            },
            // Other paths on the child are still hosted by the room and client. Build
            // only these subscriptions and keep the attachment in the wire view.
            Root::scoped(RECEIVER, receiver.index, Arc::new(scope)),
        ))
    }

    pub(super) fn sample(
        &mut self,
        mode: &mut Component,
        mut host: RoomScriptWorld<'_>,
        input: Inputs,
    ) -> io::Result<PhasePublications> {
        // The compatibility round supplies the authored phase switch index.
        let index = match input.phase {
            MatchPhase::Waiting => 0,
            MatchPhase::Assemble => 1,
            MatchPhase::Setup => 2,
            MatchPhase::Unlock | MatchPhase::Active => 3,
            MatchPhase::RoundEnd => 4,
            MatchPhase::Complete if input.winner.is_none() => 4,
            MatchPhase::Complete => 5,
        };
        let body_binding = self.publishers[index].body;
        if let Some((topic, _)) = body_binding {
            host = host.with_synchronized_publication(topic);
        }
        let host = &mut host;
        if input.phase == MatchPhase::Assemble {
            mode.set_entity_variable(CLOCK, Value::Float(f64::from(input.assembly_seconds)), host)
                .map_err(io::Error::other)?;
        }
        let winner = input
            .winner
            .map_or(Value::Null, |team| Value::Integer(i64::from(team)));
        mode.set_instance_variable(MODE_ROOT_INSTANCE, WINNER, winner, host)
            .map_err(io::Error::other)?;
        if self.active != Some(index) {
            mode.set_instance_variable(
                MODE_ROOT_INSTANCE,
                MODE_PHASE_INPUT.id,
                Value::Integer(index as i64),
                host,
            )
            .map_err(io::Error::other)?;
            if let Some(old) = self.active {
                mode.set_host_state_active(
                    MODE_ROOT_INSTANCE,
                    self.publishers[old].entry,
                    false,
                    host,
                )
                .map_err(io::Error::other)?;
            } else {
                mode.set_host_state_active(MODE_ROOT_INSTANCE, self.phase_stack, true, host)
                    .map_err(io::Error::other)?;
            }
            mode.set_host_state_active(
                MODE_ROOT_INSTANCE,
                self.publishers[index].entry,
                true,
                host,
            )
            .map_err(io::Error::other)?;
            // Beginning the scoped parent queues its child starts for this frame.
            mode.run_now(host).map_err(io::Error::other)?;
            self.active = Some(index);
        }
        let mut publications = phase_publications(mode, host)?;
        let mut body = None;
        let mut duplicate_body = false;
        publications.retain(|row| {
            if matches!(row.message.id, BODY_PHASE_TOPIC | BODY_ROUND_ENDED_TOPIC) {
                duplicate_body |= body.replace(row.clone()).is_some();
            }
            FLAGS.iter().any(|&(topic, _)| topic == row.message.id)
        });
        if duplicate_body
            || body.as_ref().map(|row| row.message.id) != body_binding.map(|(topic, _)| topic)
        {
            return Err(io::Error::other(
                "unexpected Control body phase publication",
            ));
        }
        if publications.len() != 1 {
            return Err(io::Error::other(format!(
                "expected one authored Control phase publication in {:?}, found {}",
                input.phase,
                publications.len()
            )));
        }
        Ok(PhasePublications {
            hud: publications,
            body,
        })
    }

    pub(super) fn view(&self, mode: &Component) -> io::Result<PhaseHudView> {
        let missing = || io::Error::other("Control phase HUD receiver did not start");
        let PhasePublisher {
            provider,
            scoreboard_permission,
            body,
            ..
        } = self.publishers[self.active.ok_or_else(missing)?];
        let snapshot = mode.snapshot().ok_or_else(missing)?;
        let source = snapshot
            .instances
            .get(&MODE_ROOT_INSTANCE)
            .ok_or_else(missing)?;
        let Some(StateKind::PersistentSend(topic)) = source
            .states
            .get(&provider)
            .filter(|state| state.active)
            .map(|state| state.kind)
        else {
            return Err(missing());
        };
        let active_permission = source.states.iter().filter_map(|(&state, row)| {
            (row.active && row.kind == StateKind::PersistentSend(SCOREBOARD_PERMISSION))
                .then_some(state)
        });
        if !active_permission.eq(scoreboard_permission) {
            return Err(io::Error::other(
                "unexpected Control scoreboard publication",
            ));
        }
        let active_body =
            source
                .states
                .iter()
                .filter_map(|(&state, row)| match row.kind {
                    StateKind::PersistentSend(
                        topic @ (BODY_PHASE_TOPIC | BODY_ROUND_ENDED_TOPIC),
                    ) if row.active => Some((topic, state)),
                    _ => None,
                });
        if !active_body.eq(body) {
            return Err(io::Error::other("unexpected Control body phase state"));
        }
        let index = FLAGS
            .iter()
            .position(|&(id, _)| id == topic)
            .ok_or_else(missing)?;
        let (registration, stack) = self.receivers[index];
        let receiver = snapshot.instances.get(&RECEIVER).ok_or_else(missing)?;
        if !receiver
            .states
            .get(&registration)
            .is_some_and(|state| state.active && state.kind == StateKind::ForCode)
        {
            return Err(missing());
        }
        let flags = FLAGS
            .into_iter()
            .map(|(_, id)| {
                let value = mode.resolved_variable(
                    RECEIVER,
                    Variable {
                        scope: Scope::Entity,
                        id,
                    },
                );
                (id, Value::Bool(value == Some(Value::Bool(true))))
            })
            .collect();
        let receiver_inputs = if topic == COMPLETE {
            let winner = mode
                .resolved_variable(
                    RECEIVER,
                    Variable {
                        scope: Scope::Instance,
                        id: WINNER,
                    },
                )
                .filter(|value| matches!(value, Value::Integer(_)))
                .ok_or_else(missing)?;
            Variables::from([(WINNER, winner)])
        } else {
            Variables::new()
        };
        let read_phase = |variable| {
            mode.resolved_variable(MODE_ROOT_INSTANCE, variable)
                .filter(|value| matches!(value, Value::Integer(_) | Value::Float(_)))
                .ok_or_else(missing)
        };
        Ok(PhaseHudView {
            attachment: self.attachment,
            provider,
            scoreboard_permission,
            body_publication: body.map(|(_, state)| state),
            slow_state: self.slow_state,
            slowing: source.states.get(&self.slow_state).is_some_and(|row| {
                row.active && matches!(row.kind, StateKind::CinematicTimeScale { .. })
            }),
            round_end_scale: read_phase(ROUND_END_SCALE)?,
            registration,
            stack: active_stack(receiver, stack)?,
            phase_stack: active_stack(source, self.phase_stack)?,
            mode_phase: read_phase(MODE_PHASE)?,
            mode_phase_input: read_phase(MODE_PHASE_INPUT)?,
            flags,
            receiver_inputs,
        })
    }
}

fn bind_publisher(
    graph: &Graph,
    publisher: &Node,
    body_topic: Option<u64>,
    scope: &mut BTreeSet<u16>,
) -> Option<PhasePublisher> {
    let is_permission = |node: &&Node| {
        node.runs_on_server()
            && is_networked_publication(node)
            && node.literal_game_message_id() == Some(SCOREBOARD_PERMISSION)
    };
    let mut permission_branches = graph.nodes.iter().filter(is_permission).filter_map(|node| {
        if linked_states(graph, node, "m_subgraphPlug").any(|child| child.pos == publisher.pos) {
            Some((node, node))
        } else if linked_states(graph, publisher, "m_subgraphPlug")
            .any(|child| child.pos == node.pos)
        {
            Some((publisher, node))
        } else {
            None
        }
    });
    let (entry, scoreboard_permission) =
        if let Some((entry, permission)) = permission_branches.next() {
            if permission_branches.next().is_some() {
                return None;
            }
            scope.insert(permission.pos);
            (entry, Some(permission.state?))
        } else {
            (publisher, None)
        };
    let body = if let Some(topic) = body_topic {
        let (node, parent) = body_publisher(graph, publisher, topic)?;
        if let Some(parent) = parent {
            scope.insert(parent.pos);
        }
        scope.insert(node.pos);
        Some((topic, node.state?))
    } else {
        None
    };
    scope.insert(publisher.pos);
    Some(PhasePublisher {
        entry: entry.state?,
        provider: publisher.state?,
        scoreboard_permission,
        body,
    })
}

fn body_publisher<'a>(
    graph: &'a Graph,
    publisher: &'a Node,
    topic: u64,
) -> Option<(&'a Node, Option<&'a Node>)> {
    let matches_topic = |node: &&Node| {
        node.runs_on_server()
            && is_networked_publication(node)
            && node.literal_game_message_id() == Some(topic)
    };
    let children = || linked_states(graph, publisher, "m_subgraphPlug");
    let direct = children().filter(matches_topic).map(|node| (node, None));
    // At match completion the authored body publication belongs to the door phase.
    let nested = children()
        .filter(|node| node.runs_on_server() && node.literal_game_message_id() == Some(DOOR_PHASE))
        .flat_map(|parent| {
            linked_states(graph, parent, "m_subgraphPlug")
                .filter(matches_topic)
                .map(move |node| (node, Some(parent)))
        });
    unique(direct.chain(nested))
}

fn is_networked_publication(node: &Node) -> bool {
    node.class == crate::schema::classes::PRESENTER_BINDING_STATE
        && node.is_networked()
        && node.remote >= 0
}

type PhaseReceivers = [(u16, u16); FLAGS.len()];

fn receiver_scope(graph: &Graph) -> Option<(PhaseReceivers, BTreeSet<u16>)> {
    let mut listeners = BTreeSet::new();
    let mut scope = BTreeSet::new();
    let mut states = [(0, 0); FLAGS.len()];
    for (index, (topic, id)) in FLAGS.into_iter().enumerate() {
        let listener = unique(graph.nodes.iter().filter(|node| {
            node.class == "STUStatescriptStateGameMessageEntry"
                && node.runs_on_server()
                && node.is_networked()
                && node.literal_game_message_id() == Some(topic)
        }))?;
        let children = || {
            linked_states(
                graph,
                listener,
                crate::schema::fields::PRESENTER_BINDING_OUTPUT,
            )
            .filter(|node| node.is_networked())
        };
        let registration = unique(
            children()
                .filter(|node| node.class == crate::schema::classes::CONTROL_APPEARANCE_PROVIDER),
        )?;
        let stack = unique(children().filter(|node| {
            node.class == "STUStatescriptStateStack"
                && node
                    .field("m_out_Var")
                    .and_then(|value| dynamic(value).ok().flatten())
                    == Some(Variable {
                        scope: Scope::Entity,
                        id,
                    })
        }))?;
        states[index] = (registration.state?, stack.state?);
        listeners.insert(listener.pos);
        scope.extend([listener.pos, registration.pos, stack.pos]);
    }
    let entry = unique(graph.entries.iter().flatten().filter_map(|&pos| {
        let entry = graph.node(pos)?;
        (entry.class == "STUStatescriptEntry"
            && entry.runs_on_server()
            && listeners.is_subset(
                &linked_states(graph, entry, "m_outPlug")
                    .map(|node| node.pos)
                    .collect(),
            ))
        .then_some(entry)
    }))?;
    scope.insert(entry.pos);
    Some((states, scope))
}

pub(super) fn linked_states<'a>(
    graph: &'a Graph,
    node: &'a Node,
    output: &str,
) -> impl Iterator<Item = &'a Node> {
    node.links(output)
        .filter(|&(_, port)| port == "m_beginPlug")
        .filter_map(|(pos, _)| graph.node(pos?))
        .filter(|node| node.runs_on_server())
}

fn unique<T>(mut matches: impl Iterator<Item = T>) -> Option<T> {
    matches.next().filter(|_| matches.next().is_none())
}

#[cfg(test)]
#[test]
fn control_phase_and_activation_sample_disjoint_publication_topics() {
    use super::{MAX_INIT_WORK, RoomPublicationSubject, ownership::activation_publications};
    use bevy_ecs::world::World;
    use serde_json::{Value as Json, json};

    let contract: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/control-publication-scope-v1.json"
    )))
    .unwrap();
    assert_eq!(contract["schema_version"], 1);
    assert_eq!(contract["case_id"], "control-publication-scope-v1");
    let input = &contract["input"];
    let source: u32 = serde_json::from_value(input["source"].clone()).unwrap();
    let topics = input["topics"].as_array().unwrap();
    let states: Vec<_> = (1..=topics.len()).collect();
    let links: Vec<_> = states
        .iter()
        .map(|pos| json!([pos, "m_beginPlug"]))
        .collect();
    let mut nodes = vec![json!({
        "pos":0,"uid":0,"rid":0,"remote":-1,"state":null,"class":"STUStatescriptEntry",
        "client_only":false,"server_only":false,
        "fields":{"m_outPlug":{"$":"STUStatescriptOutputPlug","links":links}}
    })];
    for (pos, topic) in states.iter().copied().zip(topics) {
        nodes.push(json!({
            "pos":pos,"uid":pos,"rid":pos,"remote":-1,"state":pos-1,"class":"STU_38EE1100",
            "client_only":false,"server_only":false,
            "fields":{
                "m_2BBEEAB8":1,"m_67FD6A60":0,"m_gameMessage":{"m_gameMessage":topic},
                "m_target":{"$":"STU_1D719351","m_111E4A0E":0,"m_1199BFE0":0,"m_6A8DB059":1},
                "m_params":[]
            }
        }));
    }
    let bundle = json!({
        "version":1,"bodies":{},"missing":[],"graphs":[{
            "index":1,"items":nodes.len(),"nodes":nodes,"states":states,"entries":[0],
            "remote":[],"sync_vars":[],"containers":{},"unknown_nodes":[],"fields":{},
            "header":{"m_nodesBitCount":4,"m_statesBitCount":4,"m_remoteSyncNodesBitCount":4,"m_syncVarsBitCount":4}
        }]
    });
    let graphs = GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap();
    let mut ecs = World::new();
    let subject = ecs
        .spawn(RoomPublicationSubject {
            wire: source,
            position: None,
        })
        .id();
    let mut host = RoomScriptWorld::new(&mut ecs, subject);
    let mut mode = Component::start(
        Arc::new(graphs),
        source,
        Variables::new(),
        vec![Root::new(MODE_ROOT_INSTANCE, 1)],
        0,
        &mut host,
        MAX_INIT_WORK,
    )
    .unwrap();
    let ids = |rows: Vec<RoomPublication>| {
        Json::Array(
            rows.into_iter()
                .map(|row| Json::String(format!("0x{:016X}", row.message.id)))
                .collect(),
        )
    };
    assert_eq!(
        ids(mode.room_publications(&mut host).unwrap()),
        input["topics"]
    );
    assert_eq!(
        ids(phase_publications(&mut mode, &mut host).unwrap()),
        contract["expected"]["phase"]
    );
    assert_eq!(
        ids(activation_publications(&mut mode, &mut host).unwrap()),
        contract["expected"]["activation"]
    );
    assert!(mode.snapshot().unwrap().diagnostics.is_empty());
}
