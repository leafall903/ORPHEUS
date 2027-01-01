use super::*;
use crate::script_init::*;
use crate::{
    collision_cache::{CollisionCache, Mesh, Triangle},
    game_bots::{BotCatalog, BotWalk},
    game_combat::RoomSimulation,
    mover_settings::MoverCatalog,
    script_graph::RoomSpatialNeeds,
};
use serde_json::{Value as Json, json};
use std::sync::Arc;

fn fixture() -> Json {
    serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/reinhardt-earthshatter-wave-v1.json"
    ))
    .unwrap()
}

fn floor(z_end: f32, wall: bool) -> CollisionScene {
    let mut vertices = vec![
        [-30.0, 0.0, -5.0],
        [-30.0, 0.0, z_end],
        [30.0, 0.0, z_end],
        [30.0, 0.0, -5.0],
    ];
    let mut faces = vec![[0, 1, 2], [0, 2, 3]];
    if wall {
        vertices.extend([
            [-30.0, 0.0, 6.0],
            [-30.0, 5.0, 6.0],
            [30.0, 5.0, 6.0],
            [30.0, 0.0, 6.0],
        ]);
        faces.extend([[4, 5, 6], [4, 6, 7]]);
    }
    let cache = CollisionCache {
        header:serde_json::from_value(json!({"meshes":[[vertices.len(),faces.len()]],"hulls":0,"models":0,"placements":0,"identifiers":[]})).unwrap(),
        meshes:vec![Mesh { vertices, triangles:faces.into_iter().map(|corners| Triangle{corners,wings:[-1;3],mask:0x18,surface:0}).collect() }],
        hulls:vec![], models:vec![], placements:vec![],
    };
    CollisionScene::movement_probe(&cache, &Default::default()).unwrap()
}

fn room(floor: CollisionScene) -> (RoomSimulation, Vec<u32>) {
    let positions = fixture()["input"]["positions"].as_array().unwrap().clone();
    let spawns: Vec<_> = positions
        .iter()
        .enumerate()
        .map(|(i, position)| {
            json!({
                "hero":if i == 2 {"0x04"} else {"0x01"},"team": if i == 0 || i == 7 {0} else {1},"position":position,
                "rotation":[0,0,0,1],"graphs":[]
            })
        })
        .collect();
    let bots = BotCatalog::from_json(
        &json!({
            "heroes":{"0x01":{"name":"Test","body":"0x02","health":200},
                      "0x04":{"name":"High health target","body":"0x02","health":600}},
            "maps":{"0x03":{"hints":{},"spawners":spawns}}
        })
        .to_string(),
    )
    .unwrap()
    .make(3, |_| BotWalk::default());
    let ids = bots.iter().map(|b| b.entity).collect();
    let mut room = RoomSimulation::new(bots).unwrap();
    room.enable_spatial_queries(false, Arc::new(floor), RoomSpatialNeeds::Queries);
    room.enable_spatial_actor_rays(Arc::new(MoverCatalog::with_entries([
        (
            crate::mover_settings::SOLDIER_BODY,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0400_0000_0000_1403,
            crate::mover_settings::MoverSettings::default(),
        ),
        (
            0x0000_0000_0000_0002,
            crate::mover_settings::MoverSettings::default(),
        ),
    ])));
    room.prepare_spatial_frame(1).unwrap();
    (room, ids)
}

fn wave() -> GroundWave {
    let f = fixture();
    let input = &f["input"];
    GroundWave {
        centre: [0.0; 3],
        sight_origin: [0.0, 2.0, 0.0],
        yaw: 0.0,
        aperture: input["angle"].as_f64().unwrap(),
        distance: input["distance"].as_f64().unwrap(),
        speed: input["speed"].as_f64().unwrap(),
        max_rise: 1.75,
        max_drop: 1.75,
        ground_range: 1.75,
    }
}

#[test]
fn charge_guard_enclosure_uses_capsules_and_excludes_its_owner_and_allies() {
    let (room, ids) = room(floor(25.0, false));
    let frame = &room.spatial().spatial_frame.as_ref().unwrap().1;
    let near = frame
        .hostile_sphere_candidates(ids[0], [0.0, 0.5, 0.0], 4.0)
        .unwrap();
    assert_eq!(near, vec![ids[1], ids[6]]);
    assert!(
        frame
            .hostile_sphere_candidates(ids[0], [0.0; 3], 1.0)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn travelling_wave_selects_grounded_opponents_at_the_authored_arrival_times() {
    let wave = wave();
    let expected = fixture()["expected"]["arrival_ms"]
        .as_array()
        .unwrap()
        .clone();
    for (ground, count) in [
        (floor(25.0, false), 3),
        (floor(7.0, false), 1),
        (floor(25.0, true), 1),
    ] {
        let (room, ids) = room(ground);
        let frame = &room.spatial().spatial_frame.as_ref().unwrap().1;
        for elapsed in [0, 99, 100, 299, 300, 499, 500, 900] {
            let n = expected
                .iter()
                .take(count)
                .filter(|t| t.as_u64().unwrap() <= elapsed)
                .count();
            assert_eq!(
                frame
                    .ground_wave_targets(ids[0], &wave, wave.reach(elapsed))
                    .unwrap(),
                ids[1..1 + n],
                "at {elapsed} ms"
            );
        }
    }
}

/// Exercise the stock ground probe, travelling wave, and both authored health placements.
/// The independent close-contact selection and presentation subgraphs are outside this probe.
#[test]
#[ignore = "tier:t3a-runtime: requires the prepared 104319 Practice Range StateScript pack"]
fn prepared_earthshatter_wave_settles_authored_damage_as_it_reaches_each_bot() {
    use crate::{
        game_combat::RoomScriptRequests,
        script_graph::GraphStore,
        script_init::{Component, MAX_INIT_WORK, Root, Site, World},
        script_wire::{Value, Variables},
    };
    use flate2::read::GzDecoder;
    use std::{fs::File, time::Duration};

    struct Host {
        frame: Arc<RoomSpatialFrame>,
        requests: RoomScriptRequests,
        scale: f64,
        ray_origin: [f64; 3],
    }
    impl World for Host {
        fn entity_variable(&mut self, _: u32, _: u32) -> Option<Value> {
            None
        }
        fn position(&mut self, entity: u32) -> Option<Vec3> {
            Some(self.frame.actor_pose(entity)?.0)
        }
        fn combat(&self) -> Option<&dyn WorldCombat> {
            Some(self)
        }
        fn combat_mut(&mut self) -> Option<&mut dyn WorldCombat> {
            Some(self)
        }
        fn movement(&self) -> Option<&dyn WorldMovement> {
            Some(self)
        }
        fn movement_mut(&mut self) -> Option<&mut dyn WorldMovement> {
            Some(self)
        }
        fn spatial(&self) -> Option<&dyn WorldSpatial> {
            Some(self)
        }
        fn spatial_mut(&mut self) -> Option<&mut dyn WorldSpatial> {
            Some(self)
        }
        fn entities(&self) -> Option<&dyn WorldEntities> {
            Some(self)
        }
        fn entities_mut(&mut self) -> Option<&mut dyn WorldEntities> {
            Some(self)
        }
    }
    impl WorldCombat for Host {
        fn ground_wave_targets(&self, site: Site, w: &GroundWave, reach: f64) -> Option<Vec<u32>> {
            assert_eq!(
                (w.speed, w.distance),
                (40.0 * self.scale, 20.0 * self.scale)
            );
            self.frame.ground_wave_targets(site.entity, w, reach)
        }
        fn queue_health_changes(&mut self, _: Site, changes: &[(u32, f64)]) -> bool {
            self.requests.queue_health_changes(&self.frame, changes)
        }
        fn set_combat_mod(&mut self, _site: Site, _entry: Option<CombatModEntry>) -> bool {
            false
        }
        fn set_deflect_state(&mut self, _site: Site, _state: Option<DeflectState>) -> bool {
            false
        }
        fn set_target_status(
            &mut self,
            _site: Site,
            _effect: u64,
            _targets: &[u32],
            _params: Variables,
        ) -> bool {
            false
        }
        fn set_target_aura(
            &mut self,
            _site: Site,
            _targets: &[u32],
            _effect: u64,
            _param: Option<f64>,
            _parameters: &Variables,
            _elapsed_ms: u64,
        ) -> bool {
            false
        }
        fn break_breakables_in_sphere(
            &mut self,
            _site: Site,
            _center: [f64; 3],
            _radius: f64,
        ) -> bool {
            false
        }
        fn queue_health_change(&mut self, _site: Site, _target: u32, _delta: f64) -> bool {
            false
        }
        fn queue_modify_health_with_instigator(
            &mut self,
            _site: Site,
            _instigator: Option<u32>,
            target: u32,
            delta: f64,
            _impulse: Option<[f64; 3]>,
            _loadout: Option<u64>,
            _tags: HitTags,
        ) -> bool {
            self.requests
                .queue_health_changes(&self.frame, &[(target, delta)])
        }
        fn cooldown_rate_modifier(&self, _site: Site) -> Option<f64> {
            None
        }

        fn can_break_breakables(&self, _site: Site) -> bool {
            false
        }
        fn emit_contact_effect(
            &mut self,
            _site: Site,
            _source: u32,
            _resource: u64,
            _targets: &[u32],
        ) -> bool {
            false
        }
        fn self_damage(&mut self, _site: Site, _amount: f64) -> bool {
            false
        }
        fn queue_contact_damage(
            &mut self,
            _site: Site,
            _source_frame: u32,
            _damage: f64,
            _changes: &[(u32, Option<[f64; 3]>)],
        ) -> bool {
            false
        }
        fn summoner_beam_damage(&mut self, _site: Site, _target: u32, _amount: f64) -> bool {
            false
        }
        fn recharge_shields(&mut self, _site: Site, _amount: f64) -> bool {
            false
        }
        fn explosion_damage(&mut self, _site: Site, _target: u32, _amount: f64) -> bool {
            false
        }
        fn set_same_team_contact_suppressed(&mut self, _site: Site, _suppressed: bool) -> bool {
            false
        }
        fn set_outgoing_damage_filter(&mut self, _site: Site, _adjustment: Option<f64>) -> bool {
            false
        }
        fn modify_health(&mut self, _site: Site, _elapsed_ms: u64) -> bool {
            false
        }
    }
    impl WorldMovement for Host {
        fn authored_position(&mut self, _: u32) -> Option<Vec3> {
            Some(self.ray_origin)
        }
        fn apply_velocity_ops(&mut self, _site: Site, _frame: u32, _ops: &[VelocityOp]) -> bool {
            false
        }
        fn queue_blink(&mut self, _site: Site, _frame: u32, _distance: f64, _dur: f64) -> bool {
            false
        }
        fn record_recall_sample(&mut self, _site: Site, _window_secs: f64) -> bool {
            false
        }
        fn execute_recall(
            &mut self,
            _site: Site,
            _frame: u32,
            _lookback: f64,
            _dur: f64,
        ) -> Option<[f64; 3]> {
            None
        }
        fn apply_rigid_teleport(&mut self, _site: Site, _relocation: Relocation) -> bool {
            false
        }
        fn apply_physics_explosion(&mut self, _site: Site, _request: PhysicsExplosion) -> bool {
            false
        }
        fn known_position(&self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn queue_scripted_motion(
            &mut self,
            _site: Site,
            _frame: u32,
            _motion: ScriptedMotion,
        ) -> Option<bool> {
            None
        }
        fn set_surface_target_mode(
            &mut self,
            _site: Site,
            _mode: Option<SurfaceTargetMode>,
        ) -> bool {
            false
        }
        fn creation_position(&mut self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn forward(&self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn authored_forward(&self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn set_wall_contact_state(
            &mut self,
            _site: Site,
            _contact: bool,
        ) -> Option<WallContactState> {
            None
        }
        fn reset_movement_state(&mut self, _site: Site, _frame: u32, _mode: u8) -> bool {
            false
        }
        fn set_rail_speed(&mut self, _site: Site, _now_ms: u64, _speed: Option<f64>) -> bool {
            false
        }
        fn edit_velocity(
            &mut self,
            _site: Site,
            _frame: u32,
            _value: orpheus_statescript::script_wire::Value,
            _cap: bool,
        ) -> bool {
            false
        }
        fn cap_horizontal_velocity(&mut self, _site: Site, _frame: u32, _cap: f64) -> bool {
            false
        }
        fn apply_velocity_impulse(
            &mut self,
            _site: Site,
            _frame: u32,
            _vertical: f64,
            _delta: [f64; 3],
        ) -> bool {
            false
        }
        fn set_cinematic_aim_lock(&mut self, _site: Site, _active: bool) -> bool {
            false
        }
        fn set_captured_aim_lock(&mut self, _site: Site, _degrees: Option<[f64; 2]>) -> bool {
            false
        }
        fn set_pitch_lock(&mut self, _site: Site, _degrees: Option<f64>) -> bool {
            false
        }
    }
    impl WorldSpatial for Host {
        fn ability_ground_ray(
            &self,
            site: Site,
            frame: u32,
            origin: Vec3,
            direction: Vec3,
            length: f64,
        ) -> Option<Option<crate::script_expr::SpatialRayHit>> {
            assert_eq!((direction, length), ([0.0, -1.0, 0.0], 1.5));
            self.frame
                .profile_ray_cast(site, frame, origin, direction, length, 0x1fdf)
        }
        fn body_eye_position(&self, _entity: u32) -> Option<[f64; 3]> {
            None
        }
        fn body_hardpoint_position(&self, _entity: u32, _hardpoint: u64) -> Option<[f64; 3]> {
            None
        }
        fn body_hardpoint_frame(&self, _entity: u32, _hardpoint: u64) -> Option<[f64; 16]> {
            None
        }
        fn body_hardpoint_fallback_position(
            &self,
            _entity: u32,
            _hardpoint: u64,
        ) -> Option<[f64; 3]> {
            None
        }
        fn placement_hardpoint_position(&self, _entity: u32, _hardpoint: u64) -> Option<[f64; 3]> {
            None
        }
        fn body_bone_point(
            &mut self,
            _entity: u32,
            _bone: u64,
            _local: [f64; 3],
        ) -> Option<[f64; 3]> {
            None
        }
        fn capsule_placement(
            &self,
            _site: Site,
            _request: CapsulePlacement,
        ) -> Option<Option<[f64; 3]>> {
            None
        }
    }
    impl WorldEntities for Host {
        fn body_scale(&mut self, _: Site, _: u32, _: &Value) -> Option<f64> {
            Some(self.scale)
        }
        fn assign_team(&mut self, _site: Site, _entity: u32, _team: i8) -> bool {
            false
        }
        fn write_foreign_entity_variable(
            &mut self,
            _site: Site,
            _target: u32,
            _variable: u32,
            _value: Value,
        ) -> bool {
            false
        }
    }
    let path = crate::test_support::runtime::shared_runtime_104319()
        .root_dir()
        .to_path_buf()
        .join("data/game_graphs_174.json.gz");
    let codecs =
        crate::script_codecs::CodecTable::load(path.with_file_name("statescript_codecs_174.json"))
            .unwrap();
    let stock: Json = serde_json::from_reader(GzDecoder::new(File::open(path).unwrap())).unwrap();
    let graph = stock["graphs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["index"] == 0xbe)
        .unwrap();
    let mut graph = graph.clone();
    let nodes = graph["nodes"].as_array_mut().unwrap();
    nodes.retain(|n| matches!(n["pos"].as_u64(), Some(1 | 3 | 105 | 117)));
    for n in nodes {
        for (key, value) in n["fields"].as_object_mut().unwrap().iter_mut() {
            if key == "m_0B1AA8CA" {
                *value = Json::Null;
            } else if value.get("links").is_some() {
                value["links"] = json!([]);
                if value.get("m_FF3DAF1E").is_some() {
                    value["m_FF3DAF1E"] = Json::Null;
                }
            }
        }
        if n["pos"] == 1 {
            n["fields"]["m_subgraphPlug"] =
                json!({"$":"STU_904BFCEC","m_FF3DAF1E":[1],"links":[[3,"m_beginPlug"]]});
        }
    }
    for pos in graph["states"].as_array_mut().unwrap() {
        if !matches!(pos.as_u64(), Some(1 | 3 | 105 | 117)) {
            *pos = Json::Null;
        }
    }
    graph["entries"] = json!([]);
    for pos in graph["remote"].as_array_mut().unwrap() {
        if !matches!(pos.as_u64(), Some(1 | 105)) {
            *pos = Json::Null;
        }
    }
    let bundle = json!({"version":1,"graphs":[graph],"bodies":{},"missing":[]});
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    let (mut room, ids) = room(floor(25.0, false));
    let mut root = Root::new(1, 0xbe);
    root.variables = Variables::from([
        (431, Value::Vector([0.0; 3])),
        (634, Value::Float(0.0)),
        (375, Value::Integer(0)),
        (468, Value::Array(vec![Value::Entity(ids[2])])),
    ]);
    let mut host = Host {
        frame: room.spatial().spatial_frame.as_ref().unwrap().1.clone(),
        requests: Default::default(),
        scale: 1.0,
        ray_origin: [0.0, 0.5, 1.0],
    };
    let mut component = Component::start(
        graphs.clone(),
        ids[0],
        Variables::new(),
        vec![root],
        0,
        &mut host,
        MAX_INIT_WORK,
    )
    .unwrap();
    // Verify the stock ray's bindings on a hit and on a subsequent miss above the same floor.
    component.begin_state(1, 37, &mut host).unwrap();
    component.run_now(&mut host).unwrap();
    let hit = &component.snapshot().unwrap().instances[&1].variables;
    assert_eq!(hit.get(&10360), Some(&Value::Bool(true)));
    assert_eq!(hit.get(&1724), Some(&Value::Vector([0.0, 0.0, 1.0])));
    host.ray_origin[1] = 3.0;
    component.advance_frame(1, &mut host).unwrap();
    assert_eq!(
        component.snapshot().unwrap().instances[&1]
            .variables
            .get(&10360),
        Some(&Value::Bool(false))
    );
    let direct_damage = fixture()["expected"]["direct_damage"].as_f64().unwrap();
    for cast in 0..2_u32 {
        let first = cast * 48 + 2;
        // The contact tracker supplies this list independently of the wave. Its geometry
        // is outside this test. Begin the stock 250-point discrete health state.
        component.begin_state(1, 41, &mut host).unwrap();
        component.run_now(&mut host).unwrap();
        // In the full graph action 00BE:2 clears this output before each impact.
        component
            .set_instance_variable(1, 375, Value::Array(Vec::new()), &mut host)
            .unwrap();
        component.begin_state(1, 0, &mut host).unwrap();
        component.run_now(&mut host).unwrap();
        let begin = component.snapshot().unwrap().instances[&1].states[&0].start_ms;
        let damage = fixture()["expected"]["base_damage"].as_f64().unwrap();
        for frame in first..first + 48 {
            component.advance_frame(frame, &mut host).unwrap();
            let snapshot = component.snapshot().unwrap();
            assert!(
                snapshot.diagnostics.is_empty(),
                "frame {frame}: {:?}",
                snapshot.diagnostics
            );
            if frame == first {
                use crate::script_snapshot_wire::{SnapshotEncoder, View};
                let encoder = SnapshotEncoder::new(&graphs, &codecs);
                for view in [View::Owner, View::Observer] {
                    let projected = encoder.project(snapshot, view).unwrap();
                    let state = &projected.instances[&1].states[&0];
                    assert!(state.active);
                    assert_eq!(state.payload.get("has_list"), Some(&Value::Bool(true)));
                    assert!(matches!(state.payload.get("f"), Some(Value::Float(_))));
                }
            }
            let source = room.sample_health_body(ids[0]).unwrap();
            for effect in host.requests.take() {
                room.settle_script_request(effect, source, frame, Duration::ZERO)
                    .unwrap();
            }
            let elapsed = snapshot.now_ms - begin;
            let hp = room.body_healths().unwrap();
            for (i, id) in ids.iter().enumerate() {
                let struck = (i == 1 && elapsed >= 100) || (i == 3 && elapsed >= 500);
                assert_eq!(
                    hp[id],
                    if i == 2 {
                        600.0 - direct_damage * f64::from(cast + 1)
                    } else if i == 1 || i == 3 {
                        200.0 - damage * (f64::from(cast) + f64::from(u8::from(struck)))
                    } else {
                        200.0
                    },
                    "bot {i}, elapsed {elapsed} ms"
                );
            }
            assert_eq!(snapshot.instances[&1].states[&0].active, elapsed < 500);
        }
    }
}

#[test]
fn shockwave_wire_projection_emits_traveled_distance_and_networked_action_effect() {
    use crate::{
        script_codecs::CodecTable,
        script_graph::GraphStore,
        script_init::{Component, MAX_INIT_WORK, Root, StateKind},
        script_snapshot_wire::{SnapshotEncoder, View},
        script_wire::{Value, Variables},
    };

    let bundle = json!({
        "version": 1,
        "missing": [],
        "bodies": {},
        "graphs": [{
            "index": 190,
            "header": {
                "m_nodesBitCount": 3,
                "m_statesBitCount": 1,
                "m_remoteSyncNodesBitCount": 2,
                "m_syncVarsBitCount": 1
            },
            "fields": {},
            "containers": {},
            "items": 3,
            "unknown_nodes": [],
            "states": [1],
            "entries": [0],
            "remote": [null, 1, 2],
            "sync_vars": [],
            "nodes": [
                {
                    "pos": 0, "uid": 0, "rid": 0, "remote": -1, "state": null,
                    "client_only": 0, "server_only": 0,
                    "class": "STUStatescriptEntry",
                    "fields": { "m_outPlug": { "$": "Plug", "links": [[2, "m_inPlug"]] } }
                },
                {
                    "pos": 1, "uid": 1, "rid": 1, "remote": 1, "state": 0,
                    "client_only": 0, "server_only": 0,
                    "class": "STUStatescriptStateShockwave",
                    "fields": {
                        "m_2BBEEAB8": true,
                        "m_3418CEA4": { "$": "STUConfigVarBool", "m_value": true },
                        "m_8A2905A0": { "$": "STUConfigVarDynamic", "m_identifier": 100 }
                    }
                },
                {
                    "pos": 2, "uid": 2, "rid": 2, "remote": 2, "state": null,
                    "client_only": 0, "server_only": 0,
                    "class": "STUStatescriptActionEffect",
                    "fields": {
                        "m_ADEB6E05": 1,
                        "m_37B02425": { "$": "STUConfigVarVec3", "m_value": { "x": 1.0, "y": 0.0, "z": 0.0 } }
                    }
                }
            ]
        }]
    });
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    let codecs = CodecTable::from_json(
        r#"{"classes":{
            "STUStatescriptStateShockwave":{
                "name":"STUStatescriptStateShockwave","codec":"shockwave","stec":false,"status":"VERIFIED",
                "layout":[
                    {"op":"bits","n":1,"f":"has_list"},
                    {"op":"if","c":"has_list","then":[
                        {"op":"w_u16","f":"n"},
                        {"op":"repeat","count":"n","f":"items","body":[
                            {"op":"w_u16","f":"a"},{"op":"bits","n":16,"f":"b"},{"op":"bits","n":32,"f":"c"}
                        ]},
                        {"op":"f32","f":"f"}
                    ],"else":[]}
                ]
            }
        }}"#,
    )
    .unwrap();
    struct GenericWorld;
    impl crate::script_init::World for GenericWorld {
        fn entity_variable(&mut self, _: u32, _: u32) -> Option<Value> {
            None
        }
        fn position(&mut self, _: u32) -> Option<Vec3> {
            None
        }
        fn combat(&self) -> Option<&dyn crate::script_init::WorldCombat> {
            Some(self)
        }
        fn combat_mut(&mut self) -> Option<&mut dyn crate::script_init::WorldCombat> {
            Some(self)
        }
    }
    impl crate::script_init::WorldCombat for GenericWorld {
        fn shockwave_targets(&mut self, _: crate::script_init::Site, _: f64) -> Option<Vec<u32>> {
            Some(Vec::new())
        }
        fn set_combat_mod(&mut self, _site: Site, _entry: Option<CombatModEntry>) -> bool {
            false
        }
        fn set_deflect_state(&mut self, _site: Site, _state: Option<DeflectState>) -> bool {
            false
        }
        fn set_target_status(
            &mut self,
            _site: Site,
            _effect: u64,
            _targets: &[u32],
            _params: Variables,
        ) -> bool {
            false
        }
        fn set_target_aura(
            &mut self,
            _site: Site,
            _targets: &[u32],
            _effect: u64,
            _param: Option<f64>,
            _parameters: &Variables,
            _elapsed_ms: u64,
        ) -> bool {
            false
        }
        fn break_breakables_in_sphere(
            &mut self,
            _site: Site,
            _center: [f64; 3],
            _radius: f64,
        ) -> bool {
            false
        }
        fn queue_health_change(&mut self, _site: Site, _target: u32, _delta: f64) -> bool {
            false
        }
        fn queue_modify_health_with_instigator(
            &mut self,
            _site: Site,
            _instigator: Option<u32>,
            _target: u32,
            _delta: f64,
            _impulse: Option<[f64; 3]>,
            _loadout: Option<u64>,
            _tags: HitTags,
        ) -> bool {
            false
        }
        fn cooldown_rate_modifier(&self, _site: Site) -> Option<f64> {
            None
        }

        fn can_break_breakables(&self, _site: Site) -> bool {
            false
        }
        fn emit_contact_effect(
            &mut self,
            _site: Site,
            _source: u32,
            _resource: u64,
            _targets: &[u32],
        ) -> bool {
            false
        }
        fn self_damage(&mut self, _site: Site, _amount: f64) -> bool {
            false
        }
        fn queue_health_changes(&mut self, _site: Site, _changes: &[(u32, f64)]) -> bool {
            false
        }
        fn queue_contact_damage(
            &mut self,
            _site: Site,
            _source_frame: u32,
            _damage: f64,
            _changes: &[(u32, Option<[f64; 3]>)],
        ) -> bool {
            false
        }
        fn summoner_beam_damage(&mut self, _site: Site, _target: u32, _amount: f64) -> bool {
            false
        }
        fn recharge_shields(&mut self, _site: Site, _amount: f64) -> bool {
            false
        }
        fn explosion_damage(&mut self, _site: Site, _target: u32, _amount: f64) -> bool {
            false
        }
        fn set_same_team_contact_suppressed(&mut self, _site: Site, _suppressed: bool) -> bool {
            false
        }
        fn set_outgoing_damage_filter(&mut self, _site: Site, _adjustment: Option<f64>) -> bool {
            false
        }
        fn modify_health(&mut self, _site: Site, _elapsed_ms: u64) -> bool {
            false
        }
    }
    let mut world = GenericWorld;
    let mut component = Component::start(
        Arc::clone(&graphs),
        0xa000_0001,
        Variables::new(),
        vec![Root::new(1, 190)],
        10,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    component.begin_state(1, 0, &mut world).unwrap();
    let mut snap = component.snapshot().unwrap().clone();
    assert_eq!(
        snap.frame_actions.len(),
        1,
        "networked STUStatescriptActionEffect with m_37B02425 must be captured"
    );
    let state = snap
        .instances
        .get_mut(&1)
        .unwrap()
        .states
        .get_mut(&0)
        .unwrap();
    state.active = true;
    state.kind = StateKind::Shockwave {
        managed: true,
        traveled: 12.5,
    };
    let encoder = SnapshotEncoder::new(&graphs, &codecs);
    let projected = encoder.project(&snap, View::Observer).unwrap();
    let payload = &projected.instances[&1].states[&0].payload;
    assert_eq!(payload.get("has_list"), Some(&Value::Bool(true)));
    assert_eq!(payload.get("f"), Some(&Value::Float(12.5)));
}

#[test]
fn ground_wave_shatters_breakable_railing_and_hits_enemy_behind_it() {
    use crate::collision_cache::{Placement, Shape};
    let map_guid = 0x03u64;
    let mut cache = CollisionCache {
        header: serde_json::from_value(json!({
            "meshes": [[4, 2]],
            "hulls": 0,
            "models": 1,
            "placements": 1,
            "identifiers": [],
            "breakable_model_shapes": { "0": [0] },
            "geometry": crate::collision_cache::RAY_GEOMETRY,
            "category_mask": 0xffff,
            "prop_scope": crate::collision_cache::RAY_PROP_SCOPE,
            "map": format!("0x{map_guid:016X}"),
            "chunk": format!("0x{:016X}", crate::collision_cache::chunk_guid(map_guid)),
            "ckey": "synthetic"
        }))
        .unwrap(),
        meshes: vec![Mesh {
            vertices: vec![
                [-30.0, 0.0, -5.0],
                [-30.0, 0.0, 25.0],
                [30.0, 0.0, 25.0],
                [30.0, 0.0, -5.0],
            ],
            triangles: vec![
                Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: 0x18 | SIGHT_CATEGORY,
                    surface: 0,
                },
                Triangle {
                    corners: [0, 2, 3],
                    wings: [-1; 3],
                    mask: 0x18 | SIGHT_CATEGORY,
                    surface: 0,
                },
            ],
        }],
        hulls: vec![],
        models: vec![vec![Shape::Mesh {
            mesh: Mesh {
                vertices: vec![
                    [-30.0, 0.0, 0.0],
                    [-30.0, 2.0, 0.0],
                    [30.0, 2.0, 0.0],
                    [30.0, 0.0, 0.0],
                ],
                triangles: vec![
                    Triangle {
                        corners: [0, 1, 2],
                        wings: [-1; 3],
                        mask: 0x18 | SIGHT_CATEGORY,
                        surface: 0,
                    },
                    Triangle {
                        corners: [0, 2, 3],
                        wings: [-1; 3],
                        mask: 0x18 | SIGHT_CATEGORY,
                        surface: 0,
                    },
                ],
            },
            mask: 0x18 | SIGHT_CATEGORY,
        }]],
        placements: vec![Placement {
            model: 0,
            group: 0,
            translation: [0.0, 0.0, 3.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
        }],
    };
    cache.header.breakable_model_shapes.insert(0, vec![0]);
    let identity = crate::collision_cache::RayCacheIdentity {
        map_guid: 0x03,
        collision_ckey: "synthetic",
        placement_ckey: None,
        prop_records_sha256: None,
    };
    let scene = CollisionScene::expanded_rays(&cache, &Default::default(), identity).unwrap();
    let breakables = Arc::new(crate::collision_scene::BreakableState::new());
    let (mut sim, ids) = room(scene);
    sim.set_breakables(Arc::clone(&breakables));
    let frame = sim.capture_spatial_frame(2).unwrap().unwrap();
    let w = wave();
    // Before wave: railing is intact and blocks sight across z=3.
    assert!(!breakables.is_broken(0));
    let hits = frame.ground_wave_targets(ids[0], &w, w.distance).unwrap();
    assert!(
        breakables.is_broken(0),
        "ground_wave_targets must mark breakable railing inside cone as broken"
    );
    assert!(
        !hits.is_empty(),
        "enemy behind shattered breakable railing must be hit on the same tick"
    );
    // Reset restores intact state.
    sim.reset_breakables();
    assert!(sim.broken_breakable_placements().is_empty());
}
