//! Run placed receivers of a payload route's notifications.

use std::{collections::BTreeSet, io, sync::Arc, time::Duration};

use bevy_ecs::{entity::Entity, resource::Resource};

use super::room_signs::CHECKPOINT_SECTION;
use crate::{
    game_combat::RoomSimulation,
    game_content::{GameMap, MapCatalog},
    room_primitives::MAP_ENTITY_BIT,
    room_script_world::{
        RoomScriptWorld,
        components::{RoomPlacementIdentities, RoomPublicationSample, RoomPublicationSubject},
    },
    script_expr::{self, EmptyContext},
    script_graph::{Graph, GraphStore, Node},
    script_init::{Component, MAX_INIT_WORK, RoomMessage, RoomPublication, Root, Snapshot},
    script_runtime::FRAME_MS,
    script_wire::Variables,
};

const GATE_OPENED: u64 = 0x0240_0000_0000_0939;
const GATE_CLOSED: u64 = 0x0240_0000_0000_093a;

pub(super) fn is_notification(message: u64) -> bool {
    matches!(message, GATE_OPENED | GATE_CLOSED)
}

pub(crate) struct PreparedGateEffect {
    placeable: u32,
    position: [f64; 3],
    roots: Vec<Root>,
}

struct MountedGateEffect {
    subject: Entity,
    vm: Component,
    tracks_actors: bool,
    replicates_effects: bool,
}

#[derive(Resource)]
pub(super) struct RouteGateEffects {
    placements: Vec<MountedGateEffect>,
    section_notices: Vec<(u32, RoomMessage)>,
}

pub(crate) fn prepare(
    map: &mut GameMap,
    catalog: &MapCatalog,
    graphs: &GraphStore,
) -> io::Result<Vec<PreparedGateEffect>> {
    let mut effects = Vec::new();
    if map.payload_route.is_none() {
        return Ok(effects);
    }

    let mut seen = BTreeSet::new();
    for row in catalog.route_gate_notification_placements(map.map_guid, map.mode_guid) {
        let invalid = || {
            io::Error::other(format!(
                "invalid route notification placement {}",
                row.placeable
            ))
        };
        if row.placeable & MAP_ENTITY_BIT != 0
            || !seen.insert(row.placeable)
            || row.script_bindings.is_empty()
        {
            return Err(invalid());
        }
        let mut roots: Vec<Root> = Vec::new();
        for binding in &row.script_bindings {
            let graph = graphs.graph(binding.graph).ok_or_else(|| {
                io::Error::other(format!(
                    "missing graph {:04X} for route placement {}",
                    binding.graph, row.placeable
                ))
            })?;
            let mut root = if is_effect_receiver(graph) {
                let instance = roots.iter().filter(|root| !root.is_server_only()).count() + 1;
                Root::new(
                    u16::try_from(instance).map_err(io::Error::other)?,
                    binding.graph,
                )
            } else if let Some(nodes) = tracking_receiver_nodes(graph) {
                Root::scoped_server_only(binding.graph, Arc::new(nodes))
            } else {
                continue;
            };
            for (&variable, operand) in &binding.variables {
                let value =
                    script_expr::evaluate(operand, &mut EmptyContext).map_err(io::Error::other)?;
                root.variables.insert(variable, value);
            }
            roots.push(root);
        }
        if roots.is_empty() {
            continue;
        }
        let position = map
            .tagged_placement_positions
            .iter()
            .find(|placement| placement.placeable == row.placeable)
            .map(|placement| placement.position)
            .filter(|position| position.iter().all(|coordinate| coordinate.is_finite()))
            .ok_or_else(invalid)?;
        if roots.iter().any(|root| !root.is_server_only())
            && !map.placeables.contains(&row.placeable)
        {
            map.placeables.push(row.placeable);
        }
        effects.push(PreparedGateEffect {
            placeable: row.placeable,
            position,
            roots,
        });
    }
    Ok(effects)
}

// Mount the authored triggers through the spatial states. Their voice and effect
// subgraph needs additional host inputs and is outside this server-only root.
fn tracking_receiver_nodes(graph: &Graph) -> Option<BTreeSet<u16>> {
    let entries: Vec<_> = graph
        .entries
        .iter()
        .flatten()
        .filter_map(|&pos| graph.node(pos))
        .filter(|entry| entry.runs_on_server())
        .collect();
    let section = entries.iter().copied().find(|entry| {
        entry.class == "STUStatescriptEntryGameMessage"
            && entry.literal_game_message_id() == Some(CHECKPOINT_SECTION)
    })?;
    let subscriber = graph.nodes.iter().find(|node| {
        node.runs_on_server()
            && node.class == "STUStatescriptStateGameMessageEntry"
            && node.literal_game_message_id() == Some(GATE_OPENED)
    })?;
    let (notification_nodes, notification_tracks) = tracking_path(graph, [subscriber]);
    let (mut nodes, section_tracks) = tracking_path(graph, [section]);
    let (startup_nodes, _) = tracking_path(
        graph,
        entries
            .into_iter()
            .filter(|entry| entry.class == "STUStatescriptEntry"),
    );
    if section_tracks.is_empty()
        || section_tracks != notification_tracks
        || !startup_nodes.contains(&subscriber.pos)
    {
        return None;
    }
    nodes.extend(notification_nodes);
    nodes.extend(startup_nodes);
    Some(nodes)
}

fn tracking_path<'a>(
    graph: &'a Graph,
    entries: impl IntoIterator<Item = &'a Node>,
) -> (BTreeSet<u16>, BTreeSet<u16>) {
    let mut pending: Vec<_> = entries.into_iter().collect();
    let mut nodes = BTreeSet::new();
    let mut tracks = BTreeSet::new();
    while let Some(node) = pending.pop() {
        if !node.runs_on_server() || nodes.contains(&node.pos) {
            continue;
        }
        if node.tracks_placed_actor_radius() {
            nodes.insert(node.pos);
            tracks.insert(node.pos);
            pending.extend(
                node.plugs()
                    .keys()
                    .flat_map(|key| node.links(key))
                    .filter_map(|(pos, _)| graph.node(pos?)),
            );
            continue;
        }
        if matches!(
            node.class.as_str(),
            "STUStatescriptEntry"
                | "STUStatescriptEntryGameMessage"
                | "STUStatescriptStateGameMessageEntry"
                | "STUStatescriptStateBooleanSwitch"
                | "STUStatescriptActionSetVar"
                | "STUStatescriptActionPlayVoice"
                | "STUStatescriptActionEffect"
                | "STUStatescriptActionGameMessage"
                | "STUStatescriptStateWait"
                | crate::schema::classes::CONDITION_PREDICATE_WRAPPER
                | crate::schema::classes::ROUTE_GATE_EFFECT_STATE
        ) {
            nodes.insert(node.pos);
            pending.extend(
                node.plugs()
                    .keys()
                    .flat_map(|key| node.links(key))
                    .filter_map(|(pos, _)| graph.node(pos?)),
            );
        }
    }
    (nodes, tracks)
}

fn is_effect_receiver(graph: &Graph) -> bool {
    let has_effect_state = graph.nodes.iter().any(|node| {
        node.runs_on_server()
            && node.is_networked()
            && node.class == crate::schema::classes::PRESENTER_EFFECT_STATE
    });
    graph.nodes.iter().any(|receiver| {
        receiver.runs_on_server()
            && receiver.class == "STUStatescriptStateGameMessageEntry"
            && receiver
                .literal_game_message_id()
                .is_some_and(is_notification)
            && receiver
                .links(crate::schema::fields::PRESENTER_BINDING_OUTPUT)
                .any(|(position, _)| {
                    position
                        .and_then(|position| graph.node(position))
                        .is_some_and(|target| {
                            target.runs_on_server()
                                && match target.class.as_str() {
                                    "STUStatescriptActionEffect" => target.is_networked(),
                                    "STUStatescriptStateStack" => has_effect_state,
                                    _ => false,
                                }
                        })
                })
    })
}

impl RoomSimulation {
    pub(crate) fn mount_route_gate_effects(
        &mut self,
        graphs: &Arc<GraphStore>,
        prepared: Vec<PreparedGateEffect>,
    ) -> io::Result<()> {
        if prepared.is_empty() {
            return Ok(());
        }
        let mut effects = Vec::new();
        for effect in prepared {
            let wire = MAP_ENTITY_BIT | effect.placeable;
            let tracks_actors = effect.roots.iter().any(Root::is_server_only);
            let replicates_effects = effect.roots.iter().any(|root| !root.is_server_only());
            if tracks_actors {
                self.world
                    .resource_mut::<RoomPlacementIdentities>()
                    .0
                    .insert(wire);
            }
            let subject = self
                .world
                .spawn(RoomPublicationSubject {
                    wire,
                    position: Some(effect.position),
                })
                .id();
            let vm = Component::start_with_public_schema(
                Arc::clone(graphs),
                wire,
                Variables::new(),
                effect.roots,
                0,
                &mut RoomScriptWorld::new(&mut self.world, subject),
                MAX_INIT_WORK,
            )
            .map_err(io::Error::other)?;
            let snapshot = vm
                .snapshot()
                .ok_or_else(|| io::Error::other("missing route effect snapshot"))?;
            if !snapshot.initialization_complete() {
                return Err(io::Error::other(format!(
                    "route effect placement {} failed to start: {:?}",
                    effect.placeable, snapshot.diagnostics,
                )));
            }
            effects.push(MountedGateEffect {
                subject,
                vm,
                tracks_actors,
                replicates_effects,
            });
        }
        self.world.insert_resource(RouteGateEffects {
            placements: effects,
            section_notices: Vec::new(),
        });
        Ok(())
    }

    pub(super) fn queue_route_section_notice(&mut self, sender: u32, message: RoomMessage) {
        if let Some(mut effects) = self
            .world
            .get_resource_mut::<RouteGateEffects>()
            .filter(|effects| effects.placements.iter().any(|effect| effect.tracks_actors))
        {
            effects.section_notices.push((sender, message));
        }
    }

    pub(super) fn step_route_gate_effects(
        &mut self,
        frame: u32,
        now: Duration,
        publications: &[RoomPublication],
    ) -> io::Result<()> {
        if !self.world.contains_resource::<RouteGateEffects>() {
            return Ok(());
        }
        let now_ms = u64::try_from(now.as_millis()).map_err(io::Error::other)?;
        let spatial = self
            .spatial_frame()
            .filter(|sample| sample.script_sample_time_ms() == u64::from(frame) * FRAME_MS);
        self.world.resource_scope(
            |ecs, mut effects: bevy_ecs::change_detection::Mut<'_, RouteGateEffects>| {
                let notices = std::mem::take(&mut effects.section_notices);
                for effect in &mut effects.placements {
                    if effect.tracks_actors {
                        let mut subject = ecs.entity_mut(effect.subject);
                        if let Some(spatial) = &spatial {
                            subject.insert(RoomPublicationSample {
                                time_ms: now_ms / FRAME_MS * FRAME_MS,
                                spatial: Arc::clone(spatial),
                            });
                        } else {
                            subject.remove::<RoomPublicationSample>();
                        }
                    }
                    let mut host = RoomScriptWorld::new(ecs, effect.subject);
                    let vm = &mut effect.vm;
                    vm.advance_clock(now_ms, &mut host)
                        .map_err(io::Error::other)?;
                    if effect.tracks_actors {
                        for (sender, notice) in &notices {
                            vm.queue_entity_message_from(
                                *sender,
                                notice.id,
                                notice.parameters.clone(),
                            )
                            .and_then(|_| vm.run_now(&mut host))
                            .map_err(io::Error::other)?;
                        }
                    }
                    vm.reconcile_room_publications(publications, &mut host)
                        .map_err(io::Error::other)?;
                }
                Ok(())
            },
        )
    }

    pub(crate) fn route_gate_effect_snapshots(&self) -> impl Iterator<Item = &Snapshot> {
        self.world
            .get_resource::<RouteGateEffects>()
            .into_iter()
            .flat_map(|effects| &effects.placements)
            .filter(|effect| effect.replicates_effects)
            .filter_map(|effect| effect.vm.snapshot())
    }
}

#[cfg(test)]
mod tests {
    use crate::script_init::WorldEntities as _;

    use super::*;
    use crate::{
        game_clock::FIRST_TICK,
        game_combat::PlayerBodyState,
        game_heroes::SOLDIER,
        game_replication::BodyId,
        mover_settings::SOLDIER_BODY,
        pvp_mode::{PvpObjectiveRuntime, START_IMMEDIATELY},
        scene_assets::PreparedScene,
        script_init::Site,
        script_wire::Value,
        world::GAME_MODE_ENTITY,
    };

    #[test]
    #[ignore = "tier:t3a-runtime: requires 104319 route notification placement bindings"]
    fn prepared_escort_checkpoint_routes_section_and_directed_tracking() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../fixtures/behavior/route-gate-tracking-receiver-v1.json"
        ))
        .unwrap();
        let input = &fixture["input"];
        let expected = &fixture["expected"];
        let guid = |key: &str| orpheus_core::parse_guid(input[key].as_str().unwrap()).unwrap();
        let number = |key: &str| input[key].as_u64().unwrap() as u32;
        let target = MAP_ENTITY_BIT | number("target_placement");
        let other = MAP_ENTITY_BIT | number("other_placement");
        let graph = expected["graph"].as_u64().unwrap() as u32;
        let section = expected["section_variable"].as_u64().unwrap() as u32;
        let section_value = expected["section"].as_i64().unwrap();
        let state = expected["tracking_state"].as_u64().unwrap() as u16;
        let count = expected["count_variable"].as_u64().unwrap() as u32;
        let dir = crate::test_support::runtime::shared_runtime_104319()
            .root_dir()
            .to_path_buf();
        let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
        let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
        let map = catalog
            .game_map(guid("map"), guid("mode"), "Escort", false, &[6, 6])
            .unwrap();
        let node = number("rail_node") as usize;
        assert_eq!(
            map.payload_route.as_ref().unwrap().waypoints[&node].placeable,
            number("waypoint")
        );
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let inspect = |room: &RoomSimulation, entity| {
            let mounted = room
                .world
                .resource::<RouteGateEffects>()
                .placements
                .iter()
                .find(|mounted| mounted.vm.snapshot().unwrap().entity == entity)
                .expect("mounted placement");
            let snapshot = mounted.vm.snapshot().unwrap();
            assert!(
                snapshot.diagnostics.is_empty(),
                "{:?}",
                snapshot.diagnostics
            );
            assert_eq!(
                mounted.replicates_effects,
                expected["wire_instance"].as_bool().unwrap()
            );
            let (&instance, view) = snapshot.instances.first().unwrap();
            assert_eq!(view.graph, graph);
            (
                mounted.subject,
                instance,
                view.variables.get(&section).cloned(),
                view.states.get(&state).is_some_and(|state| state.active),
                view.variables.get(&count).cloned(),
            )
        };
        let mut frame = FIRST_TICK;
        let mut step = |scene: &mut PreparedScene, ms| {
            frame += 1;
            let now = Duration::from_millis(ms);
            scene.advance_custom_mode(now, [1, 1]).unwrap();
            let (room, queries) = scene.bot_simulation();
            room.finish_tick(&queries, frame, now).unwrap();
            frame
        };
        for ms in [0, 30_000, 75_000] {
            step(&mut scene, ms);
        }
        assert!(!inspect(scene.simulation(), target).3);
        assert!(!inspect(scene.simulation(), other).3);
        let Some(PvpObjectiveRuntime::Escort(round)) = scene.simulation_mut().pvp_objective_mut()
        else {
            panic!("expected Escort round");
        };
        round.stage = number("escort_stage") as usize;
        let marker = round.mover.track.node_distances[node];
        round.mover.distance = marker - 0.01;
        round.mover.next_route_event = node;
        let [x, y, z] = round.pose().position;
        let mover = scene
            .player_spawn_mover_at(SOLDIER_BODY, 1, [x, y + 1.0, z], 0)
            .unwrap();
        scene
            .simulation_mut()
            .spawn_player_body(PlayerBodyState::new(
                BodyId {
                    entity: 0xa000_0100,
                    generation: 1,
                },
                1,
                1,
                1,
                SOLDIER,
                mover,
                None,
                FIRST_TICK,
                None,
            ))
            .unwrap();
        step(&mut scene, 75_016);
        let sampled = step(&mut scene, 75_032);
        assert!(scene.payload_round().unwrap().mover.distance >= marker);
        let room = scene.simulation_mut();
        for (entity, should_track) in [(target, true), (other, false)] {
            let (subject, instance, bound, active, sample) = inspect(room, entity);
            assert!(
                bound == Some(Value::Integer(section_value))
                    || bound == Some(Value::Float(section_value as f64)),
                "placement {entity:#x} received {bound:?}"
            );
            assert_eq!(active, should_track, "placement {entity:#x}");
            if should_track {
                assert!(matches!(sample, Some(Value::Integer(_))), "{sample:?}");
                let host = RoomScriptWorld::new(&mut room.world, subject);
                assert_eq!(
                    host.entity_team(
                        Site {
                            entity,
                            instance,
                            graph,
                            node: None
                        },
                        entity
                    ),
                    Some(expected["placement_team"].as_i64().unwrap() as i8)
                );
            }
        }
        assert!(
            room.route_gate_effect_snapshots()
                .all(|snapshot| { snapshot.entity != target && snapshot.entity != other })
        );

        // Withdraw the directed publication while the last section still does
        // not match either placement. The authored subscriber owns the tracker.
        room.step_route_gate_effects(sampled + 1, Duration::from_millis(75_048), &[])
            .unwrap();
        assert!(!inspect(room, target).3);
        assert!(!inspect(room, other).3);
    }

    #[test]
    #[ignore = "tier:t3a-runtime: requires fresh 104319 route notification placement bindings"]
    fn prepared_effects_withdraw_and_reopen_from_directed_providers() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../fixtures/behavior/route-gate-effect-delivery-v1.json"
        ))
        .unwrap();
        let guid =
            |value: &serde_json::Value| orpheus_core::parse_guid(value.as_str().unwrap()).unwrap();
        let dir = crate::test_support::runtime::shared_runtime_104319()
            .root_dir()
            .to_path_buf();
        let catalog = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
        let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
        let input = &fixture["input"];
        let map = catalog
            .game_map(
                guid(&input["map"]),
                guid(&input["mode"]),
                "Hybrid",
                false,
                &[6, 6],
            )
            .unwrap();
        let mode = assets
            .graphs()
            .mode_scripts(map.mode_guid)
            .unwrap()
            .graph
            .unwrap();
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let persistent = &fixture["expected"]["persistent_effect"];
        let entity = MAP_ENTITY_BIT | persistent["placeables"][0].as_u64().unwrap() as u32;
        let other = MAP_ENTITY_BIT | persistent["placeables"][1].as_u64().unwrap() as u32;
        let raw = persistent["state"].as_u64().unwrap() as u16;
        let active = |room: &RoomSimulation, entity| {
            room.route_gate_effect_snapshots()
                .find(|snapshot| snapshot.entity == entity)
                .unwrap()
                .instances[&1]
                .states
                .get(&raw)
                .is_some_and(|state| state.active)
        };
        let make = |topic, started_ms| RoomPublication {
            source: Site {
                entity: GAME_MODE_ENTITY,
                instance: 1,
                graph: mode,
                node: Some(1),
            },
            started_ms,
            recipients: Some(vec![entity]),
            message: RoomMessage {
                id: topic,
                parameters: Variables::new(),
            },
        };
        let room = scene.simulation_mut();
        for (now, providers, expected) in [
            (16, vec![make(GATE_OPENED, 16)], true),
            (48, vec![make(GATE_CLOSED, 48)], false),
            (80, vec![make(GATE_OPENED, 80)], true),
            (112, Vec::new(), false),
        ] {
            room.step_route_gate_effects(0, Duration::from_millis(now), &providers)
                .unwrap();
            room.step_route_gate_effects(0, Duration::from_millis(now + 16), &providers)
                .unwrap();
            assert_eq!(active(room, entity), expected, "{now}");
            assert!(!active(room, other), "{now}");
        }
    }
}
