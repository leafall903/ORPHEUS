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
            "../../../../../../../fixtures/behavior/native-owner-move-to-v1.json"
        ))
        .unwrap();
        let graph = 771 + u32::from(instance);
        let body_asset = 0x0400_0000_0000_0021_u64;
        let hero = Hero {
            guid: 0x0400_0000_0000_0055,
            name: "Fixture".into(),
            en_name: None,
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
    let root = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf();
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

fn prepared_store(widow_body: bool) -> (Arc<GraphStore>, u64) {
    static ISOLATED: std::sync::OnceLock<(Arc<GraphStore>, u64)> = std::sync::OnceLock::new();
    static FULL_KIT: std::sync::OnceLock<(Arc<GraphStore>, u64)> = std::sync::OnceLock::new();
    let cache = if widow_body { &ISOLATED } else { &FULL_KIT };
    let (store, item) = cache.get_or_init(|| {
        let (bytes, item) = prepared_bundle(widow_body);
        assert_tag_only_state_group(&bytes, item);
        let store = Arc::new(GraphStore::from_json(&bytes).unwrap());
        (store, item)
    });
    (Arc::clone(store), *item)
}

fn prepared_widowmaker_hero() -> Hero {
    static HERO: std::sync::OnceLock<Hero> = std::sync::OnceLock::new();
    HERO.get_or_init(|| {
        let root = crate::test_support::runtime::shared_runtime_104319()
            .root_dir()
            .to_path_buf();
        crate::game_heroes::HeroCatalog::load(root.join("data/game_heroes_174.json"))
            .unwrap()
            .get(0x02E0_0000_0000_000A)
            .expect("stock Widowmaker catalog entry")
            .clone()
    })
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
    let (store, _trace_group) = prepared_store(false);
    let codecs = crate::test_support::runtime::shared_runtime_104319().codecs();
    let hero = prepared_widowmaker_hero();
    let factory = PlayerBodyFactory::from_body(store, codecs, 0, &hero, None, false)
        .unwrap()
        .with_strict(strict);
    let id = avatar(1, 1);
    let frame = 100;
    let mover = Mover::new(
        MoverSettings {
            gravity_scale: 0.0,
            eye_height_override: Some(1.55),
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

/// The isolated real hook graph driven through the production command path
/// under the reference normal policy, with a test wall panel at `wall_z`
/// on the owner's facing axis. The wall, the authored distance gate and the
/// movement parameters are real data; the room collision mesh is the only
/// synthetic stage element (the practice-range collision scene is not part
/// of the pack). Every step asserts the owner stream stays fault-free.
mod hook_lane;
mod mine_lane;
use hook_lane::*;
use mine_lane::*;
mod abilities_and_deployables;
mod combat_and_health;
mod movement_and_prediction;
mod startup_and_spawn;
mod voice_and_emotes;
