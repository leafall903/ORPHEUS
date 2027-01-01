//! Mount authored voice emitters and route the mode's sampled phase publication.

use std::{collections::BTreeSet, io, sync::Arc, time::Duration};

use bevy_ecs::{entity::Entity, resource::Resource};

use super::RoomSimulation;
use crate::{
    actor_voice::ActorVoiceCatalog,
    game_content::VoiceScriptPlacement,
    pve_encounter::voice::VoiceRequest,
    pvp_mode::MatchPhase,
    room_membership,
    room_primitives::MAP_ENTITY_BIT,
    room_script_world::{
        RoomScriptWorld,
        components::{
            PlacedVoiceEmitter, RoomPublicationSample, RoomPublicationSubject, ScriptEnvResource,
        },
    },
    script_expr::{self, EmptyContext, Scope, Variable},
    script_graph::{Graph, GraphStore, Node},
    script_init::{Component, MAX_INIT_WORK, RoomPublication, Root},
    script_runtime::FRAME_MS,
    script_wire::{Value, Variables},
    world::GAME_MODE_ENTITY,
};

#[derive(Resource)]
struct PlacedVoiceRoom {
    publisher: Entity,
    binding: AssemblyPublication,
    placements: Vec<Entity>,
}

#[derive(bevy_ecs::component::Component)]
struct VoiceScript(Component);

struct AssemblyPublication {
    raw: u16,
    position: u16,
    countdown: Variable,
    topic: u64,
}

impl AssemblyPublication {
    fn find(graph: &Graph, topics: &BTreeSet<u64>) -> Option<Self> {
        let case = format!(
            "{}[{}]",
            crate::schema::fields::OBJECTIVE_HEADING_ASSET,
            MatchPhase::Assemble as u8
        );
        for switch in &graph.nodes {
            if switch.class != crate::schema::classes::SOUND_EFFECT_CALLOUT
                || switch
                    .field(crate::schema::fields::MESSAGE_CONTROLLER_PARAM)
                    .and_then(serde_json::Value::as_u64)
                    != Some(1)
            {
                continue;
            }
            for publisher in &graph.nodes {
                let Some(topic) = publisher
                    .literal_game_message_id()
                    .filter(|id| topics.contains(id))
                else {
                    continue;
                };
                if publisher.class != crate::schema::classes::PRESENTER_BINDING_STATE
                    || !publisher.runs_on_server()
                    || !publisher.is_state()
                    || publisher
                        .field(crate::schema::fields::PHASE_VOICE_PARAM)
                        .and_then(serde_json::Value::as_u64)
                        != Some(1)
                    || crate::schema::node_field_chain(
                        publisher,
                        &["m_target", crate::schema::fields::TARGET_INNER_REF],
                    )
                    .and_then(serde_json::Value::as_u64)
                        != Some(1)
                {
                    continue;
                }
                if room_membership::path(
                    graph,
                    switch.pos,
                    publisher.pos,
                    &[
                        &case,
                        "m_truePlug",
                        "m_falsePlug",
                        "m_outPlug",
                        "m_subgraphPlug",
                    ],
                    |node| {
                        matches!(
                            node.class.as_str(),
                            crate::schema::classes::CONDITION_PREDICATE_WRAPPER
                                | "STUStatescriptActionSetVar"
                                | crate::schema::classes::PRESENTER_BINDING_STATE
                                | crate::schema::classes::MESSAGE_DISPATCH_STATE
                        )
                    },
                )
                .is_none()
                {
                    continue;
                }
                let [parameter] = publisher.field("m_params")?.as_array()?.as_slice() else {
                    return None;
                };
                return Some(Self {
                    raw: publisher.state?,
                    position: publisher.pos,
                    countdown: script_expr::dynamic(parameter.get("m_value")?).ok()??,
                    topic,
                });
            }
        }
        None
    }
}

impl RoomSimulation {
    pub(crate) fn mount_placed_voice(
        &mut self,
        graphs: &Arc<GraphStore>,
        mode: u64,
        variables: &Variables,
        placements: &[VoiceScriptPlacement],
        catalog: Option<&Arc<ActorVoiceCatalog>>,
    ) -> io::Result<()> {
        if placements.is_empty() {
            return Ok(());
        }
        let catalog = catalog.ok_or_else(|| io::Error::other("missing placed voice catalog"))?;
        let topics = placements
            .iter()
            .flat_map(|placement| &placement.script_bindings)
            .filter_map(|row| graphs.graph(row.graph))
            .flat_map(|graph| &graph.nodes)
            .filter(|node| {
                node.class == "STUStatescriptStateGameMessageEntry" && node.runs_on_server()
            })
            .filter_map(Node::literal_game_message_id)
            .collect();
        let Some((mode_graph, binding)) = graphs
            .mode_scripts(mode)
            .and_then(|scripts| graphs.graph(scripts.graph?))
            .and_then(|graph| Some((graph, AssemblyPublication::find(graph, &topics)?)))
        else {
            // The placement remains in the initial world in modes whose
            // publisher is outside the supported assembly notification path.
            return Ok(());
        };
        if !self.world.contains_resource::<ScriptEnvResource>() {
            self.world
                .insert_resource(ScriptEnvResource::new(Arc::clone(graphs), mode));
        }
        let publisher = self
            .world
            .spawn(RoomPublicationSubject {
                wire: GAME_MODE_ENTITY,
                position: None,
            })
            .id();
        let mode = Component::start_with_public_schema(
            Arc::clone(graphs),
            GAME_MODE_ENTITY,
            variables.clone(),
            vec![Root::scoped_server_only(
                mode_graph.index,
                Arc::new(BTreeSet::from([binding.position])),
            )],
            0,
            &mut RoomScriptWorld::new(&mut self.world, publisher),
            MAX_INIT_WORK,
        )
        .map_err(io::Error::other)?;
        check(&mode)?;
        self.world.entity_mut(publisher).insert(VoiceScript(mode));

        let mut subjects = Vec::new();
        for placement in placements {
            let wire = MAP_ENTITY_BIT | placement.placeable;
            let subject = self
                .world
                .spawn((
                    RoomPublicationSubject {
                        wire,
                        position: Some(placement.position),
                    },
                    PlacedVoiceEmitter {
                        catalog: Arc::clone(catalog),
                        voice_set: placement.voice_set,
                        selection: 0,
                        busy_until: 0.0,
                        duration: 0.0,
                        pending: None,
                    },
                ))
                .id();
            let roots = placement
                .script_bindings
                .iter()
                .enumerate()
                .map(|(index, binding)| {
                    let mut root = Root::new(
                        u16::try_from(index + 1).map_err(io::Error::other)?,
                        binding.graph,
                    );
                    for (&id, operand) in &binding.variables {
                        root.variables.insert(
                            id,
                            script_expr::evaluate(operand, &mut EmptyContext)
                                .map_err(io::Error::other)?,
                        );
                    }
                    Ok(root)
                })
                .collect::<io::Result<Vec<_>>>()?;
            let vm = Component::start_with_public_schema(
                Arc::clone(graphs),
                wire,
                Variables::new(),
                roots,
                0,
                &mut RoomScriptWorld::new(&mut self.world, subject),
                MAX_INIT_WORK,
            )
            .map_err(io::Error::other)?;
            check(&vm)?;
            self.world.entity_mut(subject).insert(VoiceScript(vm));
            subjects.push(subject);
        }
        self.world.insert_resource(PlacedVoiceRoom {
            publisher,
            binding,
            placements: subjects,
        });
        Ok(())
    }

    pub(crate) fn advance_placed_voice(
        &mut self,
        tick: u32,
        now: Duration,
        phase: MatchPhase,
        seconds: u32,
    ) -> io::Result<Vec<VoiceRequest>> {
        let Some(room) = self.world.remove_resource::<PlacedVoiceRoom>() else {
            return Ok(Vec::new());
        };
        let result = self.step_placed_voice(&room, tick, now, phase, seconds);
        self.world.insert_resource(room);
        result
    }

    fn step_placed_voice(
        &mut self,
        room: &PlacedVoiceRoom,
        tick: u32,
        now: Duration,
        phase: MatchPhase,
        seconds: u32,
    ) -> io::Result<Vec<VoiceRequest>> {
        let spatial = self.spatial_frame();
        let mut env = self.world.resource_mut::<ScriptEnvResource>();
        env.spatial_frame = spatial.clone();
        env.frame = tick;
        env.now_secs = now.as_secs_f64();
        let frame = u32::try_from(now.as_millis() / u128::from(FRAME_MS)).unwrap_or(u32::MAX);
        let spatial =
            spatial.filter(|sample| sample.script_sample_time_ms() == u64::from(tick) * FRAME_MS);

        let publications = self.with_voice_script(room.publisher, |vm, host| {
            let instance = vm
                .snapshot()
                .and_then(|snapshot| snapshot.instances.keys().next())
                .copied()
                .ok_or_else(|| io::Error::other("missing placed voice mode root"))?;
            advance(vm, frame, host)?;
            set_input(
                vm,
                instance,
                room.binding.countdown,
                Value::Float(f64::from(seconds)),
                host,
            )?;
            // The surrounding round still owns phase progression. The
            // selected authored mode state owns publication and its payload.
            vm.set_host_state_active(
                instance,
                room.binding.raw,
                phase == MatchPhase::Assemble,
                host,
            )
            .map_err(io::Error::other)?;
            vm.run_now(host).map_err(io::Error::other)?;
            let mut publications = vm.room_publications(host).map_err(io::Error::other)?;
            publications.retain(|row| room.binding.topic == row.message.id);
            check(vm)?;
            Ok(publications)
        })?;
        let mut requests = Vec::new();
        for &subject in &room.placements {
            // These placement VMs run on elapsed match time, while the spatial
            // frame is captured using the room's sequence tick.
            let mut placed = self.world.entity_mut(subject);
            if let Some(spatial) = &spatial {
                placed.insert(RoomPublicationSample {
                    time_ms: u64::from(frame) * FRAME_MS,
                    spatial: Arc::clone(spatial),
                });
            } else {
                placed.remove::<RoomPublicationSample>();
            }
            self.with_voice_script(subject, |vm, host| {
                step_emitter(vm, host, frame, &publications)
            })?;
            if let Some(mut emitter) = self.world.get_mut::<PlacedVoiceEmitter>(subject) {
                requests.extend(emitter.pending.take());
            }
        }
        Ok(requests)
    }

    fn with_voice_script<T>(
        &mut self,
        subject: Entity,
        run: impl FnOnce(&mut Component, &mut RoomScriptWorld<'_>) -> io::Result<T>,
    ) -> io::Result<T> {
        let mut script = self
            .world
            .entity_mut(subject)
            .take::<VoiceScript>()
            .ok_or_else(|| io::Error::other("missing placed voice StateScript component"))?;
        let result = run(
            &mut script.0,
            &mut RoomScriptWorld::new(&mut self.world, subject),
        );
        self.world.entity_mut(subject).insert(script);
        result
    }
}

fn set_input(
    vm: &mut Component,
    instance: u16,
    variable: Variable,
    value: Value,
    host: &mut RoomScriptWorld<'_>,
) -> io::Result<()> {
    if vm.resolved_variable(instance, variable).as_ref() != Some(&value) {
        match variable.scope {
            Scope::Entity => vm.set_entity_variable(variable.id, value, host),
            Scope::Instance => vm.set_instance_variable(instance, variable.id, value, host),
        }
        .map_err(io::Error::other)?;
    }
    Ok(())
}

fn advance(vm: &mut Component, frame: u32, host: &mut RoomScriptWorld<'_>) -> io::Result<()> {
    if u64::from(frame) * FRAME_MS >= vm.now_ms() {
        vm.advance_frame(frame, host).map_err(io::Error::other)?;
    }
    Ok(())
}

fn step_emitter(
    vm: &mut Component,
    host: &mut RoomScriptWorld<'_>,
    frame: u32,
    publications: &[RoomPublication],
) -> io::Result<()> {
    vm.reconcile_room_publications(publications, host)
        .map_err(io::Error::other)?;
    advance(vm, frame, host)?;
    vm.poll_voice(host).map_err(io::Error::other)?;
    check(vm)
}

fn check(vm: &Component) -> io::Result<()> {
    let snapshot = vm
        .snapshot()
        .ok_or_else(|| io::Error::other("placed voice StateScript halted"))?;
    if !snapshot.diagnostics.is_empty() {
        return Err(io::Error::other(format!(
            "placed voice StateScript on {:08X}: {:?}",
            snapshot.entity, snapshot.diagnostics
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        game_clock::FIRST_TICK,
        game_combat::PlayerBodyState,
        game_heroes::SOLDIER,
        game_replication::BodyId,
        pvp_mode::{MODE_ASSAULT, START_IMMEDIATELY},
    };

    #[test]
    #[ignore = "tier:t3a-runtime: requires a derived 104319 Paris placement and voice catalog"]
    fn prepared_paris_assembly_withdrawal_starts_the_placed_voice_graph() {
        let _runtime = crate::test_support::runtime::shared_runtime_104319()
            .root_dir()
            .to_path_buf();
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../fixtures/behavior/placed-voice-playback-v1.json"
        ))
        .unwrap();
        let assets = crate::test_support::runtime::shared_runtime_104319().scene_assets();
        let maps = crate::test_support::runtime::shared_runtime_104319().maps();
        let map = maps
            .game_map(
                0x0800_0000_0000_0891,
                MODE_ASSAULT,
                "Assault",
                false,
                &[6, 6],
            )
            .unwrap();
        let (near, _) = map.spawn_point(1, 1).unwrap();
        let mut scene = assets.prepare_custom(map, 0, START_IMMEDIATELY).unwrap();
        let body = BodyId {
            entity: 0xA000_0201,
            generation: 1,
        };
        let template = scene.heroes().get(SOLDIER).unwrap().body;
        let mover = scene.player_spawn_mover_at(template, 1, near, 0).unwrap();
        scene
            .simulation_mut()
            .spawn_player_body(PlayerBodyState::new(
                body,
                0xA000_0200,
                0,
                1,
                SOLDIER,
                mover,
                None,
                FIRST_TICK,
                None,
            ))
            .unwrap();

        let step_ms = fixture["input"]["step_ms"].as_u64().unwrap();
        let delay = fixture["expected"]["intro_delay_ms"].as_u64().unwrap();
        let mut tick = FIRST_TICK;
        let mut step = |scene: &mut crate::scene_assets::PreparedScene, ms| {
            let now = Duration::from_millis(ms);
            scene.advance_custom_mode(now, [0, 1]).unwrap();
            scene.simulation_mut().prepare_spatial_frame(tick).unwrap();
            let requests = scene.advance_placed_voice(tick, now).unwrap();
            tick += 1;
            requests
        };
        for ms in (0..30_000).step_by(step_ms as usize) {
            assert_eq!(
                step(&mut scene, ms).len() as u64,
                fixture["expected"]["voices_during_assembly"]
                    .as_u64()
                    .unwrap()
            );
        }
        let mut intro = None;
        for ms in (30_000..30_000 + delay + 8 * step_ms).step_by(step_ms as usize) {
            let requests = step(&mut scene, ms);
            if ms < 30_000 + delay - step_ms {
                assert!(
                    requests.is_empty(),
                    "voice submitted before the graph's opening delay"
                );
            }
            if let Some(request) = requests.first() {
                intro = Some((ms, request.stimulus, request.speaker));
                break;
            }
        }
        let (ms, stimulus, speaker) = intro.expect("placed VM did not play after withdrawal");
        assert!(ms.abs_diff(30_000 + delay) <= 8 * step_ms);
        assert_eq!(stimulus, 0x0EE0_0000_0000_0B1F);
        assert_eq!(speaker, MAP_ENTITY_BIT | 569);
    }
}
