use super::*;
use crate::script_init::PhysicsExplosion;

impl<'graph, 'world, 'machine> Vm<'graph, 'world, 'machine> {
    #[inline(never)]
    pub(in crate::script_init) fn begin_spatial_query(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        let center = match self.evaluate(id, node, field(&node.fields, "m_position"), None) {
            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => v,
            Some(Value::Entity(e)) if script_expr::valid_entity(e) => {
                self.world.position(e).unwrap_or([0.0; 3])
            }
            _ => self.world.position(site.entity).unwrap_or([0.0; 3]),
        };
        let Some(radius) = self
            .evaluate(id, node, field(&node.fields, "m_radius"), None)
            .and_then(pool_number)
            .filter(|r| r.is_finite() && *r > 0.0)
        else {
            self.report(site, Issue::UnsupportedField("spatial query radius"));
            return Ok(());
        };
        static ANY_FILTER: std::sync::LazyLock<Json> = std::sync::LazyLock::new(
            || serde_json::json!({ crate::schema::fields::ENTITY_FILTER_RELATION: 0, crate::schema::fields::ENTITY_FILTER_CATEGORY: 0 }),
        );
        let targets = self
            .world
            .spatial_mut()
            .and_then(|__w| __w.tracked_targets(site, 0, center, radius, &ANY_FILTER))
            .unwrap_or_default();
        // `STU_B5C87F3D` (shared Quick Melee `0043:24` breakable cone) uses `m_C33731A1`
        // as an INPUT variable (damage = var[476] = 30), NOT an output array! Overwriting
        // `m_C33731A1` with `Value::Array` corrupted `var[476]` and crashed `0043:10`.
        if node.class == crate::schema::classes::EFFECT_CLASS_B5C87F3D {
            let _broken = self
                .world
                .combat_mut()
                .is_some_and(|__w| __w.break_breakables_in_sphere(site, center, radius));
        } else if let Ok(Some(out_var)) = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::EFFECT_FIELD_C33731A1,
        )) {
            let val = Value::Array(targets.into_iter().map(Value::Entity).collect());
            self.write(source_key(id, out_var), val)?;
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_physics_explosion(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        let radius = self
            .evaluate(id, node, field(&node.fields, "m_radius"), None)
            .and_then(pool_number)
            .filter(|r| r.is_finite() && *r > 0.0);
        if let (Some(radius_hint), Some(c)) = (
            radius,
            match self.evaluate(id, node, field(&node.fields, "m_position"), None) {
                Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => Some(v),
                Some(Value::Entity(e)) if script_expr::valid_entity(e) => self.world.position(e),
                _ => self.world.position(site.entity),
            },
        ) {
            let _broken = self
                .world
                .combat_mut()
                .is_some_and(|__w| __w.break_breakables_in_sphere(site, c, radius_hint));
        }
        // Static room geometry has no dynamic rigid bodies. Actor knockback is
        // authored separately through ModifyHealth on the same landing.
        if self
            .world
            .spatial()
            .and_then(|__w| __w.has_dynamic_map_rigid_bodies(site))
            == Some(false)
        {
            return Ok(());
        }
        // A missing dynamic operand must not turn into a hit at the origin
        // or a radial push in place of a directed one.
        let dynamic = self
            .world
            .movement()
            .is_some_and(|__w| __w.can_simulate_physics_explosion(site));
        let center = match self.evaluate(id, node, field(&node.fields, "m_position"), None) {
            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => Some(v),
            Some(Value::Entity(e)) if script_expr::valid_entity(e) => self.world.position(e),
            _ if dynamic => None,
            _ => self.world.position(site.entity),
        };
        let center = match center {
            Some(value) => value,
            None if dynamic => return Ok(()),
            None => [0.0; 3],
        };
        let Some(radius) = radius else {
            return Ok(());
        };
        let mut scalar = |name| {
            let raw = field(&node.fields, name);
            self.evaluate(id, node, raw, None)
                .and_then(pool_number)
                .filter(|v| v.is_finite())
                .or_else(|| (!dynamic || raw.is_null()).then_some(0.0))
        };
        let (Some(impulse), Some(strength)) = (
            scalar(crate::schema::fields::SHAPE_FIELD_65438EEB),
            scalar(crate::schema::fields::SHAPE_FIELD_6EFD110C),
        ) else {
            return Ok(());
        };
        let direction = match self.evaluate(id, node, field(&node.fields, "m_direction"), None) {
            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => Some(v),
            _ if dynamic && !field(&node.fields, "m_direction").is_null() => return Ok(()),
            _ => None,
        };
        if !self.world.movement_mut().is_some_and(|__w| {
            __w.apply_physics_explosion(
                site,
                PhysicsExplosion {
                    center,
                    radius,
                    direction,
                    strength,
                    impulse,
                },
            )
        }) {
            self.report(site, Issue::UnsupportedField("physics explosion service"));
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn tick_hit_tracker(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        // `STU_550D0C5C` exposes an event-driven per-target plug (`m_C41A9BE2: STU_E2DB5B06`);
        // merely having a valid entity in `m_targets` must not immediately fire the plug.
        if node.class == crate::schema::classes::PRACTICE_CONSOLE_STATE
            && field(&node.fields, crate::schema::fields::EFFECT_FIELD_C41A9BE2)
                .get("$")
                .and_then(Json::as_str)
                == Some(crate::schema::classes::EFFECT_CLASS_E2DB5B06)
        {
            return Ok(());
        }
        let targets_val = self
            .evaluate(id, node, field(&node.fields, "m_targets"), Some(key))
            .unwrap_or(Value::Null);
        let new_count: u16 = match &targets_val {
            Value::Array(items) => items
                .iter()
                .filter(|v| matches!(v, Value::Entity(e) if script_expr::valid_entity(*e)))
                .count()
                .min(u16::MAX as usize) as u16,
            Value::Entity(e) if script_expr::valid_entity(*e) => 1,
            _ => 0,
        };
        let prev_count = match self.state(key).map(|s| s.kind) {
            Some(StateKind::HitTracker { hit_count }) => hit_count,
            _ => 0,
        };
        if new_count != prev_count {
            if let Some(state) = self.state_mut(key) {
                state.kind = StateKind::HitTracker {
                    hit_count: new_count,
                };
            }
            if new_count > prev_count {
                self.follow(
                    id,
                    node,
                    crate::schema::fields::EFFECT_FIELD_C41A9BE2,
                    Some(key),
                    0,
                )?;
            } else if new_count == 0 {
                self.follow(
                    id,
                    node,
                    crate::schema::fields::EFFECT_FIELD_0647CAD7,
                    Some(key),
                    0,
                )?;
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn refresh_ray_cast(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        // Retail `STUStatescriptStateRayCast` uses `m_startPosWS`, `m_dirWS`, `m_castLength`,
        // `m_out_HitSomething`, `m_out_HitPointWS`, `m_out_HitNormal`, `m_out_HitEntity`
        // (e.g. Wrecking Ball Piledriver `160A:RayCast_90`).
        if !field(&node.fields, "m_startPosWS").is_null()
            || !field(&node.fields, "m_dirWS").is_null()
            || !field(&node.fields, "m_castLength").is_null()
        {
            return self.run_authored_raycast(id, node, Some(key));
        }
        let site = self.site(id, node);
        let origin = match self.evaluate(id, node, field(&node.fields, "m_position"), None) {
            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => v,
            Some(Value::Entity(e)) if script_expr::valid_entity(e) => self
                .world
                .spatial()
                .and_then(|__w| __w.body_eye_position(e))
                .or_else(|| self.world.position(e))
                .unwrap_or([0.0; 3]),
            _ => self
                .world
                .spatial()
                .and_then(|__w| __w.body_eye_position(site.entity))
                .or_else(|| self.world.position(site.entity))
                .unwrap_or([0.0; 3]),
        };
        let direction = match self.evaluate(id, node, field(&node.fields, "m_direction"), None) {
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
        let Some(range) = [
            "m_range",
            "m_distance",
            "m_maxDistance",
            crate::schema::fields::VOLLEY_HIT_FILTER,
        ]
        .iter()
        .find_map(|f| {
            self.evaluate(id, node, field(&node.fields, f), None)
                .and_then(pool_number)
        })
        .filter(|r| r.is_finite() && *r > 0.0) else {
            return Ok(());
        };
        let hit = self
            .world
            .spatial()
            .and_then(|__w| {
                __w.spatial_ray_cast(site, self.machine.frame, origin, direction, range)
            })
            .flatten();
        let (hit_bool, hit_pos, hit_norm, hit_dist) = if let Some(h) = hit {
            let pt = [
                origin[0] + direction[0] * h.distance,
                origin[1] + direction[1] * h.distance,
                origin[2] + direction[2] * h.distance,
            ];
            (true, pt, h.normal, h.distance)
        } else {
            let end = [
                origin[0] + direction[0] * range,
                origin[1] + direction[1] * range,
                origin[2] + direction[2] * range,
            ];
            (false, end, [0.0, 1.0, 0.0], range)
        };
        for (fname, val) in [
            ("m_hitPosition", Value::Vector(hit_pos)),
            ("m_hitNormal", Value::Vector(hit_norm)),
            ("m_hitDistance", Value::Float(hit_dist)),
            ("m_hit", Value::Bool(hit_bool)),
        ] {
            if let Ok(Some(out_var)) = script_expr::lvalue(field(&node.fields, fname)) {
                let target_key = source_key(id, out_var);
                if !same(&self.machine.value(target_key, None), &val) {
                    self.write(target_key, val)?;
                }
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_entity_attach(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        // a source scope retains the originating entity for its health effects.
        // its children can outlive that entity, as a burn outlives its projectile.
        let source = field(&node.fields, "m_source");
        if node.class == crate::schema::classes::EFFECT_CLASS_85124386
            && (script_expr::native_shape(
                source,
                crate::schema::classes::EFFECT_CLASS_111DA905,
                Some(crate::schema::fields::STATUS_ATTACH_SOURCE_INNER),
            ) || script_expr::native_shape(
                source,
                crate::schema::classes::EFFECT_CLASS_5718C1F7,
                Some(crate::schema::fields::EFFECT_FIELD_56B8547E),
            ))
        {
            let entity_field = if source.get("$").and_then(Json::as_str)
                == Some(crate::schema::classes::EFFECT_CLASS_5718C1F7)
            {
                crate::schema::fields::EFFECT_FIELD_56B8547E
            } else {
                crate::schema::fields::STATUS_ATTACH_SOURCE_INNER
            };
            if let Some(Value::Entity(entity)) = self.creation_scalar(
                id,
                node,
                field(source, entity_field),
                Value::Entity(site.entity),
            )? {
                if let Some(output) = script_expr::lvalue(field(
                    &node.fields,
                    crate::schema::fields::EFFECT_FIELD_B049E822,
                ))
                .map_err(|_| InitFault::InvalidRoot(id))?
                {
                    self.write(source_key(id, output), Value::Entity(entity))?;
                }
            }
            return Ok(());
        }
        let mut target = 0u32;
        for fname in [
            "m_target",
            crate::schema::fields::PET_ATTACH_PARAM_A,
            crate::schema::fields::EFFECT_FIELD_FB9FD621,
            "m_source",
            crate::schema::fields::EFFECT_FIELD_50D63347,
        ] {
            if let Some(Value::Entity(e)) =
                self.evaluate(id, node, field(&node.fields, fname), None)
            {
                if script_expr::valid_entity(e) {
                    target = e;
                    break;
                }
            }
        }
        // Beam/tether lock-on (`STU_9932D728`) resolves live beam contact if target isn't bound yet.
        if node.class == crate::schema::classes::EFFECT_CLASS_9932D728 {
            static ANY_BEAM_FILTER: std::sync::LazyLock<Json> = std::sync::LazyLock::new(
                || serde_json::json!({ crate::schema::fields::ENTITY_FILTER_RELATION: 0, crate::schema::fields::ENTITY_FILTER_CATEGORY: 0 }),
            );
            let origin = self
                .world
                .spatial()
                .and_then(|__w| __w.body_eye_position(site.entity))
                .or_else(|| self.world.position(site.entity));
            let dir = self
                .world
                .movement()
                .and_then(|__w| __w.authored_forward(site.entity))
                .or_else(|| {
                    self.world
                        .movement()
                        .and_then(|__w| __w.forward(site.entity))
                });
            if let Some(contact) = self.world.combat().and_then(|__w| {
                __w.generic_beam_contact(site, origin, dir, Some(20.0), 0.45, &ANY_BEAM_FILTER)
            }) {
                if let Some(e) = contact.entity {
                    target = e;
                    if let Ok(Some(out_var)) = script_expr::lvalue(field(
                        &node.fields,
                        crate::schema::fields::EFFECT_FIELD_D4E290F3,
                    )) {
                        self.write(source_key(id, out_var), Value::Entity(e))?;
                    }
                }
            }
        }
        // `STU_85124386` binds `m_B049E822` to source/self if lvalue.
        if node.class == crate::schema::classes::EFFECT_CLASS_85124386 {
            if let Ok(Some(out_var)) = script_expr::lvalue(field(
                &node.fields,
                crate::schema::fields::EFFECT_FIELD_B049E822,
            )) {
                let bound = if target != 0 { target } else { site.entity };
                self.write(source_key(id, out_var), Value::Entity(bound))?;
            }
        }
        if let Some(state) = self.state_mut(key) {
            state.kind = StateKind::EntityAttach { target };
        }
        if target != 0 && target != site.entity {
            self.register_tick(key, self.machine.now_ms);
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn tick_entity_attach(
        &mut self,
        key: StateKey,
        node: &Node,
        target: u32,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        if target != 0
            && target != site.entity
            && self
                .world
                .entities()
                .and_then(|__w| __w.entity_exists(target))
                == Some(false)
        {
            self.post(id, Event::Finish(key.raw))?;
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_input_control_lock(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let block_a = self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_8A043AB4),
                None,
            )
            .is_some_and(|v| truthy(&v));
        let block_b = self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_C0D9CA3F),
                None,
            )
            .is_some_and(|v| truthy(&v));
        if block_a || block_b {
            if let Some(state) = self.state_mut(key) {
                state.kind = StateKind::InputControlLock { blocks_input: true };
            }
            self.machine.control_blocked = true;
        }
        Ok(())
    }

    pub(in crate::script_init) fn begin_camera_orbit(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        // `STU_582E0D5F`: 3rd-person camera orbit/framing state. Evaluates
        // `m_F4669F53` (ground-collision camera lift) and `m_1A76C130`
        // (vertical clearance in meters) without altering movement speed.
        let id = key.instance;
        let ground_collision_lift = self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::OWNER_WIRE_PARAM_D),
                None,
            )
            .is_some_and(|v| truthy(&v));
        let vertical_clearance = self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::OWNER_WIRE_PARAM_A),
                None,
            )
            .and_then(pool_number)
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(0.0);
        let offset = match self.evaluate(
            id,
            node,
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_4AB67781),
            None,
        ) {
            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => v,
            _ => [0.0; 3],
        };
        if let Some(state) = self.state_mut(key) {
            state.kind = StateKind::CameraOrbit(crate::script_init::CameraOrbitSettings {
                ground_collision_lift,
                vertical_clearance,
                offset,
            });
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_yaw_steer(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        self.refresh_yaw_steer(key, node);
        if let Ok(Some(out_var)) = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::EFFECT_FIELD_9F17FE89,
        )) {
            self.write(source_key(id, out_var), Value::Float(0.0))?;
        }
        self.register_tick(key, self.machine.now_ms);
        Ok(())
    }

    pub(in crate::script_init) fn refresh_yaw_steer(&mut self, key: StateKey, node: &Node) {
        let id = key.instance;
        let read = |name: &str, host: &mut Self| {
            host.evaluate(id, node, field(&node.fields, name), None)
                .and_then(pool_number)
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or(0.0)
        };
        let cfg = crate::script_init::YawSteerConfig {
            max_rate_deg: read(crate::schema::fields::EFFECT_FIELD_6716919E, self),
            accel_deg: read(crate::schema::fields::EFFECT_FIELD_34A1CCB7, self),
            decel_deg: read(crate::schema::fields::EFFECT_FIELD_717EAFE7, self),
        };
        if let Some(state) = self.state_mut(key) {
            state.kind = StateKind::YawSteer(cfg);
        }
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_teleport_effect(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        if node.class == crate::schema::classes::PLAYER_MODIFIER_STATE_E {
            let dest = match self.evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_AF774F7D),
                None,
            ) {
                Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => Some(v),
                _ => match self.evaluate(id, node, field(&node.fields, "m_target"), None) {
                    Some(Value::Entity(e)) if script_expr::valid_entity(e) && e != site.entity => {
                        self.world.position(e)
                    }
                    _ => None,
                },
            };
            if let Some(dest) = dest {
                if let (Some(reloc), Some(frame)) = (
                    crate::script_init::Relocation::new(dest),
                    self.machine.frame.checked_add(1),
                ) {
                    if self.world.movement_mut().and_then(|__w| {
                        __w.queue_scripted_motion(
                            site,
                            frame,
                            crate::script_init::ScriptedMotion::Teleport(reloc),
                        )
                    }) != Some(true)
                    {
                        self.report(site, Issue::UnsupportedField("teleport motion service"));
                    }
                    // root teleports schedule Finish at their authored duration (104319 CA34CA).
                    if field(&node.fields, crate::schema::fields::GRAPH_FIELD_0B1AA8CA).is_null() {
                        let duration = self
                            .evaluate(
                                id,
                                node,
                                field(&node.fields, crate::schema::fields::EFFECT_FIELD_2B98273A),
                                None,
                            )
                            .and_then(pool_number)
                            .filter(|seconds| seconds.is_finite() && *seconds > 0.0);
                        if let Some(seconds) = duration {
                            let delay = ((seconds * 1000.0).round() as u64).max(1);
                            if let Some(end_ms) = self.machine.now_ms.checked_add(delay) {
                                if let Some(state) = self.state_mut(key) {
                                    state.teleport_end_ms = Some(end_ms);
                                }
                                self.post_after(id, delay, Event::Finish(key.raw))?;
                            }
                        }
                    }
                }
            }
        } else {
            // `STUStatescriptStateBlinkEffect`: evaluate start/end `STU_B8F4347B` effect descriptors
            for fname in [
                crate::schema::fields::EFFECT_FIELD_3024B8FC,
                crate::schema::fields::EFFECT_FIELD_FCA24F07,
            ] {
                let desc = field(&node.fields, fname);
                let eff = field(desc, crate::schema::fields::EXPR_FIELD_58D56DD4);
                if !eff.is_null() && self.evaluate(id, node, eff, None).is_none() {
                    self.report(site, Issue::UnsupportedField("blink effect descriptor"));
                }
                let ent = field(desc, crate::schema::fields::PET_ATTACH_PARAM_A);
                if !ent.is_null() && self.evaluate(id, node, ent, None).is_none() {
                    self.report(site, Issue::UnsupportedField("blink effect entity"));
                }
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn tick_proximity_trigger(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        let origin_entity = match self.evaluate(
            id,
            node,
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_56B8547E),
            None,
        ) {
            Some(Value::Entity(e)) if script_expr::valid_entity(e) => e,
            _ => site.entity,
        };
        let offset = match self.evaluate(
            id,
            node,
            field(&node.fields, crate::schema::fields::EXPR_FIELD_BD631144),
            None,
        ) {
            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => v,
            _ => [0.0; 3],
        };
        let Some(radius) = self
            .evaluate(id, node, field(&node.fields, "m_radius"), None)
            .or_else(|| {
                self.evaluate(
                    id,
                    node,
                    field(&node.fields, crate::schema::fields::EFFECT_FIELD_21A537D3),
                    None,
                )
            })
            .and_then(pool_number)
            .filter(|r| r.is_finite() && *r > 0.0)
        else {
            return Ok(());
        };
        static HOSTILE_PROX_FILTER: std::sync::LazyLock<Json> = std::sync::LazyLock::new(
            || serde_json::json!({ crate::schema::fields::ENTITY_FILTER_RELATION: 2, crate::schema::fields::ENTITY_FILTER_CATEGORY: 1 }),
        );
        let hits = self
            .world
            .spatial_mut()
            .and_then(|__w| {
                __w.tracked_targets(site, origin_entity, offset, radius, &HOSTILE_PROX_FILTER)
            })
            .unwrap_or_default();
        let was_triggered = matches!(
            self.state(key).map(|s| s.kind),
            Some(StateKind::ProximityTrigger { triggered: true })
        );
        if let Some(&first) = hits.first() {
            if !was_triggered {
                if let Ok(Some(out_var)) = script_expr::lvalue(field(
                    &node.fields,
                    crate::schema::fields::EFFECT_FIELD_CB6ABF9A,
                )) {
                    self.write(source_key(id, out_var), Value::Entity(first))?;
                }
                if let Some(state) = self.state_mut(key) {
                    state.kind = StateKind::ProximityTrigger { triggered: true };
                }
                self.follow(
                    id,
                    node,
                    crate::schema::fields::EFFECT_FIELD_6C433538,
                    Some(key),
                    0,
                )?;
            }
        } else if was_triggered {
            if let Some(state) = self.state_mut(key) {
                state.kind = StateKind::ProximityTrigger { triggered: false };
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_combat_status_mod(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        let enabled = field(&node.fields, crate::schema::fields::EFFECT_FIELD_B3FF693E).is_null()
            || self
                .evaluate(
                    id,
                    node,
                    field(&node.fields, crate::schema::fields::EFFECT_FIELD_B3FF693E),
                    None,
                )
                .is_none_or(|v| truthy(&v));
        let critical_profile = enabled
            .then(|| {
                asset_guid(field(
                    &node.fields,
                    crate::schema::fields::EFFECT_FIELD_D3F2EBDE,
                ))
            })
            .flatten();
        if !self.world.combat_mut().is_some_and(|__w| {
            __w.set_combat_mod(
                site,
                Some(crate::script_init::CombatModEntry {
                    stat: 0,
                    multiplicative: true,
                    value: 1.0,
                    cc_immune: enabled,
                    critical_profile,
                }),
            )
        }) {
            self.report(site, Issue::UnsupportedField("combat status mod service"));
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_contact_entity_link(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        if self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_CA7AB946),
                None,
            )
            .is_some()
        {
            self.register_tick(key, self.machine.now_ms);
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_dynamic_value_sync(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let val = self
            .evaluate(id, node, field(&node.fields, "m_value"), None)
            .or_else(|| {
                self.evaluate(
                    id,
                    node,
                    field(&node.fields, crate::schema::fields::CART_TRACKING_PARAM_B),
                    None,
                )
            });
        if let (Some(v), Ok(Some(out_var))) = (
            val,
            script_expr::lvalue(field(
                &node.fields,
                crate::schema::fields::EFFECT_FIELD_D6968981,
            )),
        ) {
            self.write(source_key(id, out_var), v)?;
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_sync_vars(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        // Evaluate and write synced variable entries (`m_values`, `m_vars`, `m_entries`, `m_value`).
        for list_field in ["m_values", "m_vars", "m_entries"] {
            for item in array_field(&node.fields, list_field) {
                if let Some(obj) = item.as_object() {
                    let val_cfg = obj
                        .get("m_value")
                        .or_else(|| obj.get("m_source"))
                        .unwrap_or(&Json::Null);
                    let out_cfg = obj
                        .get("m_out_Var")
                        .or_else(|| obj.get(crate::schema::fields::EFFECT_FIELD_26E3B366))
                        .or_else(|| obj.get("m_target"))
                        .unwrap_or(&Json::Null);
                    if !val_cfg.is_null() {
                        if let Some(val) = self.evaluate(id, node, val_cfg, Some(key)) {
                            if let Ok(Some(lval)) = script_expr::lvalue(out_cfg) {
                                self.write(source_key(id, lval), val)?;
                            }
                        }
                    }
                }
            }
        }
        let val_cfg = field(&node.fields, "m_value");
        if !val_cfg.is_null() {
            if let Some(val) = self.evaluate(id, node, val_cfg, Some(key)) {
                for dst in [
                    crate::schema::fields::EFFECT_FIELD_26E3B366,
                    "m_out_Var",
                    crate::schema::fields::EFFECT_FIELD_A07336C2,
                ] {
                    if let Ok(Some(lval)) = script_expr::lvalue(field(&node.fields, dst)) {
                        self.write(source_key(id, lval), val.clone())?;
                    }
                }
            }
        }
        Ok(())
    }

    pub(in crate::script_init) fn set_move_request(
        &mut self,
        key: StateKey,
        destination: [f64; 3],
        speed: f64,
    ) {
        let max_axis = MAX_MOVEMENT_AXIS;
        if speed > 0.0
            && speed <= max_axis
            && destination
                .iter()
                .all(|&axis| (-max_axis..=max_axis).contains(&axis))
        {
            if let Some(state) = self.state_mut(key) {
                state.kind = StateKind::MoveTo {
                    movement: Some((destination, speed)),
                };
            }
        }
    }
}
