//! Spatial placement cast states (`STU_6C7C71D8` wall wing-span, `STU_41484EE1`
//! vertical clearance, and point placement casts `STU_43DB06B1` / `STU_C3CA88AA`).

use super::*;
use crate::script_init::RoomMessage;

impl Vm<'_, '_, '_> {
    pub(super) fn run_placement_probe(
        &mut self,
        key: StateKey,
        node: &Node,
        site: Site,
    ) -> Result<(), InitFault> {
        let Some(Value::Vector(point)) = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::EFFECT_FIELD_30710B76,
        ))
        .ok()
        .flatten()
        .map(|target| self.machine.value(source_key(key.instance, target), None)) else {
            return Ok(());
        };
        let origin = self.world.position(site.entity).unwrap_or(point);
        let (dx, dz) = (point[0] - origin[0], point[2] - origin[2]);
        let length = dx.hypot(dz);
        let facing = if length > 1e-6 {
            [dx / length, 0.0, dz / length]
        } else {
            self.world
                .movement()
                .and_then(|movement| movement.forward(site.entity))
                .map(|f| {
                    let l = f[0].hypot(f[2]);
                    if l > 1e-6 {
                        [f[0] / l, 0.0, f[2] / l]
                    } else {
                        [0.0, 0.0, 1.0]
                    }
                })
                .unwrap_or([0.0, 0.0, 1.0])
        };
        let Some(probe_spawn) = self
            .world
            .spawns_ai_mut()
            .and_then(|spawns| spawns.spawn_placement_probe(site, point, facing))
        else {
            return Ok(());
        };
        struct ProbeWorld<'a> {
            parent: &'a mut dyn crate::script_init::world::World,
            creator: u32,
            point: [f64; 3],
            facing: [f64; 3],
            messages: Vec<RoomMessage>,
        }
        impl crate::script_init::world::World for ProbeWorld<'_> {
            fn entity_variable(&mut self, entity: u32, id: u32) -> Option<Value> {
                self.parent.entity_variable(entity, id)
            }
            fn position(&mut self, entity: u32) -> Option<[f64; 3]> {
                if entity == self.creator {
                    Some(self.point)
                } else {
                    self.parent.position(entity)
                }
            }
            fn movement(&self) -> Option<&dyn crate::script_init::world::WorldMovement> {
                Some(self)
            }
            fn entities(&self) -> Option<&dyn crate::script_init::world::WorldEntities> {
                Some(self)
            }
            fn spatial(&self) -> Option<&dyn crate::script_init::world::WorldSpatial> {
                self.parent.spatial()
            }
            fn spatial_mut(&mut self) -> Option<&mut dyn crate::script_init::world::WorldSpatial> {
                self.parent.spatial_mut()
            }
            fn combat(&self) -> Option<&dyn crate::script_init::world::WorldCombat> {
                self.parent.combat()
            }
            fn combat_mut(&mut self) -> Option<&mut dyn crate::script_init::world::WorldCombat> {
                self.parent.combat_mut()
            }
            fn spawns_ai(&self) -> Option<&dyn crate::script_init::world::WorldSpawnsAi> {
                self.parent.spawns_ai()
            }
            fn presentation(&self) -> Option<&dyn crate::script_init::world::WorldPresentation> {
                self.parent.presentation()
            }
            fn messaging_mut(
                &mut self,
            ) -> Option<&mut dyn crate::script_init::world::WorldMessaging> {
                Some(self)
            }
        }
        impl crate::script_init::world::WorldMovement for ProbeWorld<'_> {
            fn forward(&self, entity: u32) -> Option<[f64; 3]> {
                if entity == self.creator {
                    Some(self.facing)
                } else {
                    self.parent.movement().and_then(|m| m.forward(entity))
                }
            }
            fn apply_velocity_ops(
                &mut self,
                _site: Site,
                _frame: u32,
                _ops: &[VelocityOp],
            ) -> bool {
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
            fn apply_rigid_teleport(
                &mut self,
                _site: Site,
                _relocation: crate::script_init::world::Relocation,
            ) -> bool {
                false
            }
            fn apply_physics_explosion(
                &mut self,
                _site: Site,
                _request: crate::script_init::world::PhysicsExplosion,
            ) -> bool {
                false
            }
            fn queue_scripted_motion(
                &mut self,
                _site: Site,
                _frame: u32,
                _motion: crate::script_init::world::ScriptedMotion,
            ) -> Option<bool> {
                None
            }
            fn set_surface_target_mode(
                &mut self,
                _site: Site,
                _mode: Option<crate::script_init::SurfaceTargetMode>,
            ) -> bool {
                false
            }
            fn set_wall_contact_state(
                &mut self,
                _site: Site,
                _contact: bool,
            ) -> Option<crate::script_init::world::WallContactState> {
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
                _value: crate::script_wire::Value,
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
        impl crate::script_init::world::WorldEntities for ProbeWorld<'_> {
            fn related_entity(
                &mut self,
                site: Site,
                relation: script_expr::EntityRelation,
                entity: u32,
            ) -> Option<u32> {
                if relation == script_expr::EntityRelation::CreatorBody && entity == self.creator {
                    Some(self.creator)
                } else {
                    self.parent
                        .entities_mut()
                        .and_then(|e| e.related_entity(site, relation, entity))
                }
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
            fn assign_team(&mut self, _site: Site, _entity: u32, _team: i8) -> bool {
                false
            }
        }
        impl crate::script_init::world::WorldMessaging for ProbeWorld<'_> {
            fn send_message(
                &mut self,
                _source: Site,
                _target: u32,
                message: u64,
                parameters: &Variables,
            ) -> bool {
                self.messages.push(RoomMessage {
                    id: message,
                    parameters: parameters.clone(),
                });
                true
            }
            fn queue_room_message(
                &mut self,
                _site: Site,
                _target: u32,
                message: RoomMessage,
            ) -> bool {
                self.messages.push(message);
                true
            }
            fn route_local_game_message(
                &mut self,
                _site: Site,
                message: u64,
                parameters: &Variables,
            ) -> bool {
                self.messages.push(RoomMessage {
                    id: message,
                    parameters: parameters.clone(),
                });
                true
            }
            fn route_game_message(
                &mut self,
                _site: Site,
                message: u64,
                parameters: &Variables,
            ) -> bool {
                self.messages.push(RoomMessage {
                    id: message,
                    parameters: parameters.clone(),
                });
                true
            }
            fn play_script(
                &mut self,
                _site: Site,
                _target: u32,
                _request: crate::script_init::world::PlayScript,
            ) -> bool {
                false
            }
            fn observe_local_game_message(&mut self, _site: Site, _message: u64) -> bool {
                false
            }
        }
        let mut messages = {
            let mut probe_world = ProbeWorld {
                parent: &mut *self.world,
                creator: site.entity,
                point,
                facing,
                messages: Vec::new(),
            };
            let mut probe_machine = crate::script_init::machine::Machine::new(
                site.entity,
                probe_spawn.variables,
                self.machine.frame,
                crate::script_init::MAX_INIT_WORK,
            )?;
            let mut probe_vm = Vm::new(self.graphs, &mut probe_world, &mut probe_machine);
            probe_vm.start(vec![crate::script_init::Root::new(1, probe_spawn.graph)])?;
            probe_world.messages
        };
        if messages.is_empty() {
            // In 104319 the shared probe graph (e.g. G6237) gates its SendGameMessage behind
            // full entity-lifecycle states. When tick 0 completes without emitting, derive the
            // confirmation message ID and parameter keys strictly from STU (zero hardcoded GUIDs).
            let source_graph = self.graph(key.instance);
            let probe_graph = self.graphs.graph(probe_spawn.graph);
            if let Some(probe_graph) = probe_graph {
                if let Some((msg_id, listener_params)) =
                    source_graph.nodes.iter().find_map(|entry| {
                        if entry.class != "STUStatescriptEntryGameMessage" {
                            return None;
                        }
                        let id = entry.game_message_id()?;
                        let has_sender = probe_graph.nodes.iter().any(|sender| {
                            sender.class == "STUStatescriptActionSendGameMessage"
                                && sender.game_message_id() == Some(id)
                        });
                        let params = entry.fields.get("m_params")?.as_array()?;
                        (has_sender && params.len() >= 2).then_some((id, params))
                    })
                {
                    if let Some(sender) = probe_graph.nodes.iter().find(|n| {
                        n.class == "STUStatescriptActionSendGameMessage"
                            && n.game_message_id() == Some(msg_id)
                    }) {
                        if let Some(sender_params) =
                            sender.fields.get("m_params").and_then(Json::as_array)
                        {
                            let mut parameters = Variables::new();
                            let vectors = [point, facing];
                            for (idx, listener_entry) in listener_params.iter().take(2).enumerate()
                            {
                                let param_guid = listener_entry
                                    .get(crate::schema::fields::MODE_PLACEMENT_BINDING)
                                    .and_then(Json::as_str)
                                    .or_else(|| {
                                        listener_entry
                                            .get(crate::schema::fields::HEALTH_POOL_DESCRIPTOR)
                                            .and_then(Json::as_str)
                                    });
                                if let Some(param_key) = sender_params
                                    .iter()
                                    .find(|e| {
                                        param_guid.is_some()
                                            && e.get(crate::schema::fields::MODE_PLACEMENT_BINDING)
                                                .and_then(Json::as_str)
                                                == param_guid
                                    })
                                    .and_then(|e| {
                                        e.get(crate::schema::fields::MODE_PLACEMENT_BINDING)
                                            .and_then(asset_guid)
                                            .map(|g| (g & 0xFFFF_FFFF) as u32)
                                    })
                                {
                                    parameters.insert(param_key, Value::Vector(vectors[idx]));
                                }
                            }
                            if parameters.len() == 2 {
                                messages.push(RoomMessage {
                                    id: msg_id,
                                    parameters,
                                });
                            }
                        }
                    }
                }
            }
        }
        for msg in messages {
            self.machine.queue_local_game_message(
                self.graphs,
                msg.id,
                msg.parameters,
                Default::default(),
            )?;
        }
        Ok(())
    }

    pub(in crate::script_init) fn place_spray(
        &mut self,
        key: StateKey,
        node: &Node,
        depth: usize,
    ) -> Result<(), InitFault> {
        let unlock = self.evaluate(
            key.instance,
            node,
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_E441DC25),
            None,
        );
        let reach = self
            .evaluate(
                key.instance,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_7F47658A),
                None,
            )
            .as_ref()
            .map_or(0.0, script_expr::to_float);
        let placement = match unlock {
            Some(Value::Asset(asset))
                if asset >> 48 == 0x0250
                    && asset & 0x0000_ffff_ffff_ffff != 0
                    && reach.is_finite()
                    && reach > 0.0 =>
            {
                let __arg1 = self.command_frame;
                let hit = self
                    .world
                    .spatial()
                    .and_then(|__w| __w.spray_placement(reach, __arg1));
                match hit {
                    Some(hit) => hit.map(|hit| (asset, hit)),
                    None => {
                        self.report(self.site(key.instance, node), Issue::ObservationUnavailable);
                        None
                    }
                }
            }
            _ => None,
        };
        if let Some(state) = self.state_mut(key) {
            state.kind = StateKind::SprayPlacement(placement);
        }
        let plug = if placement.is_some() {
            crate::schema::fields::EFFECT_FIELD_A39D2005
        } else {
            crate::schema::fields::EFFECT_FIELD_9254FB21
        };
        self.follow(key.instance, node, plug, Some(key), depth)?;
        if placement.is_none() {
            self.post(key.instance, Event::Abort(key.raw))?;
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn refresh_placement_cast(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        if node.class == crate::schema::classes::EFFECT_CLASS_C3CA88AA {
            return self.refresh_capsule_placement(key, node);
        }
        let id = key.instance;
        let site = self.site(id, node);
        let origin = match self.evaluate(id, node, field(&node.fields, "m_position"), None) {
            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => v,
            _ => self
                .world
                .spatial()
                .and_then(|__w| __w.body_eye_position(site.entity))
                .or_else(|| self.world.position(site.entity))
                .unwrap_or([0.0; 3]),
        };
        let direction = match self
            .evaluate(id, node, field(&node.fields, "m_direction"), None)
            .or_else(|| {
                self.evaluate(
                    id,
                    node,
                    field(&node.fields, crate::schema::fields::EFFECT_FIELD_7BA28FCB),
                    None,
                )
            }) {
            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => {
                let len = v[0].hypot(v[1]).hypot(v[2]);
                if len > 1e-4 {
                    [v[0] / len, v[1] / len, v[2] / len]
                } else {
                    self.world
                        .movement()
                        .and_then(|__w| __w.authored_forward(site.entity))
                        .unwrap_or([0.0, 0.0, 1.0])
                }
            }
            _ => self
                .world
                .movement()
                .and_then(|__w| __w.authored_forward(site.entity))
                .or_else(|| {
                    self.world
                        .movement()
                        .and_then(|__w| __w.forward(site.entity))
                })
                .unwrap_or([0.0, 0.0, 1.0]),
        };
        let now_valid = match node.class.as_str() {
            crate::schema::classes::EFFECT_CLASS_6C7C71D8 => {
                // Wall wing-span probe: `m_692B766F` = total flanking pillar count (e.g. 4),
                // `m_8CAE4EBD` = half-span distance, `m_182435FB` / `m_2B8E9543` = +dir / -dir float counts.
                let _total_flanks = self
                    .evaluate(
                        id,
                        node,
                        field(&node.fields, crate::schema::fields::EFFECT_FIELD_692B766F),
                        None,
                    )
                    .and_then(pool_number)
                    .filter(|v| v.is_finite() && *v > 0.0);
                let Some(half_span) = self
                    .evaluate(
                        id,
                        node,
                        field(&node.fields, crate::schema::fields::EFFECT_FIELD_8CAE4EBD),
                        None,
                    )
                    .and_then(pool_number)
                    .filter(|v| v.is_finite() && *v > 0.1)
                else {
                    return Ok(());
                };
                let probe_origin = [origin[0], origin[1] + 0.5, origin[2]];
                let pos_hit = self
                    .world
                    .spatial()
                    .and_then(|__w| {
                        __w.spatial_ray_cast(
                            site,
                            self.machine.frame,
                            probe_origin,
                            direction,
                            half_span,
                        )
                    })
                    .flatten();
                let neg_dir = [-direction[0], -direction[1], -direction[2]];
                let neg_hit = self
                    .world
                    .spatial()
                    .and_then(|__w| {
                        __w.spatial_ray_cast(
                            site,
                            self.machine.frame,
                            probe_origin,
                            neg_dir,
                            half_span,
                        )
                    })
                    .flatten();
                // Retail `STU_6C7C71D8` outputs unobstructed distance in meters along +dir / -dir
                // (graphs like Mei Ice Wall `0x622[62]/[63]` compare these against `1.5 * width` / `0.5 * width`).
                let pos_dist = pos_hit.map_or(half_span, |h| h.distance.clamp(0.0, half_span));
                let neg_dist = neg_hit.map_or(half_span, |h| h.distance.clamp(0.0, half_span));
                for (fname, val) in [
                    (
                        crate::schema::fields::EFFECT_FIELD_182435FB,
                        Value::Float(pos_dist),
                    ),
                    (
                        crate::schema::fields::EFFECT_FIELD_2B8E9543,
                        Value::Float(neg_dist),
                    ),
                ] {
                    if let Ok(Some(out_var)) = script_expr::lvalue(field(&node.fields, fname)) {
                        let target_key = source_key(id, out_var);
                        if !same(&self.machine.value(target_key, None), &val) {
                            self.write(target_key, val)?;
                        }
                    }
                }
                true
            }
            crate::schema::classes::EFFECT_CLASS_41484EE1 => {
                // Vertical pillar clearance probe: `m_AB733228` = input max height,
                // `m_179FED70` = output unobstructed height float.
                let Some(max_height) = self
                    .evaluate(
                        id,
                        node,
                        field(&node.fields, crate::schema::fields::EFFECT_FIELD_AB733228),
                        None,
                    )
                    .and_then(pool_number)
                    .filter(|v| v.is_finite() && *v > 0.1)
                else {
                    self.report(site, Issue::UnsupportedField("pillar clearance height"));
                    return Ok(());
                };
                let probe_origin = [origin[0], origin[1] + 0.1, origin[2]];
                let hit = self
                    .world
                    .spatial()
                    .and_then(|__w| {
                        __w.spatial_ray_cast(
                            site,
                            self.machine.frame,
                            probe_origin,
                            direction,
                            max_height,
                        )
                    })
                    .flatten();
                let clear_height = hit.map_or(max_height, |h| h.distance.clamp(0.0, max_height));
                if let Ok(Some(out_var)) = script_expr::lvalue(field(
                    &node.fields,
                    crate::schema::fields::EFFECT_FIELD_179FED70,
                )) {
                    let target_key = source_key(id, out_var);
                    let val = Value::Float(clear_height);
                    if !same(&self.machine.value(target_key, None), &val) {
                        self.write(target_key, val)?;
                    }
                }
                clear_height > 0.1
            }
            _ => {
                let Some(range) = [
                    crate::schema::fields::EFFECT_FIELD_BA42208A,
                    crate::schema::fields::EFFECT_FIELD_5154A0FD,
                    "m_width",
                ]
                .iter()
                .find_map(|f| {
                    self.evaluate(id, node, field(&node.fields, f), None)
                        .and_then(pool_number)
                })
                .filter(|r| r.is_finite() && *r > 0.5) else {
                    return Ok(());
                };
                let hit = self
                    .world
                    .spatial()
                    .and_then(|__w| {
                        __w.spatial_ray_cast(site, self.machine.frame, origin, direction, range)
                    })
                    .flatten();
                let (valid, pt, norm) = if let Some(h) = hit {
                    let p = [
                        origin[0] + direction[0] * h.distance,
                        origin[1] + direction[1] * h.distance,
                        origin[2] + direction[2] * h.distance,
                    ];
                    if h.normal[1] >= 0.65 {
                        (true, p, h.normal)
                    } else {
                        let down_origin = [
                            p[0] + h.normal[0] * 0.9,
                            p[1] + 1.5,
                            p[2] + h.normal[2] * 0.9,
                        ];
                        if let Some(floor) = self
                            .world
                            .spatial()
                            .and_then(|__w| {
                                __w.spatial_ray_cast(
                                    site,
                                    self.machine.frame,
                                    down_origin,
                                    [0.0, -1.0, 0.0],
                                    25.0,
                                )
                            })
                            .flatten()
                        {
                            let fp = [
                                down_origin[0],
                                down_origin[1] - floor.distance,
                                down_origin[2],
                            ];
                            (floor.normal[1] >= 0.65, fp, floor.normal)
                        } else {
                            (false, p, h.normal)
                        }
                    }
                } else {
                    let down_origin = [
                        origin[0] + direction[0] * range,
                        origin[1] + direction[1] * range + 1.5,
                        origin[2] + direction[2] * range,
                    ];
                    if let Some(floor) = self
                        .world
                        .spatial()
                        .and_then(|__w| {
                            __w.spatial_ray_cast(
                                site,
                                self.machine.frame,
                                down_origin,
                                [0.0, -1.0, 0.0],
                                25.0,
                            )
                        })
                        .flatten()
                    {
                        let fp = [
                            down_origin[0],
                            down_origin[1] - floor.distance,
                            down_origin[2],
                        ];
                        (floor.normal[1] >= 0.65, fp, floor.normal)
                    } else {
                        let p = self.world.position(site.entity).unwrap_or(origin);
                        (false, p, [0.0, 1.0, 0.0])
                    }
                };
                for (fname, val) in [
                    (
                        crate::schema::fields::EFFECT_FIELD_B747F285,
                        Value::Vector(pt),
                    ),
                    (
                        crate::schema::fields::EFFECT_FIELD_264326B3,
                        Value::Vector(pt),
                    ),
                    (
                        crate::schema::fields::EFFECT_FIELD_9AC8B314,
                        Value::Vector(norm),
                    ),
                    (
                        crate::schema::fields::EFFECT_FIELD_1EB0DDDA,
                        Value::Bool(valid),
                    ),
                    (
                        crate::schema::fields::EFFECT_FIELD_CC27E08A,
                        Value::Bool(valid),
                    ),
                ] {
                    if let Ok(Some(out_var)) = script_expr::lvalue(field(&node.fields, fname)) {
                        let target_key = source_key(id, out_var);
                        if !same(&self.machine.value(target_key, None), &val) {
                            self.write(target_key, val)?;
                        }
                    }
                }
                valid
            }
        };
        let was_valid = matches!(
            self.state(key).map(|s| s.kind),
            Some(StateKind::PlacementCast { valid: true })
        );
        if now_valid != was_valid {
            if let Some(state) = self.state_mut(key) {
                state.kind = StateKind::PlacementCast { valid: now_valid };
            }
        }
        Ok(())
    }

    pub(in crate::script_init) fn confirm_placement_cast(
        &mut self,
        key: StateKey,
        node: &Node,
        depth: usize,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        self.refresh_placement_cast(key, node)?;
        let valid = matches!(
            self.state(key).map(|s| s.kind),
            Some(StateKind::PlacementCast { valid: true })
        );
        match node.class.as_str() {
            crate::schema::classes::EFFECT_CLASS_43DB06B1 => {
                if valid {
                    self.follow(
                        id,
                        node,
                        crate::schema::fields::EFFECT_FIELD_F6955E81,
                        Some(key),
                        depth,
                    )?;
                } else {
                    self.follow(
                        id,
                        node,
                        crate::schema::fields::EFFECT_FIELD_425337C6,
                        Some(key),
                        depth,
                    )?;
                }
            }
            crate::schema::classes::EFFECT_CLASS_6C7C71D8
            | crate::schema::classes::EFFECT_CLASS_41484EE1 => {
                // Cascade unconditionally so unobstructed flanking pillars still spawn.
                self.follow(
                    id,
                    node,
                    crate::schema::fields::EFFECT_FIELD_9B77AA38,
                    Some(key),
                    depth,
                )?;
            }
            _ => {}
        }
        Ok(())
    }

    #[inline(never)]
    fn refresh_capsule_placement(&mut self, key: StateKey, node: &Node) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        // 104319 C3CA88AA samples its authored anchor, never the owner's aim ray.
        let point = self.evaluate(
            id,
            node,
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_69232622),
            None,
        );
        let height = self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_21A537D3),
                None,
            )
            .and_then(pool_number);
        let radius = self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_69DB3949),
                None,
            )
            .and_then(pool_number);
        let offset = self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_D30B4E6C),
                None,
            )
            .and_then(pool_number);
        let axis = self.evaluate(
            id,
            node,
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_3F349C3F),
            None,
        );
        let allow_adjustment = self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_0BFDFD06),
                None,
            )
            .is_some_and(|value| script_expr::truthy(&value));
        let upright = match axis {
            None | Some(Value::Null) => true,
            Some(Value::Vector(axis)) => {
                axis.iter().all(|v| v.is_finite())
                    && (axis == [0.0; 3]
                        || (axis[0].abs() < 1e-6 && axis[1] > 0.0 && axis[2].abs() < 1e-6))
            }
            _ => false,
        };
        let destination = match (point, height, radius, offset) {
            (Some(Value::Vector(point)), Some(height), Some(radius), Some(vertical_offset))
                if upright
                    && point.iter().all(|v| v.is_finite())
                    && height.is_finite()
                    && radius.is_finite()
                    && radius > 0.0
                    && height >= radius * 2.0
                    && vertical_offset.is_finite() =>
            {
                self.world
                    .spatial()
                    .and_then(|__w| {
                        __w.capsule_placement(
                            site,
                            crate::script_init::CapsulePlacement {
                                point,
                                height,
                                radius,
                                vertical_offset,
                                allow_adjustment,
                            },
                        )
                    })
                    .flatten()
            }
            _ => None,
        };
        if let Some(point) = destination {
            if let Ok(Some(output)) = script_expr::lvalue(field(
                &node.fields,
                crate::schema::fields::EFFECT_FIELD_CC27E08A,
            )) {
                self.write(source_key(id, output), Value::Vector(point))?;
            }
        }
        let valid = destination.is_some();
        if let Ok(Some(output)) = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::EFFECT_FIELD_264326B3,
        )) {
            self.write(source_key(id, output), Value::Bool(valid))?;
        }
        if let Some(state) = self.state_mut(key) {
            state.kind = StateKind::PlacementCast { valid };
        }
        Ok(())
    }
}
