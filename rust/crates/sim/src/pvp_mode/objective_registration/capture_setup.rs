//! Preparation publication and placed receivers for timed capture outlines.

use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::Arc,
};

use bevy_ecs::world::World as EcsWorld;

use super::{CURRENT_OBJECTIVE, MODE_ROOT_INSTANCE, MatchPhase, state_number};
use crate::{
    game_content::MapObjective,
    pvp_mode::cart_progress::push_block::linked,
    room_primitives::MAP_ENTITY_BIT,
    room_script_world::{RoomScriptWorld, components::RoomPublicationSubject},
    script_expr::{self, EmptyContext, Scope, Variable},
    script_graph::{Graph, GraphStore, Node, asset_guid},
    script_init::{Component, MAX_INIT_WORK, RoomPublication, Root},
    script_wire::{Value, Variables},
    world::GAME_MODE_ENTITY,
};

const POINT_SETUP: u64 = 0x0240_0000_0000_079e;
const OUTLINE_PROVIDER: u64 = 0x0240_0000_0000_079f;
const LOCK_PARAMETER: u64 = 0x0a40_0000_0000_0440;
const PLACEMENT_ROOT: u16 = 1;

pub(super) struct CaptureSetup {
    prepare: u16,
    guard: u16,
    points: Vec<PlacementVm>,
    outlines: BTreeMap<u32, Outline>,
}

struct PlacementVm {
    entity: u32,
    position: Option<[f64; 3]>,
    vm: Component,
}

struct Outline {
    placement: PlacementVm,
    source: Variable,
    locked: Variable,
}

impl CaptureSetup {
    pub(super) fn bind(graph: &Graph, nodes: &mut BTreeSet<u16>) -> io::Result<Self> {
        let mut branches = graph.nodes.iter().filter_map(|prepare| {
            if !prepare.runs_on_server() || prepare.class != "STUStatescriptActionSetVar" {
                return None;
            }
            let guard = linked(graph, prepare, "m_outPlug", "m_beginPlug")?;
            if guard.class != "STUStatescriptStateBooleanSwitch" {
                return None;
            }
            let publisher = linked(graph, guard, "m_trueSubgraphPlug", "m_beginPlug")?;
            (is_publication(publisher, POINT_SETUP)
                && dynamic(publisher, "m_target.m_targets") == Some(CURRENT_OBJECTIVE))
            .then_some((prepare, guard, publisher))
        });
        let (prepare, guard, publisher) = branches
            .next()
            .filter(|_| branches.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique capture preparation publisher"))?;
        nodes.extend([prepare.pos, guard.pos, publisher.pos]);
        Ok(Self {
            prepare: prepare.pos,
            guard: state_number(guard)?,
            points: Vec::new(),
            outlines: BTreeMap::new(),
        })
    }

    pub(super) fn mount(
        &mut self,
        ecs: &mut EcsWorld,
        graphs: &Arc<GraphStore>,
        entity: u32,
        point: &MapObjective,
        initialized: Variables,
    ) -> io::Result<()> {
        let Some(outline) = point.outline.map(|id| MAP_ENTITY_BIT | id) else {
            return Ok(());
        };
        let point_graph =
            super::super::presentation::capture_point_graph(graphs, &point.script_bindings)
                .ok_or_else(|| io::Error::other("missing point preparation presenter"))?;
        let point_receiver = subscription(point_graph, POINT_SETUP)?;
        let mut trackers = point_receiver
            .links(crate::schema::fields::PRESENTER_BINDING_OUTPUT)
            .filter(|&(_, port)| port == "m_beginPlug")
            .filter_map(|(pos, _)| point_graph.node(pos?))
            .filter_map(|tracker| {
                if !tracker.runs_on_server() || tracker.class != "STUStatescriptStateTrackTargets" {
                    return None;
                }
                let publisher = linked(point_graph, tracker, "m_transitionPlug[0]", "m_beginPlug")?;
                let output = dynamic(tracker, crate::schema::fields::TRACK_TARGETS_DETONATE_VAR)?;
                (is_publication(publisher, OUTLINE_PROVIDER)
                    && dynamic(publisher, "m_target.m_targets") == Some(output))
                .then_some((tracker, publisher))
            });
        let (tracker, publisher) = trackers
            .next()
            .filter(|_| trackers.next().is_none())
            .ok_or_else(|| io::Error::other("missing unique point outline tracker"))?;
        self.points.push(PlacementVm::mount(
            ecs,
            graphs,
            (entity, Some(point.position)),
            point_graph.index,
            point_receiver,
            BTreeSet::from([point_receiver.pos, tracker.pos, publisher.pos]),
            initialized,
        )?);

        if let std::collections::btree_map::Entry::Vacant(entry) = self.outlines.entry(outline) {
            let graph = super::super::presentation::capture_outline_graph(
                graphs,
                &point.outline_script_bindings,
            )
            .ok_or_else(|| io::Error::other("missing outline preparation presenter"))?;
            let receiver = subscription(graph, OUTLINE_PROVIDER)?;
            let source = dynamic(receiver, crate::schema::fields::CAPTURE_SETUP_PARAM)
                .filter(|variable| variable.scope == Scope::Instance)
                .ok_or_else(|| io::Error::other("missing outline provider source output"))?;
            let locked = receiver
                .field("m_params")
                .and_then(|params| params.as_array())
                .and_then(|params| {
                    params.iter().find(|parameter| {
                        parameter
                            .get(crate::schema::fields::MODE_PLACEMENT_BINDING)
                            .and_then(asset_guid)
                            == Some(LOCK_PARAMETER)
                    })
                })
                .and_then(|parameter| parameter.get("m_out_Var"))
                .and_then(|operand| script_expr::dynamic(operand).ok().flatten())
                .filter(|variable| variable.scope == Scope::Instance)
                .ok_or_else(|| io::Error::other("missing outline provider lock output"))?;
            let binding = point
                .outline_script_bindings
                .iter()
                .find(|binding| binding.graph == graph.index)
                .ok_or_else(|| io::Error::other("missing outline placement variables"))?;
            let variables = binding
                .variables
                .iter()
                .map(|(&id, operand)| {
                    script_expr::evaluate(operand, &mut EmptyContext)
                        .map(|value| (id, value))
                        .map_err(io::Error::other)
                })
                .collect::<io::Result<_>>()?;
            let placement = PlacementVm::mount(
                ecs,
                graphs,
                (outline, None),
                graph.index,
                receiver,
                BTreeSet::from([receiver.pos]),
                variables,
            )?;
            entry.insert(Outline {
                placement,
                source,
                locked,
            });
        }
        Ok(())
    }

    pub(super) fn sync(
        &mut self,
        ecs: &mut EcsWorld,
        mode: &mut Component,
        phase: MatchPhase,
        previous: Option<MatchPhase>,
    ) -> io::Result<()> {
        let preparing = phase == MatchPhase::Setup;
        let was_preparing = previous == Some(MatchPhase::Setup);
        if !preparing && !was_preparing {
            return Ok(());
        }
        let publications = with_subject(ecs, GAME_MODE_ENTITY, None, |host| {
            if preparing && !was_preparing {
                if !mode
                    .run_host_action(MODE_ROOT_INSTANCE, self.prepare, host)
                    .map_err(io::Error::other)?
                {
                    return Err(io::Error::other("capture preparation action did not run"));
                }
            } else if !preparing {
                mode.set_host_state_active(MODE_ROOT_INSTANCE, self.guard, false, host)
                    .map_err(io::Error::other)?;
            }
            // The preparation action queues the guard's begin event.
            mode.run_now(host).map_err(io::Error::other)?;
            mode.room_publications_for_topics(&[POINT_SETUP], host)
                .map_err(io::Error::other)
        })?;
        let now_ms = mode
            .snapshot()
            .ok_or_else(|| io::Error::other("missing capture preparation mode snapshot"))?
            .now_ms;
        let mut providers = Vec::new();
        for point in &mut self.points {
            point.reconcile(ecs, now_ms, &publications, Some(&mut providers))?;
        }
        for outline in self.outlines.values_mut() {
            outline.placement.reconcile(ecs, now_ms, &providers, None)?;
        }
        Ok(())
    }

    pub(super) fn outline_lock(&self, entity: u32, point: u32) -> Option<bool> {
        let outline = self.outlines.get(&entity)?;
        let vm = &outline.placement.vm;
        if vm.resolved_variable(PLACEMENT_ROOT, outline.source) != Some(Value::Entity(point)) {
            return None;
        }
        match vm.resolved_variable(PLACEMENT_ROOT, outline.locked)? {
            Value::Bool(locked) => Some(locked),
            _ => None,
        }
    }
}

impl PlacementVm {
    fn mount(
        ecs: &mut EcsWorld,
        graphs: &Arc<GraphStore>,
        (entity, position): (u32, Option<[f64; 3]>),
        graph: u32,
        receiver: &Node,
        nodes: BTreeSet<u16>,
        variables: Variables,
    ) -> io::Result<Self> {
        let state = state_number(receiver)?;
        let mut root = Root::scoped(PLACEMENT_ROOT, graph, Arc::new(nodes));
        root.variables = variables;
        let vm = with_subject(ecs, entity, position, |host| {
            let mut vm = Component::start_with_public_schema(
                Arc::clone(graphs),
                entity,
                Variables::new(),
                vec![root],
                0,
                host,
                MAX_INIT_WORK,
            )
            .map_err(io::Error::other)?;
            vm.set_host_state_active(PLACEMENT_ROOT, state, true, host)
                .map_err(io::Error::other)?;
            check(&vm, entity)?;
            Ok(vm)
        })?;
        Ok(Self {
            entity,
            position,
            vm,
        })
    }

    fn reconcile(
        &mut self,
        ecs: &mut EcsWorld,
        now_ms: u64,
        publications: &[RoomPublication],
        outgoing: Option<&mut Vec<RoomPublication>>,
    ) -> io::Result<()> {
        with_subject(ecs, self.entity, self.position, |host| {
            self.vm
                .advance_clock(now_ms, host)
                .and_then(|()| self.vm.reconcile_room_publications(publications, host))
                .map_err(io::Error::other)?;
            if let Some(outgoing) = outgoing {
                outgoing.extend(
                    self.vm
                        .room_publications_for_topics(&[OUTLINE_PROVIDER], host)
                        .map_err(io::Error::other)?,
                );
            }
            check(&self.vm, self.entity)
        })
    }
}

fn check(vm: &Component, entity: u32) -> io::Result<()> {
    let snapshot = vm.snapshot().ok_or_else(|| {
        io::Error::other(format!("missing preparation snapshot for {entity:#010x}"))
    })?;
    if snapshot.diagnostics.is_empty() {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "preparation diagnostics for {entity:#010x}: {:?}",
        snapshot.diagnostics,
    )))
}

fn with_subject<T>(
    ecs: &mut EcsWorld,
    wire: u32,
    position: Option<[f64; 3]>,
    run: impl FnOnce(&mut RoomScriptWorld<'_>) -> io::Result<T>,
) -> io::Result<T> {
    let subject = ecs.spawn(RoomPublicationSubject { wire, position }).id();
    let result = run(&mut RoomScriptWorld::new(ecs, subject));
    ecs.despawn(subject);
    result
}

fn subscription(graph: &Graph, topic: u64) -> io::Result<&Node> {
    let mut receivers = graph.nodes.iter().filter(|node| {
        node.runs_on_server()
            && node.class == "STUStatescriptStateGameMessageEntry"
            && node.literal_game_message_id() == Some(topic)
    });
    receivers
        .next()
        .filter(|_| receivers.next().is_none())
        .ok_or_else(|| {
            io::Error::other(format!("missing unique placement subscription {topic:#x}"))
        })
}

fn is_publication(node: &Node, topic: u64) -> bool {
    node.class == crate::schema::classes::PRESENTER_BINDING_STATE
        && node.literal_game_message_id() == Some(topic)
}

fn dynamic(node: &Node, path: &str) -> Option<Variable> {
    script_expr::dynamic(node.field(path)?).ok().flatten()
}
