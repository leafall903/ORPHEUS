//! StateScript VM integration tests that exercise root server, vitals, and combat modules.

use crate::script_init::*;
use std::sync::Arc;

use orpheus_wire::commands::Command;
use serde_json::{Value as Json, json};

use crate::{
    pve_encounter::messages::DefenderMessage,
    pve_encounter::voice::{IntroCue, intro_cue, victory_cue},
    script_expr::{self, EvalError, Scope},
    script_graph::GraphStore,
    script_init::{
        ABORT_PLUG, Component, HUD_MAX_HEALTH, MAX_INIT_WORK, OWNER_HEALTH, Root, Site, Snapshot,
        StateKind, World, player_entity_variables, player_roots,
    },
    script_wire::{Value, Variables},
    vitals::{Death, PoolKind, Vitals},
    world::GAME_MODE_ENTITY,
};

fn node(position: u16, class: &str, state: Option<u16>, mut fields: Json) -> Json {
    fields["m_2BBEEAB8"] = json!(state.is_some());
    fields["m_ADEB6E05"] = json!(
        class.contains("Action")
            || matches!(
                class,
                "STU_12F5D52D" | "STU_22926252" | "STU_DA54F8F7" | "STU_4C3509FB" | "STU_CBE8BDAA"
            )
    );
    json!({
        "pos":position, "class":class, "uid":position, "rid":position, "remote":-1,
        "state":state, "client_only":false, "server_only":false, "fields":fields,
    })
}

fn graph(index: u32, nodes: Vec<Json>, states: Json, entries: Json) -> Json {
    json!({
        "index":index, "items":nodes.len(), "nodes":nodes, "states":states,
        "entries":entries, "remote":[], "sync_vars":[], "containers":{},
        "unknown_nodes":[], "fields":{},
        "header":{
            "m_nodesBitCount":4, "m_statesBitCount":4, "m_remoteSyncNodesBitCount":4,
            "m_syncVarsBitCount":4
        }
    })
}

fn store(graphs: Vec<Json>) -> GraphStore {
    GraphStore::from_json(
        &serde_json::to_vec(&json!({
            "version":1, "graphs":graphs, "bodies":{}, "missing":[]
        }))
        .unwrap(),
    )
    .unwrap()
}

fn plug(links: &[(u16, &str)], states: &[u16]) -> Json {
    json!({"$":"Plug","links":links,"m_FF3DAF1E":states})
}

fn var(id: u32, entity: bool) -> Json {
    json!({"$":"STUConfigVarDynamic","m_identifier":id,"m_60DB8F99":entity})
}

fn active(snapshot: &Snapshot, id: u16) -> Vec<u16> {
    snapshot.instances[&id]
        .states
        .iter()
        .filter_map(|(&raw, state)| state.active.then_some(raw))
        .collect()
}

struct RifleWorld(Arc<GraphStore>);

impl World for RifleWorld {
    fn entity_variable(&mut self, entity: u32, id: u32) -> Option<Value> {
        if entity != GAME_MODE_ENTITY {
            return None;
        }
        self.0
            .mode_variables(0x0230_0000_0000_0018)
            .map(|values| values.get(&id).copied().map_or(Value::Null, Value::from))
    }
    fn position(&mut self, _entity: u32) -> Option<[f64; 3]> {
        None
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
impl WorldCombat for RifleWorld {
    fn body_health(
        &self,
        _site: Site,
        _kind: Option<crate::script_runtime::PoolKind>,
        _maximum: bool,
    ) -> Option<f64> {
        Some(200.0)
    }
    fn temporary_shield_current(&self, _site: Site, _identifier: u64) -> Option<f64> {
        Some(0.0)
    }
    fn local_combat_context_available(&self, _site: Site) -> Option<bool> {
        Some(false)
    }
    fn add_health_pool(
        &mut self,
        _site: Site,
        _kind: crate::script_runtime::PoolKind,
        _maximum: f64,
        _current: f64,
    ) -> Option<u32> {
        Some(1)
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
impl WorldMovement for RifleWorld {
    fn movement_sample(&self, _site: Site) -> Option<crate::script_init::MovementSample> {
        Some(crate::script_init::MovementSample {
            flags: 0,
            air_ticks: 0,
            pose_frame: None,
        })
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
impl WorldSpatial for RifleWorld {
    fn has_dynamic_map_rigid_bodies(&self, _site: Site) -> Option<bool> {
        Some(false)
    }
    fn spatial_binding_owner_available(&self, _site: Site) -> Option<bool> {
        Some(false)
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
    fn body_hardpoint_fallback_position(&self, _entity: u32, _hardpoint: u64) -> Option<[f64; 3]> {
        None
    }
    fn placement_hardpoint_position(&self, _entity: u32, _hardpoint: u64) -> Option<[f64; 3]> {
        None
    }
    fn body_bone_point(&mut self, _entity: u32, _bone: u64, _local: [f64; 3]) -> Option<[f64; 3]> {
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
impl WorldMessaging for RifleWorld {
    fn for_code_transport(&self, _site: Site) -> Option<bool> {
        Some(false)
    }
    fn accepts_client_self_message(&self, _site: Site, topic: u64) -> bool {
        !self.0.has_server_message_receiver(topic)
    }
    fn observe_local_game_message(&mut self, _site: Site, _message: u64) -> bool {
        false
    }
    fn route_game_message(&mut self, _site: Site, _message: u64, _parameters: &Variables) -> bool {
        false
    }
    fn play_script(&mut self, _site: Site, _target: u32, _request: PlayScript) -> bool {
        false
    }
}
impl WorldEntities for RifleWorld {
    fn ruleset(&mut self, id: u32) -> Option<Value> {
        crate::body_ruleset::get(
            &self.0,
            0x0230_0000_0000_0018,
            crate::game_heroes::SOLDIER,
            crate::body_ruleset::ActorKind::Player,
            id,
        )
        .or(match id {
            0x2538 | 0x2819 | 0x32e8 => Some(Value::Float(1.0)),
            0x260f => Some(Value::Bool(true)),
            0x281a | 0x32e0 | 0x32e9 => Some(Value::Bool(false)),
            _ => None,
        })
    }
    fn engine_setting(&self, _site: Site, key: u32) -> crate::script_expr::EngineSetting {
        crate::body_ruleset::engine_setting(&self.0, 0x0230_0000_0000_0018, key)
    }
    fn native(&mut self, site: Site, config: &Json) -> Option<Value> {
        match config.get("$")?.as_str()? {
            "STU_1FF67CA6" => Some(Value::Entity(site.entity)),
            "STU_310D6529" => Some(Value::Vector([0.0; 3])),
            "STU_37F20D24" => Some(Value::Asset(0x0230_0000_0000_0018)),
            "STU_A3DEF368" if self.0.mode_variables(0x0230_0000_0000_0018).is_some() => {
                Some(Value::Entity(GAME_MODE_ENTITY))
            }
            "STU_D3EB8D87" | "STU_A77AC2AC" => Some(Value::Null),
            "STU_4A101787" | "STU_F76C486C" | "STU_783B4CF0" | "STU_32E6E4D8" | "STU_AC829876"
            | "STU_25ECB55F" | "STU_1ED4F039" | "STU_F7262B36" | "STU_E18C7DE7" => {
                Some(Value::Bool(false))
            }
            "STU_FDBB0B67" => Some(Value::Float(1.0)),
            _ => None,
        }
    }
    fn body_scale(&mut self, _site: Site, _target: u32, _override_value: &Value) -> Option<f64> {
        Some(1.0)
    }
    fn has_target_tag(&self, _site: Site, _entity: u32, _tag: u64) -> Option<bool> {
        Some(false)
    }
    fn body_on_fire(&mut self, _site: Site, _entity: u32) -> Option<crate::script_expr::OnFire> {
        Some(crate::script_expr::OnFire::NoStats)
    }
    fn related_entity(
        &mut self,
        _site: Site,
        _relation: crate::script_expr::EntityRelation,
        _entity: u32,
    ) -> Option<u32> {
        Some(0)
    }
    fn local_command_present(&self, _site: Site) -> Option<bool> {
        Some(false)
    }
    fn set_target_tag_effect(
        &mut self,
        _site: Site,
        _effect: crate::script_init::TargetTagEffect,
        _active: bool,
    ) -> bool {
        true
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
impl WorldPresentation for RifleWorld {
    fn voice_category_service_available(&self, _site: Site) -> Option<bool> {
        Some(false)
    }
    fn player_stats_service_available(&self, _site: Site) -> Option<bool> {
        Some(false)
    }
    fn outline_context_available(&self, _site: Site) -> Option<bool> {
        Some(false)
    }
    fn player_stats_available(&self, _site: Site) -> Option<bool> {
        Some(false)
    }
    fn record_player_stat(&mut self, _site: Site, _target: u32, _stat: u64, _amount: f64) -> bool {
        false
    }
}

mod shields_and_pools;
mod soldier_and_boss;
