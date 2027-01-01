//! Authored checkpoint message receivers for placed room signs.

use std::{collections::BTreeMap, io, sync::Arc};

use bevy_ecs::{entity::Entity, resource::Resource};

use crate::{
    game_combat::RoomSimulation,
    game_content::PayloadRoute,
    room_primitives::{BarrierKind, DynamicBarrierRegistry},
    room_script_world::{RoomScriptWorld, components::RoomPublicationSubject},
    script_expr::{self, EmptyContext},
    script_graph::GraphStore,
    script_init::{Component, MAX_INIT_WORK, RoomMessage, Root, Snapshot},
    script_wire::Variables,
};

pub(super) const CHECKPOINT_SECTION: u64 = 0x0240_0000_0000_0071;
const RESET_CHECKPOINT: u64 = 0x0240_0000_0000_0656;

#[derive(Resource)]
struct RoomSigns(BTreeMap<u32, (Entity, Component)>);

impl RoomSimulation {
    pub(crate) fn mount_room_signs(
        &mut self,
        graphs: &Arc<GraphStore>,
        route: &PayloadRoute,
        barriers: &DynamicBarrierRegistry,
    ) -> io::Result<()> {
        if self.cart_progress().is_none() {
            return Ok(());
        }
        let mut signs = BTreeMap::new();
        for entry in &barriers.entries {
            if entry.kind != BarrierKind::RestrictedSign {
                continue;
            }
            let bindings = route
                .barrier_scripts
                .get(&entry.placeable)
                .into_iter()
                .flatten();
            let mut candidates = bindings.filter(|binding| {
                graphs.graph(binding.graph).is_some_and(|graph| {
                    [CHECKPOINT_SECTION, RESET_CHECKPOINT]
                        .into_iter()
                        .all(|topic| {
                            graph.entries.iter().flatten().any(|&pos| {
                                graph.node(pos).is_some_and(|node| {
                                    node.runs_on_server()
                                        && node.class == "STUStatescriptEntryGameMessage"
                                        && node.literal_game_message_id() == Some(topic)
                                })
                            })
                        })
                })
            });
            let binding = candidates.next().ok_or_else(|| {
                io::Error::other(format!(
                    "missing checkpoint sign receiver for placement {}",
                    entry.placeable
                ))
            })?;
            if candidates.next().is_some() {
                return Err(io::Error::other("multiple checkpoint sign receivers"));
            }
            let mut root = Root::new(1, binding.graph);
            for (&id, operand) in &binding.variables {
                root.variables.insert(
                    id,
                    script_expr::evaluate(operand, &mut EmptyContext).map_err(io::Error::other)?,
                );
            }
            let subject = self
                .world
                .spawn(RoomPublicationSubject {
                    wire: entry.entity,
                    position: Some(entry.position),
                })
                .id();
            let vm = Component::start_with_public_schema(
                Arc::clone(graphs),
                entry.entity,
                Variables::new(),
                vec![root],
                0,
                &mut RoomScriptWorld::new(&mut self.world, subject),
                MAX_INIT_WORK,
            )
            .map_err(io::Error::other)?;
            check(&vm)?;
            signs.insert(entry.entity, (subject, vm));
        }
        if !signs.is_empty() {
            self.world.insert_resource(RoomSigns(signs));
        }
        Ok(())
    }

    pub(crate) fn dispatch_room_sign_message(
        &mut self,
        time_ms: u64,
        sender: u32,
        message: RoomMessage,
    ) -> io::Result<()> {
        if !self.world.contains_resource::<RoomSigns>() {
            return Ok(());
        }
        self.world.resource_scope(
            |ecs, mut signs: bevy_ecs::change_detection::Mut<'_, RoomSigns>| {
                for (subject, vm) in signs.0.values_mut() {
                    let mut host = RoomScriptWorld::new(ecs, *subject);
                    vm.advance_clock(time_ms, &mut host)
                        .map_err(io::Error::other)?;
                    let queued = vm
                        .queue_entity_message_from(sender, message.id, message.parameters.clone())
                        .map_err(io::Error::other)?;
                    if queued != 1 {
                        return Err(io::Error::other("checkpoint sign receiver did not queue"));
                    }
                    vm.run_now(&mut host).map_err(io::Error::other)?;
                    check(vm)?;
                }
                Ok(())
            },
        )
    }

    pub(crate) fn room_sign_snapshot(&self, entity: u32) -> Option<&Snapshot> {
        self.world
            .get_resource::<RoomSigns>()?
            .0
            .get(&entity)?
            .1
            .snapshot()
    }
}

fn check(vm: &Component) -> io::Result<()> {
    let snapshot = vm
        .snapshot()
        .ok_or_else(|| io::Error::other("missing checkpoint sign snapshot"))?;
    if !snapshot.initialization_complete() || !snapshot.diagnostics.is_empty() {
        return Err(io::Error::other(format!(
            "checkpoint sign {:08X}: {:?}",
            snapshot.entity, snapshot.diagnostics,
        )));
    }
    Ok(())
}
