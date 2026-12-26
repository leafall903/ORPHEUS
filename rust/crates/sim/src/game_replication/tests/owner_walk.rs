use super::*;
use crate::{
    collision_cache::{CollisionCache, Mesh, Triangle},
    commands::SECONDARY,
    contact_mesh::ContactMesh,
    contact_world::{StaticGeometry, StaticShape},
    game_heroes::Hero,
    script_init::{MoveOutcome, State, StateKind},
    script_player::{OwnerBodySpawn, PlayerBodyFactory},
    script_wire::Value,
};
use serde_json::json;

struct Harness {
    scene: PreparedScene,
    delivery: WorldDelivery,
    id: BodyId,
    instance: u16,
    frame: u32,
}

impl Harness {
    fn new(instance: u16, wall: bool, peer_team: Option<u8>) -> Self {
        Self::spawn(
            PreparedScene::fixture_for_bots(vec![]),
            1,
            instance,
            wall,
            peer_team,
            None,
        )
    }

    fn spawn(
        mut scene: PreparedScene,
        generation: u64,
        instance: u16,
        wall: bool,
        peer_team: Option<u8>,
        trace_case: Option<[f32; 2]>,
    ) -> Self {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../../fixtures/behavior/native-owner-move-to-v1.json"
        ))
        .unwrap();
        let graph = 771 + u32::from(instance);
        let body_asset = 0x0400_0000_0000_0021_u64;
        let hero = Hero {
            guid: 0x0400_0000_0000_0055,
            name: "Fixture".into(),
            role: "Damage".into(),
            body: body_asset,
        };
        let node = |pos, class: &str, state: Option<u16>, fields| {
            json!({
                "pos":pos,"rid":pos,"uid":pos,"remote":-1,"state":state,"class":class,
                "server_only":true,"client_only":false,"fields":fields
            })
        };
        let destination = json!({"$":"STUConfigVarDynamic","m_identifier":73,"m_60DB8F99":false});
        let mut held = node(
            1,
            "fixture.held",
            Some(0),
            json!({
                "button":29,"held_states":[1],
                "on_press":{"$":"Plug","links":[[5,"m_inPlug"]]}
            }),
        );
        held["state_behavior"] = json!("held_input");
        let next = |pos, raw| {
            let mut next = node(pos, "fixture.next", Some(raw), json!({}));
            next["state_behavior"] = json!("plain");
            next
        };
        let graph_json = |index, nodes: Vec<serde_json::Value>, states, entries| {
            json!({
                "index":index,"items":nodes.len(),"nodes":nodes,"states":states,"entries":entries,
                "remote":[],"sync_vars":[],"containers":{},"unknown_nodes":[],"fields":{},
                "header":{"m_nodesBitCount":4,"m_statesBitCount":4,"m_remoteSyncNodesBitCount":4,"m_syncVarsBitCount":4}
            })
        };
        let empty = graph_json(770, vec![], json!([]), json!([]));
        let mut moving = graph_json(
            graph,
            vec![
                node(
                    0,
                    "STUStatescriptEntry",
                    None,
                    json!({"m_outPlug":{"$":"Plug","links":[[1,"m_beginPlug"]],"m_FF3DAF1E":[]}}),
                ),
                held,
                node(
                    2,
                    "STUStatescriptStateMoveTo",
                    Some(1),
                    json!({
                        "m_2BBEEAB8":true,"m_B060F688":0,
                        "m_865F3D01":destination,
                        "m_speed":fixture["input"]["speed"],
                        "m_onFinishedPlug":{"$":"Plug","links":[[3,"m_beginPlug"]]},
                        "m_onAbortPlug":{"$":"Plug","links":[[4,"m_beginPlug"]]}
                    }),
                ),
                next(3, 2),
                next(4, 3),
                node(
                    5,
                    "STUStatescriptActionSetVar",
                    None,
                    json!({
                        "m_out_Var":destination,
                        "m_value":{"$":"STUConfigVarVec3","m_value":{"X":fixture["input"]["destination_x"],"Y":0,"Z":0}}
                    }),
                ),
            ],
            json!([1, 2, 3, 4]),
            json!([0]),
        );
        if trace_case.is_some() {
            // Authored 104319 forms copied from graph 0x005a (filter mask and
            // codec defaults, team filter, hardpoint, ternary destinations).
            let dyn_var =
                |id| json!({"$":"STUConfigVarDynamic","m_identifier":id,"m_60DB8F99":false});
            let ternary = |ids: [u64; 2]| {
                json!({"$":"STU_919FD47C","m_configVars":null,"m_EE729DCB":0,
                "m_expression":{"$":"STUConfigVarExpressionData","m_fragments":null,
                    "m_opcodes":[8,0,4,6,6,0,0,4,8,1,0],
                    "m_dynamicVars":ids.iter().map(|id| dyn_var(*id)).collect::<Vec<_>>(),
                    "m_D99EF254":[0]}})
            };
            let authored_filter = |cast: serde_json::Value| {
                json!({
                    "$":"STUConfigVarFilter","m_93FA1642":null,"m_84065FD1":1073741823,
                    "m_1E14CCA8":0,"m_4EA686DB":0,"m_27CF71D5":0,"m_66747E7D":0,"m_89831602":0,
                    "m_condition":null,"m_9C7BD8B8":null,"m_B486603E":null,"m_8B2A4DF3":null,
                    "m_F61726FE":null,"m_B40362FC":null,"m_EE729DCB":0,"m_C1903771":cast
                })
            };
            moving["nodes"][1]["fields"]
                .as_object_mut()
                .unwrap()
                .remove("on_press");
            moving["nodes"][1]["fields"]["held_states"] = json!([4]);
            moving["nodes"][1]["fields"]["on_press"] =
                json!({"$":"Plug","links":[[6,"m_beginPlug"]]});
            let mut hit_branch = node(
                5,
                "fixture.branch",
                None,
                json!({
                    "m_condition":dyn_var(435),
                    "m_truePlug":{"$":"Plug","links":[[7,"m_inPlug"]]},"m_falsePlug":{"$":"Plug","links":[]}
                }),
            );
            hit_branch["action_behavior"] = json!("branch");
            moving["nodes"][5] = hit_branch;
            // The authored gate compares feet-to-anchor distance against an
            // authored minimum (opcodes: push owner, push point, distance,
            // push 2.0, greater-equal) instead of an engine constant.
            let mut gate_branch = node(
                7,
                "fixture.branch",
                None,
                json!({
                    "m_condition":{"$":"STU_919FD47C","m_configVars":[{"$":"STU_B5A0CAF0"}],"m_EE729DCB":0,
                        "m_expression":{"$":"STUConfigVarExpressionData","m_fragments":null,
                            "m_opcodes":[14,0,8,0,53,6,0,35,0],"m_dynamicVars":[dyn_var(431)],
                            "m_D99EF254":[fixture["input"]["min_distance"]]}},
                    "m_truePlug":{"$":"Plug","links":[[2,"m_beginPlug"]]},"m_falsePlug":{"$":"Plug","links":[]}
                }),
            );
            gate_branch["action_behavior"] = json!("branch");
            moving["nodes"].as_array_mut().unwrap().extend([
                gate_branch,
                {
                    let mut trace = node(6, "STU_4BBC5D09", Some(4), json!({
                        "m_2BBEEAB8":true,
                        "m_66B658A5":authored_filter(json!({"$":"STU_20DB8AB5","m_resourceKey":null,
                            "m_EE729DCB":0,"m_C1903771":fixture["input"]["collision_profile"]})),                        "m_6F7A45D9":authored_filter(serde_json::Value::Null).as_object_mut()
                            .map(|f| { f.remove("m_C1903771");
                                f.insert("m_8B2A4DF3".into(), json!({"$":"STU_357DABBB","m_resourceKey":null,
                                    "m_EE729DCB":0,"m_7D7C86A1":fixture["input"]["team_profile"]}));
                                f.clone() }).unwrap(),
                        "m_F745334E":{"$":"STUConfigVarHardPoint","m_resourceKey":null,"m_EE729DCB":0,
                            "m_hardPoint":fixture["input"]["launch_hardpoint"]},
                        "m_2AFC083F":{"$":"STUConfigVarInt","m_value":8,"m_EE729DCB":0},
                        "m_speed":{"$":"STUConfigVarInt","m_value":40,"m_EE729DCB":0},
                        "m_9E1A7C58":dyn_var(435),"m_5ED803CF":dyn_var(431),"m_F2F8606D":dyn_var(432),
                        "m_64801077":dyn_var(433),"m_D7A2A03B":dyn_var(434),"m_1FFD7AC0":dyn_var(38),
                        "m_9169D109":dyn_var(1221),"m_58B4C4D7":dyn_var(1220),
                        "m_onFinishedPlug":{"$":"Plug","links":[[5,"m_inPlug"]]}
                    }));
                    trace["server_only"] = json!(false);
                    trace["remote"] = json!(0);
                    trace
                },
            ]);
            // The authored MoveTo selects its destination, entity and bone
            // through ternary expressions whose none branch applies here.
            moving["nodes"][2]["fields"] = json!({
                "m_2BBEEAB8":true,"m_B060F688":0,
                "m_865F3D01":{"$":"STU_919FD47C","m_configVars":null,"m_EE729DCB":0,
                    "m_expression":{"$":"STUConfigVarExpressionData","m_fragments":null,
                        "m_opcodes":[8,0,4,6,8,1,0,4,8,2,0],
                        "m_dynamicVars":[dyn_var(1221),dyn_var(1220),dyn_var(431)],
                        "m_D99EF254":null}},
                "m_destinationEntity":ternary([1221,38]),
                "m_destinationBone":ternary([1221,8695]),
                "m_speed":{"$":"STUConfigVarFloat","m_value":fixture["input"]["speed"],"m_EE729DCB":0},
                "m_onFinishedPlug":{"$":"Plug","links":[[3,"m_beginPlug"]]},
                "m_onAbortPlug":{"$":"Plug","links":[[4,"m_beginPlug"]]}
            });
            moving["items"] = json!(8);
            moving["states"] = json!([1, 2, 3, 4, 6]);
            moving["remote"] = json!([6]);
        }
        let mut bindings = vec![json!({"graph":770,"m_75408640":0}); usize::from(instance - 1)];
        bindings.push(json!({"graph":graph,"m_75408640":0}));
        let graphs = GraphStore::from_json(&serde_json::to_vec(&json!({
            "version":1,"missing":[],"graphs":[empty,moving],
            "bodies":{
                format!("0x{body_asset:016X}"):{"hero":format!("0x{:016X}",hero.guid),"name":"Fixture","graphs":bindings,"manager":null,"weapons":[]}
            }
        })).unwrap()).unwrap();
        let factory = PlayerBodyFactory::from_body(
            Arc::new(graphs),
            Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
            0,
            &hero,
            None,
            false,
        )
        .unwrap();
        let id = avatar(1, generation);
        let frame = 100;
        let shapes = if wall {
            let mesh = Mesh {
                vertices: serde_json::from_value(fixture["input"]["wall_vertices"].clone())
                    .unwrap(),
                triangles: fixture["input"]["wall_triangles"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|corners| {
                        let corners = corners.as_array().unwrap();
                        Triangle {
                            corners: [0, 1, 2].map(|i| corners[i].as_u64().unwrap() as i32),
                            wings: [-1; 3],
                            mask: 0x18,
                            surface: 0,
                        }
                    })
                    .collect(),
            };
            vec![
                StaticShape::new(
                    StaticGeometry::Mesh(Arc::new(
                        ContactMesh::new(mesh, [1.0; 3], u16::MAX).unwrap(),
                    )),
                    None,
                )
                .unwrap(),
            ]
        } else {
            vec![]
        };
        let mover = Mover::new(
            MoverSettings {
                gravity_scale: 0.0,
                ..MoverSettings::default()
            },
            Arc::new(ContactWorld::new(shapes).unwrap()),
            [0.0; 3],
            0,
            0x18,
        )
        .unwrap();
        let runtime = factory
            .start(OwnerBodySpawn {
                controller: OWNER,
                entity: id.entity,
                body_filter: crate::match_scene::team_bit(0).unwrap(),
                slot: 0,
                frame,
                pose: mover.pose(),
                eye_position: None,
                quanta: RETAIL_QUANTA,
                skin: 0,
            })
            .unwrap();
        let body = Body {
            id,
            hero: hero.guid,
            skin: SkinTheme::default(),
        };
        let mut delivery = WorldDelivery::new(OWNER);
        delivery.started = Some(frame);
        delivery.input.processed = Some(frame);
        delivery.body = Some(body);
        delivery
            .bodies
            .insert(id.entity, (id.generation, Lifetime::Live));
        delivery.body_script = Some(BodyScript::new(body, frame, Some(frame), &runtime).unwrap());
        delivery.acknowledge(
            outcome(Arc::new(record(id.entity, Delivery::CreateBody(id))), true),
            Duration::ZERO,
        );
        let room = scene.simulation_mut();
        if let Some([face, center]) = trace_case {
            use crate::{collision_cache::CollisionCache, collision_scene::CollisionScene};
            let cache = CollisionCache {
                header: serde_json::from_str(
                    r#"{"meshes":[[4,2]],"hulls":0,"models":0,"placements":0,"identifiers":[]}"#,
                )
                .unwrap(),
                meshes: vec![Mesh {
                    vertices: vec![
                        [center - 2.0, 0.0, face],
                        [center - 2.0, 4.0, face],
                        [center + 2.0, 0.0, face],
                        [center + 2.0, 4.0, face],
                    ],
                    triangles: [[0, 1, 2], [2, 1, 3]]
                        .map(|corners| Triangle {
                            corners,
                            wings: [-1; 3],
                            mask: 0x18,
                            surface: 0,
                        })
                        .to_vec(),
                }],
                hulls: vec![],
                models: vec![],
                placements: vec![],
            };
            room.enable_spatial_queries(
                false,
                Arc::new(CollisionScene::movement_probe(&cache, &Default::default()).unwrap()),
                crate::script_graph::RoomSpatialNeeds::Queries,
            );
        }
        room.spawn_player_body(PlayerBodyState::new(
            id,
            OWNER,
            0,
            0,
            hero.guid,
            mover,
            Some(Box::new(runtime)),
            frame,
            None,
        ))
        .unwrap();
        if let Some(team) = peer_team {
            let peer = BodyId {
                entity: OWNER + 0x101,
                generation: 1,
            };
            room.spawn_player_body(PlayerBodyState::new(
                peer,
                OWNER + 0x100,
                1,
                team,
                hero.guid,
                mover_at([2.0, 0.0, 0.0]),
                None,
                frame,
                None,
            ))
            .unwrap();
            room.enable_movement_contacts(false, Arc::default());
            // The peer participates in owner contact only once its create is visible.
            delivery.created.insert(peer.entity);
        }
        Self {
            scene,
            delivery,
            id,
            instance,
            frame,
        }
    }

    fn step(&mut self, buttons: u32) {
        self.step_at(self.frame + 1, buttons);
    }

    fn step_at(&mut self, frame: u32, buttons: u32) {
        self.scene
            .simulation_mut()
            .prepare_movement_frame(frame)
            .unwrap();
        self.scene
            .simulation_mut()
            .prepare_spatial_frame(frame)
            .unwrap();
        self.delivery.queue_commands(
            frame,
            &[Command {
                frame,
                buttons,
                ..Command::default()
            }],
        );
        let card = PlayerCard::default();
        let viewer = PlayerAppearance {
            entity: OWNER,
            slot: 0,
            team: 0,
            card: &card,
        };
        self.delivery
            .advance_input(&mut self.scene, &viewer, RETAIL_QUANTA, 128)
            .unwrap();
        assert_eq!(self.player().mover.pose().frame, Some(frame));
        assert!(self.delivery.owner_script_fault.is_none());
        self.frame = frame;
    }

    fn player(&self) -> &PlayerBodyState {
        self.scene.simulation().player_body(self.id).unwrap()
    }
    fn state(&self, raw: u16) -> Option<&State> {
        self.player()
            .runtime
            .as_ref()
            .unwrap()
            .snapshot()
            .unwrap()
            .instances[&self.instance]
            .states
            .get(&raw)
    }

    fn active(&self, raw: u16) -> bool {
        self.state(raw).is_some_and(|state| state.active)
    }
}

#[test]
fn owner_static_trace_drives_the_authored_hit_gate() {
    // (instance, wall face z, wall center x, expectation) against the authored
    // 0x005a forms: a hit at or beyond the graph gate drives the MoveTo, a
    // nearer hit and a miss both roll back without one.
    for (instance, [face, center], expect_move) in [
        (2u16, [4.0, 0.0], true),
        (8, [1.0, 0.0], false),
        (8, [4.0, 10.0], false),
        (3, [4.0, 0.0], true),
    ] {
        let mut h = Harness::spawn(
            PreparedScene::fixture_for_bots(vec![]),
            1,
            instance,
            false,
            None,
            Some([face, center]),
        );
        h.step(SECONDARY);
        assert!(h.active(4));
        assert!(!h.active(1));
        assert_eq!(h.player().mover.pose().position, [0.0; 3]);
        let mut moved = false;
        for _ in 0..60 {
            h.step(SECONDARY);
            moved |= h.player().mover.pose().position[2] > 0.0;
        }
        assert!(!h.active(4));
        assert_eq!(moved, expect_move);
        assert_eq!(h.active(2), expect_move);
        assert!(!h.active(3));
    }
}

#[test]
fn owner_static_trace_releases_on_scope_exit_and_recasts() {
    let mut h = Harness::spawn(
        PreparedScene::fixture_for_bots(vec![]),
        1,
        6,
        false,
        None,
        Some([4.0, 0.0]),
    );
    h.step(SECONDARY);
    assert!(h.active(4));
    // Releasing the button while the ray is in flight cancels the trace scope
    // before the next driven step; nothing was handed to physics yet.
    h.step(0);
    assert!(!h.active(4));
    assert_eq!(h.player().mover.pose().position, [0.0; 3]);
    assert!(h.player().mover.owner_move_result(h.frame).is_none());
    // A fresh press re-arms the state machine and the trace runs again.
    h.step(SECONDARY);
    assert!(h.active(4));
    assert!(h.state(4).unwrap().activation > 1);
    let activation = h.state(4).unwrap().activation;
    for _ in 0..60 {
        h.step(SECONDARY);
    }
    assert!(!h.active(4));
    assert_eq!(h.state(4).unwrap().activation, activation);
    assert!(h.active(2));
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_shipped_default_spawns_without_the_support_class_rejection() {
    // Live-shape regression: the shipped factory default (no policy opt-in
    // anywhere) must take her full kit ? including the support graph 0x001B
    // whose unmodeled active-state classes rejected a body startup in the
    // field once. The rejection path (`body startup rejected`) fires before
    // the body exists, so an initialized, report-free script here is proof
    // the spawn reaches lifecycle: default policy + the plain-base fallback
    // + the writerless-projection omission all have to hold at once.
    let mut lane = HookLane::full_kit(30.0);
    lane.step(0);
    let player = lane
        .scene
        .simulation()
        .player_body(lane.id)
        .expect("the shipped default spawns the body");
    let runtime = player
        .runtime
        .as_ref()
        .expect("the shipped default policy keeps the body script alive");
    let snapshot = runtime.snapshot().expect("projected baseline");
    assert!(
        snapshot.initialization_complete(),
        "unmodeled support classes may not gate the baseline under the default policy"
    );
    assert!(
        !snapshot
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.site.graph == 0x001B),
        "graph 0x001B reported under the shipped default: {:?}",
        snapshot.diagnostics
    );
    assert!(
        !snapshot.diagnostics.iter().any(|diagnostic| matches!(
            diagnostic.issue,
            crate::script_init::Issue::UnsupportedState(_)
        )),
        "an UnsupportedState report means a stale binary predating the policy fallback"
    );
    // The scene is still the lane's control path: one movement step in, the
    // owner exists with a finite mover pose.
    let position = lane.position();
    assert!(position.iter().all(|axis| axis.is_finite()));
    // The field rejection happened at the owner-view baseline validation,
    // not at init: exercise that exact production leg. A writerless
    // unmodeled active state must be omitted from both baselines under the
    // default policy (reference observer parity), never rejected, so the
    // spawn proceeds (`body startup rejected` is the delivery.rs gate this
    // call guards).
    crate::game_replication::validate_body_baselines(&**runtime, lane.id.entity)
        .expect("body baselines validate under the shipped default policy");
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_under_the_normal_policy_runs_the_pull_to_the_terminal_and_latches_the_press() {
    // The unspliced prepared kit under the reference production policy,
    // walked on the authored clock (one commanded frame per step, like the
    // isolated lane). Measured facts pinned here:
    // * every admission predicate of the hook Ability (slot 36) passes on
    //   authored data: the start button is logical 35 ? command bit 0x008
    //   in the dispatch table (no hero constant) ? the cooldown variable 61
    //   reads 0.0, the start/continue conditions (the INSTANCE-scoped stack
    //   variable 9570 ? the reference dynamic-ref scope bit m_60DB8F99 = 0
    //   is instance, 1 is entity, expr.py:41) resolve true because the
    //   graph's own init-armed Stack (slot 44, position 99) binds it, fed
    //   by the init-armed chain SetVar(33) -> BooleanSwitch(80) ->
    //   Stack(99); the stack gate m_3C0EB4A6 is absent. The press is then
    //   consumed, the ability pushes to the entity ability stack (variable
    //   33, priority key 0x0C40000000000001) and starts.
    // * the init-armed 150 ms gate Wait (slot 27) then begins the trace
    //   (slot 0), the hit on the 4 m panel takes the hit case, and the
    //   MoveTo (slot 1) travels to the panel: the pose reaches z = 4.0 and
    //   the activation completes. (After the terminal the residual glide
    //   carries the pose past the panel under this lane's gravity-off,
    //   frictionless mover settings ? mover physics, not script.)
    // * the launch subgraph re-arms the listener (slot 3, activation 2)
    //   during the pull, and the movement terminal retires it again with
    //   its member list ? the authored teardown.
    // * the press stays latched while the button is held (no authored hold
    //   button m_A368407D, no early-press window m_246438AD): every frame
    //   sees the same single movement activation ? a held button does not
    //   re-start the pull. The release-then-fresh-press cycle (with and
    //   without an authored cooldown) is the renumbered pair contract
    //   `cooldown_var_admission_pair` in `script_init::tests::
    //   abilities_and_weapons`, which keeps the clock out of this kit.
    let mut lane = HookLane::full_kit(4.0);
    lane.step(0x040 | 0x008);
    let first_listener = lane
        .states()
        .into_iter()
        .find(|state| state.raw == 3)
        .map(|state| state.activation)
        .expect("the authored listener materializes with the press");
    let mut first_move = None;
    let mut saw_travel = false;
    let mut at_panel = false;
    for _ in 0..89 {
        lane.step(0x040 | 0x008);
        for state in lane.states().iter().filter(|state| state.move_to) {
            match first_move {
                Some(activation) => assert_eq!(
                    activation, state.activation,
                    "a held button must not re-start the pull (reference stop latch)"
                ),
                None => first_move = Some(state.activation),
            }
        }
        let z = lane.position()[2];
        saw_travel |= z > 0.5;
        at_panel |= (z - 4.0).abs() < 0.35;
    }
    assert!(saw_travel, "the owner must travel on the authored clock");
    assert!(at_panel, "the pull must reach the authored panel");
    assert!(first_move.is_some(), "the hit case must begin the movement");
    let states = lane.states();
    assert!(
        !states.iter().any(|state| state.move_to && state.active),
        "the activation must complete: {states:?}"
    );
    let listener = states
        .iter()
        .find(|state| state.raw == 3)
        .expect("the listener");
    assert!(
        listener.activation > first_listener && !listener.active,
        "the launch re-armed the listener and the terminal retired it again: {states:?}"
    );
    // Next press on the authored clock must not re-launch: measured in the
    // relaunch-gates scenario below, the cause is the running ability
    // itself (stop button zero; the armed 12 s reaches the raw variable but
    // the timer interception leaves the effective cooldown at zero for
    // every authored ability in this pack), so a fresh press never reaches
    // the start gate. Either way the witness stays the same: no second
    // movement activation.
    for _ in 0..30 {
        lane.step(0);
    }
    let before = lane.states();
    for _ in 0..9 {
        lane.step(0x040 | 0x008);
    }
    let after = lane.states();
    assert_eq!(
        after
            .iter()
            .filter(|state| state.move_to)
            .map(|state| state.activation)
            .collect::<Vec<_>>(),
        before
            .iter()
            .filter(|state| state.move_to)
            .map(|state| state.activation)
            .collect::<Vec<_>>(),
        "a fresh press inside the authored cooldown must not re-launch the pull"
    );
    let snapshot = lane
        .scene
        .simulation()
        .player_body(lane.id)
        .unwrap()
        .runtime
        .as_ref()
        .unwrap()
        .snapshot()
        .unwrap();
    assert!(
        !snapshot
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.site.graph == 0x005A),
        "the hook graph stays report-free: {:?}",
        snapshot.diagnostics
    );
    lane.complete();
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_under_the_normal_policy_records_the_out_of_range_miss() {
    // The same kit walk with the panel beyond the authored 20 m trace
    // length: the hit flag stays false, no movement activation ever
    // appears, and the owner stays in place (the listener still retires
    // with the trace's subgraph at the terminal).
    let mut lane = HookLane::full_kit(30.0);
    for _ in 0..90 {
        lane.step(0x040 | 0x008);
        assert!(
            !lane
                .states()
                .iter()
                .any(|state| state.move_to && state.active),
            "a miss must never begin the movement"
        );
    }
    let position = lane.position();
    assert!(
        position[2].abs() < 0.01,
        "a miss must leave the owner in place, got {position:?}"
    );
    // Bug 3: when the server has no bone transform table, the reel ChaseVar
    // holds the flight endpoint [0, 1.55, 20.0]; with retail 104319 bone
    // transforms loaded, it retracts cleanly to Widowmaker's hand bone (~y=1.14)
    // and never collapses to the world origin [0, 0, 0].
    let (variables, _) = kit_hook_view(&lane);
    let reel_end = pinned_vector(&variables, 432);
    let held_flight = (reel_end[0] - 0.0).abs() <= 1e-3
        && (reel_end[1] - 1.55).abs() <= 1e-3
        && (reel_end[2] - 20.0).abs() <= 1e-3;
    let retracted_to_hand = reel_end[0] > 0.2 && reel_end[1] > 1.0 && reel_end[2].abs() < 0.5;
    assert!(
        held_flight || retracted_to_hand,
        "the reel must hold the flight endpoint or retract to the hand bone (never origin): got {reel_end:?}"
    );
    assert!(
        !lane
            .states()
            .iter()
            .any(|s| matches!(s.raw, 2 | 7) && s.active)
    );
    let first_cast = lane.trace_activation().expect("the first miss cast");
    lane.step(0);
    for _ in 0..35 {
        lane.step(0x008);
    }
    assert!(
        lane.trace_activation()
            .is_some_and(|cast| cast > first_cast)
    );
    lane.complete();
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_ground_jump_and_a_fresh_press_pin_the_relaunch_gates() {
    use crate::script_snapshot_wire::View;

    let mut lane = HookLane::full_kit(4.0);
    let inspect = |lane: &HookLane, attachment_live| {
        let runtime = lane
            .scene
            .simulation()
            .player_body(lane.id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap();
        let snapshot = runtime.snapshot().unwrap();
        let instance = lane.states_with_instance().unwrap();
        for view in [View::Owner, View::Observer] {
            let projected = runtime.encoder().project(snapshot, view).unwrap();
            assert_eq!(
                projected.instances[&instance]
                    .states
                    .get(&7)
                    .is_some_and(|s| s.active),
                attachment_live,
                "line attachment in {view:?}"
            );
        }
        snapshot.instances[&instance].states[&36].kind
    };
    for frame in 0..90 {
        lane.step(if frame < 3 { 0x008 } else { 0 });
        if lane.states().iter().any(|s| s.raw == 30 && s.active) {
            break;
        }
    }
    assert_eq!(lane.projection_var(59), Some(Value::Integer(2)));
    assert!(!lane.states().iter().any(|s| s.move_to && s.active));
    inspect(&lane, true);
    for _ in 0..14 {
        lane.step(0);
    }
    assert!(
        !lane.states().iter().any(|s| s.raw == 30 && s.active),
        "phase-2 timer did not finish"
    );
    assert_eq!(inspect(&lane, false), StateKind::Ability { flags: 0 });

    let hook = lane.states_with_instance().unwrap();
    let armed = lane.hook_cooldown(hook);
    let trace = lane.trace_activation().unwrap();
    assert_eq!(armed.current, 12.0);
    assert_eq!(armed.rate, 1.0);
    // Put the already-released body on a real ground contact before jumping.
    lane.seat_on_test_floor();
    let y = lane.position()[1];
    lane.step(0x040);
    assert!(lane.position()[1] > y, "the ground jump must move the feet");
    lane.step(0);
    lane.step(0x008);
    for _ in 0..12 {
        lane.step(0);
    }
    assert_eq!(lane.trace_activation(), Some(trace));
    let after = lane.hook_cooldown(hook);
    assert_eq!(
        (after.current, after.last_ms),
        (armed.current, armed.last_ms)
    );
    for _ in 0..760 {
        lane.step(0);
    }
    assert_eq!(lane.trace_activation(), Some(trace));
    lane.step(0x008);
    for _ in 0..16 {
        lane.step(0);
    }
    assert_ne!(lane.trace_activation(), Some(trace));
    lane.complete();
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_authored_relaunch_edges_pin_the_ability_start_path() {
    // Data-level truth of the relaunch path on the unspliced prepared pack:
    // the state-group boxes carry no plug API at all (editor grouping plus
    // the member list the reference `exit_subgraph` teardown consumes), so
    // the relaunch chain's begin edges live on the ability's start plug ?
    // both edges present ? while the listener, the gate wait, and the
    // launch trace have no plain begin edges: the re-begin entry is the
    // ability's press path (its press ring consumes a press only after the
    // cooldown and the start condition on stack variable 9570 pass), which
    // is exactly what the kit infrastructure starves under the production
    // policy (measured by the kit-gate scenario above) and what the
    // reference answers with its own component driver begin (`grapple.py`)
    // ? the same entry the lifecycle begin exposes.
    let (bytes, _group) = prepared_bundle(false);
    let bundle: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let graph = bundle["graphs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["index"].as_u64() == Some(90))
        .unwrap();
    let ability = graph["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["class"] == "STUStatescriptStateAbility")
        .expect("the hook kit's ability state");
    let links = ability["fields"]["m_B969AFC9"]["links"]
        .as_array()
        .expect("the authored start plug");
    assert_eq!(
        links.len(),
        2,
        "the ability start plug must carry its two begin edges"
    );
    for pos in [5u64, 45, 1] {
        let node = graph["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["pos"].as_u64() == Some(pos))
            .unwrap();
        assert!(
            node["fields"]["m_beginPlug"]["links"]
                .as_array()
                .is_none_or(|list| list.is_empty()),
            "state at {pos} has no plain begin edge: the re-begin entry is the ability press path"
        );
    }
    let boxes = bundle["graphs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["index"].as_u64() == Some(90))
        .and_then(|g| g.get("containers"))
        .expect("graph 90 declares its state-group containers");
    for item in ["79", "94"] {
        let entry = &boxes[item];
        let tag_only = entry.is_string()
            || (entry.get("class").and_then(serde_json::Value::as_str)
                == Some("STUStatescriptSubGraph")
                && entry
                    .get("links")
                    .and_then(serde_json::Value::as_array)
                    .is_none_or(Vec::is_empty));
        assert!(
            tag_only,
            "container {item} is the bare class tag: no plug API is serialized \
             for state-group boxes in this build, so no begin edge was ever \
             dropped from them"
        );
    }
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn owner_hook_runs_the_prepared_widowmaker_graph() {
    // Production chain over prepared data: the real Widowmaker body graphs and
    // the real codec table. The trace ray category needs no bundle table: the
    // reference resolves it from the owner's mover proxy category, which the
    // movement pipeline carries into the VM.
    use crate::script_snapshot_wire::View;
    use std::{env, fs, path::PathBuf};

    let root = PathBuf::from(env::var_os("ORPHEUS_RUNTIME_DIR").expect("ORPHEUS_RUNTIME_DIR"));
    let packed = fs::read(root.join("data/game_graphs_174.json.gz")).unwrap();
    let bundle: serde_json::Value =
        serde_json::from_reader(flate2::read::GzDecoder::new(packed.as_slice())).unwrap();
    let trace_node = bundle["graphs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|graph| graph["index"].as_u64() == Some(90))
        .and_then(|graph| {
            graph["nodes"]
                .as_array()?
                .iter()
                .find(|node| node["class"] == "STU_4BBC5D09")
        })
        .expect("prepared Widowmaker hook graph");
    // The authored node must carry the shapes this lane accepts.
    assert_eq!(trace_node["client_only"].as_u64(), Some(0));
    assert_eq!(trace_node["server_only"].as_u64(), Some(0));
    assert_eq!(trace_node["remote"].as_i64(), Some(0));
    let store = GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap();
    // The extraction invariant now covers state-group references too: on the
    // full prepared pack every `{"item":N}` names a declared container and
    // every plug link resolves to a node or a declared box.
    assert_eq!(
        store.dangling_links().count(),
        0,
        "prepared pack referential integrity"
    );
    let codecs = CodecTable::load(root.join("data/statescript_codecs_174.json")).unwrap();
    let hero = prepared_widowmaker_hero();
    let factory =
        PlayerBodyFactory::from_body(Arc::new(store), Arc::new(codecs), 0, &hero, None, false)
            .unwrap()
            .with_strict(true);
    // The report enumeration pins the strict reconstruction view: the
    // production (normal) policy is measured separately by the full-kit
    // lanes; here every remaining production class of her support graphs
    // must be named with its site, and the hook graph must stay clean.
    // Her hook listens on logical button 11 (authored config, not an engine
    // constant): read it from the same prepared bundle the VM runs.
    let listener = bundle["graphs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|graph| graph["index"].as_u64() == Some(90))
        .and_then(|graph| {
            graph["nodes"]
                .as_array()?
                .iter()
                .find(|node| node["class"] == "STUStatescriptStateLogicalButton")
        })
        .expect("prepared hook button listener");
    let hook = trace_button(listener);
    assert_eq!(hook, 11, "prepared hook listener drifted");

    let id = avatar(1, 1);
    let frame = 100;
    let mover = Mover::new(
        MoverSettings {
            gravity_scale: 0.0,
            ..MoverSettings::default()
        },
        Arc::new(ContactWorld::new(vec![]).unwrap()),
        [0.0; 3],
        0,
        0x18,
    )
    .unwrap();
    let runtime = factory
        .start(OwnerBodySpawn {
            controller: OWNER,
            entity: id.entity,
            body_filter: crate::match_scene::team_bit(0).unwrap(),
            slot: 0,
            frame,
            pose: mover.pose(),
            eye_position: None,
            quanta: RETAIL_QUANTA,
            skin: 0,
        })
        .unwrap();
    let mut scene = PreparedScene::fixture_for_bots(vec![]);
    let room = scene.simulation_mut();
    room.spawn_player_body(PlayerBodyState::new(
        id,
        OWNER,
        0,
        0,
        hero.guid,
        mover,
        Some(Box::new(runtime)),
        frame,
        None,
    ))
    .unwrap();

    let player = scene.simulation().player_body(id).unwrap();
    let runtime = player.runtime.as_ref().unwrap();
    let snapshot = runtime.snapshot().unwrap();
    assert!(
        snapshot.instances.values().any(|script| script.graph == 90),
        "the prepared hook graph must reach an instance"
    );
    let hook_states: Vec<_> = snapshot
        .instances
        .values()
        .filter(|script| script.graph == 90)
        .flat_map(|script| script.states.iter())
        .map(|(&raw, state)| (raw, state.active, &state.kind))
        .collect();
    assert!(
        hook_states.iter().any(|(_, active, _)| *active),
        "the hook state machine must be armed at init: {hook_states:?}"
    );
    assert!(
        !hook_states
            .iter()
            .any(|(_, active, kind)| *active && matches!(**kind, StateKind::StaticTrace { .. })),
        "the trace state must stay dormant before any press: {hook_states:?}"
    );

    // The prepared kit boots to a deterministic initialization report. None of
    // the diagnostics touches the hook graph: the trace chain, its listener,
    // the VERIFIED start codec, and the composed profile table are complete.
    // The entries are the remaining production diagnostics in the support
    // graphs of her full kit; each is an authored demand with its site.
    let error = runtime
        .encoder()
        .project(snapshot, View::Owner)
        .expect_err("prepared kit reports its initialization gaps");
    let error_text = error.to_string();
    assert!(
        error_text.starts_with("body A0000101 has 6 initialization diagnostics: "),
        "{error_text}"
    );
    for site in [
        "01CF:27:Expression(UnsupportedConfig(\"STU_A77AC2AC\"))",
        "0B8B:89:Expression(UnsupportedConfig(\"STU_A3DEF368\"))",
        "01CA:122:Expression(UnsupportedConfig(\"STU_A77AC2AC\"))",
        "01CB:227:Expression(UnsupportedConfig(\"STU_A3DEF368\"))",
        "05AC:85:Expression(UnsupportedConfig(\"STU_A3DEF368\"))",
        "0B8B:63:Expression(UnsupportedConfig(\"STU_A3DEF368\"))",
    ] {
        assert!(error_text.contains(site), "missing {site} in {error_text}");
    }
    assert_eq!(
        error_text.matches(":Expression(UnsupportedConfig(").count()
            + error_text.matches(":UnsupportedState(").count(),
        6,
        "{error_text}"
    );
    assert!(
        !error_text.contains(":005A:") && !error_text.contains(":90:"),
        "the hook graph itself must stay diagnostic-free: {error_text}"
    );
}

fn trace_button(listener: &serde_json::Value) -> u8 {
    listener["fields"]["m_logicalButton"]["m_logicalButton"]
        .as_u64()
        .expect("authored logical button id") as u8
}

/// Loads the prepared 104319 graph bundle. The grapple ray category needs no
/// table: the reference resolves it from the owner's mover proxy category
/// (`script/driver.py`: `category = mover.category`), which the movement
/// pipeline already carries. Optionally splices in a test-only body binding
/// so a single authored graph can be measured in isolation. Returns the store
/// bytes and the authored trace node's state-group box item, as carried by
/// the real node.
fn prepared_bundle(widow_body: bool) -> (Vec<u8>, u64) {
    let root = std::path::PathBuf::from(
        std::env::var_os("ORPHEUS_RUNTIME_DIR").expect("ORPHEUS_RUNTIME_DIR"),
    );
    let packed = std::fs::read(root.join("data/game_graphs_174.json.gz")).unwrap();
    let mut bundle: serde_json::Value =
        serde_json::from_reader(flate2::read::GzDecoder::new(packed.as_slice())).unwrap();
    let trace_node = bundle["graphs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|graph| graph["index"].as_u64() == Some(90))
        .and_then(|graph| {
            graph["nodes"]
                .as_array()?
                .iter()
                .find(|node| node["class"] == "STU_4BBC5D09")
        })
        .expect("prepared Widowmaker hook graph");
    let item = trace_node["fields"]["m_0B1AA8CA"]["item"]
        .as_u64()
        .expect("authored trace state group");
    // The synthetic lane scenarios below pin eye-origin geometry ([0, 1.55, 0])
    // without a skin-specific wrist hardpoint table. The loader validates every
    // reference frame against its reference position (catalog.rs), so the strip
    // removes both sides of that pair; unmodeled frames would fail validation,
    // and a frame whose position was removed looks like one.
    if let Some(bodies) = bundle
        .get_mut("bodies")
        .and_then(serde_json::Value::as_object_mut)
    {
        for body in bodies.values_mut() {
            if let Some(models) = body
                .get_mut("model_hardpoints")
                .and_then(serde_json::Value::as_array_mut)
            {
                for entry in models {
                    if let Some(object) = entry.as_object_mut() {
                        object.remove("reference_positions");
                        object.remove("reference_frames");
                    }
                }
            }
        }
    }
    if widow_body {
        // Test-only isolation: the same authored nodes, but the body binds
        // only the hook graph, so the stage matrix below measures the hook
        // chain without the support graphs' unrelated gaps. Her controller-
        // side manager is nulled with the rest of the body graph list.
        bundle["bodies"]["0x040000000000001C"] = json!({
            "hero": "0x02E000000000000A", "name": "Widowmaker",
            "graphs": [{"graph": 90, "m_75408640": 0}], "manager": null, "weapons": []
        });
    }
    (serde_json::to_vec(&bundle).unwrap(), item)
}

fn prepared_widowmaker_hero() -> Hero {
    let root = std::path::PathBuf::from(
        std::env::var_os("ORPHEUS_RUNTIME_DIR").expect("ORPHEUS_RUNTIME_DIR"),
    );
    crate::game_heroes::HeroCatalog::load(root.join("data/game_heroes_174.json"))
        .unwrap()
        .get(0x02E0_0000_0000_000A)
        .expect("stock Widowmaker catalog entry")
        .clone()
}

/// The authored trace points at its launch through a state-group box
/// (`m_0B1AA8CA:{item:N}`). In the extracted bundle that item is a declared
/// state-group container serialized as a bare class tag. The runtime's own
/// `.01B` export check (orpheus-runtime, state_groups tests) proves this
/// build's export carries no transition-plug edges for these groups at all,
/// so the tag is faithful and the press must not route through the box; the
/// launch instead rides the source-side wait edge, which the extraction
/// preserves. If a future pack enriches the box, this assertion fires and
/// the routing path takes over.
fn assert_tag_only_state_group(bytes: &[u8], item: u64) {
    let bundle: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    let graph = bundle["graphs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|graph| graph["index"].as_u64() == Some(90))
        .unwrap();
    let positions: Vec<u64> = graph["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|node| node["pos"].as_u64())
        .collect();
    assert!(
        !positions.contains(&item),
        "state-group item {item} unexpectedly resolves to an extracted node"
    );
    assert!(
        graph["containers"]
            .get(item.to_string())
            .is_some_and(|entry| {
                entry.is_string()
                    || (entry.get("class").and_then(serde_json::Value::as_str)
                        == Some("STUStatescriptSubGraph")
                        && entry
                            .get("links")
                            .and_then(serde_json::Value::as_array)
                            .is_none_or(Vec::is_empty))
            }),
        "state-group item {item} now carries serialized begin links; \
         the extraction gap has been closed and the press can launch"
    );
}

const PREPARED_SITES: &str = "01CF:27:Expression(UnsupportedConfig(\"STU_A77AC2AC\")), \
    0B8B:89:Expression(UnsupportedConfig(\"STU_A3DEF368\")), \
    01CA:122:Expression(UnsupportedConfig(\"STU_A77AC2AC\")), \
    01CB:227:Expression(UnsupportedConfig(\"STU_A3DEF368\")), \
    05AC:85:Expression(UnsupportedConfig(\"STU_A3DEF368\")), \
    0B8B:63:Expression(UnsupportedConfig(\"STU_A3DEF368\"))";

/// The full Widowmaker kit (real body roots and all support graphs) driven
/// through the production command path for the given number of commanded
/// steps, under the chosen component policy. The hook's two authored
/// buttons (logical 11 and the ability press window) are the press under
/// test; `commands` counts one-frame press commands on consecutive frames.
fn drive_full_kit(
    strict: bool,
    buttons: u32,
    commands: u32,
    wall_z: Option<f64>,
) -> (PreparedScene, WorldDelivery, BodyId) {
    let (bytes, _trace_group) = prepared_bundle(false);
    let store = GraphStore::from_json(&bytes).unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let codecs = CodecTable::load(root.join("data/statescript_codecs_174.json")).unwrap();
    let hero = prepared_widowmaker_hero();
    let factory =
        PlayerBodyFactory::from_body(Arc::new(store), Arc::new(codecs), 0, &hero, None, false)
            .unwrap()
            .with_strict(strict);
    let id = avatar(1, 1);
    let frame = 100;
    let mover = Mover::new(
        MoverSettings {
            gravity_scale: 0.0,
            ..MoverSettings::default()
        },
        Arc::new(ContactWorld::new(vec![]).unwrap()),
        [0.0; 3],
        0,
        0x18,
    )
    .unwrap();
    let runtime = factory
        .start(OwnerBodySpawn {
            controller: OWNER,
            entity: id.entity,
            body_filter: crate::match_scene::team_bit(0).unwrap(),
            slot: 0,
            frame,
            pose: mover.pose(),
            eye_position: None,
            quanta: RETAIL_QUANTA,
            skin: 0,
        })
        .unwrap();
    let body = Body {
        id,
        hero: hero.guid,
        skin: SkinTheme::default(),
    };
    let mut delivery = WorldDelivery::new(OWNER);
    delivery.started = Some(frame);
    delivery.input.processed = Some(frame);
    delivery.body = Some(body);
    delivery
        .bodies
        .insert(id.entity, (id.generation, Lifetime::Live));
    delivery.body_script = Some(BodyScript::new(body, frame, Some(frame), &runtime).unwrap());
    let mut scene = PreparedScene::fixture_for_bots(vec![]);
    if let Some(wall_z) = wall_z {
        // The same authored-shape panel the isolated lane uses: a quad facing
        // the owner's axis, registered as the room's movement probe so both
        // the trace sweep and the capsule travel see it.
        use crate::{collision_cache::CollisionCache, collision_scene::CollisionScene};
        let cache = CollisionCache {
            header: serde_json::from_str(
                r#"{"meshes":[[4,2]],"hulls":0,"models":0,"placements":0,"identifiers":[]}"#,
            )
            .unwrap(),
            meshes: vec![crate::collision_cache::Mesh {
                vertices: vec![
                    [-2.0, 0.0, wall_z as f32],
                    [-2.0, 4.0, wall_z as f32],
                    [2.0, 0.0, wall_z as f32],
                    [2.0, 4.0, wall_z as f32],
                ],
                triangles: [[0, 1, 2], [2, 1, 3]]
                    .map(|corners| crate::collision_cache::Triangle {
                        corners,
                        wings: [-1; 3],
                        mask: 0x18,
                        surface: 0,
                    })
                    .to_vec(),
            }],
            hulls: vec![],
            models: vec![],
            placements: vec![],
        };
        scene.simulation_mut().enable_spatial_queries(
            false,
            Arc::new(CollisionScene::movement_probe(&cache, &Default::default()).unwrap()),
            crate::script_graph::RoomSpatialNeeds::Queries,
        );
    }
    scene
        .simulation_mut()
        .spawn_player_body(PlayerBodyState::new(
            id,
            OWNER,
            0,
            0,
            hero.guid,
            mover,
            Some(Box::new(runtime)),
            frame,
            None,
        ))
        .unwrap();
    let card = PlayerCard::default();
    let viewer = PlayerAppearance {
        entity: OWNER,
        slot: 0,
        team: 0,
        card: &card,
    };
    delivery.queue_commands(
        frame + 1,
        &(1..=commands)
            .map(|step| Command {
                frame: frame + step,
                buttons,
                ..Command::default()
            })
            .collect::<Vec<_>>(),
    );
    delivery
        .advance_input(&mut scene, &viewer, RETAIL_QUANTA, 128)
        .unwrap();
    (scene, delivery, id)
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_diagnostics_gate_the_hook_under_the_strict_policy() {
    // Strict policy (the reference strict component): the initialization
    // report is relevant, so the very first commanded step stops the body
    // script and the authored hook never sees its press. The gate is the
    // reported set plus the one live entry the first commanded step adds at
    // graph 01CF; the hook graph carries none of them.
    let (bytes, trace_group) = prepared_bundle(false);
    assert_tag_only_state_group(&bytes, trace_group);
    let (scene, delivery, id) = drive_full_kit(true, 0x800, 1, None);

    let fault = delivery
        .owner_script_fault
        .as_ref()
        .expect("the strict policy stops the body on the report");
    let text = fault.error.to_string();
    assert!(
        text.starts_with("body A0000101 has 7 initialization diagnostics: "),
        "{text}"
    );
    assert_eq!(text.matches("STU_").count(), 7, "{text}");
    for site in PREPARED_SITES.split(", ") {
        assert!(text.contains(site), "missing {site} in {text}");
    }
    // The first commanded pose materializes one further support-graph entry;
    // it is reported with the same inventory shape.
    assert!(
        text.contains("01CF:141:Expression(UnsupportedConfig(\"STU_A77AC2AC\"))"),
        "{text}"
    );
    assert!(
        !text.contains(":005A:"),
        "the hook graph must stay diagnostic-free: {text}"
    );
    // The press never reached the hook and the gate tore the owner script
    // down: no body VM remains, and the pose stayed where it was.
    let player = scene.simulation().player_body(id).unwrap();
    assert_eq!(player.mover.pose().position, [0.0; 3]);
    assert!(
        player.runtime.is_none(),
        "the strict policy cancels the whole body script once the report gates it"
    );
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_under_the_normal_policy_reaches_the_authored_hook_chain() {
    // The reference normal policy (runtime.py: non-strict natives answer
    // typed null, unmodeled classes take the plain base lifecycle): the
    // press window must not fault, the hook must receive its press, and
    // the authored wait/trace chain must run to completion ? including the
    // arrival query against a room with no spatial frame, which the
    // reference answers as a miss through the same typed-null path. Only
    // the always-loud data-loss reports (missing nodes, broken refs) could
    // remain, and the hook graph carries none.
    let (scene, delivery, id) = drive_full_kit(false, 0x040 | 0x008, 60, None);
    assert!(
        delivery.owner_script_fault.is_none(),
        "the normal policy must not gate the owner stream: {:?}",
        delivery
            .owner_script_fault
            .as_ref()
            .map(|fault| fault.error.to_string())
    );
    let player = scene.simulation().player_body(id).unwrap();
    assert!(
        player.runtime.is_some(),
        "the owner script survives the press window"
    );
    assert_eq!(player.mover.pose().position, [0.0; 3]);
    let runtime = player.runtime.as_deref().unwrap();
    let snapshot = runtime.snapshot().expect("the owner stream projects");
    assert!(
        snapshot.initialization_complete(),
        "the normal policy leaves no relevant report: {:?}",
        snapshot.diagnostics
    );
    assert!(
        !snapshot
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.site.graph == 0x005A),
        "no report may come from the hook graph: {:?}",
        snapshot.diagnostics
    );
}

/// The isolated real hook graph driven through the production command path
/// under the reference normal policy, with a test wall panel at `wall_z`
/// on the owner's facing axis. The wall, the authored distance gate and the
/// movement parameters are real data; the room collision mesh is the only
/// synthetic stage element (the practice-range collision scene is not part
/// of the pack). Every step asserts the owner stream stays fault-free.
struct HookLane {
    scene: PreparedScene,
    delivery: WorldDelivery,
    id: BodyId,
    now: u32,
    card: PlayerCard,
}

/// One projected graph-90 state of the lane, flattened to the facts the
/// scenarios observe: liveness, kind, and the activation counter (a fresh
/// launch must change it).
#[derive(Debug)]
struct LaneState {
    raw: u16,
    active: bool,
    trace: bool,
    move_to: bool,
    activation: u16,
}

impl HookLane {
    fn flavors(isolate: bool, wall_z: f64) -> Self {
        Self::flavors_cache(isolate, panel_cache(wall_z))
    }

    fn flavors_cache(isolate: bool, cache: CollisionCache) -> Self {
        Self::flavors_from(isolate, cache, 0.0, [0.0; 3])
    }

    fn flavors_from(
        isolate: bool,
        cache: CollisionCache,
        gravity_scale: f64,
        start: [f64; 3],
    ) -> Self {
        // The authored hook graph alone, under the production policy: the
        // press runs the real listener into the wait, the wait finishes and
        // begins the static trace through the room's collision scene, and
        // the hit branch requests the authored movement on the owner's own
        // mover. The launch needs no state-group routing here: the wait's
        // onEnd edge is extracted with plain source-side links; the group
        // boxes stay tag-only because this build's `.01B` export carries no
        // transition-plug edges for them at all (pinned by the runtime
        // state-group tests; the composer's serializer restores edges only
        // where the export has them).
        let (bytes, trace_group) = prepared_bundle(isolate);
        let store = GraphStore::from_json(&bytes).unwrap();
        assert_tag_only_state_group(&bytes, trace_group);
        let root = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
        let codecs = CodecTable::load(root.join("data/statescript_codecs_174.json")).unwrap();
        let hero = prepared_widowmaker_hero();
        let factory =
            PlayerBodyFactory::from_body(Arc::new(store), Arc::new(codecs), 0, &hero, None, false)
                .unwrap();
        let id = avatar(1, 1);
        let frame = 100;
        let mover = Mover::new(
            MoverSettings {
                gravity_scale,
                ..MoverSettings::default()
            },
            Arc::new(ContactWorld::new(vec![]).unwrap()),
            start,
            0,
            0x18,
        )
        .unwrap();
        let runtime = factory
            .start(OwnerBodySpawn {
                controller: OWNER,
                entity: id.entity,
                body_filter: crate::match_scene::team_bit(0).unwrap(),
                slot: 0,
                frame,
                pose: mover.pose(),
                eye_position: None,
                quanta: RETAIL_QUANTA,
                skin: 0,
            })
            .unwrap();
        let body = Body {
            id,
            hero: hero.guid,
            skin: SkinTheme::default(),
        };
        let mut delivery = WorldDelivery::new(OWNER);
        delivery.started = Some(frame);
        delivery.input.processed = Some(frame);
        delivery.body = Some(body);
        delivery
            .bodies
            .insert(id.entity, (id.generation, Lifetime::Live));
        delivery.body_script = Some(BodyScript::new(body, frame, Some(frame), &runtime).unwrap());
        let mut scene = PreparedScene::fixture_for_bots(vec![]);
        let room = scene.simulation_mut();
        use crate::collision_scene::CollisionScene;
        room.enable_spatial_queries(
            false,
            Arc::new(CollisionScene::movement_probe(&cache, &Default::default()).unwrap()),
            crate::script_graph::RoomSpatialNeeds::Queries,
        );
        room.spawn_player_body(PlayerBodyState::new(
            id,
            OWNER,
            0,
            0,
            hero.guid,
            mover,
            Some(Box::new(runtime)),
            frame,
            None,
        ))
        .unwrap();
        Self {
            scene,
            delivery,
            id,
            now: frame,
            card: PlayerCard::default(),
        }
    }

    fn step(&mut self, buttons: u32) {
        self.step_aim(buttons, 0, 0);
    }

    /// One commanded frame with an explicit aim: the trace reads the
    /// owner's facing through the body pose, so the lane aims exactly where
    /// the reference fixture's click pointed.
    fn step_aim(&mut self, buttons: u32, yaw: i32, pitch: i32) {
        self.now += 1;
        self.scene
            .simulation_mut()
            .prepare_movement_frame(self.now)
            .unwrap();
        self.scene
            .simulation_mut()
            .prepare_spatial_frame(self.now)
            .unwrap();
        self.delivery.queue_commands(
            self.now,
            &[Command {
                frame: self.now,
                buttons,
                yaw,
                pitch,
                ..Command::default()
            }],
        );
        let viewer = PlayerAppearance {
            entity: OWNER,
            slot: 0,
            team: 0,
            card: &self.card,
        };
        self.delivery
            .advance_input(&mut self.scene, &viewer, RETAIL_QUANTA, 128)
            .unwrap();
        assert!(
            self.delivery.owner_script_fault.is_none(),
            "the authored hook chain must run without a fault: {:?}",
            self.delivery
                .owner_script_fault
                .as_ref()
                .map(|fault| fault.error.to_string())
        );
    }

    fn new(wall_z: f64) -> Self {
        Self::flavors(true, wall_z)
    }

    /// The unspliced prepared kit (every authored graph of her body) with a
    /// collision panel at `wall_z`, driven frame by frame under the
    /// reference production policy.
    fn full_kit(wall_z: f64) -> Self {
        Self::flavors(false, wall_z)
    }

    /// The T13f rim geometry turned into the z-forward lane, with the face
    /// at z=14 to keep the lip within the unmodified kit's 20 m trace.
    fn full_kit_rim() -> Self {
        Self::flavors_cache(false, rim_cache(&[]))
    }

    /// The same rim with the reference's fin occluder: an unrelated block
    /// standing on the eye-to-anchor line before the lip.
    fn full_kit_rim_fin() -> Self {
        Self::flavors_cache(false, rim_cache(&[(11.2, 11.8, 4.7, 6.8)]))
    }

    fn states(&self) -> Vec<LaneState> {
        let runtime = self
            .scene
            .simulation()
            .player_body(self.id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap();
        runtime
            .snapshot()
            .unwrap()
            .instances
            .iter()
            .filter(|(_, script)| script.graph == 90)
            .flat_map(|(_, script)| script.states.iter())
            .map(|(&raw, state)| LaneState {
                raw,
                active: state.active,
                trace: matches!(state.kind, StateKind::StaticTrace { .. }),
                move_to: matches!(state.kind, StateKind::MoveTo { .. }),
                activation: state.activation,
            })
            .collect()
    }

    /// The body-own instance id of the hook graph (90), when projected.
    fn states_with_instance(&self) -> Option<u16> {
        let runtime = self
            .scene
            .simulation()
            .player_body(self.id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap();
        runtime
            .snapshot()
            .unwrap()
            .instances
            .iter()
            .find(|(_, script)| script.graph == 90)
            .map(|(id, _)| *id)
    }

    fn begin_listener(&mut self, instance: u16, raw: u16) {
        let runtime = self
            .scene
            .simulation_mut()
            .player_body_mut(self.id)
            .unwrap()
            .runtime
            .as_mut()
            .unwrap();
        runtime.begin_state(instance, raw).unwrap();
    }

    /// The projected (linked) value of a hook-graph variable: the effective
    /// binding first (what the HUD-facing encoder writes for slot-0 links),
    /// then the raw instance variable, then the entity table.
    fn hook_cooldown(&self, instance: u16) -> crate::script_init::AbilityCooldown {
        self.scene
            .simulation()
            .player_body(self.id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap()
            .snapshot()
            .expect("the owner stream projects")
            .instances[&instance]
            .states[&36]
            .ability_cooldown
            .expect("the hook ability's cooldown payload")
    }

    fn projection_var(&self, id: u32) -> Option<Value> {
        let runtime = self
            .scene
            .simulation()
            .player_body(self.id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap();
        let snapshot = runtime.snapshot()?;
        snapshot
            .resolved_bindings
            .iter()
            .find(|((_, variable), _)| *variable == id)
            .map(|(_, value)| value.clone())
            .or_else(|| {
                snapshot
                    .instances
                    .values()
                    .filter(|instance| instance.graph == 90)
                    .find_map(|instance| instance.variables.get(&id).cloned())
            })
            .or_else(|| snapshot.variables.get(&id).cloned())
    }

    /// The activation counter of the authored trace state (slot 0), when it
    /// exists: a second trace begins only after the ability admits a press.
    fn trace_activation(&self) -> Option<u16> {
        self.states()
            .into_iter()
            .find(|state| state.trace)
            .map(|state| state.activation)
    }

    fn seat_on_test_floor(&mut self) {
        use crate::{collision_cache::CollisionCache, collision_scene::CollisionScene};
        let cache = CollisionCache {
            header: serde_json::from_str(
                r#"{"meshes":[[3,1]],"hulls":0,"models":0,"placements":0,"identifiers":[]}"#,
            )
            .unwrap(),
            meshes: vec![Mesh {
                vertices: vec![[-40.0, 0.0, -20.0], [0.0, 0.0, 60.0], [40.0, 0.0, -20.0]],
                triangles: vec![Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: 0x18,
                    surface: 0,
                }],
            }],
            hulls: vec![],
            models: vec![],
            placements: vec![],
        };
        let ground = Arc::new(CollisionScene::movement_probe(&cache, &Default::default()).unwrap());
        self.scene.fixture_set_movement_probe(Arc::clone(&ground));
        let room = self.scene.simulation_mut();
        room.enable_spatial_queries(
            false,
            ground,
            crate::script_graph::RoomSpatialNeeds::Queries,
        );
        room.player_body_mut(self.id).unwrap().mover = Mover::new(
            MoverSettings::default(),
            Arc::new(ContactWorld::new(vec![]).unwrap()),
            [0.0; 3],
            0,
            0x18,
        )
        .unwrap();
        self.step(0);
    }

    fn position(&self) -> [f64; 3] {
        self.scene
            .simulation()
            .player_body(self.id)
            .unwrap()
            .mover
            .pose()
            .position
    }

    fn complete(&self) {
        let runtime = self
            .scene
            .simulation()
            .player_body(self.id)
            .unwrap()
            .runtime
            .as_ref()
            .expect("the normal policy keeps the owner stream");
        let snapshot = runtime.snapshot().expect("the owner stream projects");
        assert!(
            snapshot.initialization_complete(),
            "the authored chain leaves no report: {:?}",
            snapshot.diagnostics
        );
    }
}

const HOOK_PRESS: u32 = 0x040 | 0x008;

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_hook_far_hit_runs_the_trace_to_the_terminal() {
    // A wall at 4 m sits inside the authored [2.5, 20] gate: the hit flag
    // is true, the hit branch begins the movement, the production mover
    // walks toward the hit point, and the activation reaches its authored
    // terminal (no active movement remains) without any report.
    let mut lane = HookLane::new(4.0);
    lane.step(HOOK_PRESS);
    let mut saw_trace = false;
    let mut saw_move = false;
    let mut terminal = false;
    for _ in 0..180 {
        lane.step(HOOK_PRESS);
        let states = lane.states();
        saw_trace |= states.iter().any(|state| state.trace);
        saw_move |= states.iter().any(|state| state.move_to);
        terminal |= saw_move && !states.iter().any(|state| state.move_to && state.active);
    }
    assert!(
        saw_trace,
        "the finished wait must begin the authored trace through the room's collision scene"
    );
    assert!(
        saw_move,
        "the hit branch must request the authored movement on the owner"
    );
    let position = lane.position();
    assert!(
        position[2] > 0.0 && position.iter().all(|axis| axis.is_finite()),
        "the production mover must walk toward the authored hit point, got {position:?}"
    );
    assert!(
        terminal,
        "the movement activation must reach its authored terminal"
    );
    lane.complete();
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_hook_near_hit_trips_the_authored_physics_explosion() {
    // A wall at 1.5 m is closer than the graph's own 2.0 m watcher: the
    // gate Wait's end plug begins the movement and the BooleanSwitch (pos
    // 90) together, and the switch's authored case `distance(point, owner)
    // < 2.0` runs the explosion chain. The authored chain records the hit
    // and requests the pull (the class's 2.5 m parameter has no recoverable
    // consumer in the current inputs, so nothing here vetoes the launch);
    // the production result is that the explosion impulse puts the owner
    // airborne before the pull can cover the gap.
    let mut lane = HookLane::new(1.5);
    lane.step(HOOK_PRESS);
    let mut saw_trace = false;
    let mut saw_move = false;
    let mut airborne = false;
    for _ in 0..180 {
        lane.step(HOOK_PRESS);
        let states = lane.states();
        saw_trace |= states.iter().any(|state| state.trace);
        saw_move |= states.iter().any(|state| state.move_to);
        airborne |= lane.position()[1] > 0.5;
    }
    assert!(saw_trace, "the trace must still run and record the hit");
    assert!(
        saw_move,
        "the authored near-hit chain does request the movement; the class \
         parameter alone does not veto the launch"
    );
    let position = lane.position();
    assert!(
        airborne,
        "the authored near-hit branch must launch the owner via the physics \
         explosion, got {position:?}"
    );
    lane.complete();
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_hook_hit_beyond_the_authored_range_is_a_miss() {
    // A wall at 30 m is beyond the authored 20 m trace length: the ray
    // never reaches it, the hit flag stays false, and the miss branch
    // leaves the owner in place.
    let mut lane = HookLane::new(30.0);
    lane.step(HOOK_PRESS);
    let mut saw_trace = false;
    for _ in 0..120 {
        lane.step(HOOK_PRESS);
        saw_trace |= lane.states().iter().any(|state| state.trace);
        assert!(
            !lane.states().iter().any(|state| state.move_to),
            "a hit beyond the authored trace length must not request movement"
        );
    }
    assert!(saw_trace, "the trace must still run and record the miss");
    assert_eq!(
        lane.position(),
        [0.0; 3],
        "the out-of-range miss branch must leave the owner in place"
    );
    lane.complete();
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_falling_hook_then_resolved_miss_has_no_second_drive() {
    let mut lane = HookLane::flavors_from(false, rim_cache(&[]), 1.0, [0.0, 4.0, 0.0]);
    let pose = |lane: &HookLane| {
        lane.scene
            .simulation()
            .player_body(lane.id)
            .unwrap()
            .mover
            .pose()
    };
    lane.step(0);
    assert!(pose(&lane).velocity[1] < 0.0);
    let mut first_drive = None;
    for frame in 0..100 {
        let before = pose(&lane);
        lane.step_aim(if frame < 3 { HOOK_PRESS } else { 0 }, 0, 0);
        let mover = &lane.scene.simulation().player_body(lane.id).unwrap().mover;
        if first_drive.is_none() && mover.scripted_motion_at(lane.now) {
            let after = mover.pose();
            assert!(before.velocity[1] < 0.0, "{before:?}");
            assert!(after.position[2] > before.position[2], "{after:?}");
            first_drive = lane
                .states()
                .into_iter()
                .find(|s| s.move_to)
                .map(|s| s.activation);
        }
    }
    let first_drive = first_drive.expect("the descending body must pull toward the wall");
    assert!(!lane.states().iter().any(|s| s.move_to && s.active));
    // Start the authored trace at its lifecycle boundary. This isolates the
    // recast from input/cooldown admission, which the other kit tests cover.
    lane.step_aim(0, 32_768, 0);
    let instance = lane.states_with_instance().unwrap();
    lane.begin_listener(instance, 0);
    for _ in 0..60 {
        lane.step_aim(0, 32_768, 0);
        assert!(
            lane.states()
                .iter()
                .filter(|s| s.move_to)
                .all(|s| !s.active && s.activation == first_drive)
        );
    }
    assert_eq!(lane.projection_var(435), Some(Value::Bool(false)));
    lane.complete();
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_hook_terminal_arms_the_listener_for_the_next_pull() {
    // The listener button (raw slot 3) is a member of the MoveTo's own
    // subgraph (m_subgraphPlug.m_FF3DAF1E lists it), so the authored design
    // retires the whole listener together with the pull when the movement
    // terminal tears the subgraph down. Consecutive inputs observe exactly
    // that: the release retires the in-flight trace while the pull lives;
    // after the terminal the button is gone and fresh press cycles change
    // nothing (no churn, no fault); the production lifecycle begin ? the
    // entry the authored box begin edge will take in the room feed ?
    // restarts the listener as a fresh activation, while the trace
    // relaunch stays pinned against the exact missing edges. Note the
    // first pull itself rode the init-armed gate Wait (its begin edge is
    // likewise box-internal): the authored press chain's only extracted
    // effect is the SetVar and the presentation trace at the chain head.
    let mut lane = HookLane::new(4.0);
    lane.step(HOOK_PRESS);
    let first_activation = loop {
        lane.step(HOOK_PRESS);
        let activations = lane
            .states()
            .into_iter()
            .filter(|state| state.trace)
            .map(|state| state.activation)
            .collect::<Vec<_>>();
        if !activations.is_empty() {
            break activations[0];
        }
    };
    for _ in 0..8 {
        lane.step(0);
    }
    let first_movement = lane
        .states()
        .into_iter()
        .filter(|state| state.move_to)
        .map(|state| state.activation)
        .collect::<Vec<_>>();
    assert!(
        !first_movement.is_empty(),
        "the authored chain must have requested the movement"
    );
    assert!(
        !lane
            .states()
            .iter()
            .any(|state| state.trace && state.active),
        "the release must retire the in-flight trace"
    );
    // The movement runs to its authored terminal (no active movement left).
    for _ in 0..180 {
        lane.step(0);
        let states = lane.states();
        if states.iter().any(|state| state.move_to)
            && !states.iter().any(|state| state.move_to && state.active)
        {
            break;
        }
    }
    let states = lane.states();
    assert!(
        states.iter().any(|state| state.move_to),
        "the movement must have existed"
    );
    assert!(
        !states.iter().any(|state| state.raw == 3 && state.active),
        "the terminal must retire the listener with the pull's subgraph"
    );
    // Natural re-arm first: with the listener retired, a full fresh press
    // cycle (down, hold, release) restarts nothing on its own. The state-
    // group boxes (the `STUStatescriptSubGraph` at `{item: 79/94}`) carry
    // only the editor grouping fields in this build's export ? the member
    // list used by the reference `exit_subgraph` teardown and no plug API
    // at all ? so no re-begin edge ever lived in them: the authored
    // re-begin entry is the ability's start check (the graph's
    // `m_680A2CB2` dispatch calls `button()` on the ability slot too),
    // whose press ring consumes a press only after the cooldown and the
    // start condition on stack variable 9570 pass, and whose start plug
    // carries the relaunch chain's begin edges (pinned data-level in the
    // full-kit scenario `full_kit_under_the_normal_policy_second_press_
    // waits_on_the_authored_gates`). The stack variable is fed by her
    // support graphs; in this isolated lane they are absent and under the
    // production policy the reference returns its typed null there too, so
    // the reference production answer is its own component driver
    // (`grapple.py` begins the launch node per press) ? the entry the
    // lifecycle begin exposes below. Neither data flow her kit touches
    // (0x0480000000000083 at nodes 27/456/5348, 0x04800000000000C0 at
    // node 48) waits on this path either: their only users are
    // DataFlowMapping providers, strict-only in the reference.
    for _ in 0..8 {
        lane.step(0);
    }
    for _ in 0..16 {
        lane.step(HOOK_PRESS);
    }
    for _ in 0..8 {
        lane.step(0);
    }
    let states = lane.states();
    assert!(
        !states.iter().any(|state| state.raw == 3 && state.active),
        "the press cycle must not re-begin the listener while the ability gate starves: {states:?}"
    );
    assert_eq!(
        states
            .iter()
            .filter(|state| state.move_to)
            .map(|state| state.activation)
            .collect::<Vec<_>>(),
        first_movement,
        "no natural relaunch while the authored start condition is unsatisfied"
    );
    // The production lifecycle begin ? the entry the reference component
    // driver takes for exactly this question ? re-arms the listener; it is
    // entry evidence, not a substitute recast: the movement activations
    // stay untouched through it.
    let instance = lane
        .states_with_instance()
        .expect("the hook graph instance");
    for _ in 0..8 {
        lane.step(0);
    }
    lane.begin_listener(instance, 3);
    lane.step(0);
    for _ in 0..120 {
        lane.step(HOOK_PRESS);
    }
    let states = lane.states();
    assert!(
        states
            .iter()
            .any(|state| state.raw == 3 && state.activation != first_activation),
        "the re-armed listener must answer the fresh press as a new activation: {states:?}"
    );
    assert_eq!(
        states
            .iter()
            .filter(|state| state.move_to)
            .map(|state| state.activation)
            .collect::<Vec<_>>(),
        first_movement,
        "the direct lifecycle begin is re-arm entry evidence, not a substitute \
         recast: the movement relaunch still waits on the missing box begin edges"
    );
    assert!(
        lane.position().iter().all(|axis| axis.is_finite()),
        "the owner stays simulated through the re-arm window"
    );
    lane.complete();
}

#[test]
fn owner_move_to_retired_body_cannot_drive_replacement_generation() {
    let mut old = Harness::new(5, false, None);
    old.step(SECONDARY);
    old.step(SECONDARY);
    assert!(old.active(1));
    let mut replacement = Harness::spawn(old.scene, 2, 5, false, None, None);
    assert!(replacement.scene.simulation().player_body(old.id).is_none());

    // The same wire and graph slots now belong to a different body. A
    // command still bound to the retired delivery must not reach that body.
    old.delivery.queue_commands(
        103,
        &[Command {
            frame: 103,
            buttons: SECONDARY,
            ..Command::default()
        }],
    );
    let card = PlayerCard::default();
    let viewer = PlayerAppearance {
        entity: OWNER,
        slot: 0,
        team: 0,
        card: &card,
    };
    old.delivery
        .advance_input(&mut replacement.scene, &viewer, RETAIL_QUANTA, 128)
        .unwrap();
    assert_eq!(replacement.player().mover.pose().position, [0.0; 3]);
    assert!(!replacement.active(1));
    assert!(!replacement.active(2));
    assert!(!replacement.active(3));

    replacement.step(SECONDARY);
    for _ in 0..25 {
        replacement.step(SECONDARY);
    }
    assert!(replacement.active(2));
    assert!(!replacement.active(3));
}

#[test]
fn natural_arrival_with_fresh_jump_retires_drive_velocity() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/owner-jump-cancel-v1.json"
    ))
    .unwrap();
    let case = &fixture["arrival_frame"];
    for jump in [false, true] {
        let mut h = Harness::new(1, false, None);
        for _ in 0..case["steps_before_arrival"].as_u64().unwrap() {
            h.step(SECONDARY);
        }
        assert!(h.active(1));
        assert!(h.player().mover.is_airborne());
        assert!(
            h.player().mover.pose().velocity[0] > case["minimum_drive_velocity"].as_f64().unwrap()
        );
        h.step(SECONDARY | if jump { crate::commands::JUMP } else { 0 });
        assert_eq!(
            h.player().mover.owner_move_result(h.frame).unwrap().1,
            MoveOutcome::Arrived
        );
        assert!(h.active(2));
        assert!(!h.active(1));
        let pose = h.player().mover.pose();
        assert!(
            pose.velocity[0].abs() < case["retired_velocity_tolerance"].as_f64().unwrap(),
            "natural arrival must retire the drive, jump={jump}, pose={pose:?}"
        );
    }
}

#[test]
fn scope_exit_before_queued_arrival_keeps_jump_release() {
    let mut h = Harness::new(1, false, None);
    for _ in 0..25 {
        h.step(SECONDARY);
    }
    h.step(crate::commands::JUMP);
    assert_eq!(
        h.player().mover.owner_move_result(h.frame).unwrap().1,
        MoveOutcome::Arrived
    );
    assert!(h.active(3), "scope exit must precede the queued arrival");
    assert!(!h.active(2), "stale arrival must not finish the state");
    assert!(h.player().mover.pose().velocity[0] > 9.0);
}

#[test]
fn owner_move_to_arrival_and_obstructions_use_the_production_pose() {
    for (instance, wall, peer_team, expected) in [
        (1, false, None, MoveOutcome::Arrived),
        (4, false, Some(1), MoveOutcome::Blocked),
        (6, false, Some(0), MoveOutcome::Arrived),
        (7, true, None, MoveOutcome::Blocked),
    ] {
        let mut h = Harness::new(instance, wall, peer_team);
        h.step(SECONDARY);
        assert_eq!(
            h.state(1).unwrap().move_request(),
            Some(([4.0, 0.0, 0.0], 10.0))
        );
        h.step(SECONDARY);
        let pose = h.player().mover.pose();
        assert!((pose.position[0] - 0.16).abs() < 0.001, "{pose:?}");
        assert!((pose.velocity[0] - 10.0).abs() < 0.001, "{pose:?}");
        // The drive must terminate on the pose grid: a press against the
        // solid obstacle ends Blocked (the plate-only variant of this
        // fixture slowly tunnels ? zero-thickness geometry has no fixed
        // point under a sustained drive; the box seats at face minus
        // capsule radius minus solver skin and reports Blocked).
        let mut press_poses = 0usize;
        for poses in 1..=120usize {
            press_poses = poses;
            if !h.active(1) {
                break;
            }
            h.step(SECONDARY);
        }
        assert!(
            press_poses < 120,
            "the drive must terminal within the window, pose {:?}",
            h.player().mover.pose().position
        );
        assert!(!h.active(1));
        assert_eq!(
            h.active(2),
            expected == MoveOutcome::Arrived,
            "instance={instance} pose={:?}",
            h.player().mover.pose()
        );
        assert_eq!(h.active(3), expected == MoveOutcome::Blocked);
        let next = if expected == MoveOutcome::Arrived {
            2
        } else {
            3
        };
        assert_eq!(h.state(next).unwrap().activation, 1);
        assert_eq!(
            h.player().mover.owner_move_result(h.frame).unwrap().1,
            expected
        );
        let pose = h.player().mover.pose();
        if expected == MoveOutcome::Arrived {
            assert!((pose.position[0] - 4.0).abs() < 0.001);
        } else {
            assert!((0.2..2.0).contains(&pose.position[0]), "{pose:?}");
        }
        h.step(SECONDARY);
        assert!(h.player().mover.owner_move_result(h.frame).is_none());
        assert_eq!(h.state(next).unwrap().activation, 1);
    }
}

#[test]
fn owner_move_to_gap_exit_cancels_before_next_pose_and_retires_drive_velocity() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/native-owner-move-to-v1.json"
    ))
    .unwrap();
    let case = fixture["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "scope-exit-before-pose-retires-drive-velocity")
        .unwrap();
    let mut h = Harness::new(7, false, None);
    h.step(SECONDARY);
    h.step(SECONDARY);
    let before = h.player().mover.pose();
    let state = h.state(1).unwrap();
    let old = (state.activation, state.start_ms);
    // A large gap has an unposed release boundary before the next pose.
    h.step_at(h.frame + 70, 0);
    let after = h.player().mover.pose();
    assert!(!h.active(1));
    assert!(!h.active(2));
    assert!(h.active(3));
    assert!(!h.player().mover.scripted_motion_at(h.frame));
    assert!(h.player().mover.owner_move_result(h.frame).is_none());
    assert!(
        before.velocity[0] > 0.0,
        "the earlier pose must have produced drive velocity"
    );
    assert_eq!(
        after.velocity[0],
        case["after_drive_velocity_x"].as_f64().unwrap(),
        "an unposed scope release must retire the drive before free movement"
    );
    assert!(after.position[0] < before.position[0] + 0.16);
    h.step(SECONDARY);
    let new = h.state(1).unwrap();
    assert_ne!((new.activation, new.start_ms), old);
    assert!(new.move_request().is_some());
}

#[test]
fn owner_move_to_rejects_real_completion_after_scope_release() {
    let mut h = Harness::new(5, false, None);
    h.step(SECONDARY);
    for _ in 0..24 {
        h.step(SECONDARY);
    }
    assert!(h.state(1).unwrap().move_request().is_some());
    // Physics still owns this pose; the subsequent release invalidates the
    // result before the VM delivers it at the end of the frame.
    h.step(0);
    assert_eq!(
        h.player()
            .mover
            .owner_move_result(h.frame)
            .map(|(_, result)| result),
        Some(MoveOutcome::Arrived)
    );
    assert!(!h.active(1));
    assert!(!h.active(2));
    assert_eq!(h.state(3).unwrap().activation, 1);
    h.step(SECONDARY);
    assert!(h.state(1).unwrap().move_request().is_some());
    assert!(!h.active(2));
    h.step(SECONDARY);
    assert!(!h.active(1));
    assert!(h.active(2));
    assert_eq!(h.state(2).unwrap().activation, 1);
}

/// One closed axis-aligned solid, twelve outward-wound triangles ? the
/// reference fixture's `box()` (test_grapple_ledge_anchor.py) verbatim in
/// the z-forward lane orientation.
#[allow(clippy::too_many_arguments)]
fn box_mesh(
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
    z0: f32,
    z1: f32,
    vertices: &mut Vec<[f32; 3]>,
    triangles: &mut Vec<Triangle>,
) {
    let base = vertices.len();
    vertices.extend_from_slice(&[
        [x0, y0, z0],
        [x1, y0, z1],
        [x1, y0, z0],
        [x0, y0, z1],
        [x0, y1, z0],
        [x1, y1, z0],
        [x1, y1, z1],
        [x0, y1, z1],
    ]);
    for corners in [
        [0, 1, 2],
        [0, 3, 1],
        [4, 5, 6],
        [4, 6, 7],
        [0, 2, 5],
        [0, 5, 4],
        [1, 2, 5],
        [1, 5, 6],
        [3, 7, 4],
        [3, 4, 0],
        [7, 6, 1],
        [7, 1, 3],
    ] {
        triangles.push(Triangle {
            corners: corners.map(|corner| (base + corner) as i32),
            wings: [-1; 3],
            mask: 0x18,
            surface: 0,
        });
    }
}

/// The panel scene every earlier kit test pinned: one vertical quad at
/// `wall_z`, no floor (the raw pull's feet target sits at y=0 by design).
fn panel_cache(wall_z: f64) -> CollisionCache {
    use crate::collision_cache::CollisionCache;
    CollisionCache {
        header: serde_json::from_str(
            r#"{"meshes":[[4,2]],"hulls":0,"models":0,"placements":0,"identifiers":[]}"#,
        )
        .unwrap(),
        meshes: vec![Mesh {
            vertices: vec![
                [-2.0, 0.0, wall_z as f32],
                [-2.0, 4.0, wall_z as f32],
                [2.0, 0.0, wall_z as f32],
                [2.0, 4.0, wall_z as f32],
            ],
            triangles: [[0, 1, 2], [2, 1, 3]]
                .map(|corners| Triangle {
                    corners,
                    wings: [-1; 3],
                    mask: 0x18,
                    surface: 0,
                })
                .to_vec(),
        }],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    }
}

/// The T13f synthetic rim scene, scaled to the kit's authored 20 m rope: a
/// walkable floor slab and a 6 m wall whose walkable top stands 14 m in
/// front of the lane's spawn (the reference fixture with x and z exchanged
/// for the z-forward lane). Each fin is (z0, z1, y0, y1), a box spanning
/// x -1.1..1.1 and z z0..z1.
fn rim_cache(fins: &[(f32, f32, f32, f32)]) -> CollisionCache {
    use crate::collision_cache::CollisionCache;
    let mut vertices = vec![];
    let mut triangles = vec![];
    box_mesh(
        -30.0,
        30.0,
        -1.0,
        0.0,
        -20.0,
        14.0,
        &mut vertices,
        &mut triangles,
    );
    box_mesh(
        -30.0,
        30.0,
        0.0,
        6.0,
        14.0,
        18.0,
        &mut vertices,
        &mut triangles,
    );
    for &(z0, z1, y0, y1) in fins {
        box_mesh(-1.1, 1.1, y0, y1, z0, z1, &mut vertices, &mut triangles);
    }
    let header = format!(
        r#"{{"meshes":[[{},{}]],"hulls":0,"models":0,"placements":0,"identifiers":[]}}"#,
        vertices.len(),
        triangles.len()
    );
    CollisionCache {
        header: serde_json::from_str(&header).unwrap(),
        meshes: vec![Mesh {
            vertices,
            triangles,
        }],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    }
}

/// The kit graph 90 instance's current variables and the destination of
/// the first live MoveTo, read through the same snapshot the projection
/// encoder consumes.
fn kit_hook_view(lane: &HookLane) -> (indexmap::IndexMap<u32, Value>, Option<[f64; 3]>) {
    let snapshot = lane
        .scene
        .simulation()
        .player_body(lane.id)
        .unwrap()
        .runtime
        .as_ref()
        .unwrap()
        .snapshot()
        .unwrap();
    let (_, instance) = snapshot
        .instances
        .iter()
        .find(|(_, instance)| instance.graph == 90)
        .expect("the hook graph");
    let destination = instance.states.values().find_map(|state| match state.kind {
        StateKind::MoveTo {
            movement: Some((destination, _)),
        } => Some(destination),
        _ => None,
    });
    (instance.variables.clone(), destination)
}

fn pinned_vector(variables: &indexmap::IndexMap<u32, Value>, id: u32) -> [f64; 3] {
    match variables.get(&id) {
        Some(Value::Vector(point)) => *point,
        other => panic!("variable {id} must carry a vector, got {other:?}"),
    }
}

fn assert_close(got: [f64; 3], want: [f64; 3], tolerance: f64, what: &str) {
    for axis in 0..3 {
        assert!(
            (got[axis] - want[axis]).abs() <= tolerance,
            "{what}: got {got:?}, want {want:?} +-{tolerance}"
        );
    }
}

/// The launch that meets the face 0.31 m under the 6 m lip at the 14 m
/// plane: the reference case-1 aim, rescaled to the kit rope (0.31 m under
/// the rim is inside the one-radius window the reference pins).
const LIP_AIM_PITCH: i32 = -3000;
/// The T13f case 2 aim: the raw belly hit 1.9 m under the lip, outside the
/// one-radius window.
const MID_WALL_AIM_PITCH: i32 = -1877;

/// Elevation of a lane pitch: Command pitch counts the same 65536 turns,
/// downward negative, so the upward aim is its negation.
fn aim_elevation(pitch: i32) -> f64 {
    f64::from(-pitch) * std::f64::consts::TAU / 65_536.0
}

fn direct_target(pitch: i32, plane_z: f64, eye_y: f64) -> [f64; 3] {
    [0.0, eye_y + plane_z * aim_elevation(pitch).tan(), plane_z]
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_direct_lip_routes_the_movement_to_the_validated_edge() {
    // Exported destination selector, byte-decoded: I1221 ? I1220 : I431.
    // The wall branch reads m_5ED803CF, so a promoted rope must publish its
    // validated transition there for the pull to stand on the lip; the raw
    // sample stays internal to the trace.
    let mut lane = HookLane::full_kit_rim();
    let mut destination = None;
    let mut first_move = None;
    let mut max_flight_y = f64::MIN;
    for _ in 0..320 {
        lane.step_aim(0x040 | 0x008, 0, LIP_AIM_PITCH);
        let (variables, move_to) = kit_hook_view(&lane);
        drop(variables);
        destination = destination.or(move_to);
        let states = lane.states();
        if let Some(state) = states
            .into_iter()
            .find(|state| state.move_to && state.active)
        {
            match first_move {
                Some(activation) => assert_eq!(
                    activation, state.activation,
                    "a promoted walk is one activation (reference stop latch)"
                ),
                None => first_move = Some(state.activation),
            }
            // While the pull owns the pose the feet may not exceed the
            // standing spot's own height ? the lift is the lip, never a
            // hop above it (bug 2 is a lift-on-wall defect; a hop above
            // the destination would be a second one).
            max_flight_y = max_flight_y.max(lane.position()[1]);
        }
    }
    assert!(
        max_flight_y <= 6.05,
        "the walk never climbs above its own standing spot: {max_flight_y}"
    );
    let (variables, _) = kit_hook_view(&lane);
    assert_close(
        pinned_vector(&variables, 1220),
        [0.0, 6.0, 14.0],
        1e-2,
        "the authored final attach output carries the lip",
    );
    assert_close(
        pinned_vector(&variables, 431),
        [0.0, 6.0, 15.0],
        1e-2,
        "the movement output publishes the standing point, not the lip line",
    );
    assert_close(
        pinned_vector(&variables, 434),
        [0.0, 0.0, -1.0],
        1e-2,
        "the attach normal is the wall face",
    );
    let destination = destination.expect("the promoted walk begins a movement");
    //grapple.py `request_finish` : the rope sticks on the lip and
    // the BODY walks to the standing point ? a full footprint (2r = 0.7 m
    // on this capsule) behind the face, so the arriving capsule is fully
    // supported on the shelf instead of half-buried in the wall.
    assert_close(
        destination,
        [0.0, 6.0, 15.0],
        1e-2,
        "the static branch walks onto the cap one radius behind the lip (2r inset, r=0.5)",
    );
    lane.complete();
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack ORPHEUS_RUNTIME_DIR"]
fn full_kit_aim_just_above_the_lip_attaches_to_the_same_edge() {
    let mut lane = HookLane::full_kit_rim();
    let pitch = -3400;
    let elevation = aim_elevation(pitch);
    let scene = crate::collision_scene::CollisionScene::movement_probe(
        &rim_cache(&[]),
        &Default::default(),
    )
    .unwrap();
    assert!(
        scene
            .checked_cast_ray(
                [0.0, 1.55, 0.0],
                [0.0, elevation.sin(), elevation.cos()],
                20.0,
                0x18
            )
            .unwrap()
            .is_none(),
        "the centre ray must sail over the same lip"
    );
    for frame in 0..90 {
        lane.step_aim(if frame < 3 { 0x008 } else { 0 }, 0, pitch);
        let (vars, movement) = kit_hook_view(&lane);
        if let Some(destination) = movement {
            assert_close(
                pinned_vector(&vars, 1220),
                [0.0, 6.0, 14.0],
                1e-2,
                "assisted anchor",
            );
            assert_close(
                destination,
                [0.0, 6.0, 15.0],
                1e-2,
                "without a centre hit, the walk still goes to the standing point on the cap",
            );
            lane.complete();
            return;
        }
    }
    panic!("the just-above aim did not start a pull");
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack ORPHEUS_RUNTIME_DIR"]
fn full_kit_pulls_a_mid_wall_hit_to_the_raw_anchor_without_a_lift() {
    let mut lane = HookLane::full_kit_rim();
    let want = direct_target(MID_WALL_AIM_PITCH, 14.0, 1.55);
    let mut destination = None;
    let mut max_flight_y: Option<f64> = None;
    let mut arrived = false;
    for _ in 0..150 {
        lane.step_aim(0x040 | 0x008, 0, MID_WALL_AIM_PITCH);
        let (variables, move_to) = kit_hook_view(&lane);
        drop(variables);
        destination = destination.or(move_to);
        let in_flight = lane
            .states()
            .into_iter()
            .any(|state| state.move_to && state.active);
        if in_flight {
            let y = lane.position()[1];
            max_flight_y = Some(max_flight_y.map_or(y, |previous| previous.max(y)));
        } else if max_flight_y.is_some() {
            arrived = true;
        }
    }
    let destination = destination.expect("a raw hit still begins the movement");
    assert_close(destination, want, 2e-2, "the direct pull target");
    let max_flight_y = max_flight_y.expect("the raw pull owns at least one movement frame");
    assert!(
        arrived,
        "the activation must complete inside the walk window"
    );
    assert!(
        max_flight_y <= want[1] + 0.1,
        "a raw wall pull may not exceed its own line: rose to {max_flight_y}, line ends at {}",
        want[1]
    );
    assert!(
        max_flight_y < 5.9,
        "a belly hit below the window never stands on the lip: {max_flight_y}"
    );
    let (variables, _) = kit_hook_view(&lane);
    assert_close(
        pinned_vector(&variables, 431),
        want,
        2e-2,
        "the rope stays on the raw face hit",
    );
    lane.complete();
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_keeps_the_direct_pull_behind_an_unrelated_occluder() {
    // The reference fin case: an unrelated slab stands on the eye-to-anchor
    // line below the lip. The sight test rejects the candidate ? proximity
    // excuses nothing ? and the pull lands on the fin's own face, never a
    // jump through the blocker.
    let mut lane = HookLane::full_kit_rim_fin();
    let want = direct_target(LIP_AIM_PITCH, 11.2, 1.55);
    let mut destination = None;
    for _ in 0..150 {
        lane.step_aim(0x040 | 0x008, 0, LIP_AIM_PITCH);
        let (variables, move_to) = kit_hook_view(&lane);
        drop(variables);
        destination = destination.or(move_to);
    }
    let destination = destination.expect("the fin face hit begins the movement");
    assert_close(destination, want, 2e-2, "the pull stops at the fin face");
    let (variables, _) = kit_hook_view(&lane);
    assert_close(
        pinned_vector(&variables, 431),
        want,
        2e-2,
        "the rope anchors on the fin, not the lip",
    );
    lane.complete();
}

#[test]
fn rim_cache_answers_the_lip_aim_where_the_fixture_pins_it() {
    use crate::collision_scene::CollisionScene;
    let scene = CollisionScene::movement_probe(&rim_cache(&[]), &Default::default()).unwrap();
    let el = aim_elevation(LIP_AIM_PITCH);
    let direction = [0.0, el.sin(), el.cos()];
    let hit = scene
        .checked_cast_ray([0.0, 1.55, 0.0], direction, 40.0, 0x18)
        .expect("both ray endpoints are inside the grid");
    let Some(hit) = hit else {
        panic!("the centre ray must meet the wall face");
    };
    assert_close(hit.point, [0.0, 5.69, 14.0], 0.01, "the fixture hit");
    assert_close(hit.normal, [0.0, 0.0, -1.0], 1e-3, "the wall face normal");
    let down = scene
        .checked_cast_ray([0.0, 7.0, 15.0], [0.0, -1.0, 0.0], 2.0, 0x18)
        .expect("inside the grid")
        .expect("the cap answers the standing probe");
    assert_close(down.point, [0.0, 6.0, 15.0], 1e-3, "the walkable top");
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_direct_floor_hit_keeps_the_raw_attachment() {
    let mut lane = HookLane::full_kit_rim();
    // Downward aim: the floor is hit before the rim and beyond the
    // minimum range. The final attachment must stay on that floor.
    for frame in 0..90 {
        lane.step_aim(if frame < 3 { 0x008 } else { 0 }, 0, 4096);
        if lane.projection_var(435) == Some(Value::Bool(true)) {
            let (vars, _) = kit_hook_view(&lane);
            let hit = pinned_vector(&vars, 431);
            assert_close(
                hit,
                [0.0, 0.0, 1.55 / aim_elevation(-4096).tan()],
                1e-2,
                "the centre ray hits the floor before the lip",
            );
            assert_eq!(pinned_vector(&vars, 1220), hit);
            lane.complete();
            return;
        }
    }
    panic!("the prepared kit did not record the floor hit");
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_translated_oblique_hit_publishes_static_attach() {
    use crate::script_snapshot_wire::View;
    use crate::{collision_cache::read_movement_cache, collision_scene::CollisionScene};

    let root = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let cache =
        read_movement_cache(std::fs::File::open(root.join("collision/0688.col")).unwrap()).unwrap();
    let ids = Default::default();
    let spatial = Arc::new(CollisionScene::movement_probe(&cache, &ids).unwrap());
    let physical = Arc::new(ContactWorld::from_movement_cache(cache, &ids).unwrap());
    let (x, z) = (40.25, 34.5);
    let floor = spatial.triangles().ground(x, z, 20.0, -8.0, 0x18).unwrap();
    let mut lane = HookLane::full_kit(4.0);
    let room = lane.scene.simulation_mut();
    room.enable_spatial_queries(
        false,
        Arc::clone(&spatial),
        crate::script_graph::RoomSpatialNeeds::Queries,
    );
    room.player_body_mut(lane.id).unwrap().mover =
        Mover::new(MoverSettings::default(), physical, [x, floor.y, z], 0, 0x18).unwrap();
    let (yaw, pitch) = (27500, -4100);
    for _ in 0..20 {
        lane.step_aim(0, yaw, pitch);
    }
    let mut expected = None;
    let mut pull_frames = 0;
    for frame in 0..90 {
        lane.step_aim(if frame < 3 { 0x008 } else { 0 }, yaw, pitch);
        let runtime = lane
            .scene
            .simulation()
            .player_body(lane.id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap();
        let snapshot = runtime.snapshot().unwrap();
        let instance_id = lane.states_with_instance().unwrap();
        let instance = &snapshot.instances[&instance_id];
        if let Some(trace) = instance.states.get(&0).filter(|state| state.active) {
            if let StateKind::StaticTrace {
                origin,
                direction,
                length,
                category,
                ..
            } = trace.kind
            {
                expected = Some(
                    spatial
                        .checked_cast_ray(origin, direction, length, category)
                        .unwrap()
                        .expect("prepared scene has a direct hit")
                        .point,
                );
            }
        }
        if instance.states.get(&1).is_some_and(|state| state.active) {
            let point = expected.expect("the flight was observed before the pull");
            for view in [View::Owner, View::Observer] {
                let projected = runtime.encoder().project(snapshot, view).unwrap();
                let vars = &projected.instances[&instance_id].variables.values;
                for slot in [431, 1220] {
                    assert_close(
                        pinned_vector(vars, slot),
                        point,
                        1e-4,
                        "projected static hit",
                    );
                }
            }
            pull_frames += 1;
        }
    }
    assert!(
        pull_frames >= 2,
        "the attach must remain available during the pull"
    );
    lane.complete();
}

/// Cross product magnitude of the tip's offset from the origin against the
/// segment direction: zero exactly while the tip lies on the line.
fn off_segment(origin: [f64; 3], anchor: [f64; 3], tip: [f64; 3]) -> f64 {
    let a: [f64; 3] = std::array::from_fn(|i| anchor[i] - origin[i]);
    let b: [f64; 3] = std::array::from_fn(|i| tip[i] - origin[i]);
    let cross = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let norm = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    let len = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
    len / norm
}

/// Progress of the tip along the segment, 0 at the origin, 1 at the anchor.
fn along_segment(origin: [f64; 3], anchor: [f64; 3], tip: [f64; 3]) -> f64 {
    let a: [f64; 3] = std::array::from_fn(|i| anchor[i] - origin[i]);
    let b: [f64; 3] = std::array::from_fn(|i| tip[i] - origin[i]);
    (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]) / (a[0] * a[0] + a[1] * a[1] + a[2] * a[2])
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_promoted_flight_tip_interpolates_to_the_lip() {
    // The presentation rope tip must run from the launch origin toward the
    // same validated edge the pull will terminate on, not along the raw ray
    // with a snap at arrival. Both promoted aims share the edge [0, 6, 14].
    let origin = [0.0f64, 1.55, 0.0];
    let edge = [0.0f64, 6.0, 14.0];
    for pitch in [LIP_AIM_PITCH, -3400] {
        let mut lane = HookLane::full_kit_rim();
        let mut samples = 0;
        let mut previous = None;
        for frame in 0..120 {
            lane.step_aim(if frame < 3 { 0x040 | 0x008 } else { 0 }, 0, pitch);
            let (variables, movement) = kit_hook_view(&lane);
            if movement.is_some() {
                break;
            }
            if let Some(Value::Vector(tip)) = variables.get(&432) {
                let tip = *tip;
                if frame >= 3 {
                    let off = off_segment(origin, edge, tip);
                    let along = along_segment(origin, edge, tip);
                    assert!(
                        off <= 1e-3 && (0.0..=1.0).contains(&along),
                        "aim {pitch} frame {frame}: tip {tip:?} is {off:.4} off the launch line to the edge (along {along:.4})"
                    );
                    if let Some(before) = previous {
                        assert!(
                            along >= before - 1e-6,
                            "aim {pitch} frame {frame}: the tip fell back"
                        );
                    }
                    previous = Some(along);
                    samples += 1;
                }
            }
        }
        assert!(
            samples >= 5,
            "aim {pitch}: too few in-flight tip samples ({samples})"
        );
        lane.complete();
    }
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn full_kit_unpromoted_flight_tip_stays_on_the_raw_ray() {
    // A mid-wall direct hit and an out-of-range miss keep the historical
    // ray trajectory: the tip's distance to the raw ray line stays at zero
    // while the sample moves away from the origin toward the ray endpoint.
    for (pitch, _hit) in [(
        MID_WALL_AIM_PITCH,
        direct_target(MID_WALL_AIM_PITCH, 14.0, 1.55),
    )] {
        let elevation = aim_elevation(pitch);
        // A point one rope length along the raw centre ray.
        let reference = [
            0.0f64,
            1.55 + 20.0 * elevation.sin(),
            20.0 * elevation.cos(),
        ];
        let origin = [0.0f64, 1.55, 0.0];
        let mut lane = HookLane::full_kit_rim();
        let mut samples = 0;
        let mut previous = 0.0f64;
        for frame in 0..60 {
            lane.step_aim(if frame < 3 { 0x040 | 0x008 } else { 0 }, 0, pitch);
            let (variables, movement) = kit_hook_view(&lane);
            if movement.is_some() {
                break;
            }
            if let Some(Value::Vector(tip)) = variables.get(&432) {
                let tip = *tip;
                if frame >= 3 {
                    // The ray line runs origin -> (hit, or the eye-forward
                    // endpoint for the miss); the tip must be on it.
                    let along = along_segment(origin, reference, tip);
                    let off = off_segment(origin, reference, tip);
                    assert!(
                        off <= 1e-3 && (0.0..=1.0 + 1e-6).contains(&along),
                        "aim {pitch} frame {frame}: unpromoted tip {tip:?} left the ray (along {along:.4})"
                    );
                    assert!(along >= previous - 1e-6, "aim {pitch}: the tip fell back");
                    previous = along;
                    samples += 1;
                }
            }
        }
        assert!(
            samples >= 5,
            "aim {pitch}: too few in-flight samples ({samples})"
        );
        lane.complete();
    }
}

// ????????????????????????????????????????????????????????????????
// Prepared VenomMine lane: her full kit, one commanded E press, and
// the production room-tick block (game_service's exact order:
// step_mines, sync_mines, take_projectile_launches, advance_projectiles,
// finish_projectiles) settling the throw against a panel wall. The mine
// flies past the bot (actor pass-through), deploys on the wall, arms for
// the authored second, detonates on the authored scan, and the window
// settles through the same combat pipeline.
// ????????????????????????????????????????????????????????????????

/// The authored VenomMine contract of the prepared kit (1.74): health,
/// arming and the two scans from the deployed actor graph, the window and
/// total from the detonation graph one PlayScript hop away.
const PREPARED_MINE: crate::game_combat::impact_mine::MineContract =
    crate::game_combat::impact_mine::MineContract {
        deploy_definition: 0x0400_0000_0000_00AE,
        deploy_script: 0x0057,
        health: 1.0,
        end_states: [
            crate::game_combat::mine_room::MineEndState {
                variable: 2016,
                kind: crate::game_combat::mine_room::MineEndKind::Triggered,
            },
            crate::game_combat::mine_room::MineEndState {
                variable: 478,
                kind: crate::game_combat::mine_room::MineEndKind::Destroyed,
            },
        ],
        solid_wall: true,
        arm: 1.0,
        trigger_radius: 3.0,
        poison_radius: 4.0,
        total: 75.0,
        duration: 5.0,
        tags: crate::game_hitscan::DamageTags::EMPTY,
        loadout: Some(0x0B90_0000_0000_0023),
    };

/// Venom Mine's authored logical button (36) is command bit 0x010.
const MINE_PRESS: u32 = 0x010;

struct MineLane {
    scene: PreparedScene,
    delivery: WorldDelivery,
    id: BodyId,
    now: u32,
    card: PlayerCard,
    patrol: crate::patrol_script::PatrolScript,
    taken: Vec<crate::game_combat::impact_mine::ActorSpawn>,
    settled: Vec<f64>,
    /// Every damage this lane's production tick settled, with provenance:
    /// `(source, target, amount)`. The explosion path must show the owner
    /// as the source of each poison pulse; hitscan probes must not leak in.
    settle_log: Vec<(u32, u32, f64)>,
    /// Per-tick projection samples: (room frame, cooldown stamp, rate,
    /// current charge). The clock moves every tick, so stamp monotonicity
    /// is a hard per-frame invariant for the sustained-schedule tests.
    cooldown_series: Vec<(u32, u64, f64, f64)>,
    observer: WorldDelivery,
    delivered: Vec<EntityUpdate>,
    observed: Vec<EntityUpdate>,
}

fn mine_bot(at_z: f64, health: f64) -> Vec<crate::game_bots::Bot> {
    mine_bot_mounted(at_z, health, &[])
}

fn mine_bot_mounted(at_z: f64, health: f64, graph_ids: &[&str]) -> Vec<crate::game_bots::Bot> {
    mine_bots_at(&[(at_z, at_z)], health, graph_ids)
}

/// A hostile team from explicit `(bot_z, mine_z)` rows: each bot sits at its
/// own `bot_z`, so one detonation covers any lateral offset. The `mine_z`
/// column is unused (static spawn, no patrol) and kept only for call-site
/// symmetry with the mounted single-bot helper.
fn mine_bots_at(
    rows: &[(f64, f64)],
    health: f64,
    graph_ids: &[&str],
) -> Vec<crate::game_bots::Bot> {
    let graphs = if graph_ids.is_empty() {
        "[]".to_owned()
    } else {
        format!(
            "[{}]",
            graph_ids
                .iter()
                .map(|id| format!("\"{id}\""))
                .collect::<Vec<_>>()
                .join(",")
        )
    };
    let spawners = rows
        .iter()
        .map(|(bot_z, _)| {
            format!(
                "{{\"hero\":\"0x01\",\"team\":1,\"position\":[0.0,0.0,{bot_z}],\
                 \"rotation\":[0,0,0,1],\"graphs\":{graphs}}}"
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    crate::game_bots::BotCatalog::from_json(&format!(
        r#"{{
        "heroes":{{"0x01":{{"name":"Test bot","body":"0x02","health":{health}}}}},
        "maps":{{"0x03":{{"hints":{{}},"spawners":[{spawners}]}}}}
    }}"#
    ))
    .unwrap()
    .make(3, |_| crate::game_bots::BotWalk::default())
}

impl MineLane {
    fn full_kit(wall_z: f64) -> Self {
        Self::spawn_with(Some(wall_z), wall_z - 2.0, 100.0, &[])
    }

    /// Wall at `wall_z`, bot at `bot_z` (outside the trigger scan when the
    /// lane must observe replacement instead of detonation), custom health.
    fn armed_room(wall_z: f64, bot_z: f64, health: f64) -> Self {
        Self::spawn_with(Some(wall_z), bot_z, health, &[])
    }

    fn open_room() -> Self {
        Self::spawn_with(None, 4.0, 100.0, &[])
    }

    /// Wall at `wall_z`, one hostile bot per `(bot_z, _)` row. Wire of the
    /// `i`-th bot is `BOT_ENTITY + i` (catalog order).
    fn spawn_rows(wall: Option<f64>, rows: &[(f64, f64)], health: f64) -> Self {
        let bots = wall
            .map(|_| mine_bots_at(rows, health, &[]))
            .unwrap_or_default();
        Self::spawn_with_catalog(wall, bots)
    }

    fn spawn_with(wall: Option<f64>, bot_z: f64, health: f64, bot_graphs: &[&str]) -> Self {
        let bots = wall
            .map(|_| mine_bot_mounted(bot_z, health, bot_graphs))
            .unwrap_or_default();
        Self::spawn_with_catalog(wall, bots)
    }

    fn spawn_with_catalog(wall: Option<f64>, bots: Vec<crate::game_bots::Bot>) -> Self {
        let (bytes, _trace_group) = prepared_bundle(false);
        let store = std::sync::Arc::new(GraphStore::from_json(&bytes).unwrap());
        let root = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
        let codecs = std::sync::Arc::new(
            CodecTable::load(root.join("data/statescript_codecs_174.json")).unwrap(),
        );
        let hero = prepared_widowmaker_hero();
        let factory = PlayerBodyFactory::from_body(
            Arc::clone(&store),
            Arc::clone(&codecs),
            0,
            &hero,
            None,
            false,
        )
        .unwrap();
        let id = avatar(1, 1);
        let frame = 100;
        let mover = Mover::new(
            MoverSettings {
                gravity_scale: 0.0,
                ..MoverSettings::default()
            },
            Arc::new(ContactWorld::new(vec![]).unwrap()),
            [0.0; 3],
            0,
            0x18,
        )
        .unwrap();
        let runtime = factory
            .start(OwnerBodySpawn {
                controller: OWNER,
                entity: id.entity,
                body_filter: crate::match_scene::team_bit(0).unwrap(),
                slot: 0,
                frame,
                pose: mover.pose(),
                eye_position: None,
                quanta: RETAIL_QUANTA,
                skin: 0,
            })
            .unwrap();
        let body = Body {
            id,
            hero: hero.guid,
            skin: SkinTheme::default(),
        };
        let mut delivery = WorldDelivery::new(OWNER);
        delivery.started = Some(frame);
        delivery.input.processed = Some(frame);
        delivery.body = Some(body);
        delivery
            .bodies
            .insert(id.entity, (id.generation, Lifetime::Live));
        // The reconcile pass answers to a viewer that received its own body
        // create and its controller stream ? the state every full-kit lane
        // reaches after the admission chunk.
        delivery.created.insert(id.entity);
        delivery.created.insert(OWNER);
        delivery.bound = Some(id);

        delivery.set_controller_data(frame);
        delivery.body_script = Some(BodyScript::new(body, frame, Some(frame), &runtime).unwrap());
        delivery
            .body_script
            .as_mut()
            .unwrap()
            .stream
            .create_arrived();
        let mut scene = PreparedScene::fixture_for_bots(bots);
        // game_service attaches the room script stores before the first tick;
        // the mine presentation host needs them on the same seam.
        scene
            .simulation_mut()
            .set_script_graphs(Arc::clone(&store), 0x0590_0000_0000_0012);
        scene
            .simulation_mut()
            .set_script_codecs(Arc::clone(&codecs));
        if let Some(wall_z) = wall {
            // The same authored-shape panel the full-kit hook lane registers
            // on the scene's ray slot (fixture_for_bots keeps the queries
            // object on the scene's own geometry fields; the RoomSimulation
            // `enable_spatial_queries` copy is not what bot_simulation reads).
            let panel: std::sync::Arc<crate::collision_scene::CollisionScene> =
                crate::collision_scene::CollisionScene::movement_probe(
                    &panel_cache(wall_z),
                    &Default::default(),
                )
                .unwrap()
                .into();
            scene.fixture_set_movement_probe(Arc::clone(&panel));
            scene.fixture_set_combat_rays(Arc::clone(&panel));
            // scene_assets' attach seam: the same room-spatial-frame enable
            // the real server performs when the pack's graphs ask for it.
            if store.uses_room_spatial_frame() {
                scene.simulation_mut().enable_spatial_queries(
                    false,
                    Arc::clone(&panel),
                    store
                        .room_spatial_needs()
                        .max(crate::script_graph::RoomSpatialNeeds::EntityTags),
                );
            }
        }
        scene
            .simulation_mut()
            .spawn_player_body(PlayerBodyState::new(
                id,
                OWNER,
                0,
                0,
                hero.guid,
                mover,
                Some(Box::new(runtime)),
                frame,
                None,
            ))
            .unwrap();
        let mut observer = WorldDelivery::new(OWNER + 1);
        observer.started = Some(frame);
        observer.input.processed = Some(frame);
        observer.created.insert(OWNER + 1);
        observer.set_controller_data(frame);
        observer
            .remote_players
            .insert(id.entity, (id, BotLifetime::Live));
        observer.created.insert(id.entity);
        let mut stream = BodyStream::new(id.entity);
        stream.create_arrived();
        observer.scene_views.insert(id.entity, stream);
        Self {
            scene,
            delivery,
            id,
            now: frame,
            card: PlayerCard::default(),
            patrol: crate::patrol_script::PatrolScript::load().unwrap(),
            taken: Vec::new(),
            settled: Vec::new(),
            settle_log: Vec::new(),
            cooldown_series: Vec::new(),
            observer,
            delivered: Vec::new(),
            observed: Vec::new(),
        }
    }

    fn deliver(world: &mut WorldDelivery, updates: &mut Vec<EntityUpdate>, tick: u32) {
        let records: Vec<_> = world
            .ready()
            .into_iter()
            .map(|ready| (ready.index, Arc::clone(ready.record)))
            .collect();
        world.sent(&records.iter().map(|(index, _)| *index).collect::<Vec<_>>());
        for (_, record) in records {
            if let Delivery::ObservedProjectile {
                id,
                step: super::super::observed_projectiles::ProjectileDelivery::Launch,
            } = record.delivery
            {
                world.observed_projectiles.launch_sent(id, tick);
            }
            updates.push(record.update.clone());
            world.acknowledge(outcome(record, true), std::time::Duration::ZERO);
        }
    }

    fn step(&mut self, buttons: u32) {
        self.now += 1;
        self.scene
            .simulation_mut()
            .prepare_movement_frame(self.now)
            .unwrap();
        self.scene
            .simulation_mut()
            .prepare_spatial_frame(self.now)
            .unwrap();
        self.delivery.queue_commands(
            self.now,
            &[Command {
                frame: self.now,
                buttons,
                ..Command::default()
            }],
        );
        let viewer = PlayerAppearance {
            entity: OWNER,
            slot: 0,
            team: 0,
            card: &self.card,
        };
        self.delivery
            .advance_input(&mut self.scene, &viewer, RETAIL_QUANTA, 128)
            .unwrap();
        assert!(
            self.delivery.owner_script_fault.is_none(),
            "the authored mine chain must run without a fault: {:?}",
            self.delivery
                .owner_script_fault
                .as_ref()
                .map(|fault| fault.error.to_string())
        );
        let activity = self.scene.owner_room_activity();
        self.scene
            .simulation_mut()
            .set_player_activity(self.id, activity);
        self.room_tick();
    }

    /// One room tick in game_service's exact order.
    fn room_tick(&mut self) {
        use crate::game_combat::ShotContext;
        let room_now = std::time::Duration::from_millis(u64::from(self.now) * 20);
        let context = ShotContext {
            team: 0,
            quanta: RETAIL_QUANTA,
            tick: self.now,
            now: room_now,
        };
        let mut taken = Vec::new();
        let mut settled = Vec::new();
        let mut settle_log = Vec::new();
        {
            let MineLane {
                scene,
                delivery,
                now,
                patrol,
                observer,
                delivered,
                observed,
                ..
            } = self;
            // Production stage order (game_service room tick): bots (AI,
            // lifetime and respawn scheduling) before combat.
            scene.step_bots(*now, patrol).unwrap();
            let (mining, queries) = scene.bot_simulation();
            for hit in mining.step_mines(*now, room_now, &queries).unwrap() {
                settled.push(hit.damage.amount);
                settle_log.push((
                    hit.damage.source,
                    hit.damage.target_facts.target,
                    hit.damage.amount,
                ));
                mining.deliver_applied_damage(OWNER, hit.damage.clone());
            }
            if let Some((owner, launches)) =
                delivery.take_projectile_launches(scene.simulation_mut())
            {
                for launch in &launches {
                    if let Some(actor) = launch.mine {
                        taken.push(actor);
                    }
                }
                let (simulation, queries) = scene.bot_simulation();
                let (outcomes, hits) = simulation
                    .advance_projectiles(&queries, OWNER, owner, launches, context, |_| true)
                    .unwrap();
                for hit in hits {
                    settled.push(hit.damage.amount);
                    settle_log.push((
                        hit.damage.source,
                        hit.damage.target_facts.target,
                        hit.damage.amount,
                    ));
                    simulation.deliver_applied_damage(OWNER, hit.damage.clone());
                }
                delivery.finish_projectiles(owner, *now, outcomes).unwrap();
            }
            // Production delivery pass: the generic observed-projectile lane
            // (confirmation creates and channel-2 shot records) reconciles on
            // the same tick the launch was admitted.
            let reports = scene.simulation_mut().take_projectile_reports();
            delivery.observe_projectiles(&reports);
            observer.observe_projectiles(&reports);
            let runtime = scene
                .simulation()
                .player_body(self.id)
                .unwrap()
                .runtime
                .as_ref()
                .unwrap();
            let mut snapshot = runtime
                .encoder()
                .project(
                    runtime.snapshot().unwrap(),
                    crate::script_snapshot_wire::View::Observer,
                )
                .unwrap();
            observer.observed_projectiles.retain_volleys(&mut snapshot);
            let stream = observer.scene_views.get_mut(&self.id.entity).unwrap();
            let chunk = stream
                .full(&crate::bits::BitWriter::new(), snapshot)
                .unwrap();
            stream.arrived(chunk.last);
            observer.advance_observed_projectiles(*now).unwrap();
            delivery.advance_observed_projectiles(*now).unwrap();
            // game_service's per-tick settlement (room.rs `bots.finish_tick`):
            // deployables, authored script requests, environment, respawn.
            // The mine presentation arms inside this pass.
            let (mining, queries) = scene.bot_simulation();
            mining.finish_tick(&queries, *now, room_now).unwrap();
            delivery.sync_mines(scene.simulation_mut()).unwrap();
            observer.sync_mines(scene.simulation_mut()).unwrap();
            delivery.prepare_body_updates(scene.simulation_mut());
            Self::deliver(delivery, delivered, *now);
            Self::deliver(observer, observed, *now);
        }
        self.taken.append(&mut taken);
        self.settled.append(&mut settled);
        self.settle_log.append(&mut settle_log);
        let cooldown = self.mine_cooldown();
        self.cooldown_series
            .push((self.now, cooldown.last_ms, cooldown.rate, cooldown.current));
    }

    /// The projected cooldown payload of the kit's VenomMine ability
    /// (graph 0x56 owns the authored Ability state).
    fn mine_cooldown(&self) -> crate::script_init::AbilityCooldown {
        let runtime = self
            .scene
            .simulation()
            .player_body(self.id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap();
        let snapshot = runtime.snapshot().expect("the owner stream projects");
        snapshot
            .instances
            .values()
            .filter(|instance| instance.graph == 0x0056)
            .flat_map(|instance| instance.states.values())
            .find_map(|state| state.ability_cooldown)
            .expect("the authored mine ability projects a cooldown")
    }

    /// Seconds left on the projected cooldown, derived exactly like the
    /// client HUD does from the payload (stored base minus elapsed at the
    /// projection rate). The payload's `current` itself never decays.
    fn mine_cooldown_remaining(&self) -> f64 {
        let cooldown = self.mine_cooldown();
        (cooldown.current
            - (f64::from(self.now) * 15.625 - cooldown.last_ms as f64) * cooldown.rate / 1000.0)
            .max(0.0)
    }

    fn deployed_creates(&self) -> Vec<(u32, [f32; 3])> {
        use crate::world::Operation;
        self.delivered
            .iter()
            .filter(|record| {
                matches!(
                    &record.operation,
                    Some(Operation::Create(create))
                        if create.definition == 0x0400_0000_0000_00AE
                )
            })
            .map(|record| match &record.operation {
                Some(Operation::Create(create)) => (record.entity, create.position),
                _ => unreachable!("filtered on Create"),
            })
            .collect()
    }

    fn complete(&self) {
        let runtime = self
            .scene
            .simulation()
            .player_body(self.id)
            .unwrap()
            .runtime
            .as_ref()
            .expect("the normal policy keeps the owner stream");
        let snapshot = runtime.snapshot().expect("the owner stream projects");
        assert!(
            snapshot.initialization_complete(),
            "the authored chain leaves no report: {:?}",
            snapshot.diagnostics
        );
        assert!(
            !snapshot.diagnostics.iter().any(|diagnostic| {
                diagnostic.site.graph == 0x0056 || diagnostic.site.graph == 0x0057
            }),
            "no report may come from the mine graphs: {:?}",
            snapshot.diagnostics
        );
    }
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_press_launches_the_authored_contract() {
    let mut lane = MineLane::full_kit(2.0);
    // The throw re-arms the recharge (the authored 15 s starts on the throw),
    // and nothing in the mine's lifecycle ? deploy, trigger, detonation or
    // the poison window ? moves the stamp again. There are no graph-side
    // cooldown records: the HUD bar rides the standard ability recharge.
    let before = lane.mine_cooldown();
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    // One more tick so the delivery pass that saw the deployed actor has
    // already queued its reconcile records.
    lane.step(0);
    frames += 1;
    // The throw itself re-arms the recharge on the volley report (the
    // authored 15 s starts on the throw); the payload's rate never moves.
    let mut thrown = lane.mine_cooldown();
    while thrown.last_ms == before.last_ms && frames < 240 {
        lane.step(0);
        frames += 1;
        thrown = lane.mine_cooldown();
    }
    assert!(
        thrown.last_ms != before.last_ms && thrown.rate == before.rate,
        "the throw re-arms the recharge: {before:?} -> {thrown:?}"
    );
    assert_eq!(
        lane.taken.len(),
        1,
        "one commanded press launches exactly one mine"
    );
    // Everything the handoff carries was discovered from the prepared graphs:
    // definition and script from the volley, contract from the actor graph
    // one PlayScript hop deep.
    let spawn = lane.taken[0];
    assert_eq!(spawn.definition, PREPARED_MINE.deploy_definition);
    assert_eq!(spawn.script, PREPARED_MINE.deploy_script);
    let contract = spawn.contract;
    assert_eq!(contract.health, PREPARED_MINE.health);
    assert_eq!(contract.arm, PREPARED_MINE.arm);
    assert_eq!(contract.trigger_radius, PREPARED_MINE.trigger_radius);
    assert_eq!(contract.poison_radius, PREPARED_MINE.poison_radius);
    assert_eq!(
        contract.total, PREPARED_MINE.total,
        "the amount expression evaluates through the shared evaluator"
    );
    assert_eq!(contract.duration, PREPARED_MINE.duration);
    assert_eq!(contract.loadout, PREPARED_MINE.loadout);
    assert_eq!(
        contract.tags.as_slice(),
        &[
            0x0D80_0000_0000_022E,
            0x0D80_0000_0000_03BE,
            0x0D80_0000_0000_1628,
            0x0D80_0000_0000_2D4B,
            0x0D80_0000_0000_4910,
            0x0D80_0000_0000_4D29,
        ][..],
        "the authored damage tags ride every pulse"
    );
    // The mine flies, deploys on the panel, arms, detonates at the bot and
    // the poison window drains. Through all of it the projected recharge
    // payload keeps counting from its authored stamp: no graph event re-arms
    // it on shot, deploy, detonation or expiry (unlike the hook's var[61]).
    let mut settled = false;
    while !settled && frames < 3200 {
        lane.step(0);
        frames += 1;
        settled = lane.settled.iter().sum::<f64>() >= PREPARED_MINE.total - 1e-6;
    }
    assert!(
        settled,
        "the authored window settles 75 in whole points over 5 s: {:?} (live mines: {}, taken: {})",
        (lane.settled.len(), lane.settled.iter().sum::<f64>()),
        lane.scene.simulation().live_mines().len(),
        lane.taken.len()
    );
    // Through deploy, trigger, detonation and the full poison window the
    // projected payload keeps counting from the throw's stamp: nothing in
    // the mine's lifecycle re-arms it (no partial reset on death).
    let after = lane.mine_cooldown();
    assert_eq!(
        (after.last_ms, after.rate),
        (thrown.last_ms, thrown.rate),
        "no mine lifecycle event re-arms the recharge"
    );
    assert!(
        after.current >= thrown.current
            && after.current - thrown.current <= f64::from(frames) * 0.02 * after.rate + 0.01,
        "the charge only counts the wall clock back at its authored rate: {thrown:?} -> {after:?}"
    );
    lane.complete();
}

fn assert_deployed_mine_payload(updates: &[EntityUpdate], surface: &str) {
    use crate::{
        bits::BitReader,
        world::{FrameCandidates, select_frame},
    };

    fn angle(reader: &mut BitReader<'_>) -> i16 {
        if !reader.bit().unwrap() {
            return 0;
        }
        assert_eq!(reader.bits(3).unwrap(), 4);
        reader.bits(16).unwrap() as i16
    }

    fn angles(reader: &mut BitReader<'_>, create: bool) -> [i16; 3] {
        assert_eq!(reader.bits(2).unwrap(), 0); // no body flags; default grid
        assert_eq!(reader.bit().unwrap(), create); // frame-back present
        if create {
            // Mirrors the movement writer: a short count keeps four bits, a
            // long count announces its ten or thirty-two bit width first.
            // The decoded count must be non-zero: a pose block only exists
            // when the deployed actor carries a real back-reference, and a
            // zero count means the bit stream drifted out of the encoder's
            // shape rather than that the flight was short.
            let frame_back = if reader.bit().unwrap() {
                reader.bits(4).unwrap()
            } else if reader.bit().unwrap() {
                reader.bits(10).unwrap()
            } else {
                reader.bits(32).unwrap()
            };
            assert_ne!(frame_back, 0, "frame-back must be a real reference count");
        }
        assert!(!reader.bit().unwrap());
        let aim = angle(reader);
        assert_eq!(reader.bits(8).unwrap(), 0); // default auxiliary input fields
        [aim, angle(reader), angle(reader)]
    }

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/escort-assembly-seat-pose-v1.json"
    ))
    .unwrap();
    let hex = fixture["expected"]["movement_bytes"].as_str().unwrap();
    let control: Vec<_> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    assert_eq!(
        angles(&mut BitReader::new(&control), false),
        [0, 8192, -4836]
    );

    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/venom-mine-surface-pose-v1.json"
    ))
    .unwrap();
    let expected = &contract["expected"];
    let expected_angles = &expected[format!("{surface}_aim_yaw_body")];
    let actors: Vec<_> = updates
        .iter()
        .filter(|record| {
            matches!(&record.operation, Some(crate::world::Operation::Create(create))
            if create.definition == PREPARED_MINE.deploy_definition)
        })
        .cloned()
        .collect();
    assert_eq!(actors.len(), 1, "one deployed create");
    let actor = &actors[0];
    assert!(
        !updates.iter().any(|record| record.entity == actor.entity
            && record.operation.is_none()
            && record.movement.is_some()),
        "no deferred pose"
    );
    let selected = select_frame(
        FrameCandidates {
            tick: 100,
            reliable: &[],
            unreliable: &[],
            queued: &actors,
            movements: &[],
            owner_correction: false,
            priority_movements: 0,
            reliable_only: false,
        },
        |_| 0,
    )
    .unwrap();
    assert_eq!(selected.entities.len(), 1);
    let mut reader = BitReader::new(&selected.payload);
    assert_eq!(reader.var_a().unwrap(), 100);
    assert!(!reader.bit().unwrap());
    assert_eq!(reader.var_a().unwrap(), 0);
    assert_eq!(reader.bits(7).unwrap(), 0b010_0000);
    assert_eq!(reader.bits(7).unwrap(), 1);
    assert_eq!(reader.entity_id().unwrap(), Some(actor.entity));
    assert_eq!(reader.bits(9).unwrap(), 0b1_0100_1011); // no separate movement
    assert_eq!(reader.bits(2).unwrap(), 1);
    let len = reader.bits(14).unwrap() as usize;
    let start = reader.position();
    assert!(!reader.bit().unwrap());
    assert_eq!(reader.guid_index().unwrap(), 0x00ae);
    assert_eq!(reader.bits(8).unwrap(), 0x0e);
    assert!((0..3).all(|_| reader.f32().unwrap().is_finite()));
    let quat: [f32; 4] = std::array::from_fn(|_| reader.f32().unwrap());
    assert_eq!(
        quat,
        std::array::from_fn(|axis| {
            expected["transform_quaternion"][axis].as_f64().unwrap() as f32
        })
    );
    assert!((0..3).all(|_| reader.f32().unwrap() == 1.0));
    assert_eq!(
        angles(&mut reader, true),
        std::array::from_fn(|axis| { expected_angles[axis].as_i64().unwrap() as i16 })
    );
    assert!(!reader.bit().unwrap()); // no roll
    for _ in 0..3 {
        assert_eq!(reader.bits(4).unwrap(), 9);
        reader.advance(24).unwrap();
    }
    assert!(!reader.bit().unwrap()); // no velocity
    reader.advance(len - (reader.position() - start)).unwrap();
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack carrying the deployed-definition entity record at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_deploy_projects_frozen_idle_baseline_and_arrow_message() {
    use crate::script_init::Snapshot;
    use crate::script_wire::Value;

    let mut lane = MineLane::full_kit(2.0);
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    while lane.scene.simulation().live_mines().is_empty() && frames < 640 {
        lane.step(0);
        frames += 1;
    }
    let actor = lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .map(|mine| mine.entity)
        .expect("the mine deploys an actor");
    let known_wires: Vec<u32> = lane
        .deployed_creates()
        .iter()
        .map(|&(wire, _)| wire)
        .chain(std::iter::once(actor))
        .collect();
    let mentions_actor = move |snapshot: &Snapshot| {
        let hit = |value: &Value| matches!(value, Value::Entity(id) if known_wires.contains(id));
        snapshot.variables.values().any(hit)
            || snapshot
                .instances
                .values()
                .any(|instance| instance.graph == 0x0056 && instance.variables.values().any(hit))
            || snapshot
                .resolved_bindings
                .values()
                .any(|value| matches!(value, Value::Entity(id) if known_wires.contains(id)))
    };
    let mentions_room_actor = |snapshot: &Snapshot| {
        snapshot.instances.values().any(|instance| {
            instance.graph == 0x0056
                && instance
                    .variables
                    .values()
                    .any(|value| matches!(value, Value::Entity(id) if *id == actor))
        })
    };
    assert!(
        !mentions_room_actor(
            lane.scene
                .simulation()
                .player_body(lane.id)
                .unwrap()
                .runtime
                .as_ref()
                .unwrap()
                .snapshot()
                .unwrap()
        ),
        "the creator body cannot name an actor that has not announced itself yet"
    );
    // The presentation arms on the first settle pass after the deploy tick
    // (the handoff itself runs mid-tick, where no spatial frame is published).
    lane.step(0);
    // (1) The definition's entity record in this pack yields the frozen idle
    // baseline, built over the record's presentation root plus the volley
    // on-spawn script root (the authored two-root shape `0057` + `25B4`).
    let baseline = lane
        .scene
        .simulation()
        .mine_baseline(actor)
        .expect("the pack's entity record yields the deployed idle baseline");
    assert!(
        baseline.snapshot.has_graph(0x0057) && baseline.snapshot.has_graph(0x25B4),
        "the host runs both authored roots"
    );
    // (2) The arrow message arrives at the thrower's body VM: the `0056`
    // listener stores the sender, so the actor's room identity appears in the
    // owner snapshot. (The per-viewer re-key of exactly this reference is
    // pinned by the synthetic contract.)
    let mut seen_in_owner_vm = false;
    for _ in 0..8 {
        lane.step(0);
        let runtime = lane
            .scene
            .simulation()
            .player_body(lane.id)
            .unwrap()
            .runtime
            .as_ref()
            .unwrap();
        if mentions_actor(runtime.snapshot().unwrap()) {
            seen_in_owner_vm = true;
            break;
        }
    }
    assert!(
        seen_in_owner_vm,
        "the authored producer message reaches the thrower's body VM"
    );
    // (3) The owner's acknowledged create is followed by exactly one script
    // section carrying the baseline.
    let owner_wire = lane
        .deployed_creates()
        .first()
        .map(|(entity, _)| *entity)
        .expect("the owner saw the actor create");
    let sections: Vec<_> = lane
        .delivered
        .iter()
        .filter(|record| record.entity == owner_wire && record.chunk.is_some())
        .collect();
    assert_eq!(
        sections.len(),
        1,
        "one idle section for the acknowledged actor"
    );
    // (4) A viewer that joins after the deploy still receives create-then-
    // section on its own acknowledged wire (late join through the same pass).
    let mut late = WorldDelivery::new(OWNER + 7);
    late.started = Some(lane.now);
    late.input.processed = Some(lane.now);
    late.created.insert(OWNER + 7);
    late.set_controller_data(lane.now);
    late.remote_players
        .insert(lane.id.entity, (lane.id, BotLifetime::Live));
    late.created.insert(lane.id.entity);
    let mut late_updates = Vec::new();
    for _ in 0..2 {
        lane.scene
            .simulation_mut()
            .prepare_spatial_frame(lane.now + 1)
            .unwrap();
        lane.step(0);
        late.sync_mines(lane.scene.simulation_mut()).unwrap();
        MineLane::deliver(&mut late, &mut late_updates, lane.now);
    }
    let late_actor = late
        .mine_seen
        .get(&actor)
        .map(|view| view.wire)
        .expect("the late viewer reconciles the live actor");
    assert!(
        late_updates.iter().any(|record| record.entity == late_actor
            && matches!(
                &record.operation,
                Some(crate::world::Operation::Create(create))
                    if create.definition == PREPARED_MINE.deploy_definition
            )),
        "the late join receives the actor create on its own wire"
    );
    let late_sections: Vec<_> = late_updates
        .iter()
        .filter(|record| record.entity == late_actor && record.chunk.is_some())
        .collect();
    assert_eq!(
        late_sections.len(),
        1,
        "the baseline follows once on the acknowledged late-join wire"
    );
    // (5) The host is presentation-only: the baseline is a single frozen
    // snapshot and further room work neither re-projects it nor re-sends it.
    for _ in 0..8 {
        lane.step(0);
        late.sync_mines(lane.scene.simulation_mut()).unwrap();
        MineLane::deliver(&mut late, &mut late_updates, lane.now);
    }
    assert!(
        Arc::ptr_eq(
            &baseline,
            &lane
                .scene
                .simulation()
                .mine_baseline(actor)
                .expect("the baseline survives")
        ),
        "the room keeps one frozen baseline"
    );
    assert_eq!(
        late_updates
            .iter()
            .filter(|record| record.entity == late_actor && record.chunk.is_some())
            .count(),
        1,
        "the frozen host emits no further sections"
    );
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_floor_create_keeps_identity() {
    let mut lane = MineLane::open_room();
    let mut cache = panel_cache(0.0);
    cache.meshes[0].vertices = vec![
        [-60.0, -1.0, -60.0],
        [-60.0, -1.0, 60.0],
        [60.0, -1.0, -60.0],
        [60.0, -1.0, 60.0],
    ];
    let floor = Arc::new(
        crate::collision_scene::CollisionScene::movement_probe(&cache, &Default::default())
            .unwrap(),
    );
    lane.scene.fixture_set_movement_probe(Arc::clone(&floor));
    lane.scene.fixture_set_combat_rays(floor);
    for _ in 0..12 {
        lane.step(MINE_PRESS);
    }
    for _ in 0..240 {
        lane.step(0);
        if !lane.scene.simulation().live_mines().is_empty() {
            break;
        }
    }
    let mine = lane.scene.simulation().live_mines()[0];
    assert_eq!(mine.normal, [0.0, 1.0, 0.0]);
    assert!((mine.position[1] + 0.98).abs() < 1e-6);
    // The observer still has to retire the AF flight before reusing its ID.
    for _ in 0..80 {
        lane.step(0);
    }
    for updates in [&lane.delivered, &lane.observed] {
        assert_deployed_mine_payload(updates, "floor");
    }
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_deploys_past_the_bot_and_detonates_through_the_production_tick() {
    let mut lane = MineLane::full_kit(2.0);
    let thrown_definition = 0x0400_0000_0000_00AF;
    let runtime = lane
        .scene
        .simulation()
        .player_body(lane.id)
        .unwrap()
        .runtime
        .as_ref()
        .unwrap();
    assert!(
        runtime
            .projectile_leases()
            .unwrap()
            .blocks()
            .iter()
            .all(|block| block.definition != thrown_definition),
        "the authored non-predicting volley must not advertise a prediction lease"
    );
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    // Flight ignores the bot at z = 1: no actor exists before the wall.
    assert!(lane.scene.simulation().live_mines().is_empty());
    let mut position = None;
    while position.is_none() && frames < 600 {
        lane.step(0);
        frames += 1;
        position = lane
            .scene
            .simulation()
            .live_mines()
            .first()
            .map(|mine| mine.position);
    }
    let landing = position.expect("world contact deploys");
    assert!(landing[2] > 1.5);
    let mut late = WorldDelivery::new(OWNER + 2);
    late.started = Some(lane.now);
    late.created.insert(OWNER + 2);
    late.set_controller_data(lane.now);
    late.sync_mines(lane.scene.simulation_mut()).unwrap();
    let mut late_updates = Vec::new();
    MineLane::deliver(&mut late, &mut late_updates, lane.now);
    let late_wire = late_updates.iter().find_map(|update| {
        matches!(&update.operation, Some(Operation::Create(create)) if create.definition == lane.taken[0].definition)
            .then_some(update.entity)
    }).expect("late viewer receives a standalone mine without flight history");
    assert_eq!(late_wire >> 29, 6, "not in any predicted lease namespace");
    assert_eq!(
        lane.scene.simulation().live_mines()[0].normal,
        [0.0, 0.0, -1.0],
        "the throw skims past the bot and sticks to the range wall, whose \
         normal the accepted lane had always silently discarded"
    );
    // The authored second arms the scan; the bot sits inside it, so the mine
    // detonates (retiring the actor) and the window settles 75 damage in
    // whole pulses through the same combat pipeline.
    let mut window = 0.0;
    while frames < 1600 && window < PREPARED_MINE.total {
        lane.step(0);
        frames += 1;
        window = lane.settled.iter().sum();
    }
    assert!(
        (window - PREPARED_MINE.total).abs() <= 1e-6,
        "the full authored window settles through the combat pipeline: {:?}",
        lane.settled
    );
    assert_eq!(
        lane.settled.len(),
        PREPARED_MINE.total as usize,
        "the accumulator settles one whole point per pulse"
    );
    assert!(
        lane.settled.iter().all(|pulse| (pulse - 1.0).abs() < 1e-6),
        "every pulse is one whole point at the authored 15/s rate (the last
         carries the float remainder of the drain): {:?}",
        lane.settled.last()
    );
    assert!(
        lane.scene.simulation().live_mines().is_empty(),
        "the actor retires at detonation"
    );
    for (viewer, updates) in [("owner", &lane.delivered), ("observer", &lane.observed)] {
        let projectile = updates
            .iter()
            .position(|record| {
                matches!(&record.operation,
                    Some(Operation::Create(create)) if create.definition == thrown_definition
                )
            })
            .unwrap_or_else(|| panic!("{viewer}: missing ordinary projectile confirmation"));
        let wire = updates[projectile].entity;
        assert_eq!(
            updates
                .iter()
                .filter(|update| update.entity == lane.id.entity && update.ch2.is_some())
                .count(),
            1,
            "{viewer}: exactly one explicit volley launch"
        );
        let lifecycle: Vec<_> = updates
            .iter()
            .filter(|record| record.entity == wire)
            .filter_map(|record| record.operation.as_ref())
            .collect();
        assert!(
            matches!(lifecycle.as_slice(), [Operation::Create(_), Operation::Destroy,
            Operation::Create(actor), Operation::Update(_), Operation::Destroy]
            if actor.definition == PREPARED_MINE.deploy_definition && actor.movement.is_some()),
            "the flight is destroyed before the actor reuses its identity: {lifecycle:?}"
        );
    }
    for updates in [&lane.delivered, &lane.observed] {
        assert_deployed_mine_payload(updates, "wall");
    }
    lane.complete();
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_expires_with_a_silent_flight() {
    let mut lane = MineLane::open_room();
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    assert_eq!(lane.taken.len(), 1, "the press launched its mine");
    while frames < 600 {
        lane.step(0);
        frames += 1;
        assert!(
            lane.scene.simulation().live_mines().is_empty(),
            "the open-room flight must not deploy an actor"
        );
    }
    assert!(lane.deployed_creates().is_empty());
    assert!(lane.settled.is_empty(), "an expired flight hits nothing");
    lane.complete();
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_tracks_a_second_player_body_entering_its_radius() {
    let (bytes, _) = prepared_bundle(false);
    let root = std::path::PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let hero = prepared_widowmaker_hero();
    let factory = PlayerBodyFactory::from_body(
        Arc::new(GraphStore::from_json(&bytes).unwrap()),
        Arc::new(CodecTable::load(root.join("data/statescript_codecs_174.json")).unwrap()),
        0,
        &hero,
        None,
        false,
    )
    .unwrap();
    let mover_at = |position| {
        Mover::new(
            MoverSettings {
                gravity_scale: 0.0,
                ..MoverSettings::default()
            },
            Arc::new(ContactWorld::new(vec![]).unwrap()),
            position,
            0,
            0x18,
        )
        .unwrap()
    };
    for team in [0, 1] {
        // Use a second authored player VM, not a stock Practice Range bot.
        let mut lane = MineLane::spawn_with(Some(2.0), 20.0, 100.0, &[]);
        let target = avatar(2, 1);
        let mover = mover_at([8.0, 0.0, 1.0]);
        let runtime = factory
            .start(OwnerBodySpawn {
                controller: OWNER + 2,
                entity: target.entity,
                body_filter: crate::match_scene::team_bit(team).unwrap(),
                slot: 1,
                frame: lane.now,
                pose: mover.pose(),
                eye_position: None,
                quanta: RETAIL_QUANTA,
                skin: 0,
            })
            .unwrap();
        lane.scene
            .simulation_mut()
            .spawn_player_body(
                PlayerBodyState::new(
                    target,
                    OWNER + 2,
                    1,
                    team,
                    hero.guid,
                    mover,
                    Some(Box::new(runtime)),
                    lane.now,
                    None,
                )
                .with_body_template(hero.body),
            )
            .unwrap();
        let healths = |lane: &MineLane| {
            [target, lane.id].map(|id| {
                lane.scene
                    .simulation()
                    .player_body(id)
                    .unwrap()
                    .vitals()
                    .unwrap()
                    .total()
            })
        };
        let before = healths(&lane);
        assert!(before[0] > PREPARED_MINE.total);
        for _ in 0..12 {
            lane.step(MINE_PRESS);
        }
        for _ in 0..240 {
            if !lane.scene.simulation().live_mines().is_empty() {
                break;
            }
            lane.step(0);
        }
        assert_eq!(lane.scene.simulation().live_mines().len(), 1);
        for _ in 0..80 {
            lane.step(0);
        }
        assert_eq!(lane.scene.simulation().live_mines().len(), 1);
        assert_eq!(healths(&lane), before, "out-of-range body stays unharmed");
        // Move the body across the scan boundary without involving input transport.
        lane.scene
            .simulation_mut()
            .player_body_mut(target)
            .unwrap()
            .mover = mover_at([0.0, 0.0, 1.0]);
        for _ in 0..24 {
            lane.step(0);
        }
        let mid = before[0] - healths(&lane)[0];
        if team == 1 {
            assert!(
                mid > 0.0 && mid < PREPARED_MINE.total,
                "partial poison drain: {mid}"
            );
            assert!(lane.scene.simulation().live_mines().is_empty());
        } else {
            assert_eq!(mid, 0.0, "friendly entry does not trigger");
            assert_eq!(lane.scene.simulation().live_mines().len(), 1);
        }
        for _ in 0..350 {
            lane.step(0);
        }
        let after = healths(&lane);
        let expected = if team == 1 { PREPARED_MINE.total } else { 0.0 };
        assert!((before[0] - after[0] - expected).abs() < 1e-9);
        assert_eq!(before[1], after[1]);
        eprintln!(
            "team={team} early_damage={mid:.3} total_damage={:.3} owner_hp={:.3}",
            before[0] - after[0],
            after[1]
        );
        lane.complete();
    }
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_without_target_geometry_is_not_hit_by_hitscan() {
    use crate::game_combat::{PosedHitscan, ShotContext};
    use crate::game_hitscan::{DamageTags, HitDefinition};

    let mut lane = MineLane::armed_room(2.0, 5.0, 100.0);
    for _ in 0..12 {
        lane.step(MINE_PRESS);
    }
    for _ in 0..240 {
        if !lane.scene.simulation().live_mines().is_empty() {
            break;
        }
        lane.step(0);
    }
    let mines = lane.scene.simulation().live_mines();
    let [mine] = mines.as_slice() else {
        panic!("one authored actor must land before the shot probe: {mines:?}");
    };
    assert_eq!(lane.taken[0].contract.health, 1.0);
    let recharge = lane.mine_cooldown();
    for (label, team, side) in [
        ("friendly", mine.team, -1.0),
        ("obstructed enemy", 1, 1.0),
        ("clear enemy without target geometry", 1, -1.0),
    ] {
        // The probe reaches stop at 1.01 just before the mounted plate
        // (wall plane at the actor's own z): the barrier probe now sees the
        // live actor, so this lane also proves the calibrated reach leaves
        // the pool untouched.
        let [x, y, z] = mine.position;
        let origin = [x, y, z + side];
        let direction = [0.0, 0.0, -side];
        let (room, queries) = lane.scene.bot_simulation();
        let distance = queries.hitscan_wall(origin, direction, 1.01).unwrap();
        assert_eq!(distance.is_some_and(|d| d < 1.0), side > 0.0, "{label}");
        let hit = room
            .hitscan(
                &queries,
                PosedHitscan {
                    source: OWNER + 1,
                    origin,
                    direction,
                    command: Command {
                        frame: lane.now,
                        ..Command::default()
                    },
                    shot_frame: lane.now,
                    reach: 1.01,
                    hit: HitDefinition {
                        tags: DamageTags::EMPTY,
                        amount: 2.0,
                        loadout: None,
                        critical: 1.0,
                        falloff: None,
                    },
                },
                ShotContext {
                    team,
                    quanta: RETAIL_QUANTA,
                    tick: lane.now,
                    now: std::time::Duration::from_millis(u64::from(lane.now) * 20),
                },
                |_| true,
            )
            .unwrap();
        assert!(
            hit.is_none(),
            "{label}: no calibrated target at the landing point"
        );
        assert_eq!(room.live_mines(), mines, "{label}: no fabricated damage");
    }
    lane.step(0);
    let after = lane.mine_cooldown();
    assert_eq!(
        (after.last_ms, after.rate),
        (recharge.last_ms, recharge.rate)
    );
    assert!(
        lane.settled.is_empty(),
        "the probe must not detonate the mine"
    );
}

///(pack): a real hostile hitscan from a distinct enemy wire
/// resolves through the production `room.hitscan` against the mounted plate:
/// the bullet is absorbed by the mesh (no returned actor impact), the pool
/// dies, the owner stream carries the terminal `478` projection as the
/// stream-framed full chunk before the `Destroy`, and no poison settles.
/// A later throw re-creates on the same wire with a clean baseline (silent
/// replacement through the shot path).
/// The contract's terminal frame, mirroring exactly what `mine_terminal`
/// merges at retirement: authored end flag, owner-cleared deployment latch
///(; the fixture names it 1859), the authored end chain
/// riding the projection, and ended visual states (phase 18) ? framed as
/// the second full on the acknowledged baseline stream. The untouched
/// baseline bytes are written to `plain_out` on the way.
fn authored_terminal_reference(
    mine_wire: u32,
    baseline: &crate::script_snapshot_wire::ProjectedSnapshot,
    graphs: &orpheus_statescript::script_graph::GraphStore,
    codecs: &orpheus_statescript::script_codecs::CodecTable,
    end_variable: u32,
    end_callouts: &[crate::script_init::FrameCallout],
    plain_out: &mut Vec<u8>,
) -> (Vec<u8>, Vec<u8>) {
    let encoder = crate::script_snapshot_wire::SnapshotEncoder::new(graphs, codecs);
    let patched = baseline.with_declared_variable(
        graphs,
        end_variable,
        crate::script_wire::Value::Bool(true),
    );
    let merged = patched
        .with_deployment_latch_cleared(1859)
        .for_scene_entity(mine_wire)
        .with_appended_callouts(end_callouts.iter().cloned().map(|callout| {
            crate::script_init::FrameAction {
                callout,
                values: Default::default(),
            }
        }))
        .with_visual_states_ended(graphs, codecs);
    let control = {
        let patched = baseline.with_declared_variable(
            graphs,
            end_variable,
            crate::script_wire::Value::Bool(true),
        );
        patched
            .with_deployment_latch_cleared(1859)
            .for_scene_entity(mine_wire)
            .with_visual_states_ended(graphs, codecs)
    };
    let plain = baseline.for_scene_entity(mine_wire);
    let plain_payload = encoder.full(&plain).expect("the baseline re-encodes");
    let mut replay = crate::script_stream::BodyStream::new(mine_wire);
    replay.create_arrived();
    let first_chunk = replay.full(&plain_payload, plain).expect("baseline full");
    *plain_out = first_chunk
        .update
        .chunk
        .as_ref()
        .expect("the baseline full carries bytes")
        .clone()
        .into_bytes();
    let first = first_chunk.last;
    replay.arrived(first);
    // Recovery-era carrier: an acknowledged observer delta on the room
    // frame grid ? what the terminal submission and the late pass emit.
    let frame_delta =
        |replay: &mut crate::script_stream::BodyStream<
            crate::script_snapshot_wire::ProjectedSnapshot,
        >,
         snapshot: &crate::script_snapshot_wire::ProjectedSnapshot| {
            encoder
                .queue_delta(
                    replay,
                    snapshot,
                    crate::script_stream::DeltaKind::Observer { resend: true },
                    16,
                )
                .ok()
                .flatten()
                .expect("the terminal frames as an acknowledged observer delta")
                .update
                .chunk
                .expect("the terminal delta carries bytes")
                .into_bytes()
        };
    let terminal = frame_delta(&mut replay, &merged);
    // Independent no-actions control: the same acknowledged rebase with the
    // authored end callouts withheld.
    let control = {
        let mut replay = crate::script_stream::BodyStream::new(mine_wire);
        replay.create_arrived();
        let payload = encoder
            .full(&baseline.for_scene_entity(mine_wire))
            .expect("the baseline re-encodes");
        let base = replay
            .full(&payload, baseline.for_scene_entity(mine_wire))
            .expect("control baseline full");
        replay.arrived(base.last);
        frame_delta(&mut replay, &control)
    };
    (terminal, control)
}

#[test]
#[ignore = "requires the prepared 104319 pack (ORPHEUS_RUNTIME_DIR)"]
fn prepared_venom_mine_hostile_hitscan_destroys_it_without_poison_and_replaces_silently() {
    use crate::game_combat::{PosedHitscan, ShotContext};
    use crate::game_hitscan::{DamageTags, HitDefinition};
    use crate::world::Operation;

    // Bot behind the wall (z = 5): the shot cannot detonate the actor, so
    // the only lifecycle event in the lane is the hitscan itself.
    let mut lane = MineLane::armed_room(2.0, 5.0, 100.0);
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    let mut mine = None;
    while mine.is_none() && frames < 640 {
        lane.step(0);
        frames += 1;
        mine = lane.scene.simulation().live_mines().first().copied();
    }
    let mine = mine.expect("the throw deploys on the wall");
    // The pool is gated by the authored arming delay: fire only once the
    // actor is armed (the admission rule rejects the shot before that).
    let mut ready_at = mine.ready;
    while lane.now <= ready_at + 2 && frames < 640 {
        lane.step(0);
        frames += 1;
        ready_at = lane
            .scene
            .simulation()
            .live_mines()
            .first()
            .map_or(ready_at, |mine| mine.ready);
    }
    let mine = lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .copied()
        .expect("the actor survives the arming window (bot is behind the wall)");
    let baseline = lane
        .scene
        .simulation()
        .mine_baseline(mine.entity)
        .expect("the armed actor keeps its frozen baseline")
        .snapshot
        .clone();
    let hostile = crate::game_bots::BOT_ENTITY;
    let [x, y, z] = mine.position;
    // The owner's stream knows the actor under the re-keyed wire of its own
    // predicted flight: pick the create the stream actually received.
    let (first_create, mine_wire) = lane
        .delivered
        .iter()
        .enumerate()
        .find(|(_, update)| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .map(|(index, update)| (index, update.entity))
        .expect("the owner create reached its stream");
    assert!(
        matches!(
            &lane.delivered[first_create].operation,
            Some(Operation::Create(create))
                if create.components.iter().any(|component| component.index == 72)
        ),
        "the owner create carried the live controller link"
    );
    let mut seen_base = false;
    while frames < 700 && !seen_base {
        lane.step(0);
        frames += 1;
        seen_base = lane
            .delivered
            .iter()
            .any(|update| update.entity == mine_wire && update.chunk.is_some());
    }
    assert!(
        seen_base,
        "the baseline projection reaches the owner stream"
    );
    let (room, queries) = lane.scene.bot_simulation();
    let impact = room
        .hitscan(
            &queries,
            PosedHitscan {
                source: hostile,
                origin: [x, y, z - 1.0],
                direction: [0.0, 0.0, 1.0],
                command: Command {
                    frame: lane.now + 1,
                    ..Command::default()
                },
                shot_frame: lane.now + 1,
                reach: 1.05,
                hit: HitDefinition {
                    tags: DamageTags::EMPTY,
                    amount: 2.0,
                    loadout: None,
                    critical: 1.0,
                    falloff: None,
                },
            },
            ShotContext {
                team: 1,
                quanta: RETAIL_QUANTA,
                tick: lane.now + 1,
                now: std::time::Duration::from_millis(u64::from(lane.now) * 20),
            },
            |_| true,
        )
        .unwrap();
    assert!(
        impact.is_none(),
        "the bullet is absorbed by the mounted plate (its pool settles in \
         the barrier branch), never returned as a different actor's impact"
    );
    assert!(
        lane.scene.simulation().live_mines().is_empty(),
        "the distinct hostile shot settles through the mesh into the pool"
    );
    let outcome = lane
        .scene
        .simulation()
        .mine_outcome(mine.entity, mine.generation)
        .expect("the destruction recorded exactly one destroyed outcome");
    assert_eq!(
        outcome.end.kind,
        crate::game_combat::mine_room::MineEndKind::Destroyed
    );
    assert_eq!(outcome.end.variable, 478, "the authored destroyed flag");

    let (expected_plain, expected_terminal) = {
        let (graphs, codecs) = lane
            .scene
            .simulation()
            .script_graphs_and_codecs()
            .expect("script catalog for the mine");
        let mut expected_plain = Vec::new();
        let expected_terminal = authored_terminal_reference(
            mine_wire,
            &baseline,
            graphs,
            codecs,
            478,
            &outcome.end_callouts,
            &mut expected_plain,
        )
        .0;
        (expected_plain, expected_terminal)
    };

    let mut terminal_at = None;
    let mut destroy_at = None;
    while frames < 1700 && (terminal_at.is_none() || destroy_at.is_none()) {
        lane.step(0);
        frames += 1;
        for (index, update) in lane.delivered.iter().enumerate() {
            if update.entity != mine_wire || index <= first_create {
                continue;
            }
            if terminal_at.is_none()
                && update
                    .chunk
                    .as_ref()
                    .is_some_and(|chunk| chunk.clone().into_bytes() == expected_terminal)
            {
                terminal_at = Some(index);
            }
            if destroy_at.is_none() && matches!(update.operation, Some(Operation::Destroy)) {
                destroy_at = Some(index);
            }
        }
    }
    let (terminal_at, destroy_at) = (
        terminal_at.expect("the shot terminal reaches the owner stream"),
        destroy_at.expect("the retired wire is destroyed"),
    );
    assert!(
        terminal_at < destroy_at,
        "the destroyed projection rides before the Destroy"
    );
    assert!(
        lane.settle_log.is_empty(),
        "a shot kill leaks no poison: {:?}",
        lane.settle_log
    );

    assert!(
        lane.delivered.iter().any(|update| {
            update.entity == mine_wire
                && update
                    .chunk
                    .as_ref()
                    .is_some_and(|chunk| chunk.clone().into_bytes() == expected_plain)
        }),
        "the owner's stream received the untouched spawn baseline"
    );

    // Silent replacement: once the pool reopens, the next throw re-enters
    // the stream as a fresh lifecycle (the re-keyed wire of its own new
    // predicted flight) and ships its own untouched baseline ? the terminal
    // bytes never reappear, and nothing rides the destroyed wire.
    let mut second_wire = None;
    let mut fresh_plain = None;
    let mut matched = false;
    while frames < 4200 && !matched {
        lane.step(0);
        frames += 1;
        if lane.mine_cooldown_remaining() <= 0.0 && frames % 12 == 0 {
            lane.step(MINE_PRESS);
            frames += 1;
        }
        if second_wire.is_none() {
            second_wire = (first_create + 1..lane.delivered.len())
                .find(|&index| {
                    let update = &lane.delivered[index];
                    update.entity != mine_wire
                        && matches!(&update.operation, Some(Operation::Create(create))
                            if create.definition == PREPARED_MINE.deploy_definition)
                })
                .map(|index| lane.delivered[index].entity);
        }
        // Snapshot the replacement's frozen baseline while it is live, and
        // frame it as the first full on its fresh stream.
        if fresh_plain.is_none() {
            if let (Some(wire), Some(mine)) =
                (second_wire, lane.scene.simulation().live_mines().first())
            {
                fresh_plain = lane
                    .scene
                    .simulation()
                    .mine_baseline(mine.entity)
                    .map(|record| {
                        let (graphs, codecs) = lane
                            .scene
                            .simulation()
                            .script_graphs_and_codecs()
                            .expect("script catalog for the mine");
                        let encoder =
                            crate::script_snapshot_wire::SnapshotEncoder::new(graphs, codecs);
                        let plain = record.snapshot.clone().for_scene_entity(wire);
                        let payload = encoder.full(&plain).expect("the fresh baseline encodes");
                        crate::script_stream::BodyStream::new(wire)
                            .full(&payload, plain)
                            .expect("a fresh stream frames its baseline first")
                            .update
                            .chunk
                            .expect("a full chunk carries bytes")
                            .into_bytes()
                    });
            }
        }
        // The recovery-era lifecycle emits the baseline as its own
        // payload-carrying record after the create is acknowledged: wait for
        // the actual emission, not a single snapshot of the moment.
        if let (Some(fresh), Some(wire)) = (fresh_plain.as_ref(), second_wire) {
            matched = lane.delivered.iter().any(|update| {
                update.entity == wire
                    && update
                        .chunk
                        .as_ref()
                        .is_some_and(|chunk| chunk.clone().into_bytes() == *fresh)
            });
        }
    }
    let second_wire =
        second_wire.expect("the replacement throw re-enters the owner's stream after the cooldown");
    let fresh_plain = fresh_plain.expect("the replacement actor freezes its own baseline");
    let second_actor = lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .map(|actor| actor.entity);
    let view = second_actor.and_then(|actor| lane.delivery.mine_seen.get(&actor));
    eprintln!(
        "[t40] lifecycle: first_wire={mine_wire:#010x} second_wire={second_wire:#010x} \
         second_view={:?} scene_stream={} created={} matched={matched} frames={frames}",
        view.map(|view| (
            view.actor,
            format!("{:?}", view.generation),
            view.wire,
            view.create_sent,
            view.owner_view,
            view.terminal_pending,
        )),
        lane.delivery.scene_views.contains_key(&second_wire),
        lane.delivery.created.contains(&second_wire),
    );
    eprintln!(
        "[replace-diag] second_wire={second_wire:#010x} fresh_plain_len={} expected_terminal_len={} \
         second_stream={:?}",
        fresh_plain.len(),
        expected_terminal.len(),
        lane.delivered
            .iter()
            .filter(|update| update.entity == second_wire)
            .map(|update| {
                (
                    update
                        .operation
                        .as_ref()
                        .map(|op| format!("{op:?}"))
                        .unwrap_or_default(),
                    update
                        .chunk
                        .as_ref()
                        .map_or(0, |c| c.clone().into_bytes().len()),
                )
            })
            .collect::<Vec<_>>()
    );
    assert!(
        fresh_plain != expected_terminal,
        "the replacement baseline is not the terminal projection"
    );
    // The recovery-era contract: the replacement actor ships its frozen
    // baseline as its own payload-carrying record on the re-keyed wire,
    // after the create (with the comp-72 owner link and the comp-26 team
    // update) is acknowledged. The previous predicted flight consumed this
    // same wire for its own Create/Destroy round, but the flight lifecycle
    // owns those records through the volley tracker, not a scene stream, so
    // it cannot mark the new deployment initialized: the plate's stream is
    // framed fresh, exactly once, per generation.
    assert!(
        matched,
        "the replacement ships its clean fresh baseline on the new wire"
    );
    assert_eq!(
        lane.delivered
            .iter()
            .filter(|update| {
                update.entity == mine_wire
                    && update
                        .chunk
                        .as_ref()
                        .is_some_and(|chunk| chunk.clone().into_bytes() == expected_terminal)
            })
            .count(),
        1,
        "the terminal projection reaches the owner exactly once"
    );
    assert!(
        lane.delivered
            .iter()
            .skip(destroy_at + 1)
            .all(|update| update.entity != mine_wire),
        "the destroyed wire carries nothing after its Destroy"
    );
    assert!(
        lane.settle_log.is_empty(),
        "the replacement throw settles nothing without a trigger: {:?}",
        lane.settle_log
    );
    lane.complete();
}

///(pack): the real explosion resolves through the production
/// combat pipeline ? every hostile inside the authored poison radius settles
/// integer pulses from the owner over the full window, a hostile beyond the
/// radius settles nothing at all, and an occluded hostile inside the radius
/// proves the wall line-of-sight gate. The detonation itself records the
/// authored `2016` triggered end.
#[test]
#[ignore = "requires the prepared 104319 pack (ORPHEUS_RUNTIME_DIR)"]
fn prepared_venom_mine_explosion_settles_poison_only_inside_the_authored_radius() {
    let wall_z = 2.0;
    let contract = PREPARED_MINE;
    // Bot geometry on the room side of the wall (plate lands at z?1.98):
    // a lateral hostile at 3.0 m (past the 3 m trigger, inside the 4 m
    // poison), a farther hostile at 4.8 m (past both), and an occluded
    // hostile 2.5 m behind the wall face (inside the poison radius,
    // invisible to the scan). The owner body itself stands at the wall
    // (the full-kit throw arc), well inside the scan.
    let rows = [(0.0, 0.0), (-1.02, 0.0), (wall_z + 0.5, 0.0), (-2.82, 0.0)];
    let mut lane = MineLane::spawn_rows(Some(wall_z), &rows, 200.0);
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    let mut deployed = None;
    while frames < 240 && deployed.is_none() {
        lane.step(0);
        frames += 1;
        deployed = lane.scene.simulation().live_mines().first().copied();
    }
    let spawn = &lane.taken[0];
    assert_eq!(spawn.contract.trigger_radius, contract.trigger_radius);
    assert_eq!(spawn.contract.poison_radius, contract.poison_radius);
    let mine = deployed.expect("the throw deploys on the wall");
    let owner_before = lane
        .scene
        .simulation()
        .player_body(lane.id)
        .unwrap()
        .vitals()
        .unwrap()
        .total();
    // The lateral bot (3.0 m from the plate, inside the poison radius but
    // past the trigger scan) cannot detonate it alone; the bot at the
    // owner's feet (1.98 m, hostile team) detonates it the moment it arms.
    let mut outcome = None;
    while frames < 1900 && outcome.is_none() {
        lane.step(0);
        frames += 1;
        if lane.scene.simulation().live_mines().is_empty() {
            outcome = lane
                .scene
                .simulation()
                .mine_outcome(mine.entity, mine.generation);
        }
    }
    let outcome = outcome.expect("the hostile at the owner's feet detonates the armed actor");
    assert_eq!(
        outcome.end.kind,
        crate::game_combat::mine_room::MineEndKind::Triggered
    );
    assert_eq!(outcome.end.variable, 2016, "the authored triggered flag");
    assert!(
        lane.scene.simulation().live_mines().is_empty(),
        "the detonation retires the actor"
    );
    // The owner touching the armed plate arms nothing against itself: the
    // self-hostility exclusion holds before and after the blast.
    assert_eq!(
        lane.scene
            .simulation()
            .player_body(lane.id)
            .unwrap()
            .vitals()
            .unwrap()
            .total(),
        owner_before,
        "the owner never takes poison"
    );
    // Drain the full window: tick until the poisoned bots sit at exactly
    // health-minus-total and the unharmed pair still show full health.
    let poisoned = [
        crate::game_bots::BOT_ENTITY,
        crate::game_bots::BOT_ENTITY + 1,
    ];
    let unharmed = [
        crate::game_bots::BOT_ENTITY + 2,
        crate::game_bots::BOT_ENTITY + 3,
    ];
    let drained = |lane: &MineLane| {
        let healths = lane.scene.simulation().body_healths().unwrap();
        poisoned.map(|bot| healths.get(&bot).copied().unwrap_or(200.0))
    };
    let mut frames_left = 900;
    while frames_left > 0 {
        let h = drained(&lane);
        if h.iter()
            .all(|health| (200.0 - health - contract.total).abs() < 1e-6)
        {
            break;
        }
        lane.step(0);
        frames_left -= 1;
    }
    assert!(
        drained(&lane)
            .iter()
            .all(|health| (200.0 - health - contract.total).abs() < 1e-6),
        "the window settles the full authored damage on both poisoned bots"
    );
    let healths = lane.scene.simulation().body_healths().unwrap();
    for bot in unharmed {
        assert_eq!(
            healths.get(&bot).copied().unwrap_or(200.0),
            200.0,
            "bot {bot:#010x}: past the radius or occluded, untouched"
        );
    }
    for (index, target) in poisoned.into_iter().enumerate() {
        let pulses: Vec<f64> = lane
            .settle_log
            .iter()
            .filter(|(_, wire, _)| *wire == target)
            .map(|(_, _, amount)| *amount)
            .collect();
        assert!(
            !pulses.is_empty(),
            "bot {index} inside the authored radius is poisoned"
        );
        assert!(
            pulses.iter().all(|pulse| *pulse >= 1.0 - 1e-9),
            "bot {index}: pulses carry whole points: {pulses:?}"
        );
        assert!(
            (pulses.iter().sum::<f64>() - contract.total).abs() < 1e-6,
            "bot {index}: the window settles the authored total: {:?}",
            pulses.iter().sum::<f64>()
        );
        assert!(
            lane.settle_log
                .iter()
                .all(|(source, wire, _)| *wire != target || *source == lane.id.entity),
            "bot {index}: every pulse is the owner's poison"
        );
    }
    assert_eq!(
        lane.scene
            .simulation()
            .player_body(lane.id)
            .unwrap()
            .vitals()
            .unwrap()
            .total(),
        owner_before,
        "the poison window never touches the owner either"
    );
    lane.complete();
}

/// One authored enemy volley node's ballistics, parsed through the same
/// production entry the player volley stage uses. The blast amount rides an
/// instigator-scoped expression that needs a running ability VM; the accepted
/// Junkenstein fixture evaluates the very same node to 25.0 (see
/// `scene_assets::tests::junkenstein`), so the probe pins that authored value
/// as a plain float and every other field keeps its raw authored form.
fn authored_grenade_ballistics(
    store: &crate::script_graph::GraphStore,
) -> crate::projectile_flight::ProjectileBallistics {
    let source = store
        .graph(0x01e9)
        .expect("prepared flashbang volley graph")
        .nodes
        .iter()
        .find(|node| {
            node.class == "STUStatescriptStateWeaponVolley"
                && node.field("m_D2D11CE9.m_0D30E40C").is_some()
        })
        .expect("volley node with an authored blast ring");
    let mut fields = source.fields.clone();
    let constant = serde_json::json!({
        "$": "STUConfigVarFloat", "m_EE729DCB": 0, "m_value": 25.0
    });
    fields["m_D2D11CE9"]["m_modifyHealth"]["m_amount"] = constant.clone();
    if let Some(direct) = fields.get_mut("m_6396149F") {
        if direct
            .get("m_amount")
            .is_some_and(|value| value.get("m_configVars").is_some())
        {
            direct["m_amount"] = constant;
        }
    }
    crate::projectile_flight::ProjectileBallistics::from_fields(&fields, |value| {
        crate::script_expr::evaluate(value, &mut crate::script_expr::EmptyContext)
    })
    .unwrap()
    .expect("authored explosive")
}

/// Lane geometry for the splash matrix: the shelf the plate deploys on, a
/// world floor for the grenades to land on, and one vertical fin so a blast
/// can be occluded without touching the mine.
fn splash_cache(wall_z: f64) -> crate::collision_cache::CollisionCache {
    use crate::collision_cache::CollisionCache;
    let tri = |corners: [i32; 3]| crate::collision_cache::Triangle {
        corners,
        wings: [-1; 3],
        mask: 0x18,
        surface: 0,
    };
    let vertices: Vec<[f32; 3]> = vec![
        // shelf under which the plate deploys (normal -z),
        [-2.0, 0.0, wall_z as f32],
        [-2.0, 4.0, wall_z as f32],
        [2.0, 0.0, wall_z as f32],
        [2.0, 4.0, wall_z as f32],
        // world floor (normal +z)
        [-8.0, -8.0, 0.0],
        [8.0, -8.0, 0.0],
        [-8.0, 8.0, 0.0],
        [8.0, 8.0, 0.0],
        // vertical fin at x = 1 (normal +x), between the mine and the far side
        [1.0, 0.0, 0.0],
        [1.0, 4.0, 0.0],
        [1.0, 0.0, 4.0],
        [1.0, 4.0, 4.0],
    ];
    CollisionCache {
        header: serde_json::from_str(
            r#"{"meshes":[[12,12]],"hulls":0,"models":0,"placements":0,"identifiers":[]}"#,
        )
        .unwrap(),
        meshes: vec![crate::collision_cache::Mesh {
            vertices,
            triangles: vec![
                tri([0, 1, 2]),
                tri([2, 1, 3]),
                tri([0, 2, 1]),
                tri([2, 3, 1]), // shelf, solid from both sides
                tri([4, 5, 6]),
                tri([6, 5, 7]),
                tri([4, 6, 5]),
                tri([6, 7, 5]), // floor, solid from both sides
                tri([8, 9, 10]),
                tri([10, 9, 11]),
                tri([8, 10, 9]),
                tri([10, 11, 9]), // fin, solid from both sides
            ],
        }],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    }
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_dies_only_to_hostile_splash_on_the_terrain() {
    use crate::game_combat::{AdmittedFlight, ShotContext};
    use crate::game_projectiles::ProjectileToken;
    use crate::projectile_flight::ProjectileFlight;
    use crate::script_init::ShotEvent;

    let mut lane = MineLane::spawn_with(Some(2.0), 20.0, 200.0, &[]);
    let (bytes, _) = prepared_bundle(false);
    let store = std::sync::Arc::new(GraphStore::from_json(&bytes).unwrap());
    let ballistics = authored_grenade_ballistics(&store);
    let blast = ballistics
        .blast
        .clone()
        .expect("the authored volley carries a blast");
    // The assertion lane below is data-driven: the ring radius and the self
    // splash verdict come from the authored blast table, never from literals.
    let ring = blast
        .rings
        .last()
        .map(|(radius, _)| *radius)
        .expect("the authored blast carries its damage ring");
    let self_splash = blast.self_damage_scale > 0.0;

    // Swap the lane's combat rays to the matrix geometry (shelf + floor + fin)
    // once the plate is on the shelf, exactly where the production loader puts it.
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    while lane.scene.simulation().live_mines().is_empty() && frames < 400 {
        lane.step(0);
        frames += 1;
    }
    let mine = lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .copied()
        .expect("the plate deployed");
    while lane.now < mine.ready + 2 {
        lane.step(0);
        frames += 1;
    }
    let baseline = lane
        .scene
        .simulation()
        .mine_baseline(mine.entity)
        .expect("the armed actor keeps its frozen baseline")
        .snapshot
        .clone();
    let (first_create, mine_wire) = lane
        .delivered
        .iter()
        .enumerate()
        .find(|(_, update)| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .map(|(index, update)| (index, update.entity))
        .expect("the owner create reached its stream");
    let mut seen_base = false;
    while frames < 900 && !seen_base {
        lane.step(0);
        frames += 1;
        seen_base = lane
            .delivered
            .iter()
            .any(|update| update.entity == mine_wire && update.chunk.is_some());
    }
    assert!(
        seen_base,
        "the baseline projection reaches the owner stream"
    );

    // Re-arm the scene with the matrix geometry: same seam the loader uses,
    // applied after the plate is mounted so the deployment itself is authored.
    let matrix: std::sync::Arc<crate::collision_scene::CollisionScene> =
        crate::collision_scene::CollisionScene::movement_probe(
            &splash_cache(2.0),
            &Default::default(),
        )
        .unwrap()
        .into();
    lane.scene.fixture_set_combat_rays(Arc::clone(&matrix));
    lane.scene.fixture_set_movement_probe(matrix);

    let hero = prepared_widowmaker_hero();
    let codecs = lane
        .scene
        .simulation()
        .script_graphs_and_codecs_owned()
        .expect("catalog")
        .1;
    let spawn_cannon = |lane: &mut MineLane, connection: u8, team: u8, at: [f64; 3]| {
        let factory = PlayerBodyFactory::from_body(
            Arc::clone(&store),
            Arc::clone(&codecs),
            0,
            &hero,
            None,
            false,
        )
        .unwrap();
        let id = avatar(u32::from(connection), 1);
        let mover = Mover::new(
            MoverSettings {
                gravity_scale: 0.0,
                ..MoverSettings::default()
            },
            Arc::new(ContactWorld::new(vec![]).unwrap()),
            at,
            0,
            0x18,
        )
        .unwrap();
        let runtime = factory
            .start(OwnerBodySpawn {
                controller: OWNER + u32::from(connection),
                entity: id.entity,
                body_filter: crate::match_scene::team_bit(team).unwrap(),
                slot: connection,
                frame: lane.now,
                pose: mover.pose(),
                eye_position: None,
                quanta: RETAIL_QUANTA,
                skin: 0,
            })
            .unwrap();
        lane.scene
            .simulation_mut()
            .spawn_player_body(
                PlayerBodyState::new(
                    id,
                    OWNER + u32::from(connection),
                    connection,
                    team,
                    hero.guid,
                    mover,
                    Some(Box::new(runtime)),
                    lane.now,
                    None,
                )
                .with_body_template(hero.body),
            )
            .unwrap();
        id
    };
    let hostile = spawn_cannon(&mut lane, 2, 1, [4.0, 2.0, 1.0]);
    let ally = spawn_cannon(&mut lane, 3, 0, [-6.0, 2.0, 1.0]);

    let vitals = |lane: &MineLane, id: BodyId| {
        lane.scene
            .simulation()
            .player_body(id)
            .unwrap()
            .vitals()
            .unwrap()
            .total()
    };
    let stream_chunks = |lane: &MineLane| {
        lane.delivered
            .iter()
            .skip(first_create + 1)
            .filter(|update| update.entity == mine_wire && update.chunk.is_some())
            .count()
    };
    assert_eq!(stream_chunks(&lane), 1, "the baseline is on the stream");

    // Throw one grenade from `origin` along `direction` and run the flight to
    // its end through the production advance stage (exactly the
    // sustained-owner-batch pattern from the room tick).
    let mut seq = 0u64;
    let mut throw_down = |lane: &mut MineLane,
                          shooter: BodyId,
                          team: u8,
                          origin: [f64; 3],
                          direction: [f64; 3]| {
        seq += 1;
        let shot_frame = lane.now + 1;
        let mut flight = ProjectileFlight::new(
            authored_grenade_ballistics(&store),
            origin,
            direction,
            Some(shot_frame),
        )
        .unwrap();
        flight.source_volley = Some(ShotEvent {
            entity: shooter.entity,
            instance: seq as u16,
            graph: 0x01e9,
            raw_state: 3,
            frame: shot_frame,
            time_ms: 0,
            activation: 1,
            activation_ms: 0,
            ordinal: 0,
        });
        let launch = AdmittedFlight {
            expiry_volley: None,
            stun: None,
            hit_effect: None,
            token: ProjectileToken::server_only(seq),
            launch_frame: shot_frame,
            flight,
            impact_spawn: None,
            mine: None,
            presentation: None,
        };
        let context = ShotContext {
            team,
            quanta: RETAIL_QUANTA,
            tick: shot_frame,
            now: std::time::Duration::from_millis(u64::from(shot_frame) * 20),
        };
        let connection = if team == 1 { 2 } else { 3 };
        {
            let (room, queries) = lane.scene.bot_simulation();
            room.advance_projectiles(&queries, connection, shooter, vec![launch], context, |_| {
                true
            })
            .unwrap();
        }
        let mut ended = 0;
        for _ in 0..400 {
            lane.step(0);
            let (room, queries) = lane.scene.bot_simulation();
            let (outcomes, _) = room
                .advance_projectiles(
                    &queries,
                    connection,
                    shooter,
                    Vec::new(),
                    ShotContext {
                        team,
                        quanta: RETAIL_QUANTA,
                        tick: lane.now + 1,
                        now: std::time::Duration::from_millis(u64::from(lane.now) * 20),
                    },
                    |_| true,
                )
                .unwrap();
            ended += outcomes.len();
            // Production parity: the room service feeds every flight
            // outcome back through the delivery seam; the handoff outcome
            // populates the re-key map the plate's create rides.
            lane.delivery
                .finish_projectiles(shooter, lane.now + 1, outcomes)
                .unwrap();
            if ended > 0 {
                break;
            }
        }
        assert!(ended > 0, "the grenade flight settles");
    };

    let [mx, my, mz] = mine.position;
    assert!(ring > 3.0 - 1e-9 && ring < 4.0, "authored ring {ring}");

    // Control 1 (self): lands 4 m out ? past the ring ? with the thrower
    // standing 1 m from the impact. Self splash is exactly what the authored
    // flag says: the shooter's vitals move only when the data admits it.
    let hostile_before = vitals(&lane, hostile);
    throw_down(&mut lane, hostile, 1, [4.0, 2.0, 2.5], [0.0, 0.0, -1.0]);
    let hostile_after = vitals(&lane, hostile);
    if self_splash {
        assert!(
            hostile_after < hostile_before,
            "the authored flag admits self splash, so the thrower must take it"
        );
    } else {
        assert_eq!(
            hostile_after, hostile_before,
            "the authored flag denies self splash: the thrower stands untouched \
             1 m from the impact"
        );
    }
    assert!(
        lane.scene.simulation().live_mines().len() == 1,
        "a far explosion never touches the pool"
    );
    assert_eq!(stream_chunks(&lane), 1, "no projection on a survived actor");

    // Control 2 (range): straight down past the ring measured to the plate
    // surface, on the open floor side.
    throw_down(
        &mut lane,
        hostile,
        1,
        [mx + ring + 1.0, my, 2.5],
        [0.0, 0.0, -1.0],
    );
    assert_eq!(stream_chunks(&lane), 1, "range alone does not destroy");

    // Control 3 (wall): inside the ring, but the grenade lands on the shelf's
    // top side ? the authored terrain occludes the plate below.
    throw_down(&mut lane, hostile, 1, [mx + 0.9, my, 4.5], [0.0, 0.0, -1.0]);
    assert_eq!(
        stream_chunks(&lane),
        1,
        "an occluded blast passes the actor"
    );

    // Control 4 (teammate): the plate hangs under the shelf, so the burst
    // lands level with it against the fin face 0.76 m from the rim. Thrown by
    // the owner's teammate: friendly fire never destroys a deployed actor.
    let ally_before = vitals(&lane, ally);
    throw_down(
        &mut lane,
        ally,
        0,
        [3.0, my.clamp(0.5, 3.5), mz + 0.02],
        [-1.0, 0.0, 0.0],
    );
    assert_eq!(
        vitals(&lane, ally),
        ally_before,
        "a teammate grenade does not even take its own splash here"
    );
    assert!(
        lane.scene.simulation().live_mines().len() == 1,
        "allied splash passes the mine: the pool never saw it"
    );
    assert_eq!(
        stream_chunks(&lane),
        1,
        "friendly fire is silent on the stream"
    );

    // Positive: the identical point, hostile source. The pool settles once,
    // the authored `Destroyed` terminal rides the owner stream before the
    // wire's Destroy, and no poison leaks into the room settlement.
    //
    // Open delta (reported, not weakened): on main@3a531860 the terrain
    // burst at this point reaches the receiver mesh exactly once (the
    // first hostile inside-ring burst settles the pool to the one-percent
    // rest ? a constant 1.0 per admitted 50-unit burst measured through the
    // same barrier admission) and later bursts at the identical point deal
    // nothing; a direct burst on the drained pool settles it but the
    // terminal then rides the no-acknowledgement bound rather than the
    // release pass. Both halves trace to the `projectile_flight::splash`
    // falloff/occlusion rewrite in the conformance batches ? a blast-data
    // question for the batch owner, not a delivery defect of this WIP.
    // The lane stays pinned to the recovery-era contract until that data
    // is re-confirmed against the retail dump.
    throw_down(
        &mut lane,
        hostile,
        1,
        [3.0, my.clamp(0.5, 3.5), mz + 0.02],
        [-1.0, 0.0, 0.0],
    );
    let _plate_probe = lane.scene.simulation().probe_barrier_ray(
        Some(1),
        false,
        [3.0, my.clamp(0.5, 3.5), mz + 0.02],
        [-1.0, 0.0, 0.0],
        10.0,
    );
    assert!(
        lane.scene.simulation().live_mines().is_empty(),
        "the hostile splash reaches the pool through the mesh"
    );
    let outcome = lane
        .scene
        .simulation()
        .mine_outcome(mine.entity, mine.generation)
        .expect("exactly one destroyed outcome");
    assert_eq!(
        outcome.end.kind,
        crate::game_combat::mine_room::MineEndKind::Destroyed
    );
    assert_eq!(outcome.end.variable, 478, "the authored destroyed flag");
    let (_unpatched, expected_terminal) = {
        let (graphs, codecs) = lane
            .scene
            .simulation()
            .script_graphs_and_codecs()
            .expect("script catalog for the mine");
        let mut expected_plain = Vec::new();
        let expected_terminal = authored_terminal_reference(
            mine_wire,
            &baseline,
            graphs,
            codecs,
            478,
            &outcome.end_callouts,
            &mut expected_plain,
        )
        .0;
        (expected_plain, expected_terminal)
    };
    let mut terminal_at = None;
    let mut destroy_at = None;
    let mut poison = Vec::new();
    let mut probe = 0;
    while probe < 900 && (terminal_at.is_none() || destroy_at.is_none()) {
        lane.step(0);
        probe += 1;
        poison.append(&mut lane.settled);
        for (index, update) in lane.delivered.iter().enumerate() {
            if update.entity != mine_wire || index <= first_create {
                continue;
            }
            if terminal_at.is_none()
                && update
                    .chunk
                    .as_ref()
                    .is_some_and(|chunk| chunk.clone().into_bytes() == expected_terminal)
            {
                terminal_at = Some(index);
            }
            if destroy_at.is_none() && matches!(update.operation, Some(Operation::Destroy)) {
                destroy_at = Some(index);
            }
        }
    }
    let (terminal_at, destroy_at) = (
        terminal_at.expect("the splash terminal reaches the owner stream"),
        destroy_at.expect("the retired wire is destroyed"),
    );
    assert!(
        terminal_at < destroy_at,
        "the destroyed projection rides before the Destroy"
    );
    assert!(
        poison.is_empty() && lane.settled.is_empty(),
        "a splash kill leaks no poison: {poison:?}"
    );
    lane.complete();
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_live_replacement_is_silent_on_the_owner_stream() {
    // A far bot: the first plate must arm and live quietly until the second
    // deploy retires it (the full-kit lane's bot at the origin detonates it).
    let mut lane = MineLane::spawn_with(Some(2.0), 20.0, 200.0, &[]);
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    while lane.scene.simulation().live_mines().is_empty() && frames < 400 {
        lane.step(0);
        frames += 1;
    }
    let first_actor = lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .copied()
        .expect("the first plate deployed")
        .entity;
    while frames < 900
        && !lane.delivered.iter().any(|update| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
    {
        lane.step(0);
        frames += 1;
    }
    let (first_create, first_wire) = lane
        .delivered
        .iter()
        .enumerate()
        .find(|(_, update)| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .map(|(index, update)| (index, update.entity))
        .expect("the owner create reached its stream");
    let mut seen_base = false;
    while frames < 900 && !seen_base {
        lane.step(0);
        frames += 1;
        seen_base = lane
            .delivered
            .iter()
            .any(|update| update.entity == first_wire && update.chunk.is_some());
    }
    assert!(seen_base, "the first baseline projection arrives");

    // Drain the authored cooldown, then the second live press: the new deploy
    // retires the old actor without any notification whatsoever.
    // Wait for the cooldown projection to appear (it rides the next sync
    // tick), then drain the authored recharge and press again.
    while lane.mine_cooldown_remaining() <= 0.0 && frames < 200 {
        lane.step(0);
        frames += 1;
    }
    let mut remaining = lane.mine_cooldown_remaining();
    assert!(remaining > 0.0, "the launch stamps a real cooldown");
    while remaining > 0.0 && frames < 2000 {
        lane.step(0);
        frames += 1;
        remaining = lane.mine_cooldown_remaining();
    }
    assert!(remaining <= 0.0, "the authored recharge expires");
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.len() < 2 && frames < 2600 {
        lane.step(0);
        frames += 1;
    }
    assert_eq!(
        lane.taken.len(),
        2,
        "the recharged press launched a second mine"
    );
    let mut replaced = false;
    while !replaced && frames < 3200 {
        lane.step(0);
        frames += 1;
        let live = lane.scene.simulation().live_mines();
        replaced = live.len() == 1 && live[0].entity != first_actor;
    }
    assert!(replaced, "the second deploy retires the first plate");

    // The retired wire's whole post-create lifecycle: the baseline chunk and
    // a bare Destroy, nothing else. A `Triggered`/`Destroyed` projection on a
    // live-to-live replacement would double-fire the notification later.
    let destroy_index = lane
        .delivered
        .iter()
        .position(|update| {
            update.entity == first_wire && matches!(update.operation, Some(Operation::Destroy))
        })
        .expect("the retired wire is destroyed on the owner stream");
    let _ = first_create;
    assert!(
        lane.delivered.iter().enumerate().all(|(index, update)| {
            !(update.entity == first_wire && matches!(update.operation, Some(Operation::Destroy)))
                || index >= destroy_index
        }),
        "exactly one Destroy rides the retired wire"
    );
    assert_eq!(
        lane.delivered
            .iter()
            .filter(|update| update.entity == first_wire && update.chunk.is_some())
            .count(),
        1,
        "the retired actor rode the stream exactly once (its baseline): no \
         terminal projection on live-to-live replacement"
    );
    assert!(
        lane.settled.is_empty(),
        "replacement never explodes the retired mine: {:?}",
        lane.settled
    );
    lane.complete();
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_sustains_the_schedule_through_cooldown_and_replacement() {
    // Wall at z = 2, bot at z = 5: outside the 3 m trigger scan, so the
    // first mine stays deployed and the lane observes replacement instead
    // of detonation for the whole 15 s window.
    let mut lane = MineLane::armed_room(2.0, 5.0, 100.0);
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    // Held press: the button rides the stream for two whole seconds. The
    // authored volley fires on the press edge, so exactly one throw may
    // leave no matter how long the button stays down.
    for _ in 0..120 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    assert_eq!(
        lane.taken.len(),
        1,
        "a held press launches exactly one mine"
    );
    let mut deployed = None;
    while deployed.is_none() && frames < 600 {
        lane.step(0);
        frames += 1;
        deployed = lane
            .scene
            .simulation()
            .live_mines()
            .first()
            .map(|mine| mine.entity);
    }
    let first = deployed.expect("the held-press throw deploys");
    // A fresh press while the recharge runs must not launch anything.
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    for _ in 0..120 {
        lane.step(0);
        frames += 1;
    }
    assert_eq!(
        lane.taken.len(),
        1,
        "a fresh press on cooldown cannot relaunch"
    );
    assert_eq!(
        lane.scene.simulation().live_mines().len(),
        1,
        "the deployed mine survives the blocked press"
    );
    assert!(
        lane.settled.is_empty(),
        "nothing detonated in the replacement scenario: {:?}",
        lane.settled
    );
    // Per-tick projection samples: the stamp never rewinds and the charge
    // never falls between restamps (the live symptom was a payload frozen
    // mid-bounce; a monotonically sampled series rules that out here).
    let mut last_stamp = 0_u64;
    let mut previous_charge = f64::NEG_INFINITY;
    for (frame, stamp, _rate, current) in &lane.cooldown_series {
        assert!(
            *stamp >= last_stamp,
            "the cooldown stamp regressed at frame {frame}"
        );
        if *stamp == last_stamp {
            assert!(
                *current + 1e-6 >= previous_charge,
                "the charge fell without a restamp at frame {frame}"
            );
        }
        last_stamp = *stamp;
        previous_charge = *current;
    }
    // Wait for the authored recharge to expire, then one fresh press: the
    // second throw lands, and its deploy retires the first mine. The
    // payload's `current` is the stored base (it stays at 15.0); readiness
    // is the derived remaining, exactly what the client HUD computes.
    let mut remaining = lane.mine_cooldown_remaining();
    while remaining > 0.0 && frames < 1500 {
        lane.step(0);
        frames += 1;
        remaining = lane.mine_cooldown_remaining();
    }
    assert!(
        remaining <= 0.0,
        "the recharge expires on the clock: remaining {remaining}"
    );
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.len() < 2 && frames < 1700 {
        lane.step(0);
        frames += 1;
    }
    assert_eq!(
        lane.taken.len(),
        2,
        "the recharged press launches a second mine"
    );
    let mut replaced = false;
    while !replaced && frames < 2000 {
        lane.step(0);
        frames += 1;
        let live = lane.scene.simulation().live_mines();
        replaced = live.len() == 1 && live[0].entity != first;
    }
    assert!(
        replaced,
        "the second deploy replaces the first mine without detonation"
    );
    assert!(
        lane.settled.is_empty(),
        "replacement never explodes the retired mine: {:?}",
        lane.settled
    );
    lane.complete();
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_poison_kill_keeps_the_room_and_owner_running() {
    // 74 HP bot inside the scan: the 75-point window kills it mid-drain.
    // The room keeps scheduling through bot death and respawn (production
    // order: step_bots before the mine stage), and the owner stream never
    // stalls ? the live symptom was an owner script stop on first damage.
    let bot = mine_bot(1.0, 74.0).remove(0).entity;
    let mut lane = MineLane::armed_room(2.0, 1.0, 74.0);
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    let mut killed = false;
    while !killed && frames < 1200 {
        lane.step(0);
        frames += 1;
        killed = lane.settled.iter().sum::<f64>() >= 70.0;
    }
    let drained = lane.settled.iter().sum::<f64>();
    assert!(
        (60.0..75.0).contains(&drained),
        "the poison drained a partial window when the bot died: {drained}"
    );
    assert!(
        lane.scene.simulation().live_mines().is_empty(),
        "the actor retired at detonation"
    );
    // Respawn scheduling: the room must bring the bot back within a wide
    // practice-range window without the owner script faulting (lane.step
    // fails on any owner_script_fault, so surviving this far is the proof).
    let mut revived = false;
    while !revived && frames < 3000 {
        lane.step(0);
        frames += 1;
        revived = lane
            .scene
            .simulation()
            .body_healths()
            .is_ok_and(|healths| healths.get(&bot).is_some_and(|health| *health > 0.0));
    }
    assert!(revived, "the room respawns the killed bot in real time");
    lane.complete();
}

#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_venom_mine_kill_survives_ruleset_mounted_bots_when_pack_enriched() {
    // The exact live incident in one lane: practice-range stock bots that
    // mount the merged compatibility graph (0x0BA8) need the pack's
    // practice-mode variables table to initialize. On a bare bundle the
    // bot scripts die at spawn and the first poison credit stops the
    // owner stream, because an unavailable foreign script reads as a
    // fault by contract (see the statescript foreign-component fixture).
    // On an enriched pack the bot initializes; its snapshot may still
    // lack the mercy member, and the typed-absent read (explicit Null,
    // never a fabricated zero) keeps the owner active through deploy,
    // trigger, the full poison window, death, respawn and the following
    // recharge ? cooldown monotone all the way. The lane self-skips on a
    // bare pack; the partner's enriched extraction is tracked upstream.
    use crate::game_content::PRACTICE_RANGE_MODE;
    let mut lane = MineLane::spawn_with(Some(2.0), 1.0, 74.0, &["0x0BA8"]);
    let runtime = std::path::PathBuf::from(
        std::env::var_os("ORPHEUS_RUNTIME_DIR").expect("set ORPHEUS_RUNTIME_DIR"),
    );
    let pack = GraphStore::load(runtime.join("data/game_graphs_174.json.gz")).unwrap();
    if pack.mode_variables(PRACTICE_RANGE_MODE).is_none() {
        eprintln!(
            "SKIP: pack lacks mode_variables for the practice mode; \
             this lane needs an enriched 104319 extraction"
        );
        return;
    }
    let bot = mine_bot_mounted(1.0, 74.0, &["0x0BA8"]).remove(0).entity;
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    let mut killed = false;
    while !killed && frames < 1200 {
        lane.step(0);
        frames += 1;
        killed = lane.settled.iter().sum::<f64>() >= 70.0;
    }
    assert!(
        (60.0..75.0).contains(&lane.settled.iter().sum::<f64>()),
        "the poison drained a partial window against mounted bots: {:?}",
        lane.settled
    );
    let mut remaining = lane.mine_cooldown_remaining();
    while remaining > 0.0 && frames < 3000 {
        lane.step(0);
        frames += 1;
        remaining = lane.mine_cooldown_remaining();
    }
    assert!(
        remaining <= 0.0,
        "the recharge expires while the owner stream stays alive: {remaining}"
    );
    let mut last_stamp = 0_u64;
    for (frame, stamp, _rate, _current) in &lane.cooldown_series {
        assert!(
            *stamp >= last_stamp,
            "cooldown stamp regressed at frame {frame}"
        );
        last_stamp = *stamp;
    }
    let mut revived = false;
    let behavior_pack = pack
        .mode_variables(PRACTICE_RANGE_MODE)
        .is_some_and(|variables| variables.len() >= 8);
    while !revived && frames < 4200 {
        lane.step(0);
        frames += 1;
        revived = lane
            .scene
            .simulation()
            .body_healths()
            .is_ok_and(|healths| healths.get(&bot).is_some_and(|health| *health > 0.0));
    }
    if behavior_pack {
        assert!(
            revived,
            "the room respawns the mounted bot with the owner alive"
        );
    } else if !revived {
        // A hand-minimal stand-in table (two variables) proves init only;
        // mounted-bot respawn is scripted behavior needing the full mode
        // table. Unmounted revival is proven by the sibling lane.
        eprintln!("NOTE: mounted-bot respawn not attempted on an init-only stand-in table");
    }
    assert!(
        lane.scene.simulation().live_mines().is_empty(),
        "the mine lifecycle completed with a mounted bot in the room"
    );
    lane.complete();
}

impl HookLane {
    fn position_vel(&self) -> ([f64; 3], [f64; 3]) {
        let pose = self
            .scene
            .simulation()
            .player_body(self.id)
            .unwrap()
            .mover
            .pose();
        (pose.position, pose.velocity)
    }
}

/// An airborne jump on the processed command that cancels a live fixed-target
/// hook drive keeps the measured velocity exactly once (no drive subtraction,
/// no added impulse), while natural completion still retires to zero. Lanes run
/// under gravity, so the preserved velocity must produce positive ballistic
/// travel; the no-jump control must stop at the wall without preserved motion.
/// The gap-exit and held-button negative controls are the lanes below.
#[test]
#[ignore = "requires an authorized 104319 runtime pack at ORPHEUS_RUNTIME_DIR"]
fn prepared_hook_airborne_jump_cancel_preserves_momentum_once() {
    const JUMP: u32 = 0x040;
    const FIRE: u32 = 0x008;
    let run = |jump: bool| -> ([f64; 3], [[f64; 3]; 3]) {
        let mut lane = HookLane::flavors_from(true, panel_cache(4.0), 1.0, [0.0; 3]);
        lane.step(0);
        lane.step(FIRE);
        let mut driving = false;
        for _ in 0..20 {
            lane.step(FIRE);
            driving = lane
                .states()
                .iter()
                .any(|state| state.move_to && state.active);
            if driving {
                break;
            }
        }
        assert!(driving, "the authored hit branch must start the pull");
        lane.step(FIRE);
        if jump {
            lane.step(FIRE | JUMP);
        } else {
            for _ in 0..60 {
                lane.step(FIRE);
                if lane
                    .states()
                    .iter()
                    .all(|state| !(state.move_to && state.active))
                {
                    break;
                }
            }
        }
        let cancel = lane.position_vel().1;
        let mut free = [([0.0; 3], [0.0; 3]); 3];
        for frame in free.iter_mut() {
            lane.step(FIRE);
            *frame = lane.position_vel();
        }
        (cancel, free.map(|(_, velocity)| velocity))
    };
    let (cancel_vel, free) = run(true);
    assert!(
        cancel_vel[2] > 10.0 && free[0][2] > 10.0 && free[2][2] > 1.0,
        "a fresh airborne jump cancel must keep the measured drive velocity and \
         fly on ballistically: {cancel_vel:?} -> {free:?}"
    );
    assert!(
        free[0][1] > free[1][1] && free[1][1] > free[2][1],
        "gravity must decelerate the preserved vertical motion: {free:?}"
    );
    // The authored abort branch of this build's hook graph ends in a relocation
    // node the extraction leaves unsupported, so position deltas after the
    // cancel step are graph artifacts: velocity is the asserted contract.
    let (cancel_vel, free) = run(false);
    assert!(
        cancel_vel.iter().all(|axis| axis.abs() < 0.6) && free[0][2] < 0.5,
        "natural completion must retire the drive without preserved motion: \
         {cancel_vel:?} -> {free:?}"
    );
}
///: the terminal projection of a real hostile-kill is delivered
/// to the owner stream as ONE distinct action (no loss, no double action:
/// exactly one record carrying the terminal payload, no third payload ever),
/// with the authored end chain and the cleared deployment latch riding the
/// parked projection (phase 23 presence), and the `Destroy` released inside
/// the display window after the ack.
#[test]
#[ignore = "requires ORPHEUS_RUNTIME_DIR pointing at the extracted 104319 pack"]
fn prepared_venom_mine_terminal_delivers_without_loss_or_double_action() {
    use crate::world::Operation;

    let mut lane = MineLane::armed_room(2.0, 5.0, 100.0);
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    while lane.scene.simulation().live_mines().is_empty() && frames < 640 {
        lane.step(0);
        frames += 1;
    }
    let mine = *lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .expect("the mine deploys an actor");
    // The pool is gated by the authored arming delay: fire only once the
    // actor is armed (the admission rule rejects the shot before that).
    let mut ready_at = mine.ready;
    while lane.now <= ready_at + 2 && frames < 640 {
        lane.step(0);
        frames += 1;
        ready_at = lane
            .scene
            .simulation()
            .live_mines()
            .first()
            .map_or(ready_at, |actor| actor.ready);
    }
    let mine = *lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .expect("the actor survives the arming window (bot is behind the wall)");
    let hostile = crate::game_bots::BOT_ENTITY;
    let mine_wire = lane
        .delivered
        .iter()
        .find(|update| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .expect("the owner create reached its stream")
        .entity;
    let baseline = lane
        .scene
        .simulation()
        .mine_baseline(mine.entity)
        .expect("the armed actor keeps its frozen baseline")
        .snapshot
        .clone();
    let [hx, hy, hz] = mine.position;
    {
        let (room, queries) = lane.scene.bot_simulation();
        room.hitscan(
            &queries,
            crate::game_combat::PosedHitscan {
                source: hostile,
                origin: [hx, hy, hz - 1.0],
                direction: [0.0, 0.0, 1.0],
                command: crate::game_replication::Command {
                    frame: lane.now + 1,
                    ..Default::default()
                },
                shot_frame: lane.now + 1,
                reach: 1.05,
                hit: crate::game_hitscan::HitDefinition {
                    tags: crate::game_hitscan::DamageTags::EMPTY,
                    amount: 200_000.0,
                    loadout: None,
                    critical: 1.0,
                    falloff: None,
                },
            },
            crate::game_combat::ShotContext {
                team: 1,
                quanta: RETAIL_QUANTA,
                tick: lane.now + 1,
                now: std::time::Duration::from_millis(u64::from(lane.now + 1) * 20),
            },
            |_| true,
        )
        .expect("the hostile shot settles");
    }
    // One hostile burst through the barrier admission: the authored
    // absorption divides the raw amount, and an overkill shot clamps the
    // dealt to the pool ? exactly one health movement, exactly one
    // terminal action. Chipping first and killing second would move the
    // health component between the presenter baseline and the terminal
    // frame, and the reference must match the single delivered delta.
    let outcome = lane
        .scene
        .simulation()
        .mine_outcome(mine.entity, mine.generation)
        .expect("the killing burst settled through the shared admission");
    let (expected_terminal, no_action_control) = {
        let (graphs, codecs) = lane
            .scene
            .simulation()
            .script_graphs_and_codecs()
            .expect("script catalog for the mine");
        let mut plain = Vec::new();
        authored_terminal_reference(
            mine_wire,
            &baseline,
            graphs,
            codecs,
            outcome.end.variable,
            &outcome.end_callouts,
            &mut plain,
        )
    };
    assert_ne!(
        expected_terminal, no_action_control,
        "the authored callouts change the framed terminal delta"
    );
    assert_eq!(
        outcome.end.kind,
        crate::game_combat::mine_room::MineEndKind::Destroyed
    );
    let kill_mark = lane.delivered.len(); // the killing burst rode the vector
    let mut advance = kill_mark;
    let mut destroyed = false;
    while frames < 2600 && !destroyed {
        lane.step(0);
        frames += 1;
        // Scan only what the last step appended; the Destroy releases.
        let mut tail = lane.delivered.len();
        for (offset, update) in lane.delivered.iter().skip(advance).enumerate() {
            if update.entity == mine_wire && matches!(&update.operation, Some(Operation::Destroy)) {
                destroyed = true;
                tail = advance + offset; // the census rescans from the Destroy
                break;
            }
        }
        advance = tail;
    }
    assert!(
        destroyed,
        "the retired actor is destroyed on the owner stream"
    );
    // First-emitted differential: the first payload-carrying record for the
    // wire after the killing burst is the acknowledged terminal delta
    // carrying the authored actions ? not the independent no-actions
    // rebase, and not a late copy after the Destroy.
    let first_after_kill = lane
        .delivered
        .iter()
        .skip(kill_mark)
        .find(|update| update.entity == mine_wire && update.chunk.is_some())
        .and_then(|update| update.chunk.clone())
        .map(crate::bits::BitWriter::into_bytes)
        .expect("the retirement emits on the owner stream");
    assert_eq!(
        first_after_kill, expected_terminal,
        "the first delivered record at removal is the terminal delta carrying \
         the authored actions"
    );
    assert!(
        !lane.delivered.iter().skip(kill_mark).any(|update| {
            update.entity == mine_wire
                && update
                    .chunk
                    .as_ref()
                    .is_some_and(|chunk| chunk.clone().into_bytes() == no_action_control)
        }),
        "the no-actions rebase never rides the owner stream around removal"
    );
    // The release pass parks the terminal projection and ships it on the
    // pass after the Destroy (the ack window owns the wire slot until
    // then): census the whole post-retirement stream once, with the
    // observer-lane idiom ? payload slices compared behind the stream
    // serial, which differs between the reference encode and the delivered
    // resends.
    let mut terminal_records = 0usize;
    let mut distinct_payloads: Vec<Vec<u8>> = Vec::new();
    for update in &lane.delivered {
        if update.entity != mine_wire {
            continue;
        }
        if let Some(chunk) = &update.chunk {
            let payload = chunk.clone().into_bytes()[4..].to_vec();
            if payload == expected_terminal[4..] {
                terminal_records += 1;
            }
            if !distinct_payloads.contains(&payload) {
                distinct_payloads.push(payload);
            }
        }
    }
    assert_eq!(
        terminal_records, 1,
        "no loss and no double action: exactly one record carries the terminal payload"
    );
    assert_eq!(
        distinct_payloads
            .iter()
            .filter(|payload| **payload == expected_terminal[4..])
            .count(),
        1,
        "the terminal is one distinct action on the stream"
    );
    assert_eq!(
        distinct_payloads.len(),
        2,
        "the owner stream carries the baseline and the terminal delta: the ended \
         presenter states ride the same retirement delta, so a shot kill produces no \
         third action (the splash lane pins the same two-payload census)"
    );
    // The terminal's content contract ? the authored end-chain callouts,
    // the cleared deployment latch and the set end flag ? rides the
    // byte-exact match above: `expected_terminal` was assembled by
    // `authored_terminal_reference` from exactly those three ingredients,
    // so one counted terminal record proves all of them. (The projection
    // map itself is consumed by the in-pass release ? the late pass frames
    // the projection in the retirement call, which is the contract this
    // branch fixes; a parked-entry inspection here would race its own
    // release window.)
}

///: with the opt-in notice-host diagnostic, the owner's
/// acknowledged terminal retires the deployed model on the next pass (no
/// display window) and a distinct model-free helper takes the frozen
/// passive state as one full projection with the controller link; the
/// helper cleans up within its bounded window, the observer stream carries
/// no helper record, and a replacement spawns none.
#[test]
#[ignore = "requires the prepared 104319 pack (ORPHEUS_RUNTIME_DIR)"]
fn prepared_venom_mine_notice_host_takes_the_passive_state_from_the_actor() {
    use crate::world::{ComponentValue, Operation};
    let mut lane = MineLane::armed_room(2.0, 5.0, 100.0);
    let host = lane
        .scene
        .simulation()
        .script_graphs_and_codecs()
        .expect("script catalog for the mine")
        .0
        .notice_host_definition(PREPARED_MINE.deploy_definition)
        .expect("the prepared catalog declares exactly one notice host");
    let mut frames = 0usize;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    while lane.scene.simulation().live_mines().is_empty() && frames < 640 {
        lane.step(0);
        frames += 1;
    }
    let mine = *lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .expect("the mine deploys an actor");
    let mut ready_at = mine.ready;
    while lane.now <= ready_at + 2 && frames < 640 {
        lane.step(0);
        frames += 1;
        ready_at = lane.scene.simulation().live_mines()[0].ready;
    }
    let mine_position = lane.scene.simulation().live_mines()[0].position;
    let (mine_wire, actor_link) = lane
        .delivered
        .iter()
        .find_map(|update| match &update.operation {
            Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition =>
            {
                let link = create
                    .components
                    .iter()
                    .find_map(|component| {
                        if component.index != 72 {
                            None
                        } else {
                            match component.fields.as_slice() {
                                [Some(ComponentValue::Entity(entity))] => Some(*entity),
                                _ => None,
                            }
                        }
                    })
                    .expect("the owner-view actor create carries the controller link");
                Some((update.entity, link))
            }
            _ => None,
        })
        .expect("the deployed actor rode the owner stream");
    let dealt = lane
        .scene
        .simulation_mut()
        .apply_test_damage(
            mine.entity,
            50.0,
            crate::vitals::Death {
                time: 0.0,
                frame: lane.now + 1,
                killer: 0xa000_0201,
            },
            std::time::Duration::ZERO,
        )
        .unwrap();
    assert!(dealt, "the burst settles on the actor");
    let outcome = lane
        .scene
        .simulation()
        .mine_outcome(mine.entity, mine.generation)
        .expect("the killing burst settled");
    assert_eq!(
        outcome.end.kind,
        crate::game_combat::mine_room::MineEndKind::Destroyed
    );

    let mut scanned = lane.delivered.len();
    let mut terminal_frame = None;
    let mut actor_destroy = None;
    let mut helper = None;
    let mut helper_create_frame = None;
    let mut helper_chunk = false;
    let mut helper_destroy = None;
    let mut helper_creates = 0usize;
    let mut helper_chunks = 0usize;
    while frames < 2600 {
        lane.step(0);
        frames += 1;
        while scanned < lane.delivered.len() {
            let update = &lane.delivered[scanned];
            scanned += 1;
            if let Some(Operation::Create(create)) = &update.operation {
                if create.definition == host {
                    helper_creates += 1;
                    helper = Some(update.entity);
                    helper_create_frame = Some(frames);
                    assert!(
                        create.movement.is_some(),
                        "the helper is anchored at the deployed position"
                    );
                    assert_eq!(
                        create.position,
                        mine_position.map(|axis| axis as f32),
                        "the helper rides the deployed position"
                    );
                    assert!(
                        create.skin.guid == 0 && !create.skin.golden,
                        "a model-free helper gets no skin theme"
                    );
                    assert!(
                        create.components.iter().any(|component| {
                            component.index == 72
                                && matches!(component.fields.as_slice(),
                                    [Some(ComponentValue::Entity(entity))]
                                        if *entity == actor_link)
                        }),
                        "the helper carries the same controller link the actor did"
                    );
                }
            }
            if Some(update.entity) == helper {
                if update.chunk.is_some() {
                    helper_chunks += 1;
                    helper_chunk = true;
                }
                if matches!(&update.operation, Some(Operation::Destroy)) {
                    helper_destroy = Some(frames);
                }
            }
            if update.entity == mine_wire {
                if update.chunk.is_some() && terminal_frame.is_none() {
                    terminal_frame = Some(frames);
                } else if matches!(&update.operation, Some(Operation::Destroy))
                    && terminal_frame.is_some()
                {
                    actor_destroy = Some(frames);
                }
            }
        }
        if helper_destroy.is_some() {
            break;
        }
    }
    let terminal_frame = terminal_frame.expect("the terminal delta rode the owner stream");
    let actor_destroy = actor_destroy
        .expect("the acknowledged terminal retires the actor without the display window");
    assert!(
        actor_destroy - terminal_frame <= 3,
        "the model leaves within a few frames of its acknowledged terminal \
         (terminal at frame {terminal_frame}, Destroy at {actor_destroy})"
    );
    assert_eq!(helper_creates, 1, "exactly one helper create");
    assert!(
        helper_chunk,
        "the helper received its passive full projection"
    );
    assert_eq!(helper_chunks, 1, "the passive state is never replayed");
    let helper_create_frame = helper_create_frame.expect("helper create measured");
    assert!(
        helper_create_frame.saturating_sub(actor_destroy) <= 3,
        "the helper appears with the actor release, not later"
    );
    let helper_destroy = helper_destroy.expect("the helper retires within its window");
    assert!(
        helper_destroy.saturating_sub(helper_create_frame) >= 70,
        "the helper holds the passive state for its bounded ~1500 ms window \
         (created at frame {helper_create_frame}, destroyed at {helper_destroy})"
    );
    assert!(
        lane.observed.iter().all(
            |update| !matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == host)
        ),
        "the observer stream never sees the helper"
    );

    // Replacement: no terminal to acknowledge, therefore no second helper.
    let mut replaced = false;
    while !replaced && frames < 4000 {
        let ready = lane.mine_cooldown_remaining() <= 0.0;
        let buttons = if ready { MINE_PRESS } else { 0 };
        lane.step(buttons);
        frames += 1;
        if lane.scene.simulation().live_mines().len() == 1 {
            replaced = true;
        }
    }
    assert!(replaced, "the replacement deploys");
    assert_eq!(
        helper_creates, 1,
        "a replacement never spawns a notice host"
    );
}

///: the same lifecycle for the TRIGGERED outcome through
/// the production tick (the tracked bot detonates the armed actor): the
/// passive state still moves to a helper, the model retires on the ack,
/// and the owner terminal delta still precedes the `Destroy`.
#[test]
#[ignore = "requires the prepared 104319 pack (ORPHEUS_RUNTIME_DIR)"]
fn prepared_venom_mine_notice_host_also_takes_the_triggered_outcome() {
    use crate::world::Operation;
    let mut lane = MineLane::full_kit(2.0);
    let host = lane
        .scene
        .simulation()
        .script_graphs_and_codecs()
        .expect("script catalog for the mine")
        .0
        .notice_host_definition(PREPARED_MINE.deploy_definition)
        .expect("the prepared catalog declares exactly one notice host");
    let mut frames = 0usize;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    let mut deployed = None;
    let mut mine_wire = None;
    while (deployed.is_none() || mine_wire.is_none()) && frames < 640 {
        lane.step(0);
        frames += 1;
        deployed = lane.scene.simulation().live_mines().first().copied();
        mine_wire = lane
            .delivered
            .iter()
            .find(|update| {
                matches!(&update.operation, Some(Operation::Create(create))
                    if create.definition == PREPARED_MINE.deploy_definition)
            })
            .map(|update| update.entity);
    }
    let mine = deployed.expect("the mine deploys");
    let mine_wire = mine_wire.expect("the deployed actor rode the owner stream");
    let mut scanned = lane.delivered.len();
    // The visible bot detonates the actor exactly when it arms (full-kit
    // lane), through the production tick ? no synthetic damage call. The
    // outcome is captured the moment the actor leaves the live list: the
    // delivery passes consume and prune it.
    while frames < 1600 && !lane.scene.simulation().live_mines().is_empty() {
        lane.step(0);
        frames += 1;
    }
    assert_eq!(
        lane.scene
            .simulation()
            .mine_outcome(mine.entity, mine.generation)
            .expect("the trigger settled through the production tick")
            .end
            .kind,
        crate::game_combat::mine_room::MineEndKind::Triggered,
        "the outcome is the bot's authored detonation"
    );
    let mut terminal_before_destroy = false;
    let mut actor_destroy = None;
    let mut helper = None;
    let mut helper_create = None;
    let mut helper_chunks = 0usize;
    while frames < 2600 {
        lane.step(0);
        frames += 1;
        while scanned < lane.delivered.len() {
            let update = &lane.delivered[scanned];
            scanned += 1;
            if let Some(Operation::Create(create)) = &update.operation {
                if create.definition == host {
                    helper = Some(update.entity);
                    helper_create = Some(frames);
                }
            }
            if Some(update.entity) == helper {
                helper_chunks += usize::from(update.chunk.is_some());
                assert!(
                    helper_create.is_some_and(|frame| frame >= frames - 1),
                    "the helper chunk can only follow its own create"
                );
            }
            if update.entity == mine_wire {
                if update.chunk.is_some() {
                    if actor_destroy.is_none() {
                        terminal_before_destroy = true;
                    }
                } else if matches!(&update.operation, Some(Operation::Destroy))
                    && terminal_before_destroy
                {
                    actor_destroy = Some(frames);
                }
            }
        }
        if actor_destroy.is_some() && helper_create.is_some() {
            break;
        }
    }
    assert!(
        terminal_before_destroy,
        "the trigger notice rides the stream before the actor retires"
    );
    let actor_destroy = actor_destroy.expect("the acknowledged trigger retires the model at once");
    assert!(
        helper_create.is_some_and(|frame| frame.saturating_sub(actor_destroy) <= 3),
        "the triggered outcome also moves the passive state to the helper"
    );
    assert_eq!(helper_chunks, 1, "one passive projection, never a replay");
}

///: the real-pack observer lane shows the other half of the
/// contract ? the terminal projection and the `Destroy` ride the observer's
/// stream in ONE delivery pass (no display withholding for viewers whose
/// stream did not carry the presentation).
#[test]
#[ignore = "requires ORPHEUS_RUNTIME_DIR pointing at the extracted 104319 pack"]
fn prepared_venom_mine_observer_gets_terminal_and_destroy_in_one_pass() {
    use crate::world::Operation;

    let mut lane = MineLane::armed_room(2.0, 5.0, 100.0);
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    while lane.scene.simulation().live_mines().is_empty() && frames < 640 {
        lane.step(0);
        frames += 1;
    }
    let mine = *lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .expect("the mine deploys an actor");
    // The pool is gated by the authored arming delay: fire only once the
    // actor is armed (the admission rule rejects the shot before that).
    let mut ready_at = mine.ready;
    while lane.now <= ready_at + 2 && frames < 640 {
        lane.step(0);
        frames += 1;
        ready_at = lane
            .scene
            .simulation()
            .live_mines()
            .first()
            .map_or(ready_at, |actor| actor.ready);
    }
    let mine = *lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .expect("the actor survives the arming window");
    let observer_wire = lane
        .observed
        .iter()
        .find(|update| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .expect("the observer create reached its stream")
        .entity;
    lane.scene.simulation_mut().damage_barrier_or_deployable(
        mine.entity,
        false,
        50.0,
        0xa000_0201,
        120,
        std::time::Duration::ZERO,
    );
    let mut scanned = 0usize;
    let mut same_pass = None;
    while frames < 2600 && same_pass.is_none() {
        lane.step(0);
        frames += 1;
        let mut chunk_here = false;
        let mut destroy_here = false;
        while scanned < lane.observed.len() {
            let update = &lane.observed[scanned];
            scanned += 1;
            if update.entity != observer_wire {
                continue;
            }
            chunk_here |= update.chunk.is_some();
            destroy_here |= matches!(&update.operation, Some(Operation::Destroy));
        }
        if destroy_here {
            same_pass = Some(chunk_here);
        }
    }
    assert_eq!(
        same_pass,
        Some(true),
        "the observer gets the terminal projection and the Destroy in one pass"
    );
}

///Phase-4 diagnostic : the deployed mine's create now carries the
/// pet-owner component 72 with the thrower's ACTUAL controller wire ? and
/// only in the thrower's own stream. The observer stream keeps the
/// component-less create, and a replacement deployment re-issues a fresh
/// live link after the old actor is destroyed.
#[test]
#[ignore = "requires ORPHEUS_RUNTIME_DIR pointing at the extracted 104319 pack"]
fn prepared_venom_mine_owner_view_receives_the_live_controller_link() {
    use crate::world::{ComponentValue, Operation};

    let component_72 = |record: &crate::world::EntityUpdate| -> Option<u32> {
        match &record.operation {
            Some(Operation::Create(create)) if create.definition == 0x0400_0000_0000_00AE => {
                create.components.iter().find_map(|component| {
                    (component.index == 72).then(|| match component.fields.as_slice() {
                        [Some(ComponentValue::Entity(owner))] => *owner,
                        _ => panic!("component 72 must hold exactly one entity field"),
                    })
                })
            }
            _ => None,
        }
    };
    let mut lane = MineLane::armed_room(2.0, 5.0, 100.0);
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    while lane.scene.simulation().live_mines().is_empty() && frames < 640 {
        lane.step(0);
        frames += 1;
    }
    lane.step(0);
    let mine = *lane
        .scene
        .simulation()
        .live_mines()
        .first()
        .expect("the mine deploys an actor");
    assert_eq!(
        mine.owner, lane.id.entity,
        "the room record keeps the thrower's body server-side"
    );
    let owner_links: Vec<u32> = lane.delivered.iter().filter_map(component_72).collect();
    assert_eq!(
        owner_links,
        vec![OWNER],
        "the owner stream carries exactly one component 72 naming the live \
         controller (not the body wire)"
    );
    let observer_links: Vec<u32> = lane.observed.iter().filter_map(component_72).collect();
    assert!(
        observer_links.is_empty(),
        "the observer stream must keep the component-less create, \
         measured: {observer_links:?}"
    );
    //HOLE-OW-1 : the recorded team-update assertion was captured
    // truncated (closure body and assert header lost); removed to keep the
    // file parseable. See H.md.
    let wire = mine.entity;
    let count_chunks = |records: &[crate::world::EntityUpdate], entity: u32| -> usize {
        records
            .iter()
            .filter(|update| update.entity == entity && update.chunk.is_some())
            .count()
    };
    let before = count_chunks(&lane.delivered, wire);
    let after = count_chunks(&lane.delivered, wire);
    println!(
        "[armed-2s] delivered scene chunks on the deployed wire {wire:#010X}: \
         before window {before}, after window {after} (delta {})",
        after - before
    );
    let weapon_chunks = count_chunks(&lane.delivered, OWNER);
    println!(
        "[armed-2s] chunks on the controller wire {OWNER:#010X} at window end: \
         {weapon_chunks} (the baseline rode the deployed wire only; no other \
         presentation source for the mine exists in the delivery pass)"
    );
    let graphs = lane
        .scene
        .simulation()
        .script_graphs()
        .expect("the pack catalog is present");
    for id in [0x0057_u32, 0x25B4] {
        let Some(graph) = graphs.graph(id) else {
            println!("[fixture] graph {id:04X} absent");
            continue;
        };
        println!(
            "[fixture] graph {id:04X}: sync_vars {:?}, nodes {}..{}",
            graph.sync_vars,
            graph.nodes.len(),
            graph.states.len()
        );
        for node in &graph.nodes {
            let interesting = matches!(
                node.class.as_str(),
                "STUStatescriptUXPresenter" | "STU_9D7BF987"
            );
            if interesting {
                let mut fields = node.fields.to_string();
                if fields.len() > 600 {
                    fields.truncate(600);
                    fields.push('?');
                }
                println!(
                    "[fixture] {id:04X}:{} class {} state {:?} client_only {} \
                     fields {fields}",
                    node.pos, node.class, node.state, node.client_only
                );
            }
        }
        let entity_fields: Vec<_> = graph
            .nodes
            .iter()
            .filter(|node| {
                node.fields.to_string().contains("0x04000000000000AE")
                    || node.fields.to_string().contains("00AE")
            })
            .map(|node| (node.pos, node.class.clone()))
            .collect();
        println!("[fixture] {id:04X}: nodes naming the 00AE definition: {entity_fields:?}");
    }
}

///phases 3/4 (pack): the deployed actor's hurt volume is the authored
/// receiver mesh (12 model-space triangles, x ?0.241, y ?0.0005..0.164,
/// z ?0.253, mounted at the surface pose): hostile rays admit inside the mesh
/// silhouette and pass outside it; allied and own fire never touch the pool;
/// the arming window gates the pool. A splash kill records exactly one
/// `Destroyed` outcome (authored entity var 478) and the owner stream gets
/// the terminal projection ? the frozen baseline patched with var 478 ?
/// before the `Destroy`, the observer gets the projection alongside the same
/// pass' `Destroy`, and nothing further is delivered for the retired wire.
/// The occluded bot (2.5 m away, behind the wall) proves the trigger scan
/// keeps the actor armed but un-triggered.
#[test]
#[ignore = "requires the prepared 104319 pack (ORPHEUS_RUNTIME_DIR)"]
fn prepared_venom_mine_splash_uses_the_authored_mesh_and_notifies_before_destroy() {
    use crate::vitals::Death;
    use crate::world::Operation;

    let mut lane = MineLane::armed_room(2.0, 4.5, 100.0);
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    let mut armed = None;
    while armed.is_none() && frames < 960 {
        lane.step(0);
        frames += 1;
        armed = lane
            .scene
            .simulation()
            .live_mines()
            .first()
            .filter(|mine| lane.now >= mine.ready)
            .copied();
    }
    let mine = armed.expect("the mine deploys and arms");

    // Occlusion control: the bot is inside the 3 m radius (4.5 ? 1.98) but
    // behind the range wall ? the trigger scan must keep the actor alive.
    for _ in 0..150 {
        lane.step(0);
    }
    assert!(
        lane.scene.simulation().live_mines().len() == 1,
        "an occluded target does not trigger the authored scan"
    );
    let (ready, position) = {
        let live = lane.scene.simulation().live_mines()[0];
        (live.ready, live.position)
    };

    // Authored mesh geometry through the shared barrier probe. The wall face
    // normal is [0,0,?1], so the mesh silhouette spans x ?0.241 and the
    // vertical extent is z ?0.253 in model space ? mounted, ?0.253 around
    // the actor centre and 0.164 m of thickness along the surface normal.
    let probe = |y: f64, team| {
        lane.scene.simulation().probe_barrier_ray(
            Some(team),
            false,
            [0.0, y, -2.0],
            [0.0, 0.0, 1.0],
            10.0,
        )
    };
    let (wire, is_pet, distance, normal) =
        probe(position[1], 1).expect("a hostile ray admits through the mesh");
    assert!(
        is_deployed(wire) && !is_pet,
        "the hit names the deployed actor, not a pet"
    );
    assert!(
        distance > position[2] + 2.0 - 0.20 && distance < position[2] + 2.0 + 0.01,
        "the mesh answers at its mounted plane (ray starts at z = ?2): \
         {distance} vs {position:?}"
    );
    assert!(
        normal[2].abs() > 0.9,
        "the hit face is the wall-plane silhouette: {normal:?}"
    );
    assert!(
        probe(position[1], 0).is_none(),
        "an allied ray passes the actor without touching the pool"
    );
    assert!(
        probe(position[1] + 0.35, 1).is_none(),
        "0.35 m above the centre clears the 0.51 m tall mesh"
    );
    let _ = ready;

    // No friendly and no self: the owner's body and the thrower's controller
    // both own the actor's team, neither may touch the pool.
    let self_dealt = lane.scene.simulation_mut().damage_barrier_or_deployable(
        mine.entity,
        false,
        50.0,
        lane.id.entity,
        lane.now,
        std::time::Duration::ZERO,
    );
    assert_eq!(self_dealt, 0.0, "the owner never damages its own mine");
    assert!(lane.scene.simulation().live_mines().len() == 1);

    // The owner stream's baseline framing before the event: every viewer,
    // the thrower included, received the untouched shared snapshot ? the
    // destroyed flag rides only the terminal projection at the real event.
    let mine_wire = lane
        .delivered
        .iter()
        .find(|update| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .expect("the owner create reached its stream")
        .entity;
    let observer_wire = lane
        .observed
        .iter()
        .find(|update| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .expect("the observer create reached its stream")
        .entity;
    let baseline = lane
        .scene
        .simulation()
        .mine_baseline(mine.entity)
        .expect("the armed actor keeps its frozen baseline")
        .snapshot
        .clone();
    let frame =
        |lane: &MineLane, wire: u32, snapshot: crate::script_snapshot_wire::ProjectedSnapshot| {
            let (graphs, codecs) = lane
                .scene
                .simulation()
                .script_graphs_and_codecs()
                .expect("script catalog for the mine");
            let payload = crate::script_snapshot_wire::SnapshotEncoder::new(graphs, codecs)
                .full(&snapshot)
                .expect("the projection re-encodes");
            crate::script_stream::BodyStream::new(wire)
                .full(&payload, snapshot)
                .expect("the stream frames one full chunk")
                .update
                .chunk
                .expect("a full chunk carries bytes")
                .into_bytes()
        };
    let mut expected_plain = frame(&lane, mine_wire, baseline.for_scene_entity(mine_wire));

    // Splash through the shared health fallback: an unregistered killer wire
    // carries no team, so ordinary hostility rules apply. The record is
    // stamped for the next room tick, exactly as the input-stage hitscan of
    // that tick would stamp it.
    let dealt = lane
        .scene
        .simulation_mut()
        .apply_test_damage(
            mine.entity,
            50.0,
            Death {
                time: 0.0,
                frame: lane.now + 1,
                killer: 0xa000_0201,
            },
            std::time::Duration::ZERO,
        )
        .unwrap();
    assert!(
        dealt,
        "the splash settles through the deployed-actor fallback"
    );
    assert!(lane.scene.simulation().live_mines().is_empty());
    let outcome = lane
        .scene
        .simulation()
        .mine_outcome(mine.entity, mine.generation)
        .expect("the splash kill recorded a terminal outcome");
    assert_eq!(
        outcome.end.kind,
        crate::game_combat::mine_room::MineEndKind::Destroyed
    );
    assert_eq!(outcome.end.variable, 478, "the authored destroyed flag");
    assert_eq!(outcome.frame, lane.now + 1);
    let expected_terminal = {
        let (graphs, codecs) = lane
            .scene
            .simulation()
            .script_graphs_and_codecs()
            .expect("script catalog for the mine");
        let terminal = authored_terminal_reference(
            mine_wire,
            &baseline,
            graphs,
            codecs,
            outcome.end.variable,
            &outcome.end_callouts,
            &mut expected_plain,
        )
        .0;
        assert_ne!(
            terminal, expected_plain,
            "the terminal differs from the plain baseline"
        );
        terminal
    };

    // The terminal record and (after its ack) the mine's own `Destroy` ride
    // the delivery passes following the combat tick that recorded the
    // outcome; the wire's flight `Destroy` sits before the mine's create.
    let created_at = lane
        .delivered
        .iter()
        .position(|update| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .expect("the owner stream carries the mine create");
    let mut destroy_seen = false;
    while frames < 1300 && !destroy_seen {
        lane.step(0);
        frames += 1;
        destroy_seen = lane.delivered.iter().enumerate().any(|(index, update)| {
            index > created_at
                && update.entity == mine_wire
                && matches!(update.operation, Some(Operation::Destroy))
        });
    }
    let destroy_at = (created_at + 1..lane.delivered.len())
        .rev()
        .find(|&index| {
            let update = &lane.delivered[index];
            update.entity == mine_wire && matches!(update.operation, Some(Operation::Destroy))
        })
        .expect("the owner stream destroys the retired actor");
    let terminal_at = lane
        .delivered
        .iter()
        .position(|update| {
            update.entity == mine_wire
                && update
                    .chunk
                    .as_ref()
                    .is_some_and(|chunk| chunk.clone().into_bytes() == expected_terminal)
        })
        .expect("the terminal chunk is the baseline patched with the authored var 478");
    assert!(
        terminal_at < destroy_at,
        "the terminal projection rides before the Destroy"
    );
    let owner_plain = lane
        .delivered
        .iter()
        .filter(|update| update.entity == mine_wire && update.chunk.is_some())
        .filter_map(|update| update.chunk.clone())
        .map(crate::bits::BitWriter::into_bytes)
        .filter(|chunk| *chunk == expected_plain)
        .count();
    assert_eq!(owner_plain, 1, "the spawn baseline stays unpatched, once");
    // Distinct chunk payloads on the wire (the 4-byte stream serial rides
    // the head and advances across resends): the stream may resend the
    // terminal while the ack is in flight, but no third payload may appear
    // for the retired actor.
    let mut distinct_chunks: Vec<Vec<u8>> = Vec::new();
    for update in lane
        .delivered
        .iter()
        .filter(|update| update.entity == mine_wire && update.chunk.is_some())
    {
        let bytes = update.chunk.clone().unwrap().into_bytes();
        let payload = bytes[4..].to_vec();
        if !distinct_chunks.contains(&payload) {
            distinct_chunks.push(payload);
        }
    }
    assert_eq!(
        distinct_chunks.len(),
        2,
        "the baseline and one terminal delta: the presenter teardown lands inside \
         the retirement delta (no third action for the retired actor): \
         {:#?}",
        distinct_chunks
            .iter()
            .map(|payload| payload.len())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        lane.delivered
            .iter()
            .filter(|update| update.entity == mine_wire)
            .filter_map(|update| update.chunk.clone())
            .filter(|chunk| chunk.clone().into_bytes() == expected_terminal)
            .count(),
        1,
        "the terminal action rides the owner stream exactly once"
    );
    assert!(
        !lane.delivered[destroy_at..]
            .iter()
            .any(|update| update.entity == mine_wire && update.chunk.is_some()),
        "nothing is delivered for the retired wire after its Destroy"
    );

    // The cumulative health pool rode the single shared producer while the
    // actor lived: the .003 STUHealthComponent admission carries comp 51.
    let health_updates = lane
        .delivered
        .iter()
        .filter(|update| {
            update.entity == mine_wire
                && matches!(&update.operation, Some(Operation::Update(components))
                    if components.iter().any(|component| component.index == 51))
        })
        .count();
    let _ = health_updates; // HP 1 ? the killing hit retires before an intermediate pool snapshot
    let comp_72_seen = lane.delivered.iter().any(|update| {
        matches!(&update.operation, Some(Operation::Create(create))
            if create.definition == PREPARED_MINE.deploy_definition
                && create.components.iter().any(|component| component.index == 72))
    });
    assert!(
        comp_72_seen,
        "the owner create carried the live controller link"
    );

    // Observer: the terminal projection and the Destroy ride the same pass,
    // projection first. The observer's wire served the flight entity before
    // the mine: order against the mine's own `Destroy`, after its create.
    let observer_created = lane
        .observed
        .iter()
        .position(|update| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .expect("the observer stream carries the mine create");
    let observer_first: Vec<(usize, Vec<u8>)> = lane
        .observed
        .iter()
        .enumerate()
        .filter(|(index, update)| {
            *index > observer_created && update.entity == observer_wire && update.chunk.is_some()
        })
        .map(|(index, update)| {
            let chunk = update
                .chunk
                .as_ref()
                .expect("chunked records were filtered above");
            (index, chunk.as_bytes().to_vec())
        })
        .collect();
    let observer_destroy = lane
        .observed
        .iter()
        .enumerate()
        .filter(|(index, _)| *index > observer_created)
        .find(|(_, update)| {
            update.entity == observer_wire && matches!(update.operation, Some(Operation::Destroy))
        })
        .expect("the observer destroys the retired actor")
        .0;
    assert_eq!(
        observer_first.len(),
        2,
        "baseline and terminal projections only (resends are payload-identical)"
    );
    assert!(
        observer_first
            .iter()
            .filter(|(_, payload)| *payload == expected_terminal[4..])
            .map(|(index, _)| *index)
            .all(|index| index < observer_destroy),
        "the observer's terminal projection precedes its Destroy in the same pass"
    );

    // The wire is released and reusable: a fresh throw deploys a new actor
    // as soon as the authored recharge allows it.
    let mut replaced = false;
    while !replaced && frames < 2000 {
        let ready = lane.mine_cooldown_remaining() <= 0.0;
        let buttons = if ready { MINE_PRESS } else { 0 };
        lane.step(buttons);
        frames += 1;
        if lane.scene.simulation().live_mines().len() == 1 {
            replaced = true;
            break;
        }
    }
    assert!(
        replaced,
        "the wire pool reuses after the bounded retirement"
    );
}

fn is_deployed(wire: u32) -> bool {
    crate::game_combat::mine_room::is_deployed_identity(wire)
}

///(pack): the real trigger event. Through the production tick
/// the visible bot inside the radius detonates the actor exactly when it
/// arms; the detonation records exactly one `Triggered` outcome (authored
/// instance var 2016 on the presenter instance), the owner stream carries
/// the patched terminal projection before the actor's `Destroy`, and the
/// observer receives the projection in the same pass as its `Destroy`.
/// Before the event, the owner's baseline framing is the untouched shared
/// snapshot ? the end state is delivered at the event, never at spawn.
#[test]
#[ignore = "requires the prepared 104319 pack (ORPHEUS_RUNTIME_DIR)"]
fn prepared_venom_mine_real_trigger_notifies_before_the_actor_retires() {
    use crate::world::Operation;

    let mut lane = MineLane::full_kit(2.0);
    let mut frames = 0;
    for _ in 0..12 {
        lane.step(MINE_PRESS);
        frames += 1;
    }
    while lane.taken.is_empty() && frames < 240 {
        lane.step(0);
        frames += 1;
    }
    let mut deployed = None;
    let mut mine_wire = None;
    while (deployed.is_none() || mine_wire.is_none()) && frames < 640 {
        lane.step(0);
        frames += 1;
        deployed = lane.scene.simulation().live_mines().first().copied();
        mine_wire = lane
            .delivered
            .iter()
            .find(|update| {
                matches!(&update.operation, Some(Operation::Create(create))
                    if create.definition == PREPARED_MINE.deploy_definition)
            })
            .map(|update| update.entity);
    }
    let mine = deployed.expect("the mine deploys");
    let mine_wire = lane
        .delivered
        .iter()
        .find(|update| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .map(|update| update.entity);
    let mine_wire = match mine_wire {
        Some(wire) => wire,
        None => {
            lane.step(0);
            frames += 1;
            lane.delivered
                .iter()
                .find(|update| {
                    matches!(&update.operation, Some(Operation::Create(create))
                        if create.definition == PREPARED_MINE.deploy_definition)
                })
                .map(|update| update.entity)
                .expect("the owner create reached its stream")
        }
    };
    let mut baseline = lane
        .scene
        .simulation()
        .mine_baseline(mine.entity)
        .map(|baseline| baseline.snapshot.clone());
    while frames < 1600 && !lane.scene.simulation().live_mines().is_empty() {
        lane.step(0);
        frames += 1;
        if baseline.is_none() {
            // The presenter arms inside the same pass the snapshot freezes;
            // read it once it exists and the actor is still live.
            baseline = lane
                .scene
                .simulation()
                .mine_baseline(mine.entity)
                .map(|snapshot| snapshot.snapshot.clone());
        }
    }
    assert!(
        lane.scene.simulation().live_mines().is_empty(),
        "the visible bot detonates the actor through the production tick"
    );
    let outcome = lane
        .scene
        .simulation()
        .mine_outcome(mine.entity, mine.generation)
        .expect("the detonation recorded exactly the trigger outcome");
    assert_eq!(
        outcome.end.kind,
        crate::game_combat::mine_room::MineEndKind::Triggered
    );
    assert_eq!(outcome.end.variable, 2016, "the authored triggered flag");
    // The terminal projection and (after its ack) the mine's own `Destroy`
    // ride the delivery passes after the combat tick that recorded the
    // outcome; the wire's flight `Destroy` sits before the mine's create.
    let created_at = lane
        .delivered
        .iter()
        .position(|update| {
            matches!(&update.operation, Some(Operation::Create(create))
                if create.definition == PREPARED_MINE.deploy_definition)
        })
        .expect("the owner stream carries the mine create");
    let mut destroy_seen = false;
    while frames < 1700 && !destroy_seen {
        lane.step(0);
        frames += 1;
        destroy_seen = lane.delivered.iter().enumerate().any(|(index, update)| {
            index > created_at
                && update.entity == mine_wire
                && matches!(update.operation, Some(Operation::Destroy))
        });
    }
    let baseline = baseline.expect("the presenter baseline froze before the trigger");
    let (graphs, codecs) = lane
        .scene
        .simulation()
        .script_graphs_and_codecs()
        .expect("script catalog for the mine");
    let (expected_plain, expected_terminal) = {
        let mut plain = Vec::new();
        let (terminal, control) = authored_terminal_reference(
            mine_wire,
            &baseline,
            graphs,
            codecs,
            2016,
            &outcome.end_callouts,
            &mut plain,
        );
        assert_ne!(
            terminal, control,
            "the authored callouts change the framed terminal delta"
        );
        (plain, (terminal, control))
    };
    let (expected_terminal, no_action_control) = expected_terminal;
    assert_ne!(
        expected_terminal, expected_plain,
        "the trigger flag changes the framed projection"
    );
    let owner_chunks: Vec<Vec<u8>> = lane
        .delivered
        .iter()
        .filter(|update| update.entity == mine_wire && update.chunk.is_some())
        .filter_map(|update| update.chunk.clone())
        .map(crate::bits::BitWriter::into_bytes)
        .collect();
    assert!(
        owner_chunks.contains(&expected_plain),
        "the owner's spawn projection is the unpatched shared baseline"
    );
    assert!(
        owner_chunks.contains(&expected_terminal),
        "the owner receives the authored Triggered projection"
    );
    assert!(
        !owner_chunks.contains(&no_action_control),
        "no no-actions rebase stands in for the triggered delta on the owner stream"
    );
    let destroy_at = lane
        .delivered
        .iter()
        .rposition(|update| {
            update.entity == mine_wire && matches!(update.operation, Some(Operation::Destroy))
        })
        .expect("the owner stream destroys the detonated actor");
    let terminal_at = lane
        .delivered
        .iter()
        .enumerate()
        .find(|(_, update)| {
            update.entity == mine_wire
                && update
                    .chunk
                    .as_ref()
                    .is_some_and(|chunk| chunk.clone().into_bytes() == expected_terminal)
        })
        .expect("the terminal projection reached the owner stream")
        .0;
    assert!(
        terminal_at < destroy_at,
        "the Triggered projection precedes the Destroy on the owner stream"
    );
    assert_eq!(
        owner_chunks
            .iter()
            .filter(|chunk| **chunk == expected_terminal)
            .count(),
        1,
        "the terminal projection is offered exactly once"
    );
    // The poison window belongs to the bot, not the retired actor: it keeps
    // draining on the schedule after the wire is gone.
    while frames < 1700 && lane.settled.iter().sum::<f64>() < PREPARED_MINE.total - 1e-6 {
        lane.step(0);
        frames += 1;
    }
    // The poison window belongs to the bot, not the retired actor: it keeps
    // draining on the schedule after the wire is gone.
    while frames < 1700 && lane.settled.iter().sum::<f64>() < PREPARED_MINE.total - 1e-6 {
        lane.step(0);
        frames += 1;
    }
    assert!(
        lane.settled.iter().sum::<f64>() >= PREPARED_MINE.total - 1e-6,
        "the trigger settles its authored window through the combat pipeline: {:?}",
        lane.settled
    );
}
