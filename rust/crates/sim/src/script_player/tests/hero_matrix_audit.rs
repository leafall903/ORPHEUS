use super::*;

#[test]
#[ignore = "tier:t3a-runtime: requires a tagged separately prepared 104319 statescript catalog"]
fn prepared_wheel_packet_bindings_reach_both_authored_handlers() {
    use crate::{
        collision_cache::{CollisionCache, Mesh, Triangle},
        contact_world::ContactWorld,
        game_clock::FIRST_TICK,
        game_combat::{PlayerBodyState, RoomSimulation},
        game_messages::Message,
        game_parameters::{CLIENT_WHEEL_ACTION, ClientWheelAction, ClientWheelUse},
        game_replication::BodyId,
        jam_codec::{Fields, Value as WireValue},
        mover_settings::MoverSettings,
        script_graph::RoomSpatialNeeds,
        script_init::StateKind,
        script_snapshot_wire::{SnapshotEncoder, View},
        script_stream::{BodyStream, ChangeKey, DeltaKind},
    };

    let root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
    let graphs = crate::test_support::runtime::shared_runtime_104319().graphs();
    let voice_catalog = crate::actor_voice::ActorVoiceCatalog::load(
        &root.join(crate::runtime::ACTOR_VOICE_CATALOG),
    )
    .unwrap()
    .map(Arc::new);
    let items = crate::catalog::ItemDb::load(&root.join("data")).unwrap();
    let voice_effect = voice_catalog.as_ref().and_then(|catalog| {
        items
            .wheel_voice_effects
            .values()
            .copied()
            .filter(|&effect| catalog.equipped_options(SOLDIER, 0, effect).is_some())
            .min()
    });
    let resource_graph = 0x1040;
    if graphs.graph(resource_graph).is_some() {
        let resource = Component::start(
            Arc::clone(&graphs),
            0xa000_0101,
            Variables::new(),
            vec![Root::listener(1, resource_graph, Some(0))],
            0,
            &mut crate::script_init::EmptyWorld,
            MAX_INIT_WORK,
        )
        .unwrap();
        let snapshot = resource.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{:?}",
            snapshot.diagnostics
        );
        assert!(snapshot.instances[&1].states[&0].active);
    }
    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/wheel-selection-ingress-v1.json"
    ))
    .unwrap();
    let ready = &fixture["ready_selection"];
    let asset = |value: &Json| {
        u64::from_str_radix(value.as_str().unwrap().strip_prefix("0x").unwrap(), 16).unwrap()
    };
    let action = asset(&ready["action"]);
    let request = |action| {
        ClientWheelAction::read(&Message {
            id: CLIENT_WHEEL_ACTION,
            fields: Fields::from([
                (0x78, WireValue::Unsigned(action)),
                (0x80, WireValue::Bool(true)),
            ]),
        })
        .unwrap()
    };
    let spray_fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/spray-surface-placement-v1.json"
    ))
    .unwrap();
    let spray_input = &spray_fixture["input"];
    let vector = |value: &Json| std::array::from_fn(|axis| value[axis].as_f64().unwrap());
    for with_room in [false, true] {
        let (component, mut ecs, subject) = prepared_soldier_component(Arc::clone(&graphs), true);
        if with_room {
            let ground = CollisionScene::movement_probe(
                &CollisionCache {
                    header: serde_json::from_str(
                        r#"{"meshes":[[6,2]],"hulls":0,"models":0,"placements":0,"identifiers":[]}"#,
                    )
                    .unwrap(),
                    meshes: vec![Mesh {
                        vertices: ["excluded_wall_z", "spray_wall_z"].into_iter().flat_map(|key| {
                            let z = spray_input[key].as_f64().unwrap() as f32;
                            [[-4.0, 0.0, z], [-4.0, 8.0, z], [4.0, 0.0, z]]
                        }).collect(),
                        triangles: vec![
                            Triangle { corners: [0,1,2], wings: [-1;3], mask: 0x18, surface: 0 },
                            Triangle { corners: [3,4,5], wings: [-1;3], mask: 0x40, surface: 0 },
                        ],
                    }],
                    hulls: Vec::new(),
                    models: Vec::new(),
                    placements: Vec::new(),
                },
                &Default::default(),
            )
            .unwrap();
            let mut room = RoomSimulation::new(Vec::new()).unwrap();
            room.enable_spatial_queries(false, Arc::new(ground), RoomSpatialNeeds::Queries);
            if let Some(catalog) = &voice_catalog {
                room.enable_actor_voice(Arc::clone(catalog));
            }

            let (pos, ent, ctrl, hero_guid) = {
                let sub = ecs
                    .get::<crate::room_script_world::components::ScriptSubjectComponent>(subject)
                    .unwrap();
                let pos = ecs
                    .get::<crate::room_script_world::components::ScriptPoseComponent>(subject)
                    .unwrap()
                    .position;
                (pos, sub.entity, sub.controller, sub.hero)
            };
            let mover = Mover::new(
                MoverSettings::default(),
                Arc::new(ContactWorld::new(Vec::new()).unwrap()),
                pos,
                0,
                MOVER_CATEGORY,
            )
            .unwrap();
            room.spawn_player_body(PlayerBodyState::new(
                BodyId {
                    entity: ent,
                    generation: 1,
                },
                ctrl,
                0,
                0,
                hero_guid,
                mover,
                None,
                FIRST_TICK,
                None,
            ))
            .unwrap();
            let captured = room.capture_spatial_frame(FIRST_TICK + 1).unwrap();
            assert!(captured.is_some());
            ecs.resource_mut::<crate::room_script_world::components::ScriptEnvResource>()
                .spatial_frame = captured;
        }
        let mut runtime = PlayerBodyRuntime {
            component,
            room_membership: None,
            ecs,
            subject,
            codecs: Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
            modifiers: None,
            leases: Default::default(),
            frame: FIRST_TICK,
            wheel_delivery_frame: FIRST_TICK,
            charge_binding: None,
            continuous_corrections: false,
            movement_blockers: Arc::new(std::collections::BTreeSet::new()),
            drive_jump_cancelled: None,
            ult_charge_scale: 1.0,
            ult_charge_inhibited: false,
            diagnostics: Vec::new(),
            foreign_var_cache: std::collections::BTreeMap::new(),
        };
        assert_eq!(
            runtime.wheel_actions_available(),
            graphs.has_asset_category_data()
        );
        assert_eq!(
            runtime
                .queue_wheel_selection(request(0x0a90_0000_dead_beef), None)
                .unwrap(),
            0
        );
        let selection = request(action);
        let before_selection = runtime.snapshot().unwrap().now_ms;
        if graphs.has_asset_category_data() {
            assert_eq!(runtime.queue_wheel_selection(selection, None).unwrap(), 2);
        } else {
            assert_eq!(runtime.queue_wheel_selection(selection, None).unwrap(), 0);
            let request = selection.into_local_message();
            assert_eq!(
                runtime
                    .component
                    .queue_entity_message_from(
                        runtime.subject_comp().entity,
                        request.id,
                        request.parameters
                    )
                    .unwrap(),
                2
            );
            runtime
                .component
                .run_now(&mut crate::room_script_world::RoomScriptWorld::new(
                    &mut runtime.ecs,
                    runtime.subject,
                ))
                .unwrap();
        }
        let snapshot = runtime.component.snapshot().unwrap();
        if graphs.has_asset_category_data() {
            assert_eq!(
                Some(snapshot.now_ms - before_selection),
                ready["elapsed_vm_ms"].as_u64()
            );
            assert!(!snapshot.diagnostics.iter().any(|diagnostic| {
                matches!(&diagnostic.issue, crate::script_init::Issue::Expression(crate::script_expr::EvalError::UnsupportedConfig(class))
                    if class == "STU_4460419A")
            }));
            assert_eq!(
                snapshot.diagnostics.iter().any(|diagnostic| {
                    diagnostic.issue == crate::script_init::Issue::ObservationUnavailable
                }),
                !with_room,
                "{:?}",
                snapshot.diagnostics
            );
            if with_room {
                let callout = snapshot
                    .instances
                    .values()
                    .find(|instance| instance.graph == 0x0686)
                    .unwrap();
                let local_callout = callout.variables.get(&29861);
                assert!(
                    matches!(local_callout, Some(Value::Map(rows)) if rows.iter().any(
                        |(key, value)| *key == Value::Asset(action) && matches!(value, Value::Map(parameters) if parameters.len() == 2)
                    )),
                    "{local_callout:?}"
                );
                assert!(
                    snapshot.frame_actions.iter().any(|action| {
                        snapshot
                            .instances
                            .get(&action.callout.instance)
                            .is_some_and(|instance| instance.graph == 0x0686)
                            && action.values.len() == 2
                    }),
                    "{:?}",
                    snapshot.frame_actions
                );
                if let Some(texture) = graphs.asset_texture(action) {
                    assert_eq!(callout.variables.get(&3793), Some(&Value::Asset(texture)));
                }
            }
        }
        for diagnostic in snapshot
            .diagnostics
            .iter()
            .filter(|diagnostic| !diagnostic.server_only)
        {
            eprintln!(
                "wheel room={with_room} {:04X}:{:?} {:?}",
                diagnostic.site.graph, diagnostic.site.node, diagnostic.issue
            );
        }
        for graph in [0x05ad, 0x02cf] {
            let instance = snapshot
                .instances
                .values()
                .find(|instance| instance.graph == graph)
                .unwrap();
            assert_eq!(
                instance.variables[&29699],
                Value::Asset(action),
                "{graph:04X}"
            );
            if graph == 0x05ad {
                assert_eq!(instance.variables[&9253], Value::Bool(true));
            }
        }
        let spray = 0x0a90_0000_0000_01a4;
        if with_room && graphs.has_asset_category_entry(spray) {
            let codecs = CodecTable::load(root.join("data/statescript_codecs_174.json")).unwrap();
            let encoder = SnapshotEncoder::new(&graphs, &codecs);
            let before =
                [View::Owner, View::Observer].map(|view| encoder.project(snapshot, view).unwrap());
            runtime.set_wheel_cosmetics(crate::match_scene::WheelCosmetics {
                sprays: [0, 0, 0x0250_0000_0000_0009, 0],
                ..Default::default()
            });
            runtime.pose_mut().eye_position = Some(vector(&spray_input["eye"]));
            runtime.pose_mut().movement.yaw = 0;
            runtime.pose_mut().movement.pitch = 0;
            runtime.record_command_view(FIRST_TICK + 2);
            runtime.pose_mut().movement.yaw = 32768;

            assert_eq!(
                runtime
                    .queue_wheel_selection(request(spray), Some(FIRST_TICK + 2))
                    .unwrap(),
                2
            );
            runtime
                .component
                .run_now(&mut crate::room_script_world::RoomScriptWorld::new(
                    &mut runtime.ecs,
                    runtime.subject,
                ))
                .unwrap();
            assert!(
                !runtime
                    .component
                    .snapshot()
                    .unwrap()
                    .instances
                    .values()
                    .any(|instance| {
                        instance.states.values().any(|state| {
                            state.active && matches!(state.kind, StateKind::SprayPlacement(Some(_)))
                        })
                    })
            );
            runtime
                .component
                .advance_frame(
                    FIRST_TICK + 2,
                    &mut crate::room_script_world::RoomScriptWorld::new(
                        &mut runtime.ecs,
                        runtime.subject,
                    ),
                )
                .unwrap();
            let snapshot = runtime.component.snapshot().unwrap();
            let (&spray_instance, spray_wheel) = snapshot
                .instances
                .iter()
                .find(|(_, instance)| instance.graph == 0x02cf)
                .unwrap();
            assert_eq!(
                spray_wheel.variables.get(&9259),
                Some(&Value::Integer(2)),
                "{:?}",
                snapshot.diagnostics
            );
            let (spray_slot, hit) = spray_wheel
                .states
                .iter()
                .find_map(|(&slot, state)| match state.kind {
                    StateKind::SprayPlacement(Some((_, hit))) if state.active => Some((slot, hit)),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing spray placement: {:?}", snapshot.diagnostics));
            assert_eq!(
                hit.point.map(f64::from),
                vector(&spray_fixture["expected"]["point"])
            );
            assert_eq!(
                hit.normal.map(f64::from),
                vector(&spray_fixture["expected"]["normal"])
            );
            assert_eq!(
                hit.direction.map(f64::from),
                vector(&spray_input["direction"])
            );
            assert!(
                snapshot.initialization_complete(),
                "{:?}",
                snapshot.diagnostics
            );
            let mut sent_spray = None;
            for previous in before {
                let mut stream = BodyStream::new(snapshot.entity);
                stream.create_arrived();
                let base = encoder.queue_full(&mut stream, &previous).unwrap();
                assert!(stream.arrived(base.last).advanced);
                let next = encoder.project_next(snapshot, &previous).unwrap();
                let kind = match previous.view() {
                    View::Owner => {
                        DeltaKind::InitialOwner((snapshot.now_ms / FRAME_MS).try_into().unwrap())
                    }
                    View::Observer => DeltaKind::Observer { resend: false },
                };
                let change = encoder
                    .queue_delta(&mut stream, &next, kind, 16)
                    .unwrap()
                    .unwrap();
                assert!(
                    stream
                        .touched()
                        .contains(&ChangeKey::State(spray_instance, spray_slot))
                );
                if let Some(sent) = stream.sent(change.last) {
                    sent_spray = sent.snapshot.active_spray(spray_instance, spray_slot);
                }
                assert!(stream.arrived(change.last).advanced);
            }
            // Supply a synthetic anchored hit to the real codec and
            // projection. The prepared collision cache only yields world hits.
            let mut attached = snapshot.clone();
            let state = attached
                .instances
                .get_mut(&spray_instance)
                .unwrap()
                .states
                .get_mut(&spray_slot)
                .unwrap();
            let StateKind::SprayPlacement(Some((unlock, mut hit))) = state.kind else {
                unreachable!()
            };
            let anchor = &spray_fixture["attachment"];
            let anchor_id = anchor["entity"].as_u64().unwrap() as u32;
            hit.point = vector(&anchor["point"]).map(|axis| axis as f32);
            hit.normal = vector(&anchor["normal"]).map(|axis| axis as f32);
            for case in anchor["cases"].as_array().unwrap() {
                hit.attachment = Some(crate::script_init::SprayAttachment {
                    entity: anchor_id,
                    key: case["key"]
                        .as_u64()
                        .and_then(|key| std::num::NonZeroU32::new(key as u32)),
                });
                attached.instances[&spray_instance]
                    .states
                    .get_mut(&spray_slot)
                    .unwrap()
                    .kind = StateKind::SprayPlacement(Some((unlock, hit)));
                for view in [View::Owner, View::Observer] {
                    let projection = encoder.project(&attached, view).unwrap();
                    let mut stream = BodyStream::new(attached.entity);
                    stream.create_arrived();
                    let frame = encoder.queue_full(&mut stream, &projection).unwrap();
                    assert!(stream.arrived(frame.last).advanced);
                }
            }
            let report = ClientWheelUse {
                entity: snapshot.entity,
                instance: spray_instance,
                unlock: 0x0250_0000_0000_0009,
            };
            for wrong in [
                ClientWheelUse {
                    entity: report.entity + 1,
                    ..report
                },
                ClientWheelUse {
                    instance: 0,
                    ..report
                },
                ClientWheelUse {
                    unlock: report.unlock + 1,
                    ..report
                },
            ] {
                assert_eq!(runtime.queue_wheel_use(wrong, None).unwrap(), 0);
            }
            assert_eq!(runtime.queue_wheel_use(report, None).unwrap(), 1);
            runtime.pose_mut().movement.yaw = 32768;
            assert_eq!(
                runtime.queue_wheel_selection(request(spray), None).unwrap(),
                2
            );
            runtime
                .component
                .advance_frame(
                    FIRST_TICK + 3,
                    &mut crate::room_script_world::RoomScriptWorld::new(
                        &mut runtime.ecs,
                        runtime.subject,
                    ),
                )
                .unwrap();
            let during_cooldown = &runtime.component.snapshot().unwrap().instances[&spray_instance];
            assert_eq!(during_cooldown.variables.get(&61), Some(&Value::Bool(true)));
            assert!(during_cooldown.states[&spray_slot].active);
            assert_eq!(
                during_cooldown.variables.get(&8022),
                Some(&Value::Asset(report.unlock)),
            );
            assert!(
                runtime
                    .component
                    .snapshot()
                    .unwrap()
                    .initialization_complete()
            );

            let next_selection = FIRST_TICK + 2 + 1_000_u32.div_ceil(FRAME_MS as u32);
            for frame in FIRST_TICK + 4..=next_selection {
                runtime
                    .component
                    .advance_frame(
                        frame,
                        &mut crate::room_script_world::RoomScriptWorld::new(
                            &mut runtime.ecs,
                            runtime.subject,
                        ),
                    )
                    .unwrap();
            }
            let after_cooldown = runtime.component.snapshot().unwrap();
            assert_eq!(
                after_cooldown.instances[&spray_instance].variables.get(&61),
                Some(&Value::Bool(false)),
                "{:?}",
                after_cooldown.diagnostics
            );
            assert_eq!(
                runtime.queue_wheel_selection(request(spray), None).unwrap(),
                2
            );
            runtime
                .component
                .advance_frame(
                    next_selection + 1,
                    &mut crate::room_script_world::RoomScriptWorld::new(
                        &mut runtime.ecs,
                        runtime.subject,
                    ),
                )
                .unwrap();
            assert!(
                runtime
                    .component
                    .snapshot()
                    .unwrap()
                    .instances
                    .values()
                    .find(|instance| instance.graph == 0x02cf)
                    .unwrap()
                    .states
                    .values()
                    .all(|state| !state.active
                        || !matches!(state.kind, StateKind::SprayPlacement(_)))
            );
            let start =
                runtime.component.snapshot().unwrap().instances[&spray_instance].started_at_ms();
            assert_eq!(runtime.queue_wheel_use(report, None).unwrap(), 0);
            assert_eq!(runtime.queue_wheel_use(report, Some(start + 1)).unwrap(), 0);
            assert_eq!(sent_spray, Some((start, report.unlock)));
            runtime
                .component
                .set_instance_variable(
                    spray_instance,
                    8022,
                    Value::Asset(0),
                    &mut crate::room_script_world::RoomScriptWorld::new(
                        &mut runtime.ecs,
                        runtime.subject,
                    ),
                )
                .unwrap();
            assert_eq!(
                runtime
                    .queue_wheel_use(report, sent_spray.map(|(start, _)| start))
                    .unwrap(),
                1
            );
            assert_eq!(
                runtime.component.snapshot().unwrap().instances[&spray_instance]
                    .variables
                    .get(&8022),
                Some(&Value::Asset(report.unlock))
            );
            if let Some(effect) = voice_effect {
                let selection_frame = next_selection + 160;
                for frame in next_selection + 2..=selection_frame {
                    runtime
                        .component
                        .advance_frame(
                            frame,
                            &mut crate::room_script_world::RoomScriptWorld::new(
                                &mut runtime.ecs,
                                runtime.subject,
                            ),
                        )
                        .unwrap();
                }
                runtime.frame = selection_frame;
                let _ = runtime.take_script_requests();
                runtime.set_wheel_cosmetics(crate::match_scene::WheelCosmetics {
                    voice_effects: [0, effect, 0, 0],
                    ..Default::default()
                });
                let action = 0x0a90_0000_0000_019d;
                assert_eq!(
                    runtime
                        .queue_wheel_selection(request(action), None)
                        .unwrap(),
                    2
                );
                let snapshot = runtime.component.snapshot().unwrap();
                assert!(
                    snapshot.initialization_complete(),
                    "{:?}",
                    snapshot.diagnostics
                );
                let callout = snapshot
                    .instances
                    .values()
                    .find(|instance| instance.graph == 0x0686)
                    .unwrap();
                assert!(matches!(
                    callout.states[&13].kind,
                    StateKind::ClientPulse {
                        count: 0,
                        fresh_at: None
                    }
                ));
                assert_eq!(runtime.take_script_requests().len(), 1);
            }
            let emote_action = 0x0a90_0000_0000_01a1;
            if graphs.has_asset_category_entry(emote_action) {
                let emote_frame = next_selection + 500;
                let next_frame =
                    runtime.component.snapshot().unwrap().now_ms as u32 / FRAME_MS as u32 + 1;
                for frame in next_frame..=emote_frame {
                    runtime
                        .component
                        .advance_frame(
                            frame,
                            &mut crate::room_script_world::RoomScriptWorld::new(
                                &mut runtime.ecs,
                                runtime.subject,
                            ),
                        )
                        .unwrap();
                }
                runtime.frame = emote_frame;
                runtime.pose_mut().movement.yaw = 8192;
                runtime.pose_mut().movement.pitch = 1024;
                runtime.set_wheel_cosmetics(crate::match_scene::WheelCosmetics {
                    emote_aliases: [0, 0x0c80_0000_0000_0091, 0, 0],
                    emote_blend_trees: [0, 0x0040_0000_0000_0052, 0, 0],
                    ..Default::default()
                });
                assert_eq!(
                    runtime
                        .queue_wheel_selection(request(emote_action), None)
                        .unwrap(),
                    2
                );
                let snapshot = runtime.component.snapshot().unwrap();
                let (&emote_instance, emote) = snapshot
                    .instances
                    .iter()
                    .find(|(_, instance)| instance.graph == 0x023a)
                    .unwrap_or_else(|| {
                        panic!("emote graph did not start: {:?}", snapshot.diagnostics)
                    });
                let (&resource_instance, _) = snapshot
                    .instances
                    .iter()
                    .find(|(_, instance)| instance.graph == 0x1040)
                    .expect("authored emote resource preload");
                assert!(
                    snapshot.initialization_complete(),
                    "{:?}",
                    snapshot.diagnostics
                );
                assert_eq!(
                    emote.variables.get(&8908),
                    Some(&Value::Asset(0x0040_0000_0000_0052))
                );
                assert_eq!(emote.states[&24].kind, StateKind::Plain);
                assert!(emote.states[&24].active);
                assert_eq!(emote.states[&36].kind, StateKind::Plain);
                assert!(emote.states[&36].active);
                assert!(emote.states[&19].active);
                assert_eq!(emote.states[&37].kind, StateKind::Plain);
                assert!(emote.states[&37].active);
                assert_eq!(emote.states[&19].kind, StateKind::Registered { next: None });
                assert_eq!(emote.variables.get(&2291), Some(&Value::Bool(true)));
                assert_eq!(emote.variables.get(&502), Some(&Value::Float(5.625)));
                assert_eq!(emote.states[&2].kind, StateKind::Registered { next: None });
                assert_eq!(runtime.cinematic_aim(), Some([8192, 1024]));
                assert!(!snapshot.diagnostics.iter().any(|d| {
                    matches!(&d.issue, crate::script_init::Issue::Expression(crate::script_expr::EvalError::UnsupportedConfig(class)) if matches!(class.as_str(), "STU_DF7C7C63" | "STU_250DEABD" | "STUConfigVarAnimation"))
                }), "{:?}", snapshot.diagnostics);
                assert!(!snapshot.diagnostics.iter().any(|diagnostic| {
                    matches!(&diagnostic.issue, crate::script_init::Issue::UnsupportedAction(class) if class == "STU_BC5E4622")
                }), "{:?}", snapshot.diagnostics);
                let before_playback = [View::Owner, View::Observer].map(|view| {
                    let projected = encoder.project(snapshot, view).unwrap();
                    assert!(
                        projected
                            .instance_states(emote_instance)
                            .unwrap()
                            .contains(&36)
                    );
                    encoder.full(&projected).unwrap();
                    projected
                });
                let playback_frame = emote_frame + 20;
                for frame in emote_frame + 1..=playback_frame {
                    runtime
                        .component
                        .advance_frame(
                            frame,
                            &mut crate::room_script_world::RoomScriptWorld::new(
                                &mut runtime.ecs,
                                runtime.subject,
                            ),
                        )
                        .unwrap();
                }
                let playing = runtime.component.snapshot().unwrap();
                assert!(
                    playing.initialization_complete(),
                    "{:?}",
                    playing.diagnostics
                );
                let cue = playing
                    .frame_actions
                    .iter()
                    .find(|action| {
                        action.callout.instance == emote_instance && action.callout.position == 11
                    })
                    .expect("the authored client playback message");
                for previous in before_playback {
                    let mut stream = BodyStream::new(playing.entity);
                    stream.create_arrived();
                    let base = encoder.queue_full(&mut stream, &previous).unwrap();
                    assert!(stream.arrived(base.last).advanced);
                    let kind = match previous.view() {
                        View::Owner => DeltaKind::InitialOwner(playback_frame),
                        View::Observer => DeltaKind::Observer { resend: false },
                    };
                    let next = encoder.project_next(playing, &previous).unwrap();
                    let delta = encoder
                        .queue_delta(&mut stream, &next, kind, 16)
                        .unwrap()
                        .unwrap();
                    assert!(stream.arrived(delta.last).advanced);
                    assert_eq!(
                        stream.base().unwrap().1.acknowledged_callout(),
                        cue.callout.serial
                    );
                }
                assert_eq!(
                    runtime
                        .component
                        .queue_local_instance_message(
                            emote_instance,
                            crate::script_init::RoomMessage {
                                id: 0x0240_0000_0000_083a,
                                parameters: Variables::new(),
                            }
                        )
                        .unwrap(),
                    1
                );
                runtime
                    .component
                    .advance_frame(
                        playback_frame + 1,
                        &mut crate::room_script_world::RoomScriptWorld::new(
                            &mut runtime.ecs,
                            runtime.subject,
                        ),
                    )
                    .unwrap();
                let stopped = runtime.component.snapshot().unwrap();
                assert!(
                    stopped.initialization_complete(),
                    "{:?}",
                    stopped.diagnostics
                );
                assert!(
                    !stopped.instances.contains_key(&emote_instance),
                    "emote still running: {:?}",
                    stopped.instances.get(&emote_instance)
                );
                assert_eq!(runtime.cinematic_aim(), None);

                let replay_frame = playback_frame + 500;
                for frame in playback_frame + 2..replay_frame {
                    runtime
                        .component
                        .advance_frame(
                            frame,
                            &mut crate::room_script_world::RoomScriptWorld::new(
                                &mut runtime.ecs,
                                runtime.subject,
                            ),
                        )
                        .unwrap();
                }
                assert_eq!(
                    runtime
                        .queue_wheel_selection(request(emote_action), None)
                        .unwrap(),
                    2
                );
                runtime
                    .component
                    .advance_frame(
                        replay_frame,
                        &mut crate::room_script_world::RoomScriptWorld::new(
                            &mut runtime.ecs,
                            runtime.subject,
                        ),
                    )
                    .unwrap();
                let replayed = runtime.component.snapshot().unwrap();
                assert!(
                    replayed.initialization_complete(),
                    "{:?}",
                    replayed.diagnostics
                );
                assert!(!replayed.instances.contains_key(&resource_instance));
                assert_eq!(
                    replayed
                        .instances
                        .values()
                        .filter(|instance| instance.graph == 0x1040)
                        .count(),
                    1,
                    "the authored PlayScript replacement keeps a single preload"
                );
            }
        }
        if with_room && graphs.has_asset_category_data() {
            let (component, mut ecs, subject) =
                prepared_soldier_component(Arc::clone(&graphs), true);
            ecs.resource_mut::<crate::room_script_world::components::ScriptEnvResource>()
                .spatial_frame = runtime.env_mut().spatial_frame.take();
            ecs.get_mut::<crate::room_script_world::components::ScriptPoseComponent>(subject)
                .unwrap()
                .eye_position = Some(vector(&spray_input["eye"]));
            runtime.component = component;
            runtime.ecs = ecs;
            runtime.subject = subject;
            runtime.frame = FIRST_TICK;
            runtime.wheel_delivery_frame = FIRST_TICK;
            let callouts = &fixture["repeated_callouts"];
            let rest = callouts["rest_frames"].as_u64().unwrap() as u32;
            let receiver = callouts["healing_receiver_output"].as_u64().unwrap() as u32;
            let advance = |runtime: &mut PlayerBodyRuntime, frames| {
                let start = (runtime.snapshot().unwrap().now_ms / FRAME_MS) as u32;
                for frame in start + 1..=start + frames {
                    runtime
                        .component
                        .advance_frame(
                            frame,
                            &mut crate::room_script_world::RoomScriptWorld::new(
                                &mut runtime.ecs,
                                runtime.subject,
                            ),
                        )
                        .unwrap();
                    runtime.frame = frame;
                }
            };
            for key in ["greeting", "need_healing", "greeting"] {
                assert_eq!(
                    runtime
                        .queue_wheel_selection(request(asset(&callouts[key])), None)
                        .unwrap(),
                    2
                );
                advance(&mut runtime, 10);
                let snapshot = runtime.snapshot().unwrap();
                assert!(
                    snapshot.initialization_complete(),
                    "{key}: {:?}",
                    snapshot.diagnostics
                );
                if key == "need_healing" {
                    let receiver = snapshot
                        .instances
                        .values()
                        .find(|instance| instance.graph == 0x05ad)
                        .unwrap()
                        .variables
                        .get(&receiver);
                    assert!(
                        receiver.is_some(),
                        "the authored local receiver did not run"
                    );
                } else {
                    assert!(
                        snapshot
                            .instances
                            .values()
                            .any(|instance| instance.graph == 0x0341),
                        "greeting did not start at frame {}",
                        runtime.frame
                    );
                }
                advance(&mut runtime, rest);
                let snapshot = runtime.snapshot().unwrap();
                assert!(
                    snapshot.initialization_complete(),
                    "{key} follow-up: {:?}",
                    snapshot.diagnostics
                );
            }
        }
    }
}
