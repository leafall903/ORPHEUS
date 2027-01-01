use crate::script_init::*;
const WRECKING_BALL_MINE_DEF: u64 = 0x0400_0000_0000_2578;
const MINE_ARM_TICKS: u32 = 94;
use super::*;
use crate::{
    mover::VelocityChange,
    script_init::{PetSpawn, VelocityOp},
};
use serde_json::json;

#[derive(Default)]
struct StubWorld {
    owner: u32,
    spawned: Vec<(u32, PetSpawn)>,
    despawned: Vec<u32>,
    velocity_ops: Vec<(u32, Vec<VelocityOp>)>,
}

impl crate::script_init::World for StubWorld {
    fn entity_variable(&mut self, _entity: u32, _id: u32) -> Option<Value> {
        None
    }
    fn position(&mut self, entity: u32) -> Option<[f64; 3]> {
        (entity == self.owner).then_some([1.0, 2.0, 3.0])
    }
    fn movement(&self) -> Option<&dyn crate::script_init::WorldMovement> {
        Some(self)
    }
    fn movement_mut(&mut self) -> Option<&mut dyn crate::script_init::WorldMovement> {
        Some(self)
    }
    fn spawns_ai(&self) -> Option<&dyn crate::script_init::WorldSpawnsAi> {
        Some(self)
    }
    fn spawns_ai_mut(&mut self) -> Option<&mut dyn crate::script_init::WorldSpawnsAi> {
        Some(self)
    }
}
impl crate::script_init::WorldMovement for StubWorld {
    fn apply_velocity_ops(&mut self, site: Site, frame: u32, ops: &[VelocityOp]) -> bool {
        if site.entity != self.owner {
            return false;
        }
        self.velocity_ops.push((frame, ops.to_vec()));
        true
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
    fn set_surface_target_mode(&mut self, _site: Site, _mode: Option<SurfaceTargetMode>) -> bool {
        false
    }
    fn creation_position(&mut self, _entity: u32) -> Option<[f64; 3]> {
        None
    }
    fn forward(&self, _entity: u32) -> Option<[f64; 3]> {
        None
    }
    fn authored_position(&mut self, _entity: u32) -> Option<[f64; 3]> {
        None
    }
    fn authored_forward(&self, _entity: u32) -> Option<[f64; 3]> {
        None
    }
    fn set_wall_contact_state(&mut self, _site: Site, _contact: bool) -> Option<WallContactState> {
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
impl crate::script_init::WorldSpawnsAi for StubWorld {
    fn spawn_pet(&mut self, site: Site, spawn: PetSpawn) -> Option<u32> {
        if site.entity != self.owner {
            return None;
        }
        let id = 0xc008_0042;
        self.spawned.push((id, spawn));
        Some(id)
    }
    fn despawn_pet(&mut self, site: Site, entity: u32) -> bool {
        if site.entity != self.owner {
            return false;
        }
        self.despawned.push(entity);
        true
    }
    fn request_possess_entity(&mut self, _site: Site, _target: u32) -> bool {
        false
    }
    fn duplicate_target_entity(&mut self, _site: Site, _target: u32) -> bool {
        false
    }
    fn create_entity(
        &mut self,
        _site: Site,
        _request: &EntityCreation,
    ) -> Result<Option<u32>, String> {
        Err("unsupported".into())
    }
    fn spawn_placement_probe(
        &mut self,
        _site: Site,
        _point: [f64; 3],
        _facing: [f64; 3],
    ) -> Option<PlacementProbeSpawn> {
        None
    }
}

fn single_state_store(state_node: Json) -> Arc<GraphStore> {
    let bundle = json!({
        "version": 1,
        "bodies": {},
        "missing": [],
        "graphs": [{
            "index": 1,
            "items": 2,
            "states": [1],
            "entries": [0],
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
            },
            "nodes": [
                {
                    "pos": 0, "uid": 0, "rid": 0, "remote": -1,
                    "class": "STUStatescriptEntry",
                    "state": null, "server_only": false, "client_only": false,
                    "fields": {
                        "m_outPlug": {
                            "$": "STUStatescriptOutputPlug",
                            "links": [[1, "m_beginPlug"]]
                        }
                    }
                },
                state_node
            ]
        }]
    });
    Arc::new(GraphStore::from_json(bundle.to_string().as_bytes()).unwrap())
}

fn fixture_duplicate_graphs(
    orig_body: u64,
    duration_secs: f64,
    invuln_secs: f64,
) -> Arc<GraphStore> {
    let body_key = format!("0x{orig_body:016X}");
    let bundle = serde_json::json!({
        "version": 1,
        "missing": [],
        "entities": {},
        "bodies": {
            body_key: {
                "name": "Fixture Transform Body",
                "weapons": [],
                "components": [],
                "graphs": [{ "graph": 700, "m_75408640": 0 }]
            }
        },
        "graphs": [{
            "index": 700,
            "items": 3,
            "states": [0, 1, 2],
            "entries": [],
            "remote": [],
            "sync_vars": [],
            "containers": {},
            "unknown_nodes": [],
            "fields": {},
            "header": {
                "m_nodesBitCount": 2,
                "m_statesBitCount": 2,
                "m_remoteSyncNodesBitCount": 0,
                "m_syncVarsBitCount": 0
            },
            "nodes": [
                {
                    "pos": 0, "uid": 1, "rid": 1, "remote": -1,
                    "class": "STUStatescriptStateCreateEntity", "state": 0,
                    "server_only": false, "client_only": false,
                    "fields": {}
                },
                {
                    "pos": 1, "uid": 2, "rid": 2, "remote": -1,
                    "class": "STUStatescriptStateWait", "state": 1,
                    "server_only": false, "client_only": false,
                    "fields": { "m_timeout": { "$": "STUConfigVarFloat", "m_value": duration_secs } }
                },
                {
                    "pos": 2, "uid": 3, "rid": 3, "remote": -1,
                    "class": "STUStatescriptStateWait", "state": 2,
                    "server_only": false, "client_only": false,
                    "fields": { "m_timeout": { "$": "STUConfigVarFloat", "m_value": invuln_secs } }
                }
            ]
        }]
    });
    Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap())
}

fn spawn_fixture_player_with_hp(
    sim: &mut RoomSimulation,
    owner: u32,
    hp: f64,
) -> crate::game_combat::PlayerBodyHandle {
    let mover = crate::mover::Mover::new(
        crate::mover_settings::MoverSettings::default(),
        Arc::new(crate::contact_world::ContactWorld::new(Vec::new()).unwrap()),
        [0.0; 3],
        0,
        0x08,
    )
    .unwrap();
    let handle = sim
        .spawn_player_body(crate::game_combat::PlayerBodyState::new(
            crate::game_replication::BodyId {
                entity: owner,
                generation: 1,
            },
            owner,
            0,
            0,
            1,
            mover,
            None,
            100,
            None,
        ))
        .unwrap();
    if let Some(state) = sim.player_body_mut(handle.id) {
        state.set_fixture_vitals(crate::vitals::Vitals::new(hp, 0.0, 0.0));
    }
    handle
}

fn synthetic_barrier_receiver() -> Arc<receivers::ReceiverShape> {
    let policy = serde_json::from_value(serde_json::json!({
        "model": "000000007101.00C",
        "resource": "000000007102.098",
        "triangles": [
            [[-4.0, -4.0, 2.0], [4.0, -4.0, 2.0], [4.0, 4.0, 2.0]],
            [[-4.0, -4.0, 2.0], [4.0, 4.0, 2.0], [-4.0, 4.0, 2.0]]
        ],
        "default_flags": 1,
        "overrides": []
    }))
    .unwrap();
    Arc::new(receivers::ReceiverShape::new(policy).unwrap())
}

mod barriers_and_walls;
mod lamps_and_amps;
mod mines_and_traps;
mod symmetra;
mod turrets_and_bob;
