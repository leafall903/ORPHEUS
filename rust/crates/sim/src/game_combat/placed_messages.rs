//! Passive map receivers of ordinary mode broadcasts. AREA trackers have a
//! separate lifecycle and must not be started as message-only scripts.
use super::{CombatError, Entity, RoomSimulation, RoomSpatialFrame, World};
use crate::{
    game_content::{AreaScriptPlacement, GameMap},
    room_primitives::MAP_ENTITY_BIT,
    room_script_world::{
        RoomScriptWorld,
        components::{RoomPublicationSample, RoomPublicationSubject, ScriptEnvResource},
    },
    script_expr::{self, EmptyContext},
    script_graph::GraphStore,
    script_init::{Component, MAX_INIT_WORK, RoomMessage, Root, Site},
    script_runtime::FRAME_MS,
    script_wire::Variables,
};
use bevy_ecs::resource::Resource;
use std::{collections::BTreeSet, io, sync::Arc};

pub(crate) struct Binding {
    wire: u32,
    position: [f64; 3],
    roots: Vec<Root>,
    topics: BTreeSet<u64>,
}

pub(crate) fn prepare(
    graphs: &GraphStore,
    rows: &[AreaScriptPlacement],
    map: &mut GameMap,
) -> io::Result<Vec<Binding>> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let Some(mode) = graphs
        .mode_scripts(map.mode_guid)
        .and_then(|scripts| graphs.graph(scripts.graph?))
    else {
        return Ok(Vec::new());
    };
    let broadcasts: BTreeSet<_> = mode
        .nodes
        .iter()
        .filter(|n| n.runs_on_server() && n.class == crate::schema::classes::MESSAGE_DISPATCH_STATE)
        .filter_map(|n| n.literal_game_message_id())
        .collect();
    let mut seen = BTreeSet::new();
    let mut bindings = Vec::new();
    for row in rows {
        let mut roots = Vec::new();
        let mut topics = BTreeSet::new();
        for binding in &row.script_bindings {
            let graph = graphs
                .graph(binding.graph)
                .ok_or_else(|| io::Error::other("missing area placement graph"))?;
            if graph.states.iter().any(Option::is_some) {
                continue;
            }
            let mut matched = false;
            for entry in graph
                .nodes
                .iter()
                .filter(|n| n.runs_on_server() && n.class == "STUStatescriptEntryGameMessage")
            {
                if let Some(topic) = entry
                    .literal_game_message_id()
                    .filter(|id| broadcasts.contains(id))
                {
                    topics.insert(topic);
                    matched = true;
                }
            }
            if !matched {
                continue;
            }
            let mut root = Root::new(
                u16::try_from(roots.len() + 1).map_err(io::Error::other)?,
                binding.graph,
            );
            for (&id, operand) in &binding.variables {
                root.variables.insert(
                    id,
                    script_expr::evaluate(operand, &mut EmptyContext).map_err(io::Error::other)?,
                );
            }
            roots.push(root);
        }
        if roots.is_empty() {
            continue;
        }
        if row.placeable & MAP_ENTITY_BIT != 0
            || !seen.insert(row.placeable)
            || !row.position.iter().all(|v| v.is_finite())
        {
            return Err(io::Error::other(
                "invalid or duplicate placed message receiver",
            ));
        }
        if !map.placeables.contains(&row.placeable) {
            map.placeables.push(row.placeable)
        }
        bindings.push(Binding {
            wire: MAP_ENTITY_BIT | row.placeable,
            position: row.position,
            roots,
            topics,
        });
    }
    Ok(bindings)
}

struct Receiver {
    subject: Entity,
    topics: BTreeSet<u64>,
    vm: Component,
}

#[derive(Resource, Default)]
struct Receivers {
    listeners: Vec<Receiver>,
    pending: Vec<(u32, RoomMessage)>,
    first_tick: Option<u32>,
}

pub(crate) fn broadcast(world: &mut World, site: Site, id: u64, parameters: &Variables) -> bool {
    let Some(mut receivers) = world.get_resource_mut::<Receivers>() else {
        return false;
    };
    if !receivers.listeners.iter().any(|r| r.topics.contains(&id)) {
        return false;
    }
    receivers.pending.push((
        site.entity,
        RoomMessage {
            id,
            parameters: parameters.clone(),
        },
    ));
    true
}

impl RoomSimulation {
    pub(crate) fn mount_placed_messages(&mut self, bindings: Vec<Binding>) -> io::Result<()> {
        if bindings.is_empty() {
            return Ok(());
        }
        let (graphs, mode) = self
            .config()
            .script_graphs
            .clone()
            .ok_or_else(|| io::Error::other("missing room graphs for placed messages"))?;
        if !self.world.contains_resource::<ScriptEnvResource>() {
            self.world
                .insert_resource(ScriptEnvResource::new(Arc::clone(&graphs), mode));
        }
        let mut receivers = Receivers::default();
        for binding in bindings {
            let subject = self
                .world
                .spawn(RoomPublicationSubject {
                    wire: binding.wire,
                    position: Some(binding.position),
                })
                .id();
            let vm = Component::start(
                Arc::clone(&graphs),
                binding.wire,
                Variables::new(),
                binding.roots,
                0,
                &mut RoomScriptWorld::new(&mut self.world, subject),
                MAX_INIT_WORK,
            )
            .map_err(io::Error::other)?;
            receivers.listeners.push(Receiver {
                subject,
                topics: binding.topics,
                vm,
            });
        }
        self.world.insert_resource(receivers);
        Ok(())
    }

    pub(super) fn advance_placed_messages(
        &mut self,
        tick: u32,
        spatial: &Arc<RoomSpatialFrame>,
    ) -> Result<(), CombatError> {
        let Some(mut receivers) = self.world.remove_resource::<Receivers>() else {
            return Ok(());
        };
        let result = receivers.step(&mut self.world, tick, spatial);
        self.world.insert_resource(receivers);
        result.map_err(CombatError::PlacementScript)
    }
}

impl Receivers {
    fn step(
        &mut self,
        world: &mut World,
        tick: u32,
        spatial: &Arc<RoomSpatialFrame>,
    ) -> Result<(), crate::script_init::InitFault> {
        let frame = tick.saturating_sub(*self.first_tick.get_or_insert(tick)) + 1;
        let pending = std::mem::take(&mut self.pending);
        for receiver in &mut self.listeners {
            world
                .entity_mut(receiver.subject)
                .insert(RoomPublicationSample {
                    time_ms: u64::from(frame) * FRAME_MS,
                    spatial: Arc::clone(spatial),
                });
            for (sender, message) in &pending {
                if receiver.topics.contains(&message.id) {
                    receiver
                        .vm
                        .queue_placement_message_from(*sender, message.clone())?;
                }
            }
            receiver
                .vm
                .advance_frame(frame, &mut RoomScriptWorld::new(world, receiver.subject))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        game_clock::FIRST_TICK, game_combat::PlayerBodyState, game_content::MapCatalog,
        game_heroes::SOLDIER, game_replication::BodyId, pvp_mode::START_IMMEDIATELY,
        script_wire::Value, world::GAME_MODE_ENTITY,
    };
    use serde_json::Value as Json;

    fn contract() -> Json {
        serde_json::from_str(include_str!(
            "../../../../../fixtures/behavior/statescript-placement-recipients-v1.json"
        ))
        .unwrap()
    }

    #[test]
    fn area_bindings_are_mode_local() {
        let input = &contract()["catalog"];
        let maps = MapCatalog::from_json(&input.to_string()).unwrap();
        let rows = maps.area_placements(81, 2);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].placeable, 5);
        assert_eq!(rows[0].script_bindings[0].variables[&7], 3);
        assert!(maps.area_placements(81, 3).is_empty());
        assert!(maps.area_placements(82, 2).is_empty());
    }

    #[test]
    #[ignore = "tier:t3a-runtime: requires 104319 arena placements and original graphs"]
    fn prepared_mode_broadcast_reaches_each_placed_receiver_once() {
        let dir = crate::test_support::runtime::shared_runtime_104319()
            .root_dir()
            .to_path_buf();
        let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
        let maps = MapCatalog::load(dir.join("data/game_maps_174.json")).unwrap();
        let fixture = contract();
        let teams: Vec<Vec<u32>> = serde_json::from_value(fixture["by_team"].clone()).unwrap();
        let mode = 0x0230000000000020;
        let topic = 0x02400000000013d7;
        let graph = assets
            .graphs()
            .graph(assets.graphs().mode_scripts(mode).unwrap().graph.unwrap())
            .unwrap();
        let sender = graph
            .nodes
            .iter()
            .find(|n| n.class == "STU_57692020" && n.literal_game_message_id() == Some(topic))
            .unwrap();
        let site = Site {
            entity: GAME_MODE_ENTITY,
            instance: 1,
            graph: graph.index,
            node: Some(sender.pos),
        };
        for map_id in [0x08000000000006B3, 0x0800000000000CEB] {
            let map = maps
                .game_map(map_id, mode, "Arena", false, &[3, 3])
                .unwrap();
            let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
            let template = scene.heroes().get(SOLDIER).unwrap().body;
            let players: Vec<(u32, u8)> =
                serde_json::from_value(fixture["players"].clone()).unwrap();
            for (slot, (entity, team)) in players.into_iter().enumerate() {
                let mover = scene
                    .player_spawn_mover_at(template, team, [0.0; 3], 0)
                    .unwrap();
                scene
                    .simulation_mut()
                    .spawn_player_body(PlayerBodyState::new(
                        BodyId {
                            entity,
                            generation: 1,
                        },
                        entity - 1,
                        slot as u8,
                        team,
                        SOLDIER,
                        mover,
                        None,
                        FIRST_TICK,
                        None,
                    ))
                    .unwrap();
            }
            let room = scene.simulation_mut();
            let publisher = room
                .world
                .spawn(RoomPublicationSubject {
                    wire: GAME_MODE_ENTITY,
                    position: None,
                })
                .id();
            room.prepare_spatial_frame(FIRST_TICK).unwrap();
            let (graphs, configured_mode) = room.config().script_graphs.clone().unwrap();
            assert_eq!(configured_mode, mode);
            let env = room.world.resource::<ScriptEnvResource>();
            assert_eq!(env.mode, mode);
            assert!(Arc::ptr_eq(&graphs, &env.graphs));
            let mut mode_vm = Component::start(
                graphs,
                GAME_MODE_ENTITY,
                Variables::new(),
                vec![Root::scoped(
                    1,
                    graph.index,
                    Arc::new(BTreeSet::from([sender.pos])),
                )],
                0,
                &mut RoomScriptWorld::new(&mut room.world, publisher),
                MAX_INIT_WORK,
            )
            .unwrap();
            // Frame actions are a bounded history, not a per-tick outbox.
            // These four broadcasts stay below the history capacity.
            let histories = |room: &RoomSimulation| {
                room.world
                    .resource::<Receivers>()
                    .listeners
                    .iter()
                    .map(|listener| {
                        let snap = listener.vm.snapshot().unwrap();
                        (snap.entity, snap.frame_actions.clone())
                    })
                    .collect::<std::collections::BTreeMap<_, _>>()
            };
            let mut before = histories(room);
            assert_eq!(before.len(), 10);
            assert!(before.values().all(|history| history.is_empty()));
            let mut tick = FIRST_TICK;
            for (side, weight) in [(0, 1), (1, 3), (1, 1), (0, 3)] {
                let params =
                    Variables::from([(0x8d, Value::Integer(side)), (0x8e, Value::Integer(weight))]);
                let mut host = RoomScriptWorld::new(&mut room.world, publisher);
                assert!(!crate::script_init::WorldMessaging::route_game_message(
                    &mut host,
                    site,
                    topic + 1,
                    &params
                ));
                // Only the two upstream instance inputs are supplied by the test.
                // The original broadcast reads them and binds the message slots.
                mode_vm
                    .set_instance_variable(1, 4914, Value::Integer(side), &mut host)
                    .unwrap();
                mode_vm
                    .set_instance_variable(1, 13151, Value::Integer(weight), &mut host)
                    .unwrap();
                assert!(mode_vm.run_host_action(1, sender.pos, &mut host).unwrap());
                let sent = mode_vm.snapshot().unwrap();
                assert!(sent.diagnostics.is_empty(), "{:?}", sent.diagnostics);
                let outgoing = &room.world.resource::<Receivers>().pending;
                assert_eq!(outgoing.len(), 1);
                assert_eq!(
                    outgoing[0],
                    (
                        GAME_MODE_ENTITY,
                        RoomMessage {
                            id: topic,
                            parameters: params
                        }
                    )
                );
                room.prepare_spatial_frame(tick).unwrap();
                assert_eq!(room.world.resource::<Receivers>().pending.len(), 1);
                tick += 1;
                room.prepare_spatial_frame(tick).unwrap();
                let mounted = room.world.resource::<Receivers>();
                assert!(mounted.pending.is_empty());
                assert_eq!(mounted.listeners.len(), 10);
                let mut seen = BTreeSet::new();
                let mut active = 0;
                for listener in &mounted.listeners {
                    let snap = listener.vm.snapshot().unwrap();
                    assert!(seen.insert(snap.entity));
                    assert!(snap.diagnostics.is_empty(), "{:?}", snap.diagnostics);
                    let previous = &before[&snap.entity];
                    assert!(
                        snap.frame_actions
                            .iter()
                            .take(previous.len())
                            .eq(previous.iter())
                    );
                    for (index, action) in snap.frame_actions.iter().enumerate() {
                        assert_eq!(action.callout.serial, index as u32 + 1);
                    }
                    let vars = &snap.instances[&1].variables;
                    assert_eq!(vars[&4914], Value::Integer(side));
                    assert_eq!(vars[&13151], Value::Integer(weight));
                    if vars[&1777] == Value::Integer(side) {
                        assert_eq!(&snap.frame_actions, previous);
                        continue;
                    }
                    active += 1;
                    assert_eq!(snap.frame_actions.len(), previous.len() + 2);
                    for (id, team) in [(9252, side), (8959, 1 - side)] {
                        assert_eq!(
                            vars[&id],
                            Value::Array(
                                teams[team as usize]
                                    .iter()
                                    .copied()
                                    .map(Value::Entity)
                                    .collect()
                            )
                        );
                    }
                    let binding = &maps
                        .area_placements(map_id, mode)
                        .iter()
                        .find(|row| row.placeable | MAP_ENTITY_BIT == snap.entity)
                        .unwrap()
                        .script_bindings[0];
                    let receiver = assets.graphs().graph(binding.graph).unwrap();
                    let published: Vec<_> = snap
                        .frame_actions
                        .iter()
                        .skip(previous.len())
                        .map(|action| {
                            let node = receiver.node(action.callout.position).unwrap();
                            ["m_effect", "m_9CCD4C7F"].map(|field| {
                                script_expr::dynamic(node.field(field).unwrap())
                                    .unwrap()
                                    .unwrap()
                                    .id
                            })
                        })
                        .collect();
                    let scores: Vec<(i64, Vec<[u32; 2]>)> = serde_json::from_value(
                        fixture["scores"][format!("{:x}", binding.graph)].clone(),
                    )
                    .unwrap();
                    assert_eq!(
                        published,
                        scores.into_iter().find(|v| v.0 == weight).unwrap().1
                    );
                }
                assert_eq!(active, 5);
                before = histories(room);
            }
            tick += 1;
            room.prepare_spatial_frame(tick).unwrap();
            assert_eq!(histories(room), before);
            assert!(before.values().all(|history| history.len() == 4));
        }
    }
}
