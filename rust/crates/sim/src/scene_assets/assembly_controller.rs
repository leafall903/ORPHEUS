//! Execute the mode's first assembly broadcasts and its controller assignment.

use super::PreparedScene;
mod doors;
use crate::{
    game_controller::CURRENT_HERO,
    pvp_mode::MatchPhase,
    room_script_world::{RoomScriptWorld, components::RoomPublicationSubject},
    script_expr::{Scope, Variable, dynamic, lvalue},
    script_graph::{Graph, Node},
    script_init::{Component, MAX_INIT_WORK, RoomMessage, Root},
    script_wire::{Value, Variables},
    world::GAME_MODE_ENTITY,
};
use std::{collections::BTreeSet, io, sync::Arc};

const ROOT: u16 = 1;
const ROUND_INDEX: u32 = 7901;
const RESET_DOOR: u64 = 0x0240_0000_0000_093b;
const SELECTION: Variable = Variable {
    scope: Scope::Entity,
    id: CURRENT_HERO,
};

impl PreparedScene {
    /// Sample the opening edge after the compatibility room supplies its phase.
    pub fn first_assembly_controller_message(
        &mut self,
        previous: MatchPhase,
    ) -> io::Result<Option<RoomMessage>> {
        Ok(self.first_assembly_broadcasts(previous)?.into_iter().next())
    }

    fn first_assembly_broadcasts(&mut self, previous: MatchPhase) -> io::Result<Vec<RoomMessage>> {
        let messages = self.collect_assembly_broadcasts(previous)?;
        if let Some(reset) = messages.get(1) {
            let at = self
                .custom_mode
                .as_ref()
                .and_then(|mode| mode.start.assembly_ends())
                .ok_or_else(|| io::Error::other("missing assembly start"))?
                .saturating_sub(crate::pvp_mode::ASSEMBLY_TIME);
            doors::deliver(self, reset, at)?;
        }
        Ok(messages)
    }

    fn collect_assembly_broadcasts(
        &mut self,
        previous: MatchPhase,
    ) -> io::Result<Vec<RoomMessage>> {
        if previous != MatchPhase::Waiting
            || self.selected_phase() != Some(MatchPhase::Assemble)
            || !self.has_objective_presenter()
        {
            return Ok(Vec::new());
        }
        let Some(mode) = &self.custom_mode else {
            return Ok(Vec::new());
        };
        let graphs = &mode.graphs;
        let Some(scripts) = graphs.mode_scripts(self.map.mode_guid) else {
            return Ok(Vec::new());
        };
        let Some(graph) = scripts.graph.and_then(|id| graphs.graph(id)) else {
            return Ok(Vec::new());
        };
        let assembly_case = format!(
            "{}[{}]",
            crate::schema::fields::OBJECTIVE_HEADING_ASSET,
            MatchPhase::Assemble as u8
        );
        let mut routes = graph.nodes.iter().filter_map(|switch| {
            if switch.class != crate::schema::classes::SOUND_EFFECT_CALLOUT
                || !switch.runs_on_server()
                || switch
                    .field(crate::schema::fields::MESSAGE_CONTROLLER_PARAM)
                    .and_then(serde_json::Value::as_u64)
                    != Some(1)
            {
                return None;
            }
            let phase =
                dynamic(switch.field(crate::schema::fields::ASSEMBLY_EFFECT_ASSET)?).ok()??;
            if phase.scope != Scope::Instance {
                return None;
            }
            let (send, topic) = actions(graph, switch, &assembly_case).find_map(|send| {
                if send.class != crate::schema::classes::MESSAGE_DISPATCH_STATE {
                    return None;
                }
                let topic = send.literal_game_message_id()?;
                scripts
                    .teams
                    .values()
                    .any(|team| {
                        team.controller
                            .and_then(|id| graphs.graph(id))
                            .is_some_and(|controller| selection_entry(controller, topic).is_some())
                    })
                    .then_some((send, topic))
            })?;
            Some((switch.pos, switch.state?, phase, send, topic))
        });
        let Some((switch, state, phase, send, topic)) = routes.next() else {
            return Ok(Vec::new());
        };
        if routes.next().is_some() {
            return Err(io::Error::other(
                "ambiguous authored assembly controller broadcast",
            ));
        }

        let mut resets = actions(graph, send, "m_outPlug").filter(|action| {
            action.class == crate::schema::classes::MESSAGE_DISPATCH_STATE
                && action.literal_game_message_id() == Some(RESET_DOOR)
        });
        let reset = resets.next();
        if resets.next().is_some() {
            return Err(io::Error::other("ambiguous assembly door broadcast"));
        }
        let mut nodes = BTreeSet::from([switch, send.pos]);
        if let Some(reset) = reset {
            nodes.insert(reset.pos);
        }
        let mut root = Root::scoped(ROOT, graph.index, Arc::new(nodes));
        if reset.is_some() {
            // This edge is the first round only. The graph computes the
            // broadcast parameter from its instance-local round counter.
            root.variables.insert(ROUND_INDEX, Value::Integer(0));
        }
        let ecs = &mut self.simulation.world;
        let subject = ecs
            .spawn(RoomPublicationSubject {
                wire: GAME_MODE_ENTITY,
                position: None,
            })
            .id();
        let mut outgoing = Vec::new();
        let result = (|| {
            let mut host =
                RoomScriptWorld::new(ecs, subject).with_placement_dispatches(&mut outgoing);
            let mut vm = Component::start_with_public_schema(
                Arc::clone(graphs),
                GAME_MODE_ENTITY,
                mode.variables.clone(),
                vec![root],
                0,
                &mut host,
                MAX_INIT_WORK,
            )
            .map_err(io::Error::other)?;
            vm.set_instance_variable(
                ROOT,
                phase.id,
                Value::Integer(MatchPhase::Assemble as i64),
                &mut host,
            )
            .and_then(|()| vm.set_host_state_active(ROOT, state, true, &mut host))
            .map_err(io::Error::other)?;
            check(&vm)
        })();
        ecs.despawn(subject);
        result?;
        let expected = std::iter::once(topic).chain(reset.map(|_| RESET_DOOR));
        if !outgoing.iter().map(|event| event.message.id).eq(expected)
            || outgoing
                .iter()
                .any(|event| event.source.entity != GAME_MODE_ENTITY || event.target.is_some())
            || !outgoing[0].message.parameters.is_empty()
        {
            return Err(io::Error::other(
                "invalid authored assembly broadcast sequence",
            ));
        }
        Ok(outgoing.into_iter().map(|event| event.message).collect())
    }

    pub(crate) fn controller_selection_after_assembly_message(
        &mut self,
        team: u8,
        owner: u32,
        selection: Option<u64>,
        message: &RoomMessage,
    ) -> io::Result<Option<u64>> {
        let Some(mode) = &self.custom_mode else {
            return Ok(selection);
        };
        let graphs = &mode.graphs;
        let Some(graph) = graphs
            .mode_scripts(self.map.mode_guid)
            .and_then(|mode| mode.teams.get(&team))
            .and_then(|team| graphs.graph(team.controller?))
        else {
            return Ok(selection);
        };
        let Some((entry, assignment)) = selection_entry(graph, message.id) else {
            return Ok(selection);
        };
        let ecs = &mut self.simulation.world;
        let subject = ecs
            .spawn(RoomPublicationSubject {
                wire: owner,
                position: None,
            })
            .id();
        let result = (|| {
            let mut host = RoomScriptWorld::new(ecs, subject);
            let mut vm = Component::start_with_public_schema(
                Arc::clone(graphs),
                owner,
                Variables::from([(CURRENT_HERO, Value::Asset(selection.unwrap_or(0)))]),
                vec![scoped_root(graph, [entry, assignment])],
                0,
                &mut host,
                MAX_INIT_WORK,
            )
            .map_err(io::Error::other)?;
            if vm
                .queue_placement_message_from(GAME_MODE_ENTITY, message.clone())
                .map_err(io::Error::other)?
                == 0
            {
                return Err(io::Error::other(
                    "authored controller assignment was not queued",
                ));
            }
            vm.advance_frame(1, &mut host).map_err(io::Error::other)?;
            check(&vm)?;
            match vm.resolved_variable(ROOT, SELECTION) {
                Some(Value::Asset(0) | Value::Integer(0)) => Ok(None),
                Some(Value::Asset(hero)) => Ok(Some(hero)),
                _ => Err(io::Error::other("invalid authored controller selection")),
            }
        })();
        ecs.despawn(subject);
        result
    }
}

fn actions<'a>(graph: &'a Graph, node: &Node, plug: &str) -> impl Iterator<Item = &'a Node> {
    node.links(plug)
        .filter_map(|(pos, input)| (input == "m_inPlug").then_some(pos).flatten())
        .filter_map(move |pos| graph.node(pos))
        .filter(|node| node.is_action() && node.runs_on_server())
}

fn selection_entry(graph: &Graph, topic: u64) -> Option<(u16, u16)> {
    let mut entries = graph.entries.iter().flatten().filter_map(|&pos| {
        let node = graph.node(pos)?;
        if node.class != "STUStatescriptEntryGameMessage"
            || !node.runs_on_server()
            || node.literal_game_message_id() != Some(topic)
        {
            return None;
        }
        let assignment = actions(graph, node, "m_outPlug").find(|action| {
            action.class == "STUStatescriptActionSetVar"
                && action
                    .field("m_out_Var")
                    .and_then(|field| lvalue(field).ok().flatten())
                    == Some(SELECTION)
        })?;
        Some((node.pos, assignment.pos))
    });
    entries.next().filter(|_| entries.next().is_none())
}

fn scoped_root(graph: &Graph, nodes: [u16; 2]) -> Root {
    Root::scoped(ROOT, graph.index, Arc::new(BTreeSet::from(nodes)))
}

fn check(vm: &Component) -> io::Result<()> {
    let snapshot = vm
        .snapshot()
        .ok_or_else(|| io::Error::other("assembly notification VM halted"))?;
    if !snapshot.diagnostics.is_empty() {
        return Err(io::Error::other(format!(
            "assembly notification VM: {:?}",
            snapshot.diagnostics
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pvp_mode::START_IMMEDIATELY;
    use std::time::Duration;

    #[test]
    #[ignore = "tier:t3a-runtime: requires 104319 objective room assets at ORPHEUS_RUNTIME_DIR"]
    fn prepared_first_assembly_broadcasts_follow_the_authored_sequence() {
        let contract: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../fixtures/behavior/custom-assembly-broadcasts-v1.json"
        ))
        .unwrap();
        let input = &contract["input"];
        let expected = &contract["expected"];
        let guid = |id: &serde_json::Value| orpheus_core::parse_guid(id.as_str().unwrap()).unwrap();
        let loaded =
            |name: &str| serde_json::from_value::<[usize; 2]>(input[name].clone()).unwrap();
        let topics = |name: &str| {
            expected[name]
                .as_array()
                .unwrap()
                .iter()
                .map(guid)
                .collect::<Vec<_>>()
        };
        let reset_parameters = Variables::from([(
            u32::try_from(expected["reset_parameter"].as_u64().unwrap()).unwrap(),
            Value::Bool(expected["reset_value"].as_bool().unwrap()),
        )]);
        let _runtime = crate::test_support::runtime::shared_runtime_104319()
            .root_dir()
            .to_path_buf();
        let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
        let catalog = crate::test_support::runtime::shared_runtime_104319().maps();
        for case in input["cases"].as_array().unwrap() {
            let map = catalog
                .game_map(
                    guid(&case["map"]),
                    guid(&case["mode"]),
                    "Test",
                    false,
                    &[1, 1],
                )
                .unwrap();
            let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
            for (name, previous, current, sequence) in [
                (
                    "waiting",
                    MatchPhase::Waiting,
                    MatchPhase::Waiting,
                    "unchanged_phase",
                ),
                (
                    "loaded",
                    MatchPhase::Waiting,
                    MatchPhase::Assemble,
                    case["sequence"].as_str().unwrap(),
                ),
                (
                    "loaded",
                    MatchPhase::Assemble,
                    MatchPhase::Assemble,
                    "unchanged_phase",
                ),
            ] {
                scene
                    .advance_custom_mode(Duration::ZERO, loaded(name))
                    .unwrap();
                assert_eq!(scene.selected_phase(), Some(current), "{case}");
                let mut injected = Vec::new();
                if sequence == "with_reset" {
                    if let Some(round) = scene.simulation.pvp_objective_mut() {
                        let barriers = round.room_barriers_mut();
                        for entry in &barriers.entries {
                            if entry.kind == crate::room_primitives::BarrierKind::Door
                                && !entry.payload_unlock
                                && entry.gate_tag.is_none()
                            {
                                injected.push(entry.entity);
                                barriers
                                    .gate_commands
                                    .insert(entry.entity, entry.door_command(true, 0.0, 0.0));
                            }
                        }
                    }
                    assert_eq!(injected.len() as u64, case["bound_doors"].as_u64().unwrap());
                }
                let messages = scene.first_assembly_broadcasts(previous).unwrap();
                for wire in injected {
                    let round = scene.simulation.pvp_objective_mut().unwrap();
                    if let Some(payload) = round.escort_round() {
                        assert_eq!(
                            payload.door_state(wire, 0.0, None).pose,
                            crate::room_primitives::DoorPose::Closed
                        );
                    }
                    let barriers = round.room_barriers_mut();
                    let command = barriers.gate_commands[&wire];
                    assert!(!command.opened);
                    assert_eq!(
                        (command.starts_at, command.ends_at, command.collision_at),
                        (0.0, 0.0, 0.0)
                    );
                    assert_eq!(
                        barriers.door_state(wire, 0.0, 0, true, None).pose,
                        crate::room_primitives::DoorPose::Closed
                    );
                    assert!(!barriers.door_passable(wire, 0.0, 0, true));
                }
                assert_eq!(
                    messages
                        .iter()
                        .map(|message| message.id)
                        .collect::<Vec<_>>(),
                    topics(sequence),
                    "{case}"
                );
                if let Some(controller) = messages.first() {
                    assert!(controller.parameters.is_empty(), "{case}");
                }
                if let Some(reset) = messages.get(1) {
                    assert_eq!(reset.parameters, reset_parameters, "{case}");
                }
            }
        }
    }
}
