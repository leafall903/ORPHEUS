//! Owner picker subscription. The room still supplies the phase and its clock.
use super::{PreparedScene, RoomSimulation, prepared::CustomMode};
use crate::{
    game_controller::ASSEMBLING,
    room_script_world::{RoomScriptWorld, components::RoomPublicationSubject},
    script_expr::{Scope, Variable, lvalue},
    script_init::{Component, EmptyWorld, MAX_INIT_WORK, RoomPublication, Root},
    script_wire::{Value, Variables},
    world::GAME_MODE_ENTITY,
};
use std::{collections::BTreeSet, io, sync::Arc};

const ASSEMBLY_MESSAGE: u64 = 0x0240_0000_0000_0692;
const CLOCK: u32 = 1303;
const FLAG: Variable = Variable {
    scope: Scope::Instance,
    id: ASSEMBLING,
};

pub(crate) struct AssemblyPicker {
    vm: Component,
    screen: u16,
}

// Sample just the publisher. Its parent phase remains a compatibility input.
// No outgoing message is sent to the HUD or to other room recipients here.
pub(super) fn publish(
    mode: &mut CustomMode,
    guid: u64,
    seconds: u32,
    room: &mut RoomSimulation,
) -> io::Result<RoomPublication> {
    let ecs = &mut room.world;
    let subject = ecs
        .spawn(RoomPublicationSubject {
            wire: GAME_MODE_ENTITY,
            position: None,
        })
        .id();
    let result = (|| {
        let mut host = RoomScriptWorld::new(ecs, subject);
        let vm = match &mut mode.picker_publisher {
            Some(vm) => {
                vm.set_entity_variable(CLOCK, Value::Float(f64::from(seconds)), &mut host)
                    .map_err(io::Error::other)?;
                vm
            }
            None => {
                let graphs = &mode.graphs;
                let graph = graphs
                    .mode_scripts(guid)
                    .and_then(|scripts| graphs.graph(scripts.graph?))
                    .ok_or_else(|| io::Error::other("missing objective mode graph"))?;
                let mut publishers = graph.nodes.iter().filter(|n| {
                    n.runs_on_server()
                        && n.class == crate::schema::classes::PRESENTER_BINDING_STATE
                        && n.literal_game_message_id() == Some(ASSEMBLY_MESSAGE)
                });
                let publisher = publishers
                    .next()
                    .filter(|_| publishers.next().is_none())
                    .ok_or_else(|| io::Error::other("expected a unique assembly publisher"))?;
                let state = publisher
                    .state
                    .ok_or_else(|| io::Error::other("missing assembly publisher state"))?;
                let mut variables = mode.variables.clone();
                variables.insert(CLOCK, Value::Float(f64::from(seconds)));
                let mut vm = Component::start_with_public_schema(
                    Arc::clone(graphs),
                    GAME_MODE_ENTITY,
                    variables,
                    vec![Root::scoped(
                        1,
                        graph.index,
                        Arc::new(BTreeSet::from([publisher.pos])),
                    )],
                    0,
                    &mut host,
                    MAX_INIT_WORK,
                )
                .map_err(io::Error::other)?;
                vm.set_host_state_active(1, state, true, &mut host)
                    .map_err(io::Error::other)?;
                mode.picker_publisher.insert(vm)
            }
        };
        let mut publications = vm.room_publications(&mut host).map_err(io::Error::other)?;
        check(vm)?;
        publications
            .pop()
            .filter(|p| {
                publications.is_empty()
                    && p.message.id == ASSEMBLY_MESSAGE
                    && p.source.entity == GAME_MODE_ENTITY
                    && p.recipients.is_none()
            })
            .ok_or_else(|| io::Error::other("expected one room-wide picker publication"))
    })();
    ecs.despawn(subject);
    result
}

impl PreparedScene {
    pub(crate) fn picker_assembling(
        &self,
        current: &mut Option<AssemblyPicker>,
        team: u8,
        owner: u32,
    ) -> io::Result<bool> {
        let mode = self
            .custom_mode
            .as_ref()
            .ok_or_else(|| io::Error::other("missing picker mode"))?;
        let picker = match current {
            Some(picker) => picker,
            None => {
                let (screen, graph) = self
                    .controller
                    .assembly_screen(&mode.graphs, self.map.mode_guid, team)
                    .ok_or_else(|| io::Error::other("missing team controller picker"))?;
                let mut nodes = BTreeSet::new();
                // Only admit the server entry with the matching subscription, its
                // presence/absence branches and the resulting stack contribution.
                let mut pending = Vec::new();
                for entry in graph
                    .entries
                    .iter()
                    .flatten()
                    .filter_map(|&pos| graph.node(pos))
                    .filter(|n| n.class == "STUStatescriptEntry" && n.runs_on_server())
                {
                    for receiver in entry
                        .links("m_outPlug")
                        .filter_map(|(pos, _)| graph.node(pos?))
                    {
                        if receiver.class == "STUStatescriptStateGameMessageEntry"
                            && receiver.runs_on_server()
                            && receiver.literal_game_message_id() == Some(ASSEMBLY_MESSAGE)
                        {
                            nodes.insert(entry.pos);
                            pending.push(receiver);
                        }
                    }
                }
                let mut writes_flag = false;
                while let Some(node) = pending.pop() {
                    if !node.runs_on_server() || nodes.contains(&node.pos) {
                        continue;
                    }
                    match node.class.as_str() {
                        "STUStatescriptStateGameMessageEntry" => {
                            nodes.insert(node.pos);
                            for plug in [
                                crate::schema::fields::PRESENTER_BINDING_OUTPUT,
                                crate::schema::fields::ASSEMBLY_PICKER_OPTION,
                            ] {
                                pending.extend(
                                    node.links(plug).filter_map(|(pos, _)| graph.node(pos?)),
                                );
                            }
                        }
                        "STUStatescriptStateStack"
                            if node
                                .field("m_out_Var")
                                .and_then(|f| lvalue(f).ok().flatten())
                                == Some(FLAG) =>
                        {
                            nodes.insert(node.pos);
                            writes_flag = true;
                        }
                        _ => {}
                    }
                }
                if !writes_flag {
                    return Err(io::Error::other("missing assembly subscription stack"));
                }
                let vm = Component::start_with_public_schema(
                    Arc::clone(&mode.graphs),
                    owner,
                    Variables::new(),
                    vec![Root::scoped(screen, graph.index, Arc::new(nodes))],
                    0,
                    &mut EmptyWorld,
                    MAX_INIT_WORK,
                )
                .map_err(io::Error::other)?;
                current.insert(AssemblyPicker { vm, screen })
            }
        };
        picker.update(mode.picker_source.as_slice())
    }
}

impl AssemblyPicker {
    fn update(&mut self, sources: &[RoomPublication]) -> io::Result<bool> {
        self.vm
            .reconcile_room_publications(sources, &mut EmptyWorld)
            .map_err(io::Error::other)?;
        check(&self.vm)?;
        match self.vm.resolved_variable(self.screen, FLAG) {
            Some(Value::Bool(value)) => Ok(value),
            Some(Value::Null) => Ok(false),
            value => Err(io::Error::other(format!(
                "unexpected picker stack value {value:?}"
            ))),
        }
    }
}

fn check(vm: &Component) -> io::Result<()> {
    let state = vm
        .snapshot()
        .ok_or_else(|| io::Error::other("picker VM halted"))?;
    if state.diagnostics.is_empty() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "picker VM: {:?}",
            state.diagnostics
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "tier:t3a-runtime: requires prepared 104319 objective scenes"]
    fn prepared_picker_follows_publication_and_nested_exclusions() {
        use crate::{pvp_mode::START_IMMEDIATELY, world::player_entity};
        use std::time::Duration;
        let contract: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../fixtures/behavior/custom-picker-subscription-v1.json"
        ))
        .unwrap();
        let expected = &contract["expected"];
        let guid = |s: &serde_json::Value| orpheus_core::parse_guid(s.as_str().unwrap()).unwrap();
        let _runtime = crate::test_support::runtime::shared_runtime_104319()
            .root_dir()
            .to_path_buf();
        let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
        let maps = crate::test_support::runtime::shared_runtime_104319().maps();
        for row in contract["input"]["maps"].as_array().unwrap() {
            let map = maps
                .game_map(
                    guid(&row[0]),
                    guid(&row[1]),
                    row[2].as_str().unwrap(),
                    false,
                    &[1, 1],
                )
                .unwrap();
            let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
            let mut picker = None;
            let owner = player_entity(0);
            assert_eq!(
                scene.picker_assembling(&mut picker, 0, owner).unwrap(),
                expected["waiting"]
            );
            scene.advance_custom_mode(Duration::ZERO, [1, 1]).unwrap();
            assert_eq!(
                scene.picker_assembling(&mut picker, 0, owner).unwrap(),
                expected["assembly"]
            );
            assert_eq!(
                scene
                    .picker_assembling(&mut None, 1, player_entity(1))
                    .unwrap(),
                expected["assembly"]
            );
            let mut delivery = crate::game_replication::WorldDelivery::new(owner);
            for open in [true, false, true] {
                let frame = delivery.selection_frame(&scene, open, None).unwrap();
                assert_eq!(frame.skins, expected["assembly"]);
                assert_eq!(frame.select_open, open);
            }
            let publication = scene
                .custom_mode
                .as_ref()
                .unwrap()
                .picker_source
                .as_ref()
                .unwrap();
            let clock = expected["clock_parameter"].as_u64().unwrap() as u32;
            assert_eq!(
                publication.message.parameters.get(&clock),
                Some(&Value::Float(f64::from(
                    scene.custom_mode_view().unwrap().1
                )))
            );
            for exclusion in contract["input"]["exclusions"].as_array().unwrap() {
                let mut other = publication.clone();
                other.message.id = guid(exclusion);
                other.message.parameters.clear();
                other.source.entity = player_entity(1);
                let receiver = picker.as_mut().unwrap();
                assert_eq!(
                    receiver.update(&[publication.clone(), other]).unwrap(),
                    expected["excluded"],
                    "map {row:?} exclusion {exclusion}"
                );
                assert_eq!(
                    receiver.update(std::slice::from_ref(publication)).unwrap(),
                    expected["assembly"]
                );
            }
            scene
                .advance_custom_mode(Duration::from_secs(31), [1, 1])
                .unwrap();
            assert_eq!(
                scene.picker_assembling(&mut picker, 0, owner).unwrap(),
                expected["withdrawn"]
            );
        }
    }
}
