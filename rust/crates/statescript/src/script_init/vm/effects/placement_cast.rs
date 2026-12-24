//! Spatial placement cast states (`STU_6C7C71D8` wall wing-span, `STU_41484EE1`
//! vertical clearance, and point placement casts `STU_43DB06B1` / `STU_C3CA88AA`).

use super::*;

impl Vm<'_, '_, '_> {
    #[inline(never)]
    pub(in crate::script_init) fn refresh_placement_cast(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        if node.class == "STU_C3CA88AA" {
            return self.refresh_capsule_placement(key, node);
        }
        let id = key.instance;
        let site = self.site(id, node);
        let origin = match self.evaluate(id, node, field(&node.fields, "m_position"), None) {
            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => v,
            _ => self
                .world
                .body_eye_position(site.entity)
                .or_else(|| self.world.position(site.entity))
                .unwrap_or([0.0; 3]),
        };
        let direction = match self
            .evaluate(id, node, field(&node.fields, "m_direction"), None)
            .or_else(|| self.evaluate(id, node, field(&node.fields, "m_7BA28FCB"), None))
        {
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
        let now_valid = match node.class.as_str() {
            "STU_6C7C71D8" => {
                // Wall wing-span probe: `m_692B766F` = total flanking pillar count (e.g. 4),
                // `m_8CAE4EBD` = half-span distance, `m_182435FB` / `m_2B8E9543` = +dir / -dir float counts.
                let total_flanks = self
                    .evaluate(id, node, field(&node.fields, "m_692B766F"), None)
                    .and_then(pool_number)
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .unwrap_or(4.0);
                let half_max = (total_flanks * 0.5).max(1.0);
                let half_span = self
                    .evaluate(id, node, field(&node.fields, "m_8CAE4EBD"), None)
                    .and_then(pool_number)
                    .filter(|v| v.is_finite() && *v > 0.1)
                    .unwrap_or((half_max + 0.5) * 1.6);
                let probe_origin = [origin[0], origin[1] + 0.5, origin[2]];
                let pos_hit = self
                    .world
                    .spatial_ray_cast(site, self.machine.frame, probe_origin, direction, half_span)
                    .flatten();
                let neg_dir = [-direction[0], -direction[1], -direction[2]];
                let neg_hit = self
                    .world
                    .spatial_ray_cast(site, self.machine.frame, probe_origin, neg_dir, half_span)
                    .flatten();
                // Retail `STU_6C7C71D8` outputs unobstructed distance in meters along +dir / -dir
                // (graphs like Mei Ice Wall `0x622[62]/[63]` compare these against `1.5 * width` / `0.5 * width`).
                let pos_dist = pos_hit.map_or(half_span, |h| h.distance.clamp(0.0, half_span));
                let neg_dist = neg_hit.map_or(half_span, |h| h.distance.clamp(0.0, half_span));
                for (fname, val) in [
                    ("m_182435FB", Value::Float(pos_dist)),
                    ("m_2B8E9543", Value::Float(neg_dist)),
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
            "STU_41484EE1" => {
                // Vertical pillar clearance probe: `m_AB733228` = input max height,
                // `m_179FED70` = output unobstructed height float.
                let max_height = self
                    .evaluate(id, node, field(&node.fields, "m_AB733228"), None)
                    .and_then(pool_number)
                    .filter(|v| v.is_finite() && *v > 0.1)
                    .unwrap_or(3.5);
                let probe_origin = [origin[0], origin[1] + 0.1, origin[2]];
                let hit = self
                    .world
                    .spatial_ray_cast(
                        site,
                        self.machine.frame,
                        probe_origin,
                        direction,
                        max_height,
                    )
                    .flatten();
                let clear_height = hit.map_or(max_height, |h| h.distance.clamp(0.0, max_height));
                if let Ok(Some(out_var)) = script_expr::lvalue(field(&node.fields, "m_179FED70")) {
                    let target_key = source_key(id, out_var);
                    let val = Value::Float(clear_height);
                    if !same(&self.machine.value(target_key, None), &val) {
                        self.write(target_key, val)?;
                    }
                }
                clear_height > 0.1
            }
            _ => {
                let range = ["m_BA42208A", "m_5154A0FD", "m_width"]
                    .iter()
                    .find_map(|f| {
                        self.evaluate(id, node, field(&node.fields, f), None)
                            .and_then(pool_number)
                    })
                    .filter(|r| r.is_finite() && *r > 0.5)
                    .unwrap_or(30.0)
                    .clamp(1.0, 60.0);
                let hit = self
                    .world
                    .spatial_ray_cast(site, self.machine.frame, origin, direction, range)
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
                            .spatial_ray_cast(
                                site,
                                self.machine.frame,
                                down_origin,
                                [0.0, -1.0, 0.0],
                                25.0,
                            )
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
                        .spatial_ray_cast(
                            site,
                            self.machine.frame,
                            down_origin,
                            [0.0, -1.0, 0.0],
                            25.0,
                        )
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
                    ("m_B747F285", Value::Vector(pt)),
                    ("m_264326B3", Value::Vector(pt)),
                    ("m_9AC8B314", Value::Vector(norm)),
                    ("m_1EB0DDDA", Value::Bool(valid)),
                    ("m_CC27E08A", Value::Bool(valid)),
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
            "STU_43DB06B1" => {
                if valid {
                    self.follow(id, node, "m_F6955E81", Some(key), depth)?;
                } else {
                    self.follow(id, node, "m_425337C6", Some(key), depth)?;
                }
            }
            "STU_6C7C71D8" | "STU_41484EE1" => {
                // Cascade unconditionally so unobstructed flanking pillars still spawn.
                self.follow(id, node, "m_9B77AA38", Some(key), depth)?;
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
        let point = self.evaluate(id, node, field(&node.fields, "m_69232622"), None);
        let height = self
            .evaluate(id, node, field(&node.fields, "m_21A537D3"), None)
            .and_then(pool_number);
        let radius = self
            .evaluate(id, node, field(&node.fields, "m_69DB3949"), None)
            .and_then(pool_number);
        let offset = self
            .evaluate(id, node, field(&node.fields, "m_D30B4E6C"), None)
            .and_then(pool_number);
        let axis = self.evaluate(id, node, field(&node.fields, "m_3F349C3F"), None);
        let allow_adjustment = self
            .evaluate(id, node, field(&node.fields, "m_0BFDFD06"), None)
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
                    .capsule_placement(
                        site,
                        crate::script_init::CapsulePlacement {
                            point,
                            height,
                            radius,
                            vertical_offset,
                            allow_adjustment,
                        },
                    )
                    .flatten()
            }
            _ => None,
        };
        if let Some(point) = destination {
            if let Ok(Some(output)) = script_expr::lvalue(field(&node.fields, "m_CC27E08A")) {
                self.write(source_key(id, output), Value::Vector(point))?;
            }
        }
        let valid = destination.is_some();
        if let Ok(Some(output)) = script_expr::lvalue(field(&node.fields, "m_264326B3")) {
            self.write(source_key(id, output), Value::Bool(valid))?;
        }
        if let Some(state) = self.state_mut(key) {
            state.kind = StateKind::PlacementCast { valid };
        }
        Ok(())
    }
}
