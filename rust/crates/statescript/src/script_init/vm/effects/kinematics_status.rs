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
        let radius = self
            .evaluate(id, node, field(&node.fields, "m_radius"), None)
            .and_then(pool_number)
            .filter(|r| r.is_finite() && *r > 0.0)
            .unwrap_or(6.0);
        static ANY_FILTER: std::sync::LazyLock<Json> =
            std::sync::LazyLock::new(|| serde_json::json!({ "m_66747E7D": 0, "m_89831602": 0 }));
        let targets = self
            .world
            .tracked_targets(site, 0, center, radius, &ANY_FILTER)
            .unwrap_or_default();
        // `STU_B5C87F3D` (shared Quick Melee `0043:24` breakable cone) uses `m_C33731A1`
        // as an INPUT variable (damage = var[476] = 30), NOT an output array! Overwriting
        // `m_C33731A1` with `Value::Array` corrupted `var[476]` and crashed `0043:10`.
        if node.class == "STU_B5C87F3D" {
            self.world.break_breakables_in_sphere(site, center, radius);
        } else if let Ok(Some(out_var)) = script_expr::lvalue(field(&node.fields, "m_C33731A1")) {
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
        let radius_hint = self
            .evaluate(id, node, field(&node.fields, "m_radius"), None)
            .and_then(pool_number)
            .filter(|r| r.is_finite() && *r > 0.0)
            .unwrap_or(4.0)
            .clamp(0.25, 40.0);
        if let Some(c) = match self.evaluate(id, node, field(&node.fields, "m_position"), None) {
            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => Some(v),
            Some(Value::Entity(e)) if script_expr::valid_entity(e) => self.world.position(e),
            _ => self.world.position(site.entity),
        } {
            self.world.break_breakables_in_sphere(site, c, radius_hint);
        }
        // Static room geometry has no dynamic rigid bodies. Actor knockback is
        // authored separately through ModifyHealth on the same landing.
        if self.world.has_dynamic_map_rigid_bodies(site) == Some(false) {
            return Ok(());
        }
        // A missing dynamic operand must not turn into a hit at the origin
        // or a radial push in place of a directed one.
        let dynamic = self.world.admits_dynamic_physics_explosion(site);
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
        let radius = self
            .evaluate(id, node, field(&node.fields, "m_radius"), None)
            .and_then(pool_number)
            .filter(|r| r.is_finite() && *r > 0.0);
        if dynamic && radius.is_none() {
            return Ok(());
        }
        let radius = radius.unwrap_or(4.0).clamp(0.25, 40.0);
        let mut scalar = |name| {
            let raw = field(&node.fields, name);
            self.evaluate(id, node, raw, None)
                .and_then(pool_number)
                .filter(|v| v.is_finite())
                .or_else(|| (!dynamic || raw.is_null()).then_some(0.0))
        };
        let (Some(impulse), Some(strength)) = (scalar("m_65438EEB"), scalar("m_6EFD110C")) else {
            return Ok(());
        };
        let direction = match self.evaluate(id, node, field(&node.fields, "m_direction"), None) {
            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => Some(v),
            _ if dynamic && !field(&node.fields, "m_direction").is_null() => return Ok(()),
            _ => None,
        };
        let _ = self.world.apply_physics_explosion(
            site,
            PhysicsExplosion {
                center,
                radius,
                direction,
                strength,
                impulse,
            },
        );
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
        if node.class == "STU_550D0C5C"
            && field(&node.fields, "m_C41A9BE2")
                .get("$")
                .and_then(Json::as_str)
                == Some("STU_E2DB5B06")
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
                self.follow(id, node, "m_C41A9BE2", Some(key), 0)?;
            } else if new_count == 0 {
                self.follow(id, node, "m_0647CAD7", Some(key), 0)?;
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
                .body_eye_position(e)
                .or_else(|| self.world.position(e))
                .unwrap_or([0.0; 3]),
            _ => self
                .world
                .body_eye_position(site.entity)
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
                        .authored_forward(site.entity)
                        .unwrap_or([0.0, 0.0, 1.0])
                }
            }
            _ => self
                .world
                .authored_forward(site.entity)
                .or_else(|| self.world.forward(site.entity))
                .unwrap_or([0.0, 0.0, 1.0]),
        };
        let range = ["m_range", "m_distance", "m_maxDistance", "m_244723D6"]
            .iter()
            .find_map(|f| {
                self.evaluate(id, node, field(&node.fields, f), None)
                    .and_then(pool_number)
            })
            .filter(|r| r.is_finite() && *r > 0.0)
            .unwrap_or(100.0)
            .clamp(0.25, 250.0);
        let hit = self
            .world
            .spatial_ray_cast(site, self.machine.frame, origin, direction, range)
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
        if node.class == "STU_85124386"
            && (script_expr::native_shape(source, "STU_111DA905", Some("m_81A364DE"))
                || script_expr::native_shape(source, "STU_5718C1F7", Some("m_56B8547E")))
        {
            let entity_field = if source.get("$").and_then(Json::as_str) == Some("STU_5718C1F7") {
                "m_56B8547E"
            } else {
                "m_81A364DE"
            };
            if let Some(Value::Entity(entity)) = self.creation_scalar(
                id,
                node,
                field(source, entity_field),
                Value::Entity(site.entity),
            )? {
                if let Some(output) = script_expr::lvalue(field(&node.fields, "m_B049E822"))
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
            "m_3E3E203A",
            "m_FB9FD621",
            "m_source",
            "m_50D63347",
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
        if node.class == "STU_9932D728" {
            static ANY_BEAM_FILTER: std::sync::LazyLock<Json> = std::sync::LazyLock::new(
                || serde_json::json!({ "m_66747E7D": 0, "m_89831602": 0 }),
            );
            let origin = self
                .world
                .body_eye_position(site.entity)
                .or_else(|| self.world.position(site.entity));
            let dir = self
                .world
                .authored_forward(site.entity)
                .or_else(|| self.world.forward(site.entity));
            if let Some(contact) = self.world.generic_beam_contact(
                site,
                origin,
                dir,
                Some(20.0),
                0.45,
                &ANY_BEAM_FILTER,
            ) {
                if let Some(e) = contact.entity {
                    target = e;
                    if let Ok(Some(out_var)) =
                        script_expr::lvalue(field(&node.fields, "m_D4E290F3"))
                    {
                        self.write(source_key(id, out_var), Value::Entity(e))?;
                    }
                }
            }
        }
        // `STU_85124386` binds `m_B049E822` to source/self if lvalue.
        if node.class == "STU_85124386" {
            if let Ok(Some(out_var)) = script_expr::lvalue(field(&node.fields, "m_B049E822")) {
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
        if target != 0 && target != site.entity && self.world.entity_exists(target) == Some(false) {
            self.post(id, Event::Finish(key.raw))?;
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_modifier_control(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        // Evaluate authored scale/parameter fields so watched dependencies stay live.
        for fname in [
            "m_69A20070",
            "m_10705336",
            "m_9A86AC74",
            "m_865D75D0",
            "m_90C89D90",
            "m_1A18950A",
        ] {
            let f = field(&node.fields, fname);
            if !f.is_null() {
                let _ = self.evaluate(id, node, f, None);
            }
        }
        if node.class == "STU_E3C424E1" {
            let block_a = self
                .evaluate(id, node, field(&node.fields, "m_8A043AB4"), None)
                .is_some_and(|v| truthy(&v));
            let block_b = self
                .evaluate(id, node, field(&node.fields, "m_C0D9CA3F"), None)
                .is_some_and(|v| truthy(&v));
            if block_a || block_b {
                if let Some(state) = self.state_mut(key) {
                    state.kind = StateKind::ModifierControl { blocks_input: true };
                }
                self.machine.control_blocked = true;
            }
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
            .evaluate(id, node, field(&node.fields, "m_F4669F53"), None)
            .is_some_and(|v| truthy(&v));
        let vertical_clearance = self
            .evaluate(id, node, field(&node.fields, "m_1A76C130"), None)
            .and_then(pool_number)
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(0.0);
        let offset = match self.evaluate(id, node, field(&node.fields, "m_4AB67781"), None) {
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
        let read = |name: &str, host: &mut Self| {
            host.evaluate(id, node, field(&node.fields, name), None)
                .and_then(pool_number)
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or(0.0)
        };
        let cfg = crate::script_init::YawSteerConfig {
            max_rate_deg: read("m_6716919E", self),
            accel_deg: read("m_34A1CCB7", self),
            decel_deg: read("m_717EAFE7", self),
        };
        if let Some(state) = self.state_mut(key) {
            state.kind = StateKind::YawSteer(cfg);
        }
        if let Ok(Some(out_var)) = script_expr::lvalue(field(&node.fields, "m_9F17FE89")) {
            let _ = self.write(source_key(id, out_var), Value::Float(0.0));
        }
        Ok(())
    }

    pub(in crate::script_init) fn begin_kinematics_control(
        &mut self,
        key: StateKey,
        node: &Node,
        mode: u8,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        match mode {
            1 => {
                // `STU_C1BA7545`: 3D Free Flight (Mercy Valkyrie / Echo Flight / Sigma Flux)
                let speed_scale = self
                    .evaluate(id, node, field(&node.fields, "m_2166C07A"), None)
                    .and_then(pool_number)
                    .filter(|s| s.is_finite() && *s > 0.1)
                    .map(|s| {
                        if s > 3.5 {
                            (s / 5.5).clamp(0.5, 2.5)
                        } else {
                            s.clamp(0.5, 2.5)
                        }
                    })
                    .unwrap_or(1.35);
                self.machine.movement_modifiers.insert(
                    ModifierKey {
                        instance: id,
                        state: key.raw,
                        slot: 0,
                    },
                    Modifier {
                        index: SPEED_SLOT,
                        operation: Operation::Multiply,
                        value: narrow(speed_scale),
                        priority: 0.0,
                    },
                );
                self.register_tick(key, self.machine.now_ms);
            }
            2 => {
                // `STU_582E0D5F`: 3rd-person camera offset/orbit state (e.g. Wrecking Ball Roll
                // `1203:STU_582E0D5F`, Reinhardt Shield, Brigitte Shield) — client-side camera
                // framing only; must NOT alter movement speed.
            }
            3 => {
                // `STU_FBFF5DE7`: Wall-collision detector during Charge / Rocket Punch / Wall-Slam.
                // Initialize output boolean (`m_26DA7CF8`) to false on entry so stale hits do not leak.
                if let Ok(Some(output)) = script_expr::lvalue(field(&node.fields, "m_26DA7CF8")) {
                    let _ = self.write(source_key(id, output), Value::Bool(false));
                }
                self.tick_kinematics_control(key, node, 3)?;
                self.register_tick(key, self.machine.now_ms);
            }
            4 => {
                // `STU_4773DA56`: Client-replicated pose/camera registration state during Charge /
                // Rocket Punch dash. Its lifetime is owned by the graph's state group (`m_0B1AA8CA`).
            }
            6 => {
                // `STU_54A1A6B6`: Wall-vault / double-jump impulse (Hanzo / Genji)
                let mag = self
                    .evaluate(id, node, field(&node.fields, "m_B4B3486A"), None)
                    .and_then(pool_number)
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .unwrap_or(6.5)
                    .clamp(1.0, 22.0);
                let dir = match self.evaluate(id, node, field(&node.fields, "m_5CF4834B"), None) {
                    Some(Value::Vector(v))
                        if v.iter().all(|c| c.is_finite()) && v.iter().any(|c| c.abs() > 1e-3) =>
                    {
                        v
                    }
                    _ => [0.0, 1.0, 0.0],
                };
                let len = dir[0].hypot(dir[1]).hypot(dir[2]).max(1e-4);
                let vec = [
                    dir[0] / len * mag,
                    (dir[1] / len * mag).max(mag * 0.5),
                    dir[2] / len * mag,
                ];
                let _ = self.world.apply_velocity_ops(
                    site,
                    self.machine.frame,
                    &[crate::script_init::VelocityOp::AddVector(vec)],
                );
            }
            7 => {
                // `STU_EF4C12FB`: Directional dash / glide
                let speed = self
                    .evaluate(id, node, field(&node.fields, "m_speed"), None)
                    .and_then(pool_number)
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .unwrap_or(14.0)
                    .clamp(1.0, 35.0);
                let dir = match self.evaluate(id, node, field(&node.fields, "m_direction"), None) {
                    Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => v,
                    _ => self
                        .world
                        .authored_forward(site.entity)
                        .unwrap_or([0.0, 0.0, 1.0]),
                };
                let len = dir[0].hypot(dir[1]).hypot(dir[2]).max(1e-4);
                let vel = [
                    dir[0] / len * speed,
                    dir[1] / len * speed,
                    dir[2] / len * speed,
                ];
                let op = if (dir[1] / len).abs() <= 1e-4 {
                    crate::script_init::VelocityOp::SetHorizontalVector([vel[0], vel[2]])
                } else {
                    crate::script_init::VelocityOp::SetVector(vel)
                };
                let _ = self
                    .world
                    .apply_velocity_ops(site, self.machine.frame, &[op]);
                self.register_tick(key, self.machine.now_ms);
            }
            _ => {
                // `STU_6154B909` (Meteor Strike `0x0C51:70` sky targeting) vs
                // `STU_D09BD154` / `STU_1E356736` (Seismic Slam / Air arc control)
                let _ = self.evaluate(id, node, field(&node.fields, "m_4999D53A"), None);
                let _ = self.evaluate(id, node, field(&node.fields, "m_62F6795F"), None);
                if node.class == "STU_6154B909" {
                    let min_y = self
                        .evaluate(id, node, field(&node.fields, "m_2A7E6E17"), None)
                        .and_then(pool_number)
                        .filter(|v| v.is_finite())
                        .unwrap_or(-1000.0);
                    let stay_under_roof =
                        match self.evaluate(id, node, field(&node.fields, "m_4999D53A"), None) {
                            Some(Value::Bool(b)) => b,
                            Some(Value::Integer(i)) => i != 0,
                            Some(Value::Float(f)) => f > 0.5,
                            _ => true,
                        };
                    let max_climb_height = self
                        .evaluate(id, node, field(&node.fields, "m_62F6795F"), None)
                        .and_then(pool_number)
                        .filter(|v| v.is_finite() && *v > 0.0)
                        .unwrap_or(6.0);
                    let _ = self.world.set_surface_target_mode(
                        site,
                        Some(crate::script_init::SurfaceTargetMode {
                            min_y,
                            stay_under_roof,
                            max_climb_height,
                        }),
                    );
                    self.register_tick(key, self.machine.now_ms);
                } else {
                    let target_pt =
                        match self.evaluate(id, node, field(&node.fields, "m_2A7E6E17"), None) {
                            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => Some(v),
                            _ => None,
                        };
                    let pos = self.world.position(site.entity);
                    let dir = target_pt
                        .zip(pos)
                        .and_then(|(dst, src)| {
                            let dx = dst[0] - src[0];
                            let dz = dst[2] - src[2];
                            let hlen = dx.hypot(dz);
                            (hlen > 0.25).then_some([dx / hlen, dst[1] - src[1], dz / hlen])
                        })
                        .or_else(|| self.world.authored_forward(site.entity))
                        .or_else(|| self.world.forward(site.entity))
                        .unwrap_or([0.0, 0.0, 1.0]);
                    let hlen = dir[0].hypot(dir[2]).max(1e-4);
                    let airborne = self
                        .world
                        .movement_sample(site)
                        .is_some_and(|sample| sample.air_ticks > 0);
                    let vel = if airborne {
                        [dir[0] / hlen * 18.0, -13.5, dir[2] / hlen * 18.0]
                    } else {
                        [dir[0] / hlen * 15.0, 6.2, dir[2] / hlen * 15.0]
                    };
                    let _ = self.world.apply_velocity_ops(
                        site,
                        self.machine.frame,
                        &[crate::script_init::VelocityOp::SetVector(vel)],
                    );
                    self.register_tick(key, self.machine.now_ms);
                }
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn tick_kinematics_control(
        &mut self,
        key: StateKey,
        node: &Node,
        mode: u8,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        match mode {
            1 => {
                // 3D Flight vertical control: Jump rises, Crouch descends, otherwise hover cleanly.
                // Preserve initial upward launch boost during the first 350ms when neither
                // Jump nor Crouch is held.
                let buttons = self.machine.command_buttons;
                let elapsed_ms = self
                    .state(key)
                    .map_or(0, |s| self.machine.now_ms.saturating_sub(s.start_ms));
                let vy = if buttons & 0x0040 != 0 {
                    Some(6.5)
                } else if buttons & 0x0080 != 0 {
                    Some(-6.5)
                } else if elapsed_ms >= 350 {
                    Some(0.0)
                } else {
                    None
                };
                if let Some(vy) = vy {
                    let _ = self.world.apply_velocity_ops(
                        site,
                        self.machine.frame,
                        &[crate::script_init::VelocityOp::SetSpeed {
                            axis: crate::script_init::VelocityAxis::Vertical,
                            value: vy,
                        }],
                    );
                }
            }
            3 => {
                // `STU_FBFF5DE7`: Wall-collision detector (`m_B1003775` travel direction,
                // `m_3A5CB679` probe distance, `m_87A4D0AD` max wall normal angle in degrees,
                // `m_26DA7CF8` boolean output variable such as local var 559 on Rocket Punch).
                let max_angle_deg = self
                    .evaluate(id, node, field(&node.fields, "m_87A4D0AD"), None)
                    .and_then(pool_number)
                    .filter(|a| a.is_finite() && *a > 0.0)
                    .unwrap_or(45.0)
                    .clamp(5.0, 89.0);
                let probe_dist = self
                    .evaluate(id, node, field(&node.fields, "m_3A5CB679"), None)
                    .and_then(pool_number)
                    .filter(|d| d.is_finite() && *d > 0.0)
                    .unwrap_or(1.0)
                    .clamp(0.35, 6.0);
                let dir = match self.evaluate(id, node, field(&node.fields, "m_B1003775"), None) {
                    Some(Value::Vector(v))
                        if v.iter().all(|c| c.is_finite()) && v[0].hypot(v[2]) > 1e-4 =>
                    {
                        Some(v)
                    }
                    _ => self
                        .world
                        .forward(site.entity)
                        .or_else(|| self.world.authored_forward(site.entity)),
                };
                let mut wall_hit = false;
                if let (Some(pos), Some(fwd)) = (self.world.position(site.entity), dir) {
                    let hlen = fwd[0].hypot(fwd[2]);
                    if hlen > 1e-4 {
                        let unit = [fwd[0] / hlen, 0.0, fwd[2] / hlen];
                        let geom = self.world.hook_pull_geometry(site);
                        let radius = geom.map_or(0.5, |g| g.radius);
                        let step_h = geom.map_or(0.55, |g| g.step_down.clamp(0.35, 0.65));
                        let eff_dist = if probe_dist < radius {
                            radius + 0.25
                        } else {
                            probe_dist
                        };
                        let origin = [pos[0], pos[1] + 0.8, pos[2]];
                        if let Some(Some(hit)) = self.world.spatial_ray_cast(
                            site,
                            self.machine.frame,
                            origin,
                            unit,
                            eff_dist,
                        ) {
                            let nhlen = hit.normal[0].hypot(hit.normal[2]);
                            if hit.normal[1] < 0.45 && nhlen > 1e-4 {
                                let cos_inc =
                                    -(unit[0] * hit.normal[0] + unit[2] * hit.normal[2]) / nhlen;
                                if cos_inc >= max_angle_deg.to_radians().cos() {
                                    // Low curbs (<= step_h) are stepped over; taller walls trigger slam.
                                    let curb = [pos[0], pos[1] + step_h + 0.1, pos[2]];
                                    let step_clear = self
                                        .world
                                        .spatial_ray_cast(
                                            site,
                                            self.machine.frame,
                                            curb,
                                            unit,
                                            eff_dist,
                                        )
                                        .flatten()
                                        .is_none();
                                    if !step_clear {
                                        wall_hit = true;
                                    }
                                }
                            }
                        }
                    }
                }
                if let Ok(Some(output)) = script_expr::lvalue(field(&node.fields, "m_26DA7CF8")) {
                    let _ = self.write(source_key(id, output), Value::Bool(wall_hit));
                }
            }
            4 => {
                // `STU_4773DA56`: Client-replicated dash camera/pose registration state.
            }
            7 => {
                // Sustained directional dash
                if let Some(Value::Vector(dir)) =
                    self.evaluate(id, node, field(&node.fields, "m_direction"), None)
                {
                    let speed = self
                        .evaluate(id, node, field(&node.fields, "m_speed"), None)
                        .and_then(pool_number)
                        .filter(|v| v.is_finite() && *v > 0.0)
                        .unwrap_or(14.0)
                        .clamp(1.0, 35.0);
                    let len = dir[0].hypot(dir[1]).hypot(dir[2]).max(1e-4);
                    let vel = [
                        dir[0] / len * speed,
                        dir[1] / len * speed,
                        dir[2] / len * speed,
                    ];
                    let _ = self.world.apply_velocity_ops(
                        site,
                        self.machine.frame,
                        &[crate::script_init::VelocityOp::SetVector(vel)],
                    );
                }
            }
            _ => {
                if node.class == "STU_6154B909" {
                    let min_y = self
                        .evaluate(id, node, field(&node.fields, "m_2A7E6E17"), None)
                        .and_then(pool_number)
                        .filter(|v| v.is_finite())
                        .unwrap_or(-1000.0);
                    let stay_under_roof =
                        match self.evaluate(id, node, field(&node.fields, "m_4999D53A"), None) {
                            Some(Value::Bool(b)) => b,
                            Some(Value::Integer(i)) => i != 0,
                            Some(Value::Float(f)) => f > 0.5,
                            _ => true,
                        };
                    let max_climb_height = self
                        .evaluate(id, node, field(&node.fields, "m_62F6795F"), None)
                        .and_then(pool_number)
                        .filter(|v| v.is_finite() && *v > 0.0)
                        .unwrap_or(6.0);
                    let _ = self.world.set_surface_target_mode(
                        site,
                        Some(crate::script_init::SurfaceTargetMode {
                            min_y,
                            stay_under_roof,
                            max_climb_height,
                        }),
                    );
                    return Ok(());
                }
                // Seismic Slam / Air arc control: steer forward and finish on ground contact.
                let target_pt =
                    match self.evaluate(id, node, field(&node.fields, "m_2A7E6E17"), None) {
                        Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => Some(v),
                        _ => None,
                    };
                let pos = self.world.position(site.entity);
                let target_dist = target_pt
                    .zip(pos)
                    .map(|(dst, src)| (dst[0] - src[0]).hypot(dst[2] - src[2]));
                let reached_target = target_dist.is_some_and(|d| d <= 0.75);
                let dir = target_pt
                    .zip(pos)
                    .and_then(|(dst, src)| {
                        let dx = dst[0] - src[0];
                        let dz = dst[2] - src[2];
                        let hlen = dx.hypot(dz);
                        (hlen > 0.25).then_some([dx / hlen, 0.0, dz / hlen])
                    })
                    .or_else(|| self.world.forward(site.entity))
                    .or_else(|| self.world.authored_forward(site.entity))
                    .unwrap_or([0.0, 0.0, 1.0]);
                let hlen = dir[0].hypot(dir[2]).max(1e-4);
                let _ = self.world.apply_velocity_ops(
                    site,
                    self.machine.frame,
                    &[crate::script_init::VelocityOp::SetHorizontalVector(
                        if reached_target {
                            [0.0, 0.0]
                        } else {
                            [dir[0] / hlen * 14.5, dir[2] / hlen * 14.5]
                        },
                    )],
                );
                let started_ms = self
                    .state(key)
                    .map_or(self.machine.now_ms, |state| state.start_ms);
                let elapsed_ms = self.machine.now_ms.saturating_sub(started_ms);
                let grounded_now = self
                    .world
                    .movement_sample(site)
                    .is_some_and(|sample| sample.air_ticks == 0)
                    || pos.is_some_and(|p| {
                        self.world
                            .spatial_ray_cast(
                                site,
                                self.machine.frame,
                                [p[0], p[1] + 0.35, p[2]],
                                [0.0, -1.0, 0.0],
                                0.42,
                            )
                            .flatten()
                            .is_some()
                    });
                if (elapsed_ms >= 112 && (grounded_now || reached_target)) || elapsed_ms >= 1400 {
                    let _ = self.world.apply_velocity_ops(
                        site,
                        self.machine.frame,
                        &[crate::script_init::VelocityOp::SetHorizontalVector([
                            0.0, 0.0,
                        ])],
                    );
                    self.post(id, Event::Finish(key.raw))?;
                }
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_teleport_effect(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        if node.class == "STU_746F8777" {
            let dest = match self.evaluate(id, node, field(&node.fields, "m_AF774F7D"), None) {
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
                    let _ = self.world.queue_scripted_motion(
                        site,
                        frame,
                        crate::script_init::ScriptedMotion::Teleport(reloc),
                    );
                    // root teleports schedule Finish at their authored duration (104319 CA34CA).
                    if field(&node.fields, "m_0B1AA8CA").is_null() {
                        let duration = self
                            .evaluate(id, node, field(&node.fields, "m_2B98273A"), None)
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
            for fname in ["m_3024B8FC", "m_FCA24F07"] {
                let desc = field(&node.fields, fname);
                let eff = field(desc, "m_58D56DD4");
                if !eff.is_null() {
                    let _ = self.evaluate(id, node, eff, None);
                }
                let ent = field(desc, "m_3E3E203A");
                if !ent.is_null() {
                    let _ = self.evaluate(id, node, ent, None);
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
        let origin_entity = match self.evaluate(id, node, field(&node.fields, "m_56B8547E"), None) {
            Some(Value::Entity(e)) if script_expr::valid_entity(e) => e,
            _ => site.entity,
        };
        let offset = match self.evaluate(id, node, field(&node.fields, "m_BD631144"), None) {
            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => v,
            _ => [0.0; 3],
        };
        let radius = self
            .evaluate(id, node, field(&node.fields, "m_radius"), None)
            .or_else(|| self.evaluate(id, node, field(&node.fields, "m_21A537D3"), None))
            .and_then(pool_number)
            .filter(|r| r.is_finite() && *r > 0.0)
            .unwrap_or(3.0)
            .clamp(0.25, 30.0);
        static HOSTILE_PROX_FILTER: std::sync::LazyLock<Json> =
            std::sync::LazyLock::new(|| serde_json::json!({ "m_66747E7D": 2, "m_89831602": 1 }));
        let hits = self
            .world
            .tracked_targets(site, origin_entity, offset, radius, &HOSTILE_PROX_FILTER)
            .unwrap_or_default();
        let was_triggered = matches!(
            self.state(key).map(|s| s.kind),
            Some(StateKind::ProximityTrigger { triggered: true })
        );
        if let Some(&first) = hits.first() {
            if !was_triggered {
                if let Ok(Some(out_var)) = script_expr::lvalue(field(&node.fields, "m_CB6ABF9A")) {
                    self.write(source_key(id, out_var), Value::Entity(first))?;
                }
                if let Some(state) = self.state_mut(key) {
                    state.kind = StateKind::ProximityTrigger { triggered: true };
                }
                self.follow(id, node, "m_6C433538", Some(key), 0)?;
            }
        } else if was_triggered {
            if let Some(state) = self.state_mut(key) {
                state.kind = StateKind::ProximityTrigger { triggered: false };
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_entity_status(
        &mut self,
        key: StateKey,
        node: &Node,
        mode: u8,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        match mode {
            1 => {
                // `STU_C5D842D8`: Fortify / CC-immunity / `.03B` crit override status
                let enabled = field(&node.fields, "m_B3FF693E").is_null()
                    || self
                        .evaluate(id, node, field(&node.fields, "m_B3FF693E"), None)
                        .is_none_or(|v| truthy(&v));
                let critical_profile = enabled
                    .then(|| asset_guid(field(&node.fields, "m_D3F2EBDE")))
                    .flatten();
                let _ = self.world.set_combat_mod(
                    site,
                    Some(crate::script_init::CombatModEntry {
                        stat: 0,
                        multiplicative: true,
                        value: 1.0,
                        cc_immune: enabled,
                        critical_profile,
                    }),
                );
            }
            2 => {
                // `STU_B63ECEB8`: Contact-set entity link (Moira Biotic Grasp)
                let _ = self.evaluate(id, node, field(&node.fields, "m_CA7AB946"), None);
                self.register_tick(key, self.machine.now_ms);
            }
            3 => {
                // `STU_75C1D62C`: Dynamic value sync
                let val = self
                    .evaluate(id, node, field(&node.fields, "m_value"), None)
                    .or_else(|| self.evaluate(id, node, field(&node.fields, "m_814F8EC3"), None));
                if let (Some(v), Ok(Some(out_var))) =
                    (val, script_expr::lvalue(field(&node.fields, "m_D6968981")))
                {
                    self.write(source_key(id, out_var), v)?;
                }
            }
            _ => {
                // Evaluate authored target / scalar / dynamic inputs so watched links stay current.
                for fname in [
                    "m_target",
                    "m_BBBF2499",
                    "m_00D49978",
                    "m_D7AC2990",
                    "m_F2E6B51C",
                    "m_BD2A95EE",
                    "m_15C19570",
                    "m_F35B6FEA",
                ] {
                    let f = field(&node.fields, fname);
                    if !f.is_null() {
                        let _ = self.evaluate(id, node, f, None);
                    }
                }
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_ux_presenter(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        for fname in [
            "m_entityID",
            "m_58492C31",
            "m_F56F4985",
            "m_4777D5EE",
            "m_83DD0ED5",
            "m_45017CEA",
        ] {
            let f = field(&node.fields, fname);
            if !f.is_null() {
                let _ = self.evaluate(id, node, f, None);
            }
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
                        .or_else(|| obj.get("m_26E3B366"))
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
                for dst in ["m_26E3B366", "m_out_Var", "m_A07336C2"] {
                    if let Ok(Some(lval)) = script_expr::lvalue(field(&node.fields, dst)) {
                        self.write(source_key(id, lval), val.clone())?;
                    }
                }
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_hero_override(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        for fname in ["m_entity", "m_hero", "m_C16F72F6"] {
            let f = field(&node.fields, fname);
            if !f.is_null() {
                let _ = self.evaluate(id, node, f, None);
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_ai_tactic(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        for fname in [
            "m_89AABA94",
            "m_radius",
            "m_height",
            "m_AE1D56F0",
            "m_BE0AB214",
            "m_F4B6197E",
            "m_CA523921",
        ] {
            let f = field(&node.fields, fname);
            if !f.is_null() {
                let _ = self.evaluate(id, node, f, None);
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_field_driven_state(
        &mut self,
        key: StateKey,
        node: &Node,
        depth: usize,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        let generic_player = self.world.admits_generic_player_runtime(site);
        if let Some(msg) = node.game_message_id() {
            if let Some(params) = self.game_message_parameters(id, node)? {
                let _ = self.world.route_game_message(site, msg, &params);
            }
        }
        let target_entity = ["m_entity", "m_target"]
            .into_iter()
            .find_map(|fname| {
                let f = field(&node.fields, fname);
                if f.is_null() {
                    return None;
                }
                match self.evaluate(id, node, f, None) {
                    Some(Value::Entity(e)) if script_expr::valid_entity(e) => Some(e),
                    _ => None,
                }
            })
            .unwrap_or(site.entity);
        let val_cfg = field(&node.fields, "m_value");
        if !val_cfg.is_null() {
            if let Some(val) = self.evaluate(id, node, val_cfg, None) {
                for dst in ["m_out_Var", "m_26E3B366"] {
                    if let Ok(Some(lval)) = script_expr::lvalue(field(&node.fields, dst)) {
                        if target_entity == site.entity {
                            self.write(source_key(id, lval), val.clone())?;
                        } else if lval.scope == Scope::Entity {
                            let _ = self.world.write_foreign_entity_variable(
                                site,
                                target_entity,
                                lval.id,
                                val.clone(),
                            );
                        }
                    }
                }
            }
        }
        for fname in [
            "m_targets",
            "m_AC2333F7",
            "m_effect",
            "m_amount",
            "m_index",
            "m_priority",
        ] {
            let f = field(&node.fields, fname);
            if !f.is_null() {
                let _ = self.evaluate(id, node, f, None);
            }
        }
        let cond_cfg = field(&node.fields, "m_condition");
        if generic_player && !cond_cfg.is_null() {
            if let Some(cond) = self.evaluate(id, node, cond_cfg, Some(key)) {
                let plug_name = if script_expr::truthy(&cond) {
                    "m_truePlug"
                } else {
                    "m_falsePlug"
                };
                if node.links(plug_name).next().is_some() {
                    self.follow(id, node, plug_name, Some(key), depth)?;
                }
            }
        }
        // Arm authored duration timers when no parent-owned/position timer was already armed
        // and the state has an `m_onFinishedPlug` continuation.
        if generic_player
            && crate::script_init::shapes::parent_owned_graph_duration(node).is_none()
            && crate::script_init::shapes::timed_position_duration(node).is_none()
            && node.links("m_onFinishedPlug").next().is_some()
        {
            for dur_field in [
                "m_timeout",
                "m_duration",
                "m_length",
                "m_time",
                "m_playOverDuration",
            ] {
                let cfg = field(&node.fields, dur_field);
                if cfg.is_null() {
                    continue;
                }
                if let Some(secs) = self
                    .evaluate(id, node, cfg, None)
                    .and_then(pool_number)
                    .filter(|s| s.is_finite() && *s > 0.0 && *s < 2_147_483.0)
                {
                    let delay_ms = (secs * 1000.0).round() as u64;
                    if delay_ms > 0 {
                        self.post_after(id, delay_ms, Event::Timer(key.raw, 1))?;
                    }
                    break;
                }
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn run_retail_action(
        &mut self,
        id: u16,
        node: &Node,
        caller: Option<StateKey>,
        depth: usize,
        behavior: crate::script_init::vm::retail_catalog::RetailActionBehavior,
    ) -> Result<bool, InitFault> {
        use crate::script_init::vm::retail_catalog::RetailActionBehavior;
        let site = self.site(id, node);
        match behavior {
            RetailActionBehavior::RemoteSetVar => {
                // `STU_0BDBC7B2`: write `m_value` into `m_out_Var` on `m_entity` (or self).
                let target_entity =
                    match self.evaluate(id, node, field(&node.fields, "m_entity"), caller) {
                        Some(Value::Entity(e)) if script_expr::valid_entity(e) => e,
                        _ => site.entity,
                    };
                if let Some(val) = self.evaluate(id, node, field(&node.fields, "m_value"), caller) {
                    if let Ok(Some(out_var)) = script_expr::lvalue(field(&node.fields, "m_out_Var"))
                    {
                        if target_entity == site.entity {
                            self.write(source_key(id, out_var), val)?;
                        } else if out_var.scope == Scope::Entity {
                            let _ = self.world.write_foreign_entity_variable(
                                site,
                                target_entity,
                                out_var.id,
                                val,
                            );
                        }
                    }
                }
            }
            RetailActionBehavior::SendGameMessage => {
                // `STU_1470EF32` / message-bearing actions: dispatch authored GameMessage + params.
                if let Some(msg) = node.game_message_id() {
                    if let Some(params) = self.game_message_parameters(id, node)? {
                        let _ = self.world.route_game_message(site, msg, &params);
                        let _ = self.machine.queue_entries_from(
                            self.graphs,
                            None,
                            Some(site.entity),
                            msg,
                            params,
                            self.machine.now_ms,
                        )?;
                    }
                }
            }
            RetailActionBehavior::EffectTrigger => {
                // `STU_E0687628`: evaluate effect asset & emit contact effect if targets resolve.
                let effect_guid = self
                    .evaluate(id, node, field(&node.fields, "m_AC2333F7"), caller)
                    .or_else(|| self.evaluate(id, node, field(&node.fields, "m_effect"), caller))
                    .and_then(|v| match v {
                        Value::Asset(g) if g != 0 => Some(g),
                        _ => None,
                    });
                if let Some(guid) = effect_guid {
                    let targets =
                        match self.evaluate(id, node, field(&node.fields, "m_targets"), caller) {
                            Some(Value::Array(items)) => items
                                .into_iter()
                                .filter_map(|v| match v {
                                    Value::Entity(e) if script_expr::valid_entity(e) => Some(e),
                                    _ => None,
                                })
                                .collect(),
                            Some(Value::Entity(e)) if script_expr::valid_entity(e) => vec![e],
                            _ => vec![site.entity],
                        };
                    let _ = self
                        .world
                        .emit_contact_effect(site, site.entity, guid, &targets);
                }
            }
            RetailActionBehavior::EntityCommand => {
                // Evaluate target entity / team / slot / value fields.
                for fname in [
                    "m_targets",
                    "m_entityID",
                    "m_entity",
                    "m_target",
                    "m_67465E75",
                    "m_slot",
                    "m_value",
                ] {
                    let f = field(&node.fields, fname);
                    if !f.is_null() {
                        let _ = self.evaluate(id, node, f, caller);
                    }
                }
            }
            RetailActionBehavior::FieldDrivenAction => {
                // Introspect generic authored fields: write `m_out_Var`/`m_value`, branch `m_condition`.
                let val_cfg = field(&node.fields, "m_value");
                if !val_cfg.is_null() {
                    if let Some(val) = self.evaluate(id, node, val_cfg, caller) {
                        for dst in ["m_out_Var", "m_26E3B366"] {
                            if let Ok(Some(lval)) = script_expr::lvalue(field(&node.fields, dst)) {
                                self.write(source_key(id, lval), val.clone())?;
                            }
                        }
                    }
                }
                let cond_cfg = field(&node.fields, "m_condition");
                if !cond_cfg.is_null() {
                    if let Some(cond) = self.evaluate(id, node, cond_cfg, caller) {
                        let branch = if truthy(&cond) {
                            "m_truePlug"
                        } else {
                            "m_falsePlug"
                        };
                        self.follow(id, node, branch, caller, depth)?;
                    }
                }
            }
        }
        self.follow(id, node, "m_outPlug", caller, depth)?;
        Ok(true)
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

pub(super) fn adjust_timed_move_destination(position: [f64; 3], destination: &mut [f64; 3]) {
    if destination[1] <= position[1] + 0.8 {
        return;
    }
    let dx = destination[0] - position[0];
    let dz = destination[2] - position[2];
    let hdist = dx.hypot(dz);
    if hdist > 0.65 {
        let pull = 0.5 / hdist;
        destination[0] -= dx * pull;
        destination[2] -= dz * pull;
    }
    destination[1] -= 1.4;
}

pub(in crate::script_init) fn apply_move_to_surface_offset(
    vm: &mut Vm<'_, '_, '_>,
    key: StateKey,
    node: &Node,
    destination: &mut [f64; 3],
) {
    let normal_cfg = field(&node.fields, "m_7183E9CE");
    let offset_cfg = field(&node.fields, "m_86EA271E");
    if normal_cfg.is_null() || offset_cfg.is_null() {
        return;
    }
    let Some(Value::Vector(normal)) = vm.evaluate(key.instance, node, normal_cfg, None) else {
        return;
    };
    let Some(offset) = vm
        .evaluate(key.instance, node, offset_cfg, None)
        .and_then(pool_number)
        .filter(|o| o.is_finite() && *o > 0.0)
    else {
        return;
    };
    let len = normal[0].hypot(normal[1]).hypot(normal[2]);
    if !len.is_finite() || len <= 1e-4 {
        return;
    }
    let [nx, ny, nz] = normal.map(|c| c / len);
    destination[0] += nx * offset;
    destination[2] += nz * offset;
    let site = vm.site(key.instance, node);
    if let Some(pos) = vm.world.position(site.entity) {
        if destination[1] > pos[1] + 0.8 {
            destination[1] -= offset.clamp(0.5, 1.4);
        } else if ny.abs() > 1e-4 {
            destination[1] += ny * offset;
        }
    }
}
