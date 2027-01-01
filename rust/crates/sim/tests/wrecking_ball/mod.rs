mod piledriver_and_shield;
mod real_pack;
mod roll_and_grapple;

use orpheus_statescript::script_init::*;
use std::{path::PathBuf, sync::Arc};

use orpheus_sim::{
    contact_world::ContactWorld,
    mover::Mover,
    mover_settings::MoverSettings,
    script_codecs::CodecTable,
    script_expr::{SpatialRayHit, VelocityQuery},
    script_graph::GraphStore,
    script_init::{Component, MAX_INIT_WORK, MovementSample, Root, Site, VelocityOp, World},
    script_modifiers::MoverProfile,
    script_snapshot_wire::SnapshotEncoder,
    script_wire::{Value, Variables},
};
use serde_json::{Value as Json, json};

fn prepared_runtime_root() -> PathBuf {
    PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").expect("ORPHEUS_RUNTIME_DIR"))
}

fn dyn_var(identifier: u32, scope: u8) -> Json {
    json!({
        "$": "STUConfigVarDynamic",
        "m_identifier": identifier,
        "m_60DB8F99": scope
    })
}

fn plug_link(pos: u16, plug: &str) -> Json {
    json!({ "$": "STUStatescriptBasePlug", "links": [[pos, plug]] })
}

fn node_json(pos: u16, class: &str, state: Option<u16>, rid: u16, mut fields: Json) -> Json {
    if state.is_some() {
        if let Some(map) = fields.as_object_mut() {
            map.entry("m_2BBEEAB8").or_insert_with(|| json!(1));
        }
    }
    json!({
        "pos": pos,
        "class": class,
        "uid": 0,
        "rid": rid,
        "remote": -1,
        "state": state,
        "client_only": 0,
        "server_only": 0,
        "fields": fields
    })
}

fn graph_store(
    index: u64,
    nodes: Vec<Json>,
    states: Vec<u16>,
    entries: Vec<u16>,
) -> Arc<GraphStore> {
    let items = nodes.len();
    let bundle = json!({
        "version": 1,
        "bodies": {},
        "missing": [],
        "graphs": [{
            "index": index,
            "items": items,
            "states": states,
            "entries": entries,
            "remote": [],
            "sync_vars": [],
            "containers": {},
            "unknown_nodes": [],
            "fields": {},
            "header": {
                "m_nodesBitCount": 8,
                "m_statesBitCount": 8,
                "m_remoteSyncNodesBitCount": 4,
                "m_syncVarsBitCount": 8
            },
            "nodes": nodes
        }]
    });
    Arc::new(GraphStore::from_json(bundle.to_string().as_bytes()).unwrap())
}

type TargetImpulse = (u32, Option<[f64; 3]>);

#[derive(Default)]
struct WbTestWorld {
    owner: u32,
    dead: bool,
    positions: Vec<(u32, [f64; 3])>,
    forward: [f64; 3],
    velocity: [f64; 3],
    velocity_unavailable: bool,
    grounded: bool,
    ray_hit: Option<SpatialRayHit>,
    attachment: Option<(u64, [f64; 3])>,
    bone: Option<(u64, [f64; 3])>,
    cone_targets: Vec<u32>,
    surface_distances: Vec<(u32, f64)>,
    last_swept_visible: Option<bool>,
    contact_hits: Vec<(f64, Vec<TargetImpulse>)>,
    velocity_ops: Vec<Vec<VelocityOp>>,
}

impl WbTestWorld {
    fn tracked_samples(&self) -> Vec<orpheus_sim::script_init::TrackedTarget> {
        self.cone_targets
            .iter()
            .map(|&entity| orpheus_sim::script_init::TrackedTarget {
                entity,
                surface_distance: self
                    .surface_distances
                    .iter()
                    .find(|r| r.0 == entity)
                    .map(|r| r.1),
            })
            .collect()
    }
}

impl World for WbTestWorld {
    fn entity_variable(&mut self, _entity: u32, _id: u32) -> Option<Value> {
        None
    }
    fn position(&mut self, entity: u32) -> Option<[f64; 3]> {
        self.known_position(entity)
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
    fn messaging(&self) -> Option<&dyn WorldMessaging> {
        Some(self)
    }
    fn messaging_mut(&mut self) -> Option<&mut dyn WorldMessaging> {
        Some(self)
    }
    fn entities(&self) -> Option<&dyn WorldEntities> {
        Some(self)
    }
    fn entities_mut(&mut self) -> Option<&mut dyn WorldEntities> {
        Some(self)
    }
    fn presentation(&self) -> Option<&dyn WorldPresentation> {
        Some(self)
    }
    fn presentation_mut(&mut self) -> Option<&mut dyn WorldPresentation> {
        Some(self)
    }
}
impl WorldCombat for WbTestWorld {
    fn queue_modify_health_with_meta(
        &mut self,
        _site: Site,
        target: u32,
        delta: f64,
        impulse: Option<[f64; 3]>,
        _loadout: Option<u64>,
        _tags: orpheus_sim::script_init::HitTags,
    ) -> bool {
        self.contact_hits.push((-delta, vec![(target, impulse)]));
        true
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
    fn break_breakables_in_sphere(&mut self, _site: Site, _center: [f64; 3], _radius: f64) -> bool {
        false
    }
    fn queue_health_change(&mut self, _site: Site, _target: u32, _delta: f64) -> bool {
        false
    }
    fn queue_modify_health_with_instigator(
        &mut self,
        site: Site,
        _instigator: Option<u32>,
        target: u32,
        delta: f64,
        impulse: Option<[f64; 3]>,
        loadout: Option<u64>,
        tags: HitTags,
    ) -> bool {
        self.queue_modify_health_with_meta(site, target, delta, impulse, loadout, tags)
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
impl WorldMovement for WbTestWorld {
    fn known_position(&self, entity: u32) -> Option<[f64; 3]> {
        self.positions
            .iter()
            .find(|(e, _)| *e == entity)
            .map(|(_, p)| *p)
    }
    fn forward(&self, entity: u32) -> Option<[f64; 3]> {
        (entity == self.owner).then_some(self.forward)
    }
    fn entity_velocity(&self, entity: u32) -> VelocityQuery {
        if entity == self.owner && !self.velocity_unavailable {
            VelocityQuery::Present(self.velocity)
        } else {
            VelocityQuery::Unavailable
        }
    }
    fn movement_sample(&self, site: Site) -> Option<MovementSample> {
        (site.entity == self.owner).then_some(MovementSample {
            flags: if self.grounded { 1 } else { 0 },
            air_ticks: if self.grounded { 0 } else { 10 },
            pose_frame: Some(1),
        })
    }
    fn owner_collision_category(&self, site: Site) -> Option<u16> {
        (site.entity == self.owner).then_some(0x08)
    }
    fn apply_velocity_ops(&mut self, _site: Site, _frame: u32, ops: &[VelocityOp]) -> bool {
        self.velocity_ops.push(ops.to_vec());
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
    fn authored_position(&mut self, _entity: u32) -> Option<[f64; 3]> {
        None
    }
    fn authored_forward(&self, entity: u32) -> Option<[f64; 3]> {
        self.forward(entity)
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
    fn edit_velocity(&mut self, _site: Site, _frame: u32, _value: Value, _cap: bool) -> bool {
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
impl WorldSpatial for WbTestWorld {
    fn body_eye_position(&self, entity: u32) -> Option<[f64; 3]> {
        if entity == self.owner && self.dead {
            return None;
        }
        let p = self.known_position(entity)?;
        Some([p[0], p[1] + 1.4, p[2]])
    }
    fn body_hardpoint_position(&self, entity: u32, id: u64) -> Option<[f64; 3]> {
        self.attachment
            .filter(|(key, _)| entity == self.owner && *key == id)
            .map(|(_, point)| point)
    }
    fn body_bone_point(&mut self, entity: u32, id: u64, local: [f64; 3]) -> Option<[f64; 3]> {
        let (bone, origin) = self.bone?;
        (entity == self.owner && bone == id).then(|| std::array::from_fn(|i| origin[i] + local[i]))
    }
    fn profiled_static_ray(
        &self,
        site: Site,
        origin: [f64; 3],
        direction: [f64; 3],
        max_distance: f64,
        category: u16,
    ) -> Option<Option<SpatialRayHit>> {
        assert_eq!(Some(category), self.owner_collision_category(site));
        self.spatial_ray_cast(site, 0, origin, direction, max_distance)
    }
    fn spatial_ray_cast(
        &self,
        _site: Site,
        _vm_frame: u32,
        _origin: [f64; 3],
        _direction: [f64; 3],
        _max_distance: f64,
    ) -> Option<Option<SpatialRayHit>> {
        Some(self.ray_hit)
    }
    fn cone_targets_directed(
        &self,
        _site: Site,
        _origin: u32,
        _offset: [f64; 3],
        _radius: f64,
        _angle: f64,
        _cylinder_radius: f64,
        _yaw_offset_deg: Option<f64>,
        _pitch_offset_deg: Option<f64>,
        _visible: bool,
        _filter: &Json,
    ) -> Option<Vec<orpheus_sim::script_init::TrackedTarget>> {
        Some(self.tracked_samples())
    }
    fn swept_tracked_targets(
        &mut self,
        _site: Site,
        _origin: u32,
        _start_offset: [f64; 3],
        _end_offset: Option<[f64; 3]>,
        _local_space: bool,
        _radius: f64,
        _sight_origin: Option<[f64; 3]>,
        visible: bool,
        _filter: &Json,
    ) -> Option<Vec<orpheus_sim::script_init::TrackedTarget>> {
        self.last_swept_visible = Some(visible);
        Some(self.tracked_samples())
    }
    fn body_hardpoint_frame(&self, _entity: u32, _hardpoint: u64) -> Option<[f64; 16]> {
        None
    }
    fn body_hardpoint_fallback_position(&self, _entity: u32, _hardpoint: u64) -> Option<[f64; 3]> {
        None
    }
    fn placement_hardpoint_position(&self, _entity: u32, _hardpoint: u64) -> Option<[f64; 3]> {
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
impl WorldMessaging for WbTestWorld {
    fn play_script(
        &mut self,
        _site: Site,
        _target: u32,
        _request: orpheus_sim::script_init::PlayScript,
    ) -> bool {
        true
    }
    fn observe_local_game_message(&mut self, _site: Site, _message: u64) -> bool {
        false
    }
    fn route_game_message(&mut self, _site: Site, _message: u64, _parameters: &Variables) -> bool {
        false
    }
}
impl WorldEntities for WbTestWorld {
    fn body_scale(&mut self, _site: Site, _entity: u32, _override_value: &Value) -> Option<f64> {
        Some(1.0)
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
impl WorldPresentation for WbTestWorld {
    fn player_stats_available(&self, _site: Site) -> Option<bool> {
        Some(false)
    }
    fn voice_context(&mut self, _site: Site) -> Option<bool> {
        Some(false)
    }
    fn record_player_stat(&mut self, _site: Site, _target: u32, _stat: u64, _amount: f64) -> bool {
        false
    }
}

