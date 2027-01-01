//! Route the authored membership publication from the mode through placed volumes to live bodies.

use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::Arc,
};

use bevy_ecs::{entity::Entity, resource::Resource, world::World as EcsWorld};

use crate::{
    game_content::GameMap,
    room_primitives::MAP_ENTITY_BIT,
    room_script_world::{
        RoomScriptWorld,
        components::{RoomPublicationSubject, ScriptEnvResource},
    },
    script_expr::{self, Scope, Variable},
    script_graph::{Graph, GraphStore, Node},
    script_init::{Component, InitFault, MAX_INIT_WORK, RoomPublication, Root},
    script_wire::{Value, Variables},
    world::GAME_MODE_ENTITY,
};

type Nodes = BTreeSet<u16>;

/// Only routes that have the complete mode, placement, and body chain are mounted.
#[derive(Resource)]
pub(crate) struct RoomMembership {
    mode: PublicationComponent,
    placements: Vec<PublicationComponent>,
    mode_topic: u64,
    route: ModeRoute,
    body_topic: u64,
}

struct PublicationComponent {
    subject: Entity,
    vm: Component,
    frame: Option<u32>,
}

impl PublicationComponent {
    fn instance(&self) -> Option<u16> {
        self.vm.snapshot()?.instances.keys().next().copied()
    }

    fn start(
        ecs: &mut EcsWorld,
        graphs: &Arc<GraphStore>,
        wire: u32,
        position: Option<[f64; 3]>,
        variables: Variables,
        root: Root,
    ) -> Result<Self, InitFault> {
        let subject = ecs.spawn(RoomPublicationSubject { wire, position }).id();
        let vm = Component::start_with_public_schema(
            Arc::clone(graphs),
            wire,
            variables,
            vec![root],
            0,
            &mut RoomScriptWorld::new(ecs, subject),
            MAX_INIT_WORK,
        )?;
        Ok(Self {
            subject,
            vm,
            frame: None,
        })
    }

    fn sample(
        &mut self,
        ecs: &mut EcsWorld,
        frame: u32,
        incoming: &[RoomPublication],
        topic: u64,
    ) -> Result<Vec<RoomPublication>, InitFault> {
        let mut host = RoomScriptWorld::new(ecs, self.subject);
        self.vm.reconcile_room_publications(incoming, &mut host)?;
        if self.frame.is_none_or(|previous| frame > previous) {
            self.vm.advance_frame(frame, &mut host)?;
            self.frame = Some(frame);
        } else {
            self.vm.run_now(&mut host)?;
        }
        Ok(self
            .vm
            .room_publications(&mut host)?
            .into_iter()
            .filter(|publication| publication.message.id == topic)
            .collect())
    }
}

impl RoomMembership {
    pub(crate) fn mount(
        ecs: &mut EcsWorld,
        graphs: &Arc<GraphStore>,
        map: &GameMap,
        mode_variables: Variables,
        facts: ModeFacts,
    ) -> io::Result<Option<Self>> {
        let Some(mode_scripts) = graphs.mode_scripts(map.mode_guid) else {
            return Ok(None);
        };
        let Some(mode_graph) = mode_scripts.graph.and_then(|id| graphs.graph(id)) else {
            return Ok(None);
        };
        let Some((_, body)) = mode_scripts.teams.iter().next() else {
            return Ok(None);
        };
        let Some(body) = body
            .body
            .and_then(|id| graphs.graph(id))
            .and_then(BodyBinding::find)
        else {
            return Ok(None);
        };
        let mut placement_roots = Vec::new();
        let mut mode_topic = None;
        for placement in &map.spawn_room_script_placements {
            for binding in &placement.script_bindings {
                let Some(graph) = graphs.graph(binding.graph) else {
                    continue;
                };
                let Some((topic, nodes)) = placement_path(graph, body.topic) else {
                    continue;
                };
                if mode_topic
                    .replace(topic)
                    .is_some_and(|previous| previous != topic)
                {
                    return Ok(None);
                }
                let mut root = Root::scoped_server_only(graph.index, Arc::new(nodes));
                for (&key, value) in &binding.variables {
                    let value = script_expr::evaluate(value, &mut script_expr::EmptyContext)
                        .map_err(io::Error::other)?;
                    root.variables.insert(key, value);
                }
                placement_roots.push((placement, root));
            }
        }
        let Some(mode_topic) = mode_topic else {
            return Ok(None);
        };
        let (mode_scope, route) = match facts {
            ModeFacts::Global => {
                let Some(nodes) = startup_publication(mode_graph, mode_topic) else {
                    return Ok(None);
                };
                (nodes, ModeRoute::Global)
            }
            ModeFacts::Submap(_) => {
                let Some((nodes, input)) = stage_publication(mode_graph, mode_topic) else {
                    return Ok(None);
                };
                (nodes, ModeRoute::Submap(input))
            }
            ModeFacts::Objective(..) => {
                let Some((nodes, route)) = ObjectiveRoute::bind(mode_graph, mode_topic, map) else {
                    return Ok(None);
                };
                (nodes, ModeRoute::Objective(Box::new(route)))
            }
        };

        ecs.insert_resource(ScriptEnvResource::new(Arc::clone(graphs), map.mode_guid));
        let mut mode_root = Root::scoped_server_only(mode_graph.index, Arc::new(mode_scope));
        let mut mode_variables = mode_variables;
        for (variable, value) in route.inputs(facts) {
            match variable.scope {
                Scope::Instance => mode_root.variables.insert(variable.id, value),
                Scope::Entity => mode_variables.insert(variable.id, value),
            };
        }
        let mut mode = PublicationComponent::start(
            ecs,
            graphs,
            GAME_MODE_ENTITY,
            None,
            mode_variables,
            mode_root,
        )
        .map_err(io::Error::other)?;
        if let ModeRoute::Objective(route) = &route {
            if let Some(instance) = mode.instance() {
                let mut host = RoomScriptWorld::new(ecs, mode.subject);
                // The enclosing round graphs still run in the compatibility
                // runtime. Start the authored publication and collection roots.
                for raw in route.roots {
                    mode.vm
                        .begin_state(instance, raw, &mut host)
                        .map_err(io::Error::other)?;
                }
                mode.vm.run_now(&mut host).map_err(io::Error::other)?;
            }
        }
        let mut placements = Vec::new();
        for (placement, root) in placement_roots {
            placements.push(
                PublicationComponent::start(
                    ecs,
                    graphs,
                    MAP_ENTITY_BIT | placement.placeable,
                    Some(placement.position),
                    Variables::new(),
                    root,
                )
                .map_err(io::Error::other)?,
            );
        }
        Ok(Some(Self {
            mode,
            placements,
            mode_topic,
            route,
            body_topic: body.topic,
        }))
    }

    #[cfg(test)]
    pub(crate) fn mode_trace(&self) -> impl std::fmt::Debug + '_ {
        self.mode.vm.snapshot().map(|snapshot| {
            (
                &snapshot.diagnostics,
                snapshot
                    .instances
                    .values()
                    .map(|instance| {
                        (
                            &instance.variables,
                            instance
                                .states
                                .iter()
                                .filter(|(_, state)| state.active)
                                .map(|(index, state)| (index, state.kind))
                                .collect::<Vec<_>>(),
                        )
                    })
                    .collect::<Vec<_>>(),
            )
        })
    }

    pub(crate) fn sample(
        &mut self,
        ecs: &mut EcsWorld,
        frame: u32,
        facts: ModeFacts,
    ) -> Result<Vec<RoomPublication>, InitFault> {
        if let Some(instance) = self.mode.instance() {
            let mut host = RoomScriptWorld::new(ecs, self.mode.subject);
            for (variable, value) in self.route.inputs(facts) {
                if self.mode.vm.resolved_variable(instance, variable).as_ref() == Some(&value) {
                    continue;
                }
                match variable.scope {
                    Scope::Instance => self.mode.vm.set_instance_variable(
                        instance,
                        variable.id,
                        value,
                        &mut host,
                    )?,
                    Scope::Entity => {
                        self.mode
                            .vm
                            .set_entity_variable(variable.id, value, &mut host)?
                    }
                }
            }
        }
        let mode = self.mode.sample(ecs, frame, &[], self.mode_topic)?;
        let mut publications = Vec::new();
        for placement in &mut self.placements {
            publications.extend(placement.sample(ecs, frame, &mode, self.body_topic)?);
        }
        Ok(publications)
    }
}

/// Client-side game message emitted by a body's spawn-room prompt state
/// (`STU_BD02E168` -> `STU_38EE1100`) to show the "Press H to Change Hero"
/// UX presenter on the player's controller (`0x2951`).
const SPAWN_ROOM_PROMPT_MSG: u64 = 0x0240_0000_0000_0725;

/// A dedicated private root on the actual owner body, paced by the room clock.
pub(crate) struct BodyMembership {
    vm: Component,
    frame: u32,
    qualification: Variable,
    prompt: Option<(u32, u16)>,
}

impl BodyMembership {
    pub(crate) fn start(
        graphs: &Arc<GraphStore>,
        mode: u64,
        team: u8,
        entity: u32,
        frame: u32,
        host: &mut RoomScriptWorld<'_>,
    ) -> Result<Option<Self>, InitFault> {
        let Some(graph) = graphs
            .mode_scripts(mode)
            .and_then(|mode| mode.teams.get(&team))
            .and_then(|team| team.body)
            .and_then(|body| graphs.graph(body))
        else {
            return Ok(None);
        };
        let Some(binding) = BodyBinding::find(graph) else {
            return Ok(None);
        };
        let prompt = binding.prompt_state.map(|state| (graph.index, state));
        let mut vm = Component::start_with_public_schema(
            Arc::clone(graphs),
            entity,
            Variables::new(),
            vec![Root::scoped_server_only(
                graph.index,
                Arc::new(binding.nodes),
            )],
            frame,
            host,
            MAX_INIT_WORK,
        )?;
        // Align the first subscription with the room's sampled frame boundary.
        // Following frames can withdraw before polling the earlier branch.
        vm.advance_frame(frame, host)?;
        Ok(Some(Self {
            vm,
            frame,
            qualification: binding.qualification,
            prompt,
        }))
    }

    pub(crate) fn qualified(&self) -> bool {
        self.vm
            .snapshot()
            .and_then(|snapshot| snapshot.instances.keys().next())
            .and_then(|&instance| self.vm.resolved_variable(instance, self.qualification))
            == Some(Value::Bool(true))
    }

    /// Networked `(graph, state)` of the spawn-room hero-change prompt host
    /// (`STU_BD02E168`) while this body is qualified inside a friendly spawn room.
    pub(crate) fn spawn_room_prompt(&self) -> Option<(u32, u16)> {
        self.qualified().then_some(self.prompt).flatten()
    }

    pub(crate) fn advance(
        &mut self,
        incoming: &[RoomPublication],
        frame: u32,
        host: &mut RoomScriptWorld<'_>,
    ) -> Result<(), InitFault> {
        self.vm.reconcile_room_publications(incoming, host)?;
        if self.frame != frame {
            self.vm.advance_frame(frame, host)?;
            self.frame = frame;
        }
        Ok(())
    }
}

/// The compatibility round supplies its active authored objective or submap.
#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(crate) enum ModeFacts {
    #[default]
    Global,
    Submap(usize),
    Objective(usize, u8, u8),
}

enum ModeRoute {
    Global,
    Submap(Variable),
    Objective(Box<ObjectiveRoute>),
}

impl ModeRoute {
    fn inputs(&self, facts: ModeFacts) -> Vec<(Variable, Value)> {
        match (self, facts) {
            (Self::Submap(variable), ModeFacts::Submap(stage)) => {
                vec![(*variable, Value::Integer(stage as i64))]
            }
            (Self::Objective(route), ModeFacts::Objective(stage, attack, defend)) => {
                route.inputs(stage, [attack, defend])
            }
            _ => Vec::new(),
        }
    }
}

struct ObjectiveRoute {
    roles: [ObjectiveRole; 2],
    roots: [u16; 2],
    tags: BTreeMap<usize, [Option<u64>; 2]>,
}

struct ObjectiveRole {
    team: Variable,
    objective: Variable,
    tag_field: u32,
}

impl ObjectiveRoute {
    fn bind(graph: &Graph, topic: u64, map: &GameMap) -> Option<(Nodes, Self)> {
        // The defensive publication is a child of the attacking publication.
        let (attack, defend) = graph
            .nodes
            .iter()
            .filter(|node| is_publisher(node, topic))
            .find_map(|parent| {
                let child = children(graph, parent, "m_subgraphPlug")
                    .find(|child| is_publisher(child, topic))?;
                Some((parent, child))
            })?;
        let (attack_role, attack_filter) = ObjectiveRole::bind(graph, attack)?;
        let (defend_role, defend_filter) = ObjectiveRole::bind(graph, defend)?;
        let collection = graph
            .nodes
            .iter()
            .filter(|node| node.class == crate::schema::classes::CART_TRACKING_STATE)
            .find(|node| {
                node.field(crate::schema::fields::CART_TRACKING_PARAM_B)
                    .and_then(|field| field.get("$"))
                    .and_then(serde_json::Value::as_str)
                    == Some(crate::schema::classes::NATIVE_ON_FIRE_METRIC)
                    && node.field(crate::schema::fields::CART_TRACKING_PARAM_C)
                        == attack_filter.field(crate::schema::fields::CART_TRACKING_PARAM_B)
                    && node.field(crate::schema::fields::CART_TRACKING_PARAM_C)
                        == defend_filter.field(crate::schema::fields::CART_TRACKING_PARAM_B)
                    && children(graph, node, "m_subgraphPlug")
                        .any(|child| child.pos == attack_filter.pos)
                    && children(graph, node, "m_subgraphPlug")
                        .any(|child| child.pos == defend_filter.pos)
            })?;
        let nodes = Nodes::from([
            attack.pos,
            defend.pos,
            attack_filter.pos,
            defend_filter.pos,
            collection.pos,
        ]);
        let tags: BTreeMap<_, _> = map
            .objectives
            .iter()
            .filter_map(|objective| {
                Some((
                    usize::try_from(objective.objective?).ok()?,
                    [
                        objective
                            .attack_tag
                            .as_deref()
                            .and_then(orpheus_core::parse_guid),
                        objective
                            .defense_tag
                            .as_deref()
                            .and_then(orpheus_core::parse_guid),
                    ],
                ))
            })
            .collect();
        if tags.is_empty() || !tags.values().any(|pair| pair.iter().all(Option::is_some)) {
            return None;
        }
        Some((
            nodes,
            Self {
                roles: [attack_role, defend_role],
                roots: [collection.state?, attack.state?],
                tags,
            },
        ))
    }

    fn inputs(&self, stage: usize, teams: [u8; 2]) -> Vec<(Variable, Value)> {
        self.roles
            .iter()
            .zip(teams)
            .enumerate()
            .flat_map(|(index, (role, team))| {
                let tag = self.tags.get(&stage).and_then(|tags| tags[index]);
                let fields = tag
                    .into_iter()
                    .map(|tag| (Value::Integer(i64::from(role.tag_field)), Value::Asset(tag)))
                    .collect();
                [
                    (role.team, Value::Integer(i64::from(team))),
                    (role.objective, Value::Map(fields)),
                ]
            })
            .collect()
    }
}

impl ObjectiveRole {
    fn bind<'graph>(graph: &'graph Graph, publisher: &Node) -> Option<(Self, &'graph Node)> {
        let target = publisher.field("m_target.m_targets")?;
        let mut teams = publisher
            .field("m_params")?
            .as_array()?
            .iter()
            .filter_map(|param| {
                script_expr::lvalue(param.get("m_value")?)
                    .ok()
                    .flatten()
                    .filter(|variable| variable.scope == Scope::Entity)
            });
        let team = teams.next()?;
        if teams.next().is_some() {
            return None;
        }
        let filter = graph.nodes.iter().find(|node| {
            node.class == crate::schema::classes::CART_TRACKING_STATE
                && node.field(crate::schema::fields::CART_TRACKING_PARAM_C) == Some(target)
                && crate::schema::node_field_chain(
                    node,
                    &[
                        "m_filter",
                        crate::schema::fields::ENTITY_FILTER_OWNER_MODE,
                        "m_expression",
                        "m_opcodes",
                    ],
                ) == Some(&serde_json::json!([8, 0, 7, 1, 15, 0]))
        })?;
        let variables = crate::schema::node_field_chain(
            filter,
            &[
                "m_filter",
                crate::schema::fields::ENTITY_FILTER_OWNER_MODE,
                "m_expression",
                "m_dynamicVars",
            ],
        )?
        .as_array()?;
        let [objective, field] = variables.as_slice() else {
            return None;
        };
        let objective = script_expr::lvalue(objective).ok()??;
        let field = script_expr::lvalue(field).ok()??;
        (objective.scope == Scope::Instance).then_some((
            Self {
                team,
                objective,
                tag_field: field.id,
            },
            filter,
        ))
    }
}

fn children<'graph>(
    graph: &'graph Graph,
    node: &'graph Node,
    plug: &str,
) -> impl Iterator<Item = &'graph Node> {
    node.links(plug).filter_map(|(position, edge)| {
        (edge == "m_beginPlug")
            .then_some(position)
            .flatten()
            .and_then(|position| graph.node(position))
    })
}

struct BodyBinding {
    topic: u64,
    nodes: Nodes,
    qualification: Variable,
    prompt_state: Option<u16>,
}

impl BodyBinding {
    fn find(graph: &Graph) -> Option<Self> {
        let remote = graph.remote_positions();
        let prompt_state = (0..graph.states.len()).find_map(|raw| {
            let node = graph.state(raw)?;
            if node.class != crate::schema::classes::OBJECTIVE_OVERLAY_STATE
                || !remote.contains(&node.pos)
            {
                return None;
            }
            let sends_prompt = crate::schema::node_field_chain(
                node,
                &[
                    crate::schema::fields::SUBGRAPH_PLUG_WRAPPER,
                    crate::schema::fields::SUBGRAPH_PLUG_GRAPH,
                ],
            )
            .and_then(serde_json::Value::as_array)?
            .iter()
            .filter_map(serde_json::Value::as_u64)
            .filter_map(|child| graph.state(child as usize))
            .any(|child| {
                child.class == crate::schema::classes::PRESENTER_BINDING_STATE
                    && child.literal_game_message_id() == Some(SPAWN_ROOM_PROMPT_MSG)
            });
            sends_prompt.then(|| u16::try_from(raw).ok()).flatten()
        });
        graph
            .nodes
            .iter()
            .filter(|node| node.server_only && is_state_receiver(node))
            .find_map(|receiver| {
                let topic = receiver.literal_game_message_id()?;
                let mut nodes = from_entry(graph, receiver.pos, &["m_outPlug"], |_| false)?;
                let child_plugs = &[
                    crate::schema::fields::PRESENTER_BINDING_OUTPUT,
                    "m_trueSubgraphPlug",
                    "m_subgraphPlug",
                ];
                let allow = |node: &Node| {
                    matches!(
                        node.class.as_str(),
                        "STUStatescriptStateBooleanSwitch"
                            | crate::schema::classes::PVE_WAVE_TRIGGER
                    )
                };
                let (qualification, stack_path) = graph
                    .nodes
                    .iter()
                    .filter(|node| node.class == "STUStatescriptStateStack")
                    .find_map(|stack| {
                        Some((
                            script_expr::lvalue(stack.field("m_out_Var")?).ok()??,
                            path(graph, receiver.pos, stack.pos, child_plugs, allow)?,
                        ))
                    })?;
                let health_path = graph
                    .nodes
                    .iter()
                    .filter(|node| {
                        node.server_only && node.class == "STUStatescriptStateModifyHealth"
                    })
                    .find_map(|node| path(graph, receiver.pos, node.pos, child_plugs, allow))?;
                nodes.extend(stack_path);
                nodes.extend(health_path);
                Some(Self {
                    topic,
                    nodes,
                    qualification,
                    prompt_state,
                })
            })
    }
}

fn placement_path(graph: &Graph, topic: u64) -> Option<(u64, Nodes)> {
    let publisher = graph.nodes.iter().find(|node| is_publisher(node, topic))?;
    graph
        .nodes
        .iter()
        .filter(|node| is_state_receiver(node))
        .find_map(|receiver| {
            let mut nodes = from_entry(graph, receiver.pos, &["m_outPlug"], |_| false)?;
            nodes.extend(path(
                graph,
                receiver.pos,
                publisher.pos,
                &[
                    crate::schema::fields::PRESENTER_BINDING_OUTPUT,
                    "m_subgraphPlug",
                ],
                |node| node.class == "STUStatescriptStateTrackTargets",
            )?);
            Some((receiver.literal_game_message_id()?, nodes))
        })
}

fn startup_publication(graph: &Graph, topic: u64) -> Option<Nodes> {
    let publisher = graph.nodes.iter().find(|node| {
        is_publisher(node, topic)
            && node
                .field("m_target")
                .and_then(|field| field.get("$"))
                .and_then(serde_json::Value::as_str)
                == Some(crate::schema::classes::OBJECTIVE_BODY_PHASE)
    })?;
    from_entry(
        graph,
        publisher.pos,
        &["m_outPlug", "m_subgraphPlug"],
        |node| node.class == crate::schema::classes::PRESENTER_BINDING_STATE,
    )
}

fn stage_publication(graph: &Graph, topic: u64) -> Option<(Nodes, Variable)> {
    let publisher = graph.nodes.iter().find(|node| is_publisher(node, topic))?;
    let target = script_expr::lvalue(publisher.field("m_target.m_targets")?).ok()??;
    let nodes = from_entry(
        graph,
        publisher.pos,
        &["m_outPlug", "m_onBeginPlug"],
        |node| match node.class.as_str() {
            "STUStatescriptActionSetVar" | crate::schema::classes::RESPAWN_CANDIDATE_SELECTOR => {
                true
            }
            crate::schema::classes::MEMBERSHIP_TRANSITION_NODE => {
                node.field(crate::schema::fields::MEMBERSHIP_TRANSITION_PARAM)
                    .and_then(|operand| script_expr::lvalue(operand).ok().flatten())
                    == Some(target)
            }
            _ => false,
        },
    )?;
    let watch = nodes
        .iter()
        .filter_map(|&node| graph.node(node))
        .find(|node| node.class == crate::schema::classes::RESPAWN_CANDIDATE_SELECTOR)?;
    let input = script_expr::lvalue(watch.field(crate::schema::fields::RESPAWN_CANDIDATE_PARAM_B)?)
        .ok()??;
    (input.scope == script_expr::Scope::Instance).then_some((nodes, input))
}

fn is_publisher(node: &Node, topic: u64) -> bool {
    node.class == crate::schema::classes::PRESENTER_BINDING_STATE
        && node.runs_on_server()
        && node.literal_game_message_id() == Some(topic)
}

fn is_state_receiver(node: &Node) -> bool {
    node.class == "STUStatescriptStateGameMessageEntry" && node.runs_on_server()
}

fn from_entry(
    graph: &Graph,
    target: u16,
    plugs: &[&str],
    admit: impl Fn(&Node) -> bool + Copy,
) -> Option<Nodes> {
    graph
        .entries
        .iter()
        .flatten()
        .filter_map(|&position| graph.node(position))
        .filter(|node| node.class == "STUStatescriptEntry" && node.runs_on_server())
        .find_map(|entry| path(graph, entry.pos, target, plugs, admit))
}

pub(crate) fn path(
    graph: &Graph,
    start: u16,
    target: u16,
    plugs: &[&str],
    admit: impl Fn(&Node) -> bool,
) -> Option<Nodes> {
    let mut pending = vec![(start, Nodes::new())];
    let mut seen = Nodes::new();
    while let Some((position, mut path)) = pending.pop() {
        let Some(node) = graph.node(position).filter(|node| node.runs_on_server()) else {
            continue;
        };
        if !seen.insert(position) {
            continue;
        }
        path.insert(position);
        if position == target {
            return Some(path);
        }
        if position == start || admit(node) {
            for child in
                plugs
                    .iter()
                    .flat_map(|plug| node.links(plug))
                    .filter_map(|(child, edge)| {
                        matches!(edge, "m_beginPlug" | "m_inPlug")
                            .then_some(child)
                            .flatten()
                    })
            {
                pending.push((child, path.clone()));
            }
        }
    }
    None
}
