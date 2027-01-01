//! The placed route doors that subscribe to the mode's directed door requests.

use std::{collections::BTreeMap, io, sync::Arc, time::Duration};

use bevy_ecs::{entity::Entity, resource::Resource};

use super::cart_progress::push_block::linked;
use crate::{
    game_combat::RoomSimulation,
    game_content::PayloadRoute,
    room_primitives::{BarrierKind, DynamicBarrierRegistry},
    room_script_world::{RoomScriptWorld, components::RoomPublicationSubject},
    script_expr::{self, EmptyContext, Variable},
    script_graph::{Graph, GraphStore, Node},
    script_init::{Component, MAX_INIT_WORK, RoomPublication, Root, Snapshot},
    script_wire::{Value, Variables},
};

pub(super) const GATE_REQUEST: u64 = 0x0240_0000_0000_0702;
const OPEN_PARAMETER: u64 = 0x0a40_0000_0000_03c5;
const INSTANCE: u16 = 1;

#[derive(Resource)]
pub(super) struct RouteGateDoors(BTreeMap<u32, Door>);

struct Door {
    subject: Entity,
    vm: Component,
    pose: DoorPoseBinding,
}

struct DoorPoseBinding {
    subscriber: u16,
    requested: Variable,
    closed: u16,
    opened: u16,
}

impl DoorPoseBinding {
    fn bind(graph: &Graph, subscriber: &Node) -> Option<Self> {
        let requested = subscriber
            .field("m_params")?
            .as_array()?
            .iter()
            .find_map(|param| {
                let id = param
                    .get(crate::schema::fields::MODE_PLACEMENT_BINDING)?
                    .as_str()
                    .and_then(orpheus_core::parse_guid)?;
                if id != OPEN_PARAMETER {
                    return None;
                }
                script_expr::dynamic(param.get("m_out_Var")?).ok().flatten()
            })?;
        let mut switches = graph.nodes.iter().filter(|node| {
            node.runs_on_server()
                && node.class == "STUStatescriptStateBooleanSwitch"
                && node
                    .field("m_condition")
                    .and_then(|field| script_expr::dynamic(field).ok().flatten())
                    == Some(requested)
        });
        let switch = switches.next().filter(|_| switches.next().is_none())?;
        let finished_pose = |branch: &str| {
            let mut poses = crate::schema::node_field_chain(
                switch,
                &[branch, crate::schema::fields::SUBGRAPH_PLUG_GRAPH],
            )?
            .as_array()?
            .iter()
            .filter_map(|index| {
                let wait = graph.state(usize::try_from(index.as_u64()?).ok()?)?;
                if wait.class != "STUStatescriptStateWait" || !wait.runs_on_server() {
                    return None;
                }
                let pose = linked(graph, wait, "m_onFinishedPlug", "m_beginPlug")?;
                (pose.class == crate::schema::classes::ROUTE_GATE_DOOR_STATE && pose.is_networked())
                    .then_some(pose.state?)
            });
            poses.next().filter(|_| poses.next().is_none())
        };
        Some(Self {
            subscriber: subscriber.state?,
            requested,
            closed: finished_pose("m_falseSubgraphPlug")?,
            opened: finished_pose("m_trueSubgraphPlug")?,
        })
    }

    fn settled(&self, vm: &Component) -> Option<bool> {
        let instance = vm.snapshot()?.instances.get(&INSTANCE)?;
        // During travel neither branch has reached its terminal pose. Keep the
        // last collision state until the VM finishes the new branch's wait.
        [(self.closed, false), (self.opened, true)]
            .into_iter()
            .filter_map(|(index, passable)| {
                let state = instance.states.get(&index)?;
                state
                    .active
                    .then_some(((state.start_ms, state.activation), passable))
            })
            .max_by_key(|&(stamp, _)| stamp)
            .map(|(_, passable)| passable)
    }
}

impl RoomSimulation {
    pub(crate) fn mount_route_gate_doors(
        &mut self,
        graphs: &Arc<GraphStore>,
        route: &PayloadRoute,
        barriers: &mut DynamicBarrierRegistry,
    ) -> io::Result<()> {
        if self.cart_progress().is_none() {
            return Ok(());
        }
        let mut doors = BTreeMap::new();
        for entry in &barriers.entries {
            if entry.kind != BarrierKind::CheckpointGate
                || entry.gate_tag.is_none()
                || entry.payload_unlock
            {
                continue;
            }
            let Some(bindings) = route.barrier_scripts.get(&entry.placeable) else {
                continue;
            };
            let invalid = || {
                io::Error::other(format!(
                    "invalid route door attachment on placement {}",
                    entry.placeable
                ))
            };
            let Some((binding, pose)) = select_door_binding(graphs, bindings, &invalid)? else {
                continue;
            };
            let mut root = Root::new(INSTANCE, binding.graph);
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
            let snapshot = vm.snapshot().ok_or_else(invalid)?;
            if !snapshot.initialization_complete()
                || !snapshot
                    .instances
                    .get(&INSTANCE)
                    .and_then(|instance| instance.states.get(&pose.subscriber))
                    .is_some_and(|state| state.active)
            {
                return Err(io::Error::other(format!(
                    "route door {} did not start: {:?}",
                    entry.placeable, snapshot.diagnostics
                )));
            }
            let initial = vm.resolved_variable(INSTANCE, pose.requested) == Some(Value::Bool(true));
            barriers
                .scripted_gate_passability
                .insert(entry.entity, pose.settled(&vm).unwrap_or(initial));
            doors.insert(entry.entity, Door { subject, vm, pose });
        }
        if !doors.is_empty() {
            self.world.insert_resource(RouteGateDoors(doors));
        }
        Ok(())
    }

    pub(super) fn step_route_gate_doors(
        &mut self,
        now: Duration,
        publications: &[RoomPublication],
    ) -> io::Result<()> {
        if !self.world.contains_resource::<RouteGateDoors>() {
            return Ok(());
        }
        let now_ms = u64::try_from(now.as_millis()).map_err(io::Error::other)?;
        let contacts = self.world.resource_scope(
            |ecs, mut doors: bevy_ecs::change_detection::Mut<'_, RouteGateDoors>| {
                let mut contacts = Vec::new();
                for (&wire, door) in &mut doors.0 {
                    let mut host = RoomScriptWorld::new(ecs, door.subject);
                    door.vm
                        .advance_clock(now_ms, &mut host)
                        .map_err(io::Error::other)?;
                    let before = door.pose.settled(&door.vm);
                    door.vm
                        .reconcile_room_publications(publications, &mut host)
                        .map_err(io::Error::other)?;
                    if let Some(passable) = door.pose.settled(&door.vm).or(before) {
                        contacts.push((wire, passable));
                    }
                }
                Ok::<_, io::Error>(contacts)
            },
        )?;
        if let Some(round) = self
            .pvp_objective_mut()
            .and_then(super::PvpObjectiveRuntime::escort_round_mut)
        {
            round.barriers.scripted_gate_passability.extend(contacts);
        }
        Ok(())
    }

    pub(crate) fn route_gate_door_snapshots(&self) -> impl Iterator<Item = &Snapshot> {
        self.world
            .get_resource::<RouteGateDoors>()
            .into_iter()
            .flat_map(|doors| doors.0.values())
            .filter_map(|door| door.vm.snapshot())
    }
}

fn select_door_binding<'a>(
    graphs: &GraphStore,
    bindings: &'a [crate::game_content::PlacementScriptBinding],
    invalid: &impl Fn() -> io::Error,
) -> io::Result<
    Option<(
        &'a crate::game_content::PlacementScriptBinding,
        DoorPoseBinding,
    )>,
> {
    for binding in bindings {
        let graph = graphs.graph(binding.graph).ok_or_else(invalid)?;
        let mut subscribers = graph.nodes.iter().filter(|node| {
            node.runs_on_server()
                && node.class == "STUStatescriptStateGameMessageEntry"
                && node.literal_game_message_id() == Some(GATE_REQUEST)
        });
        let Some(subscriber) = subscribers.next() else {
            continue;
        };
        let pose = DoorPoseBinding::bind(graph, subscriber)
            .filter(|_| subscribers.next().is_none())
            .ok_or_else(invalid)?;
        return Ok(Some((binding, pose)));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        game_content::MapCatalog,
        pvp_mode::START_IMMEDIATELY,
        script_init::{RoomMessage, Site},
        world::GAME_MODE_ENTITY,
    };

    #[test]
    #[ignore = "tier:t3a-runtime: requires 104319 route placements at ORPHEUS_RUNTIME_DIR"]
    fn prepared_door_holds_its_last_contact_pose_until_a_directed_transition_finishes() {
        let contract: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../fixtures/behavior/route-gate-door-v1.json"
        ))
        .unwrap();
        let case = &contract["prepared_replay"];
        let guid = |key: &str| orpheus_core::parse_guid(case[key].as_str().unwrap()).unwrap();
        let number = |key: &str| case[key].as_u64().unwrap() as u32;
        let dir = crate::test_support::runtime::shared_runtime_104319()
            .root_dir()
            .to_path_buf();
        let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
        let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
        let map = catalog
            .game_map(guid("map"), guid("mode"), "Escort", false, &[6, 6])
            .unwrap();
        let mode = assets
            .graphs()
            .mode_scripts(map.mode_guid)
            .unwrap()
            .graph
            .unwrap();
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let door = crate::room_primitives::MAP_ENTITY_BIT | number("door");
        let other = crate::room_primitives::MAP_ENTITY_BIT | number("other_door");
        let passable = |scene: &crate::scene_assets::PreparedScene, entity| {
            scene
                .payload_round()
                .unwrap()
                .barriers
                .scripted_gate_passability[&entity]
        };
        let request = |state, started_ms, open| RoomPublication {
            source: Site {
                entity: GAME_MODE_ENTITY,
                graph: mode,
                instance: 1,
                node: Some(state),
            },
            started_ms,
            recipients: Some(vec![door]),
            message: RoomMessage {
                id: GATE_REQUEST,
                parameters: Variables::from([
                    (OPEN_PARAMETER as u32, Value::Bool(open)),
                    (0x03c4, Value::Bool(false)),
                    (0x03c3, Value::Bool(false)),
                ]),
            },
        };
        let opening = 16;
        let opened = opening + u64::from(number("open_collision_delay_ms"));
        let closing = opened + 16;
        let closed = closing + u64::from(number("close_collision_delay_ms"));
        let reopen = closed + 16;
        let again = reopen + u64::from(number("open_collision_delay_ms"));
        let open = request(1, opening, true);
        let close = request(2, closing, false);
        let later = request(1, reopen, true);
        for (now, providers, expected) in [
            (opening, std::slice::from_ref(&open), false),
            (opened - 1, std::slice::from_ref(&open), false),
            (opened, std::slice::from_ref(&open), true),
            (closing, std::slice::from_ref(&close), true),
            (closed - 1, std::slice::from_ref(&close), true),
            (closed, std::slice::from_ref(&close), false),
            (reopen, std::slice::from_ref(&later), false),
            (again, std::slice::from_ref(&later), true),
        ] {
            scene
                .simulation_mut()
                .step_route_gate_doors(Duration::from_millis(now), providers)
                .unwrap();
            assert_eq!(passable(&scene, door), expected, "{now}");
            assert!(!passable(&scene, other));
        }
        let withdrawn = again + 16;
        let restored_at = withdrawn + u64::from(number("close_collision_delay_ms"));
        for (now, expected) in [
            (withdrawn, true),
            (restored_at - 1, true),
            (restored_at, false),
        ] {
            scene
                .simulation_mut()
                .step_route_gate_doors(Duration::from_millis(now), &[])
                .unwrap();
            assert_eq!(passable(&scene, door), expected, "withdrawal at {now}");
        }
        let restored = scene
            .simulation()
            .route_gate_door_snapshots()
            .find(|snapshot| snapshot.entity == door)
            .unwrap();
        assert!(restored.instances[&INSTANCE].states[&(number("closed_pose_state") as u16)].active);
    }

    #[test]
    fn mount_route_gate_doors_tolerates_companion_attachments() {
        let bundle = serde_json::json!({
            "version": 1,
            "graphs": [{
                "index": 9991,
                "items": 1,
                "nodes": [{
                    "pos": 0, "rid": 1, "uid": 1,
                    "client_only": false, "server_only": true,
                    "class": "STUStatescriptEntry", "remote": 0, "fields": {}
                }],
                "entries": [0],
                "states": [],
                "remote": [],
                "sync_vars": [],
                "containers": {},
                "unknown_nodes": [],
                "fields": {},
                "header": {
                    "m_nodesBitCount": 4,
                    "m_statesBitCount": 4,
                    "m_remoteSyncNodesBitCount": 4,
                    "m_syncVarsBitCount": 4
                }
            }],
            "bodies": {},
            "missing": []
        });
        let graphs = GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap();
        let bindings = vec![crate::game_content::PlacementScriptBinding {
            graph: graphs.graph_indexes().next().unwrap(),
            variables: BTreeMap::new(),
        }];
        let selected =
            select_door_binding(&graphs, &bindings, &|| io::Error::other("bad")).unwrap();
        assert!(selected.is_none());
    }
}
