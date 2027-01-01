use super::*;

impl<'graph, 'world, 'machine> Vm<'graph, 'world, 'machine> {
    #[inline(never)]
    pub(in crate::script_init) fn begin_free_flight(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        if let Some(speed_scale) = self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_2166C07A),
                None,
            )
            .and_then(pool_number)
            .filter(|s| s.is_finite() && *s > 0.0)
        {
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
        }
        self.register_tick(key, self.machine.now_ms);
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn tick_free_flight(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        let vertical_speed = self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_7E678A84),
                None,
            )
            .and_then(pool_number)
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or_else(|| {
                // `STU_C1BA7545` in 104319 omits `m_7E678A84`; derive vertical flight speed
                // from the active movement speed multiplier applied on flight begin.
                let mult = self
                    .machine
                    .movement_modifiers
                    .get(&ModifierKey {
                        instance: id,
                        state: key.raw,
                        slot: 0,
                    })
                    .map_or(1.0, |m| m.value);
                (5.5 * mult).max(5.5)
            });
        let rise = self.effective_button_held(crate::script_runtime::LOGICAL_BUTTON_JUMP);
        let descend = self.effective_button_held(12);
        let elapsed_ms = self
            .state(key)
            .map_or(0, |s| self.machine.now_ms.saturating_sub(s.start_ms));
        let vy = if rise && !descend {
            Some(vertical_speed)
        } else if descend && !rise {
            Some(-vertical_speed)
        } else if elapsed_ms >= 350 {
            Some(0.0)
        } else {
            None
        };
        if let Some(vy) = vy {
            if !{
                let __arg1 = self.machine.frame;
                self.world.movement_mut().is_some_and(|__w| {
                    __w.apply_velocity_ops(
                        site,
                        __arg1,
                        &[crate::script_init::VelocityOp::SetSpeed {
                            axis: crate::script_init::VelocityAxis::Vertical,
                            value: vy,
                        }],
                    )
                })
            } {
                self.report(site, Issue::UnsupportedField("velocity ops service"));
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_wall_collision_detector(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        if let Ok(Some(output)) = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::EFFECT_FIELD_26DA7CF8,
        )) {
            self.write(source_key(id, output), Value::Bool(false))?;
        }
        self.tick_wall_collision_detector(key, node)?;
        self.register_tick(key, self.machine.now_ms);
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn tick_wall_collision_detector(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        let Some(max_angle_deg) = self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_87A4D0AD),
                None,
            )
            .and_then(pool_number)
            .filter(|a| a.is_finite() && *a > 0.0 && *a < 90.0)
        else {
            return Ok(());
        };
        let Some(probe_dist) = self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_3A5CB679),
                None,
            )
            .and_then(pool_number)
            .filter(|d| d.is_finite() && *d > 0.0)
        else {
            return Ok(());
        };
        let dir = match self.evaluate(
            id,
            node,
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_B1003775),
            None,
        ) {
            Some(Value::Vector(v))
                if v.iter().all(|c| c.is_finite()) && v[0].hypot(v[2]) > 1e-4 =>
            {
                Some(v)
            }
            _ => self
                .world
                .movement()
                .and_then(|__w| __w.forward(site.entity))
                .or_else(|| {
                    self.world
                        .movement()
                        .and_then(|__w| __w.authored_forward(site.entity))
                }),
        };
        let mut wall_hit = false;
        if let (Some(pos), Some(fwd), Some(geom)) = (
            self.world.position(site.entity),
            dir,
            self.world
                .movement()
                .and_then(|__w| __w.hook_pull_geometry(site)),
        ) {
            let hlen = fwd[0].hypot(fwd[2]);
            if hlen > 1e-4 {
                let unit = [fwd[0] / hlen, 0.0, fwd[2] / hlen];
                let eff_dist = probe_dist.max(geom.radius);
                let origin = [
                    pos[0],
                    pos[1] + geom.step_down.max(0.0) + geom.radius + geom.segment * 0.5,
                    pos[2],
                ];
                if let Some(Some(hit)) = {
                    let __arg1 = self.machine.frame;
                    self.world
                        .spatial()
                        .and_then(|__w| __w.spatial_ray_cast(site, __arg1, origin, unit, eff_dist))
                } {
                    let nhlen = hit.normal[0].hypot(hit.normal[2]);
                    if hit.normal[1] < 0.45 && nhlen > 1e-4 {
                        let cos_inc = -(unit[0] * hit.normal[0] + unit[2] * hit.normal[2]) / nhlen;
                        if cos_inc >= max_angle_deg.to_radians().cos() {
                            wall_hit = true;
                        }
                    }
                }
            }
        }
        if let Ok(Some(output)) = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::EFFECT_FIELD_26DA7CF8,
        )) {
            self.write(source_key(id, output), Value::Bool(wall_hit))?;
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_directional_dash(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        self.apply_directional_dash(key, node)?;
        self.register_tick(key, self.machine.now_ms);
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn apply_directional_dash(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        let Some(speed) = self
            .evaluate(id, node, field(&node.fields, "m_speed"), None)
            .and_then(pool_number)
            .filter(|v| v.is_finite() && *v > 0.0)
        else {
            return Ok(());
        };
        let Some(dir) = (match self.evaluate(id, node, field(&node.fields, "m_direction"), None) {
            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => Some(v),
            _ => self
                .world
                .movement()
                .and_then(|__w| __w.authored_forward(site.entity)),
        }) else {
            return Ok(());
        };
        let len = dir[0].hypot(dir[1]).hypot(dir[2]);
        if !len.is_finite() || len <= 1e-4 {
            return Ok(());
        }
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
        if !{
            let __arg1 = self.machine.frame;
            self.world
                .movement_mut()
                .is_some_and(|__w| __w.apply_velocity_ops(site, __arg1, &[op]))
        } {
            self.report(site, Issue::UnsupportedField("velocity ops service"));
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn refresh_surface_target_control(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        let Some(min_y) = self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_2A7E6E17),
                None,
            )
            .and_then(pool_number)
            .filter(|v| v.is_finite())
        else {
            return Ok(());
        };
        let stay_under_roof = match self.evaluate(
            id,
            node,
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_4999D53A),
            None,
        ) {
            Some(Value::Bool(b)) => b,
            Some(Value::Integer(i)) => i != 0,
            Some(Value::Float(f)) => f > 0.5,
            _ => false,
        };
        let max_climb_height = self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_62F6795F),
                None,
            )
            .and_then(pool_number)
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(0.0);
        if !self.world.movement_mut().is_some_and(|__w| {
            __w.set_surface_target_mode(
                site,
                Some(crate::script_init::SurfaceTargetMode {
                    min_y,
                    stay_under_roof,
                    max_climb_height,
                }),
            )
        }) {
            self.report(site, Issue::UnsupportedField("surface target mode service"));
        }
        self.register_tick(key, self.machine.now_ms);
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn tick_motion_curve_control(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        let grounded_now = self
            .world
            .movement()
            .and_then(|__w| __w.movement_sample(site))
            .is_some_and(|sample| sample.air_ticks == 0);
        if grounded_now {
            self.post(id, Event::Finish(key.raw))?;
            return Ok(());
        }
        let target_pt = match self.evaluate(
            id,
            node,
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_2A7E6E17),
            None,
        ) {
            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => Some(v),
            _ => None,
        };
        if let (Some(dst), Some(src), Some(speed)) = (
            target_pt,
            self.world.position(site.entity),
            self.evaluate(id, node, field(&node.fields, "m_speed"), None)
                .and_then(pool_number)
                .filter(|s| s.is_finite() && *s > 0.0),
        ) {
            let dx = dst[0] - src[0];
            let dz = dst[2] - src[2];
            let hlen = dx.hypot(dz);
            if hlen > 1e-3 {
                if !{
                    let __arg1 = self.machine.frame;
                    self.world.movement_mut().is_some_and(|__w| {
                        __w.apply_velocity_ops(
                            site,
                            __arg1,
                            &[crate::script_init::VelocityOp::SetHorizontalVector([
                                dx / hlen * speed,
                                dz / hlen * speed,
                            ])],
                        )
                    })
                } {
                    self.report(site, Issue::UnsupportedField("velocity ops service"));
                }
            } else {
                self.post(id, Event::Finish(key.raw))?;
            }
        }
        Ok(())
    }
}
