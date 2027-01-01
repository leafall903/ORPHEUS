//! Run the point ownership publications and the mode's owner stack.

use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

use bevy_ecs::{entity::Entity, world::World as EcsWorld};

use super::{
    CURRENT_POINT, MODE_ROOT_INSTANCE, ObjectiveStack, active_stack, synced_stack_binding,
};
use crate::{
    pvp_mode::{
        MatchPhase,
        cart_progress::push_block::{initial_assignment, linked},
    },
    room_script_world::{
        RoomScriptWorld,
        components::{RoomPublicationModeInputs, RoomPublicationSubject},
    },
    script_expr::{Scope, Variable, dynamic},
    script_graph::{Graph, Node},
    script_init::{Component, FrameAction, Instance, RoomPublication},
    script_wire::{Value, Variables},
};

pub(crate) const OWNER: Variable = Variable {
    scope: Scope::Entity,
    id: 0x1332,
};
const INPUT: Variable = Variable {
    scope: Scope::Instance,
    id: OWNER.id,
};
const POINT_OWNER: u32 = 0x0063;
const POINT_ACTIVATION: u64 = 0x0240_0000_0000_079e;
pub(super) const LOCKED: u32 = 0x27ac;
const CLOCK_RATE: Variable = Variable {
    scope: Scope::Instance,
    id: 0x2872,
};
pub(super) const POINT_INSTANCE: u16 = 1;

pub(super) struct OwnerPublisher {
    publish: u16,
    activation: u16,
    topics: [u64; 2],
    cue: u16,
    current: Option<u32>,
}

pub(crate) struct OwnerView {
    pub(crate) shared: Value,
    pub(crate) input: Value,
    pub(crate) stack: ObjectiveStack,
    pub(crate) cues: Vec<FrameAction>,
}

pub(super) fn activation_publications(
    mode: &mut Component,
    host: &mut RoomScriptWorld<'_>,
) -> io::Result<Vec<RoomPublication>> {
    mode.room_publications_for_topics(&[POINT_ACTIVATION], host)
        .map_err(io::Error::other)
}

impl OwnerPublisher {
    pub(super) fn bind(
        graph: &Graph,
        nodes: &mut BTreeSet<u16>,
        initial: &mut Variables,
    ) -> io::Result<Self> {
        let mut binding = || {
            let (publisher, publish) = synced_stack_binding(graph, OWNER, &[INPUT.id]).ok()?;
            if publisher.field("m_value").and_then(variable) != Some(INPUT) {
                return None;
            }
            let owned_receiver = |node: &Node| {
                (node.class == "STUStatescriptStateGameMessageEntry").then_some(())?;
                let stack = children(graph, node, crate::schema::fields::PRESENTER_BINDING_OUTPUT)
                    .find(|child| {
                        child.class == "STUStatescriptStateStack"
                            && child.field("m_out_Var").and_then(variable) == Some(INPUT)
                    })?;
                let cue = linked(graph, stack, "m_onBeginPlug", "m_inPlug")?;
                (cue.class == "STUStatescriptActionEffect" && cue.is_networked()).then_some(())?;
                Some((node.literal_game_message_id()?, stack.pos, cue.pos))
            };
            let mut candidates = graph.nodes.iter().filter_map(|activation| {
                if activation.class != crate::schema::classes::PRESENTER_BINDING_STATE
                    || !activation.runs_on_server()
                    || activation.literal_game_message_id() != Some(POINT_ACTIVATION)
                {
                    return None;
                }
                let first = children(graph, activation, "m_subgraphPlug")
                    .find(|node| owned_receiver(node).is_some())?;
                let second = linked(graph, first, "m_subgraphPlug", "m_beginPlug")?;
                let (topic_a, stack_a, cue) = owned_receiver(first)?;
                let (topic_b, stack_b, other_cue) = owned_receiver(second)?;
                (cue == other_cue).then_some(())?;
                let mut parents = graph.nodes.iter().filter(|node| {
                    node.class == "STUStatescriptStateStack"
                        && node.runs_on_server()
                        && children(graph, node, "m_subgraphPlug")
                            .any(|child| child.pos == activation.pos)
                });
                let parent = parents.next().filter(|_| parents.next().is_none())?;
                Some((
                    parent.state?,
                    [topic_a, topic_b],
                    cue,
                    [
                        publisher.pos,
                        parent.pos,
                        activation.pos,
                        first.pos,
                        second.pos,
                        stack_a,
                        stack_b,
                        cue,
                    ],
                ))
            });
            let (activation, topics, cue, branch) =
                candidates.next().filter(|_| candidates.next().is_none())?;
            nodes.extend(branch);
            initial.insert(INPUT.id, initial_assignment(graph, INPUT)?);
            initial.insert(CLOCK_RATE.id, initial_assignment(graph, CLOCK_RATE)?);
            Some(Self {
                publish,
                activation,
                topics,
                cue,
                current: None,
            })
        };
        binding().ok_or_else(|| io::Error::other("missing authored Control owner publication"))
    }

    pub(super) fn start(
        &self,
        mode: &mut Component,
        host: &mut RoomScriptWorld<'_>,
    ) -> io::Result<()> {
        mode.set_entity_variable(LOCKED, Value::Bool(false), host)
            .map_err(io::Error::other)?;
        mode.set_host_state_active(MODE_ROOT_INSTANCE, self.publish, true, host)
            .map_err(io::Error::other)
    }

    fn activation(
        &self,
        mode: &mut Component,
        host: &mut RoomScriptWorld<'_>,
        active: bool,
        locked: bool,
    ) -> io::Result<Option<(u32, RoomPublication)>> {
        mode.set_entity_variable(LOCKED, Value::Bool(locked), host)
            .and_then(|()| {
                mode.set_host_state_active(MODE_ROOT_INSTANCE, self.activation, active, host)
            })
            .and_then(|()| mode.run_now(host))
            .map_err(io::Error::other)?;
        let mut publications = activation_publications(mode, host)?;
        match (active, publications.pop()) {
            (false, None) => Ok(None),
            (true, Some(publication)) if publications.is_empty() => {
                let Some(Value::Entity(point)) =
                    mode.resolved_variable(MODE_ROOT_INSTANCE, CURRENT_POINT)
                else {
                    return Err(io::Error::other(
                        "Control owner activation has no current point",
                    ));
                };
                if publication.recipients.as_deref() != Some(&[point][..]) {
                    return Err(io::Error::other(
                        "Control activation addressed an unexpected point",
                    ));
                }
                Ok(Some((point, publication)))
            }
            _ => Err(io::Error::other(
                "unexpected Control activation publications",
            )),
        }
    }

    pub(super) fn sample(
        &mut self,
        ecs: &mut EcsWorld,
        mode_subject: Entity,
        mode: &mut Component,
        points: &mut BTreeMap<u32, PointOwner>,
        owner: i8,
        phase: MatchPhase,
    ) -> io::Result<Vec<RoomPublication>> {
        let activation = self.activation(
            mode,
            &mut RoomScriptWorld::new(ecs, mode_subject),
            matches!(phase, MatchPhase::Unlock | MatchPhase::Active),
            phase == MatchPhase::Unlock,
        )?;
        let selected = activation.as_ref().map(|(point, _)| *point);
        if let Some(old) = self.current.filter(|old| Some(*old) != selected) {
            points.get_mut(&old).ok_or_else(missing_point)?.sample(
                ecs,
                old,
                mode.now_ms(),
                -1,
                &[],
            )?;
        }
        let publications = if let Some((point, activation)) = activation {
            points.get_mut(&point).ok_or_else(missing_point)?.sample(
                ecs,
                point,
                mode.now_ms(),
                owner,
                &[activation],
            )?
        } else {
            Vec::new()
        };
        self.current = selected;
        Ok(publications)
    }

    pub(super) fn view(&self, mode: &Component, root: &Instance) -> io::Result<OwnerView> {
        let read = |key| {
            mode.resolved_variable(MODE_ROOT_INSTANCE, key)
                .filter(|value| matches!(value, Value::Integer(_)))
                .ok_or_else(|| io::Error::other("Control owner stack did not produce a team"))
        };
        Ok(OwnerView {
            shared: read(OWNER)?,
            input: read(INPUT)?,
            stack: active_stack(root, self.publish)?,
            cues: mode
                .snapshot()
                .ok_or_else(|| io::Error::other("missing Control owner snapshot"))?
                .frame_actions
                .iter()
                .filter(|action| {
                    action.callout.instance == MODE_ROOT_INSTANCE
                        && action.callout.position == self.cue
                })
                .cloned()
                .collect(),
        })
    }
}

pub(super) struct PointOwner {
    pub(super) vm: Component,
    pub(super) position: [f64; 3],
    pub(super) receiver: u16,
}

impl PointOwner {
    pub(super) fn bind(
        graph: &Graph,
        publishers: &OwnerPublisher,
        nodes: &mut BTreeSet<u16>,
    ) -> io::Result<u16> {
        let mut paths = graph.nodes.iter().filter_map(|receiver| {
            if !receiver.runs_on_server()
                || receiver.class != "STUStatescriptStateGameMessageEntry"
                || receiver.literal_game_message_id() != Some(POINT_ACTIVATION)
            {
                return None;
            }
            let mut paths = children(
                graph,
                receiver,
                crate::schema::fields::PRESENTER_BINDING_OUTPUT,
            )
            .filter_map(|first| {
                let second = linked(graph, first, "m_falseSubgraphPlug", "m_beginPlug")?;
                let a = linked(graph, first, "m_trueSubgraphPlug", "m_beginPlug")?;
                let b = linked(graph, second, "m_trueSubgraphPlug", "m_beginPlug")?;
                (first.class == "STUStatescriptStateBooleanSwitch"
                    && second.class == first.class
                    && [a, b]
                        .into_iter()
                        .zip(publishers.topics)
                        .all(|(node, topic)| {
                            node.class == crate::schema::classes::PRESENTER_BINDING_STATE
                                && node.literal_game_message_id() == Some(topic)
                        }))
                .then_some([
                    receiver.pos,
                    first.pos,
                    second.pos,
                    a.pos,
                    b.pos,
                ])
            });
            Some((
                receiver.state?,
                paths.next().filter(|_| paths.next().is_none())?,
            ))
        });
        let (receiver, branch) = paths
            .next()
            .filter(|_| paths.next().is_none())
            .ok_or_else(|| io::Error::other("missing authored Control point ownership branch"))?;
        nodes.extend(branch);
        Ok(receiver)
    }

    fn sample(
        &mut self,
        ecs: &mut EcsWorld,
        wire: u32,
        now_ms: u64,
        owner: i8,
        activation: &[RoomPublication],
    ) -> io::Result<Vec<RoomPublication>> {
        let subject = ecs
            .spawn((
                RoomPublicationSubject {
                    wire,
                    position: Some(self.position),
                },
                RoomPublicationModeInputs(Variables::new()),
            ))
            .id();
        let result = {
            let mut host = RoomScriptWorld::new(ecs, subject);
            self.vm
                .advance_clock(now_ms, &mut host)
                .and_then(|()| {
                    self.vm
                        .set_host_state_active(POINT_INSTANCE, self.receiver, true, &mut host)
                })
                .and_then(|()| {
                    self.vm.set_entity_variable(
                        POINT_OWNER,
                        Value::Integer(i64::from(owner)),
                        &mut host,
                    )
                })
                .and_then(|()| self.vm.reconcile_room_publications(activation, &mut host))
                .and_then(|()| self.vm.room_publications(&mut host))
        };
        ecs.despawn(subject);
        result.map_err(io::Error::other).and_then(|publications| {
            if self
                .vm
                .snapshot()
                .is_none_or(|snapshot| !snapshot.diagnostics.is_empty())
            {
                return Err(io::Error::other(format!(
                    "Control point ownership diagnostics for {wire:#x}: {:?}",
                    self.vm.snapshot().map(|snapshot| &snapshot.diagnostics)
                )));
            }
            Ok(publications)
        })
    }
}

fn missing_point() -> io::Error {
    io::Error::other("Control owner activation addressed an unbound placement")
}

fn variable(field: &serde_json::Value) -> Option<Variable> {
    dynamic(field).ok().flatten()
}

fn children<'a>(graph: &'a Graph, node: &'a Node, output: &str) -> impl Iterator<Item = &'a Node> {
    node.links(output)
        .filter(|&(_, port)| port == "m_beginPlug")
        .filter_map(|(pos, _)| graph.node(pos?))
        .filter(|node| node.runs_on_server())
}
