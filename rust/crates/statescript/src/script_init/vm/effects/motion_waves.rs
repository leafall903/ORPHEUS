use super::*;
use crate::script_init::{LandingSelection, RailArrival};

impl<'graph, 'world, 'machine> Vm<'graph, 'world, 'machine> {
    pub(in crate::script_init) fn rail_arrival(
        &mut self,
        command: Site,
        arrival: RailArrival,
    ) -> Result<bool, InitFault> {
        let snapshot = &self.machine.snapshot;
        if snapshot.entity != command.entity
            || snapshot
                .instances
                .get(&command.instance)
                .map(|root| root.graph)
                != Some(command.graph)
            || !script_expr::valid_entity(arrival.target)
            || !(0.0..=1.0).contains(&arrival.progress)
        {
            return Ok(false);
        }
        let id = command.instance;
        let Some(node) = command.node.and_then(|pos| self.graph(id).node(pos)) else {
            return Ok(false);
        };
        let Some(raw) = node.state else {
            return Ok(false);
        };
        let key = StateKey { instance: id, raw };
        if !self.state(key).is_some_and(|state| {
            state.active && !state.ending && state.kind == StateKind::RailDrive
        }) {
            return Ok(false);
        }

        for (binding, value) in [
            (
                crate::schema::fields::EFFECT_FIELD_A3D27CCA,
                Value::Float(arrival.progress),
            ),
            (
                crate::schema::fields::EFFECT_FIELD_330800D9,
                Value::Entity(arrival.target),
            ),
        ] {
            if let Ok(Some(output)) = script_expr::lvalue(field(&node.fields, binding)) {
                self.write(source_key(id, output), value)?;
            }
        }
        self.follow(
            id,
            node,
            crate::schema::fields::CART_DRIVE_PARAM,
            Some(key),
            0,
        )?;
        if arrival.finished {
            self.end(key, true, 0)?;
        }
        Ok(true)
    }

    pub(in crate::script_init) fn refresh_rail_speed(&mut self, key: StateKey, node: &Node) {
        let speed = self
            .evaluate(
                key.instance,
                node,
                field(&node.fields, "m_speed"),
                Some(key),
            )
            .and_then(pool_number)
            .filter(|speed| speed.is_finite());
        if speed.is_none() {
            self.report(
                self.site(key.instance, node),
                Issue::UnsupportedField("rail speed"),
            );
        }
        self.publish_rail_speed(key, node, speed);
    }

    pub(in crate::script_init) fn publish_rail_speed(
        &mut self,
        key: StateKey,
        node: &Node,
        speed: Option<f64>,
    ) {
        let site = self.site(key.instance, node);
        if !{
            let __arg1 = self.machine.now_ms;
            self.world
                .movement_mut()
                .is_some_and(|__w| __w.set_rail_speed(site, __arg1, speed))
        } {
            self.report(site, Issue::UnsupportedField("rail speed command"));
        }
    }

    pub(in crate::script_init) fn refresh_movement_modifier(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        if let Some((factor, _)) = node.movement_scale() {
            self.spend("movement modifier")?;
            self.machine.movement_modifiers.insert(
                ModifierKey {
                    instance: id,
                    state: key.raw,
                    slot: 0,
                },
                Modifier {
                    index: SPEED_SLOT,
                    operation: Operation::Multiply,
                    value: narrow(factor),
                    priority: 0.0,
                },
            );
            return Ok(());
        }
        let mut modifiers = BTreeMap::new();
        let mut directions = BTreeMap::new();
        for (slot, config) in
            array_field(&node.fields, crate::schema::fields::DEPLOYABLE_STEP_PARAM_B)
                .iter()
                .enumerate()
        {
            self.spend("movement modifier")?;
            let shape = config.get("$").and_then(Json::as_str);
            let (operation, default) = match shape {
                Some(crate::schema::classes::EFFECT_CLASS_4CB0950F) => (Operation::Add, 0.0),
                Some(crate::schema::classes::HEALTH_MODIFIER_COND_B) => (Operation::Multiply, 1.0),
                Some(crate::schema::classes::EFFECT_CLASS_56DEE1BB) => (Operation::Set, 0.0),
                Some(crate::schema::classes::EFFECT_CLASS_C61711C8) => {
                    (Operation::Minimum, f64::from(f32::MAX))
                }
                Some(crate::schema::classes::EFFECT_CLASS_F197CFBF) => {
                    (Operation::Maximum, f64::from(f32::MIN_POSITIVE))
                }
                Some(crate::schema::classes::EFFECT_CLASS_09F9B1FE) => {
                    if let Some(value) = self.evaluate(
                        id,
                        node,
                        field(config, crate::schema::fields::SHAPE_FIELD_9B7A63EA),
                        Some(key),
                    ) {
                        let mode = config
                            .get(crate::schema::fields::EXPR_FIELD_CFEC5F76)
                            .and_then(Json::as_u64)
                            .unwrap_or(0);
                        if mode == 2 {
                            if let Value::Vector([vx, vy, vz]) = value {
                                if vx.is_finite() && vy.is_finite() && vz.is_finite() {
                                    let priority = self
                                        .movement_number(
                                            key,
                                            node,
                                            field(config, "m_priority"),
                                            0.0,
                                        )
                                        .unwrap_or(0.0);
                                    directions.insert(
                                        ModifierKey {
                                            instance: id,
                                            state: key.raw,
                                            slot,
                                        },
                                        DirectionModifier {
                                            operation: Operation::Set,
                                            value: [vx as f32, vy as f32, vz as f32],
                                            priority,
                                        },
                                    );
                                }
                                continue;
                            }
                        }
                        let op = match (mode, value) {
                            (0, Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => {
                                Some(VelocityOp::SetVector(v))
                            }
                            (0, val @ (Value::Float(_) | Value::Integer(_))) => {
                                let speed = script_expr::to_float(&val);
                                if speed.is_finite() {
                                    Some(if speed == 0.0 {
                                        VelocityOp::SetVector([0.0; 3])
                                    } else {
                                        VelocityOp::SetSpeed {
                                            axis: VelocityAxis::All,
                                            value: speed,
                                        }
                                    })
                                } else {
                                    None
                                }
                            }
                            (1, Value::Vector([vx, _, vz])) if vx.is_finite() && vz.is_finite() => {
                                Some(VelocityOp::SetHorizontalVector([vx, vz]))
                            }
                            (1, val @ (Value::Float(_) | Value::Integer(_))) => {
                                let speed = script_expr::to_float(&val);
                                if speed.is_finite() {
                                    Some(if speed == 0.0 {
                                        VelocityOp::SetHorizontalVector([0.0, 0.0])
                                    } else {
                                        VelocityOp::SetSpeed {
                                            axis: VelocityAxis::Horizontal,
                                            value: speed,
                                        }
                                    })
                                } else {
                                    None
                                }
                            }
                            (2, val @ (Value::Float(_) | Value::Integer(_))) => {
                                let speed = script_expr::to_float(&val);
                                speed.is_finite().then_some(VelocityOp::SetSpeed {
                                    axis: VelocityAxis::Vertical,
                                    value: speed,
                                })
                            }
                            _ => None,
                        };
                        if let Some(op) = op {
                            let __arg0 = self.site(id, node);
                            let __arg1 = self.machine.frame;
                            if let Some(__w) = self.world.movement_mut() {
                                if !__w.apply_velocity_ops(__arg0, __arg1, &[op]) {
                                    self.report(
                                        __arg0,
                                        Issue::UnsupportedField("apply_velocity_ops"),
                                    );
                                }
                            }
                        }
                    }
                    continue;
                }
                Some(crate::schema::classes::MODIFY_KNOCKBACK_STATE) => {
                    if let Some(component) = config
                        .get(crate::schema::fields::SHAPE_FIELD_9B7A63EA)
                        .filter(|c| {
                            c.get("$").and_then(Json::as_str) == Some("STUCharacterMoverComponent")
                        })
                    {
                        // Retail full-form override (e.g. Wrecking Ball Roll `1203:STU_316CFEF2_1`):
                        // swap the entire MoverSettings profile while this state is active instead
                        // of approximating with partial ratios.
                        if let Some(profile) =
                            crate::script_modifiers::MoverProfile::from_stu_component(component)
                        {
                            self.machine.mover_overrides.insert(key, profile);
                            continue;
                        }
                    }
                    self.report(
                        self.site(id, node),
                        Issue::UnsupportedField("movement modifier mover component"),
                    );
                    continue;
                }
                _ => {
                    self.report(
                        self.site(id, node),
                        Issue::UnsupportedField("movement modifier operation"),
                    );
                    continue;
                }
            };
            let index_field = config.get(crate::schema::fields::DEPLOYABLE_STEP_PARAM_A);
            let Some(index) = (if index_field.is_none_or(Json::is_null) {
                Some(SPEED_SLOT)
            } else {
                index_field
                    .and_then(Json::as_u64)
                    .and_then(|value| u8::try_from(value).ok())
            }) else {
                self.report(
                    self.site(id, node),
                    Issue::UnsupportedField("movement modifier index"),
                );
                continue;
            };
            let Some(value) = self.movement_number(
                key,
                node,
                field(config, crate::schema::fields::SHAPE_FIELD_9B7A63EA),
                default,
            ) else {
                continue;
            };
            let Some(priority) = self.movement_number(key, node, field(config, "m_priority"), 0.0)
            else {
                continue;
            };
            modifiers.insert(
                ModifierKey {
                    instance: id,
                    state: key.raw,
                    slot,
                },
                Modifier {
                    index,
                    operation,
                    value,
                    priority,
                },
            );
        }
        self.machine
            .movement_modifiers
            .retain(|entry, _| entry.instance != id || entry.state != key.raw);
        self.machine.movement_modifiers.extend(modifiers);
        self.machine
            .direction_modifiers
            .retain(|entry, _| entry.instance != id || entry.state != key.raw);
        self.machine.direction_modifiers.extend(directions);
        Ok(())
    }

    pub(in crate::script_init) fn movement_number(
        &mut self,
        key: StateKey,
        node: &Node,
        config: &Json,
        default: f64,
    ) -> Option<f64> {
        if config.is_null() {
            return Some(default);
        }
        let value = self.evaluate(key.instance, node, config, Some(key))?;
        Some(match value {
            Value::Null => 0.0,
            Value::Bool(_) | Value::Integer(_) | Value::Float(_) => {
                f64::from(script_expr::to_float(&value) as f32)
            }
            _ => default,
        })
    }

    pub(in crate::script_init) fn register_tick(&mut self, key: StateKey, start_ms: u64) {
        self.machine
            .ticking
            .entry(key.instance)
            .or_default()
            .entry(key.raw)
            .or_insert(start_ms);
    }

    pub(in crate::script_init) fn begin_shockwave(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let site = self.site(key.instance, node);
        let immediate = self
            .evaluate(
                key.instance,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_3418CEA4),
                None,
            )
            .is_some_and(|value| truthy(&value));
        let has_target = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::TRACK_TARGETS_DETONATE_VAR,
        ))
        .ok()
        .flatten()
        .is_some();
        if has_target
            && !immediate
            && node
                .fields
                .get(crate::schema::fields::EFFECT_FIELD_04F3240D)
                .and_then(|v| v.get("m_value"))
                .and_then(|v| v.as_i64())
                == Some(1)
            && !field(&node.fields, crate::schema::fields::ENEMY_RANGE_OVERRIDE).is_null()
            && !field(&node.fields, crate::schema::fields::GRAPH_FIELD_D59188D5).is_null()
        {
            return self.begin_ground_wave(key, node);
        }
        if has_target
            && field(&node.fields, crate::schema::fields::EFFECT_FIELD_04F3240D).is_null()
            && immediate
            && self.collect_shockwave(key, node, 0.0)?
        {
            if let Some(state) = self.state_mut(key) {
                state.kind = StateKind::Shockwave {
                    managed: true,
                    traveled: 0.0,
                };
            }
            self.register_tick(key, self.machine.now_ms);
        } else if !has_target
            && field(&node.fields, crate::schema::fields::EFFECT_FIELD_04F3240D).is_null()
            && !field(&node.fields, "m_speed").is_null()
            && !field(&node.fields, crate::schema::fields::EFFECT_FIELD_6A79BD98).is_null()
        {
            // Radial effect shockwave (e.g. Piledriver ring `160A[21]`): expand at `m_speed`
            // until `traveled >= m_6A79BD98`, then finish cleanly.
            if let Some(state) = self.state_mut(key) {
                state.kind = StateKind::Shockwave {
                    managed: true,
                    traveled: 0.0,
                };
            }
            self.register_tick(key, self.machine.now_ms);
        } else {
            self.report(site, Issue::UnsupportedField("shockwave service"));
        }
        Ok(())
    }

    pub(in crate::script_init) fn begin_ground_wave(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        use crate::script_expr::EvalError;
        use crate::script_init::GroundWave;

        let site = self.site(key.instance, node);
        let fields = &node.fields;
        let get_profile = |field: &str| {
            fields[field][crate::schema::fields::EXPR_FIELD_C1903771]
                .get(crate::schema::fields::EXPR_FIELD_C1903771)
                .and_then(asset_guid)
        };
        if fields[crate::schema::fields::EFFECT_FIELD_04F3240D]["m_value"] != 1
            || get_profile(crate::schema::fields::GRAPH_FIELD_3D667CE3)
                != Some(0x0690_0000_0000_002d)
            || get_profile(crate::schema::fields::EFFECT_FIELD_9A8CA980)
                != Some(0x0690_0000_0000_012d)
            || fields["m_filter"][crate::schema::fields::ENTITY_FILTER_TYPE_MASK] != 20
            || fields["m_filter"][crate::schema::fields::ENTITY_FILTER_ALIVE_MASK] != 64
            || fields["m_filter"][crate::schema::fields::ENTITY_FILTER_CATEGORY] != 1
            || fields["m_filter"]["m_condition"].is_null()
        {
            self.report(
                site,
                Issue::UnsupportedField("ground wave collision profile"),
            );
            return Ok(());
        }
        let wave = self.with_instance_context(site, None, |context| {
            let mut vector = |name| match script_expr::evaluate(&fields[name], context)? {
                Value::Vector(xyz) if xyz.into_iter().all(f64::is_finite) => Ok(xyz),
                _ => Err(EvalError::MalformedConfig("ground wave position")),
            };
            let centre = vector(crate::schema::fields::ENEMY_RANGE_OVERRIDE)?;
            let sight_origin = vector(crate::schema::fields::GRAPH_FIELD_D59188D5)?;
            let mut scalar = |name| {
                pool_number(script_expr::evaluate(&fields[name], context)?)
                    .filter(|v| v.is_finite())
                    .ok_or(EvalError::MalformedConfig("ground wave scalar"))
            };
            let wave = GroundWave {
                centre,
                sight_origin,
                yaw: scalar(crate::schema::fields::GRAPH_FIELD_D45E22FA)?,
                aperture: scalar(crate::schema::fields::GRAPH_FIELD_A30B383E)?,
                distance: scalar(crate::schema::fields::EFFECT_FIELD_6A79BD98)?,
                speed: scalar("m_speed")?,
                max_rise: scalar(crate::schema::fields::EFFECT_FIELD_E81B2985)?,
                max_drop: scalar(crate::schema::fields::EFFECT_FIELD_FF3B7DF2)?,
                ground_range: scalar(crate::schema::fields::EFFECT_FIELD_525E5A40)?,
            };
            if wave.speed <= 0.0
                || wave.distance <= 0.0
                || !(0.0..=360.0).contains(&wave.aperture)
                || [wave.max_rise, wave.max_drop, wave.ground_range]
                    .into_iter()
                    .any(|v| v < 0.0)
            {
                return Err(EvalError::MalformedConfig("ground wave bounds"));
            }
            Ok(wave)
        });
        match wave {
            Ok(wave) => self.state_mut(key).expect("wave state").ground_wave = Some(Box::new(wave)),
            Err(error) => {
                self.report(site, Issue::Expression(error));
                return Ok(());
            }
        }
        if self.collect_shockwave(key, node, 0.0)? {
            self.state_mut(key).expect("wave state").kind = StateKind::Shockwave {
                managed: true,
                traveled: 0.0,
            };
            self.register_tick(key, self.machine.now_ms);
        } else {
            self.report(site, Issue::UnsupportedField("ground wave room sample"));
        }
        Ok(())
    }

    pub(in crate::script_init) fn collect_shockwave(
        &mut self,
        key: StateKey,
        node: &Node,
        reach: f64,
    ) -> Result<bool, InitFault> {
        let site = self.site(key.instance, node);
        let Some(target) = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::TRACK_TARGETS_DETONATE_VAR,
        ))
        .ok()
        .flatten() else {
            return Ok(false);
        };
        let wave = self
            .state(key)
            .and_then(|state| state.ground_wave.as_deref())
            .copied();
        let bodies = if let Some(wave) = wave {
            let Some(candidates) = self
                .world
                .combat()
                .and_then(|__w| __w.ground_wave_targets(site, &wave, reach))
            else {
                return Ok(false);
            };
            let mut accepted = Vec::new();
            for candidate in candidates {
                self.spend("ground wave candidate")?;
                let previous = self
                    .parameters
                    .replace(Arc::new(Variables::from([(8, Value::Entity(candidate))])));
                let condition = self.evaluate(
                    key.instance,
                    node,
                    &node.fields["m_filter"]["m_condition"],
                    None,
                );
                self.parameters = previous;
                let Some(condition) = condition else {
                    return Ok(false);
                };
                if truthy(&condition) {
                    accepted.push(candidate);
                }
            }
            accepted
        } else {
            let Some(candidates) = self
                .world
                .combat_mut()
                .and_then(|__w| __w.shockwave_targets(site, reach))
            else {
                return Ok(false);
            };
            candidates
        };
        let var_key = source_key(key.instance, target);
        let mut items = match self.machine.value(var_key, None) {
            Value::Array(items) => items,
            _ => Vec::new(),
        };
        let mut seen: std::collections::HashSet<u32> = items
            .iter()
            .filter_map(|item| match *item {
                Value::Entity(id) if id != 0 => Some(id),
                _ => None,
            })
            .collect();
        let before = items.len();
        for body in bodies {
            if body != 0 && seen.insert(body) {
                items.push(Value::Entity(body));
            }
        }
        if items.len() != before {
            self.write(var_key, Value::Array(items))?;
        }
        Ok(true)
    }

    pub(in crate::script_init) fn tick_shockwave(
        &mut self,
        key: StateKey,
    ) -> Result<(), InitFault> {
        let node = self
            .graph(key.instance)
            .state(usize::from(key.raw))
            .expect("shockwave state");
        if let Some(state) = self.state(key) {
            if let Some(wave) = state.ground_wave.as_deref() {
                let elapsed = self.machine.now_ms.saturating_sub(state.start_ms);
                let reach = wave.reach(elapsed);
                let finished = reach >= wave.distance;
                if let Some(state) = self.state_mut(key) {
                    state.kind = StateKind::Shockwave {
                        managed: true,
                        traveled: reach as f32,
                    };
                }
                if !self.collect_shockwave(key, node, reach)? {
                    self.report(
                        self.site(key.instance, node),
                        Issue::UnsupportedField("ground wave room sample"),
                    );
                    return Ok(());
                }
                if finished {
                    self.post(key.instance, Event::Finish(key.raw))?;
                }
                return Ok(());
            }
        }
        let reach = self
            .evaluate(
                key.instance,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_6A79BD98),
                None,
            )
            .and_then(|value| match value {
                Value::Bool(_) | Value::Integer(_) | Value::Float(_) => {
                    let f = script_expr::to_float(&value);
                    Some(if f.is_finite() { f.max(0.0) } else { 0.0 })
                }
                _ => None,
            })
            .unwrap_or(0.0);
        let has_target = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::TRACK_TARGETS_DETONATE_VAR,
        ))
        .ok()
        .flatten()
        .is_some();
        if !has_target
            && field(&node.fields, crate::schema::fields::EFFECT_FIELD_04F3240D).is_null()
            && !field(&node.fields, "m_speed").is_null()
        {
            let speed = self
                .evaluate(key.instance, node, field(&node.fields, "m_speed"), None)
                .map(|value| script_expr::to_float(&value))
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(0.0);
            let elapsed_secs = self
                .state(key)
                .map(|s| self.machine.now_ms.saturating_sub(s.start_ms) as f64 / 1000.0)
                .unwrap_or(0.0);
            let traveled = (speed * elapsed_secs).min(reach);
            if let Some(state) = self.state_mut(key) {
                state.kind = StateKind::Shockwave {
                    managed: true,
                    traveled: traveled as f32,
                };
            }
            if speed <= 0.0 || traveled >= reach {
                return self.post(key.instance, Event::Finish(key.raw));
            }
            self.register_tick(key, self.machine.now_ms);
            return Ok(());
        }
        if !self.collect_shockwave(key, node, reach)? {
            let site = self.site(key.instance, node);
            self.report(site, Issue::UnsupportedField("shockwave service"));
        }
        self.post(key.instance, Event::Finish(key.raw))
    }

    pub(in crate::script_init) fn begin_placement_selector(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let site = self.site(key.instance, node);
        let toggle = field(&node.fields, crate::schema::fields::EFFECT_FIELD_A6BB0869);
        let enabled = toggle.is_null()
            || self
                .evaluate(key.instance, node, toggle, None)
                .is_none_or(|value| truthy(&value));
        if enabled {
            let ready_field = field(&node.fields, crate::schema::fields::EFFECT_FIELD_B02B1FD7);
            let ready = if ready_field.is_null() {
                true
            } else {
                self.evaluate(key.instance, node, ready_field, None)
                    .is_some_and(|value| truthy(&value))
            };
            if ready {
                if let Some(StateKind::PlacementSelector { sampled, .. }) =
                    self.state_mut(key).map(|state| &mut state.kind)
                {
                    *sampled = true;
                }
                if self.sample_placement_selector(key, node, site)?.is_none() {
                    return Ok(());
                }
            }
            self.register_tick(key, self.machine.now_ms);
        }
        Ok(())
    }

    pub(in crate::script_init) fn tick_placement_selector(
        &mut self,
        key: StateKey,
    ) -> Result<(), InitFault> {
        let node = self
            .graph(key.instance)
            .state(usize::from(key.raw))
            .expect("placement selector state");
        let site = self.site(key.instance, node);
        let sampled = matches!(
            self.state(key).map(|state| state.kind),
            Some(StateKind::PlacementSelector { sampled: true, .. })
        );
        let frame_ms = crate::script_runtime::FRAME_MS;
        let at_frame_end = self.machine.now_ms % frame_ms == frame_ms - 1;
        let ready_field = field(&node.fields, crate::schema::fields::EFFECT_FIELD_B02B1FD7);
        let ready = if ready_field.is_null() {
            true
        } else {
            self.evaluate(key.instance, node, ready_field, None)
                .is_some_and(|value| truthy(&value))
        };
        if (sampled && !at_frame_end) || !ready {
            return Ok(());
        }
        if let Some(StateKind::PlacementSelector { sampled, .. }) =
            self.state_mut(key).map(|state| &mut state.kind)
        {
            *sampled = true;
        }
        self.sample_placement_selector(key, node, site)?;
        Ok(())
    }

    pub(in crate::script_init) fn sample_placement_selector(
        &mut self,
        key: StateKey,
        node: &Node,
        site: Site,
    ) -> Result<Option<bool>, InitFault> {
        let range = field(&node.fields, crate::schema::fields::OWNER_SCALAR_A);
        let reach = if range.is_null() {
            None
        } else {
            self.evaluate(key.instance, node, range, None)
                .and_then(pool_number)
        };
        let point = match self
            .world
            .movement_mut()
            .map_or(LandingSelection::Unhandled, |__w| {
                __w.select_landing_with_range(site, reach)
            }) {
            crate::script_init::LandingSelection::Unhandled => {
                self.report(site, Issue::UnsupportedField("landing selection"));
                return Ok(None);
            }
            crate::script_init::LandingSelection::Invalid => None,
            crate::script_init::LandingSelection::Point(point) => Some(point),
        };
        if let Some(point) = point {
            for field_name in [
                crate::schema::fields::EFFECT_FIELD_2FECD1E3,
                crate::schema::fields::EFFECT_FIELD_1549F0F9,
            ] {
                if let Some(target) = script_expr::lvalue(field(&node.fields, field_name))
                    .ok()
                    .flatten()
                {
                    self.write(source_key(key.instance, target), Value::Entity(0))?;
                }
            }
            for field_name in [
                crate::schema::fields::EFFECT_FIELD_30710B76,
                crate::schema::fields::EFFECT_FIELD_3E0AE839,
            ] {
                if let Some(target) = script_expr::lvalue(field(&node.fields, field_name))
                    .ok()
                    .flatten()
                {
                    self.write(source_key(key.instance, target), Value::Vector(point))?;
                }
            }
        }
        for field_name in [
            crate::schema::fields::EFFECT_FIELD_C3240FFC,
            crate::schema::fields::EFFECT_FIELD_2339572B,
            crate::schema::fields::EFFECT_FIELD_E21062B4,
        ] {
            if let Some(target) = script_expr::lvalue(field(&node.fields, field_name))
                .ok()
                .flatten()
            {
                self.write(
                    source_key(key.instance, target),
                    Value::Bool(point.is_some()),
                )?;
            }
        }
        if point.is_some() {
            self.post(key.instance, Event::CheckTransitions(key.raw))?;
        }
        Ok(Some(point.is_some()))
    }

    pub(in crate::script_init) fn confirm_placement_selector(
        &mut self,
        key: StateKey,
        node: &Node,
        depth: usize,
    ) -> Result<(), InitFault> {
        let site = self.site(key.instance, node);
        let Some(valid) = self.sample_placement_selector(key, node, site)? else {
            return Ok(());
        };
        if let Some(StateKind::PlacementSelector { confirmed, .. }) =
            self.state_mut(key).map(|state| &mut state.kind)
        {
            *confirmed = valid;
        }
        self.follow(
            key.instance,
            node,
            if valid {
                crate::schema::fields::EFFECT_FIELD_F6955E81
            } else {
                crate::schema::fields::EFFECT_FIELD_425337C6
            },
            Some(key),
            depth,
        )?;
        if valid {
            self.run_placement_probe(key, node, site)?;
        }
        Ok(())
    }

    pub(in crate::script_init) fn begin_move_to(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        if node.class == crate::schema::classes::EFFECT_CLASS_194D744E {
            let site = self.site(key.instance, node);
            let destination = self.evaluate(
                key.instance,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_BD2A95EE),
                None,
            );
            if let (Some(Value::Vector(destination)), Some(speed)) = (
                destination,
                self.world
                    .spawns_ai()
                    .and_then(|__w| __w.ai_walk_speed(site)),
            ) {
                self.set_move_request(key, destination, speed);
            }
            return Ok(());
        }
        let speed_config = field(&node.fields, "m_speed");
        let duration_config = field(&node.fields, crate::schema::fields::EFFECT_FIELD_5BEFF040);
        if speed_config.is_null() && duration_config.is_null() {
            return Ok(());
        }
        self.register_tick(key, self.machine.now_ms);
        self.refresh_world_move_to(key, node)
    }

    pub(in crate::script_init) fn refresh_world_move_to(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        // native 104319 registration 158D49B binds 5BEFF040 to +150;
        // D3404F derives target speed as distance / duration.
        let duration_config = field(&node.fields, crate::schema::fields::EFFECT_FIELD_5BEFF040);
        let duration = if duration_config.is_null() {
            None
        } else {
            self.evaluate(key.instance, node, duration_config, None)
                .and_then(pool_number)
                .filter(|seconds| seconds.is_finite() && *seconds > 1e-6)
        };
        let tracking = self
            .evaluate(
                key.instance,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_84D349FB),
                None,
            )
            .is_some_and(|value| script_expr::truthy(&value));
        if duration.is_some()
            && !tracking
            && self
                .state(key)
                .is_some_and(|state| state.move_request().is_some())
        {
            // D31180 latches the initial controller when 84D349FB is false.
            return Ok(());
        }
        // an unavailable operand must not keep driving the previous request.
        if let Some(state) = self.state_mut(key) {
            state.kind = StateKind::MoveTo { movement: None };
        }
        let speed_config = field(&node.fields, "m_speed");
        let bone_config = field(&node.fields, "m_destinationBone");
        let bone = if bone_config.is_null() {
            0
        } else {
            match self.evaluate(key.instance, node, bone_config, None) {
                // A static map hit clears its attachment output with a null asset.
                None
                | Some(Value::Null | Value::Integer(0) | Value::Float(0.0) | Value::Asset(0)) => 0,
                Some(Value::Asset(bone)) => bone,
                _ => return Ok(()),
            }
        };
        let entity_config = field(&node.fields, "m_destinationEntity");
        let entity = if entity_config.is_null() {
            None
        } else {
            match self.evaluate(key.instance, node, entity_config, None) {
                Some(Value::Entity(0)) => None,
                Some(Value::Entity(entity)) if script_expr::valid_entity(entity) => Some(entity),
                _ => return Ok(()),
            }
        };
        let vector_config = field(&node.fields, crate::schema::fields::EFFECT_FIELD_865F3D01);
        let point = if vector_config.is_null() && entity.is_some() {
            [0.0; 3]
        } else if let Some(Value::Vector(point)) =
            self.evaluate(key.instance, node, vector_config, None)
        {
            point
        } else {
            return Ok(());
        };
        let destination = match entity {
            Some(actor) => {
                let Some(point) = self
                    .world
                    .spatial_mut()
                    .and_then(|__w| __w.body_bone_point(actor, bone, point))
                else {
                    return Ok(());
                };
                point
            }
            None if bone == 0 => point,
            None => return Ok(()),
        };
        let speed = if let Some(seconds) = duration {
            let site = self.site(key.instance, node);
            let Some(position) = self.world.position(site.entity) else {
                return Ok(());
            };
            let distance = destination
                .into_iter()
                .zip(position)
                .map(|(target, current)| (target - current).powi(2))
                .sum::<f64>()
                .sqrt();
            f64::from((distance as f32) / (seconds as f32))
        } else {
            match self.evaluate(key.instance, node, speed_config, None) {
                Some(Value::Integer(n)) => n as f64,
                Some(Value::Float(f)) => f,
                _ => return Ok(()),
            }
        };
        self.set_move_request(key, destination, speed);
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn run_create_entity(
        &mut self,
        id: u16,
        node: &Node,
        caller: Option<StateKey>,
    ) -> Result<(), InitFault> {
        let site = self.site(id, node);
        let mut spawned = Value::Null;
        if let Some(Value::Asset(definition)) =
            self.evaluate(id, node, field(&node.fields, "m_entityDefinition"), caller)
        {
            if definition >> 48 == 0x0400 && definition & 0x0000_ffff_ffff_ffff != 0 {
                let Some(pet_owner) = self.authored_pet_owner(id, node)? else {
                    return Ok(());
                };
                let parent = if configured(node, crate::schema::fields::EFFECT_FIELD_822A9EA3) {
                    field(&node.fields, crate::schema::fields::EFFECT_FIELD_822A9EA3)
                } else if !field(&node.fields, crate::schema::fields::PET_ATTACH_PARAM_D).is_null()
                {
                    field(&node.fields, crate::schema::fields::EFFECT_FIELD_AA26E7DD)
                } else {
                    &Json::Null
                };
                let attach = match self.evaluate(id, node, parent, caller) {
                    Some(Value::Entity(entity)) if script_expr::valid_entity(entity) => {
                        Some(entity)
                    }
                    _ => None,
                };
                let (position, direction, up) = self.pet_transform(id, node, caller);
                let bone = self.pet_bone(id, node, caller);
                let bone_attached = attach.is_some()
                    && !field(&node.fields, crate::schema::fields::PET_ATTACH_PARAM_D).is_null();
                let possessable = matches!(
                    self.evaluate(
                        id,
                        node,
                        field(&node.fields, crate::schema::fields::EFFECT_FIELD_E5312022),
                        caller
                    ),
                    Some(Value::Bool(true)) | Some(Value::Integer(1))
                );
                if let Some(pet_id) = self.world.spawns_ai_mut().and_then(|__w| {
                    __w.spawn_pet(
                        site,
                        crate::script_init::PetSpawn {
                            pet_owner,
                            definition,
                            attach,
                            position,
                            direction,
                            up,
                            bone,
                            bone_attached,
                            possessable,
                        },
                    )
                }) {
                    spawned = Value::Entity(pet_id);
                }
            }
        }
        if let Ok(Some(output)) = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::EFFECT_FIELD_B3019338,
        )) {
            let target = source_key(id, output);
            if spawned != Value::Null || stored(&self.machine.snapshot, target) == Value::Null {
                self.write(target, spawned)?;
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn refresh_filter_array(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        let entity_sample = {
            let __arg1 = self.machine.now_ms;
            self.world
                .spatial()
                .and_then(|__w| __w.entity_array_sample(site, __arg1))
        };
        if entity_sample == Some(false) {
            return Ok(());
        }
        let Ok(Some(output)) = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::CART_TRACKING_PARAM_C,
        )) else {
            return Ok(());
        };
        let input = field(&node.fields, crate::schema::fields::CART_TRACKING_PARAM_B);
        let placement_collection = self
            .world
            .messaging()
            .is_some_and(|__w| __w.samples_room_publications())
            && script_expr::native_fields(
                input,
                &[
                    "m_filter",
                    crate::schema::fields::ENTITY_FILTER_OWNER_MODE,
                    crate::schema::fields::ENTITY_FILTER_SORT,
                    crate::schema::fields::ENTITY_FILTER_MAX_RANGE,
                ],
            )
            && field(input, "$").as_str() == Some(crate::schema::classes::NATIVE_ON_FIRE_METRIC)
            && [
                "m_filter",
                crate::schema::fields::ENTITY_FILTER_SORT,
                crate::schema::fields::ENTITY_FILTER_MAX_RANGE,
            ]
            .iter()
            .all(|name| field(input, name).is_null());
        let source = if placement_collection {
            let operand = field(input, crate::schema::fields::ENTITY_FILTER_OWNER_MODE);
            let mut entities = Vec::new();
            if let Some(Value::Array(tags)) = self.evaluate(id, node, operand, Some(key)) {
                let mut seen = std::collections::BTreeSet::new();
                for tag in tags {
                    if let Value::Asset(tag) = tag {
                        if let Some(targets) = self
                            .world
                            .spatial()
                            .and_then(|__w| __w.tagged_placements(site, tag))
                        {
                            entities.extend(
                                targets
                                    .iter()
                                    .copied()
                                    .filter(|entity| seen.insert(*entity))
                                    .map(Value::Entity),
                            );
                        }
                    }
                }
            }
            Value::Array(entities)
        } else {
            self.evaluate(id, node, input, Some(key))
                .unwrap_or(Value::Null)
        };
        let items = match source {
            Value::Array(items) => items,
            Value::Null => Vec::new(),
            other => vec![other],
        };
        let filter = {
            let primary = field(&node.fields, "m_filter");
            if !primary.is_null() {
                primary
            } else {
                field(&node.fields, crate::schema::fields::GRAPH_FIELD_3D667CE3)
            }
        };
        let team_mode = filter
            .get(crate::schema::fields::ENTITY_FILTER_RELATION)
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let hostile_flag = filter
            .get(crate::schema::fields::ENTITY_FILTER_CATEGORY)
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let required = field(filter, crate::schema::fields::ENTITY_FILTER_OWNER_MODE);
        let placement_filter = self
            .world
            .messaging()
            .is_some_and(|__w| __w.samples_room_publications())
            && !required.is_null();
        let tag = if placement_filter {
            match self.evaluate(id, node, required, Some(key)) {
                Some(Value::Asset(tag)) if tag >> 48 == 0x0d60 => Some(tag),
                _ => None,
            }
        } else {
            None
        };
        let own_team = self
            .world
            .entities()
            .and_then(|__w| __w.entity_team(site, site.entity));
        let masks = script_expr::entity_masks(filter);
        let condition = field(filter, "m_condition");
        let mut filtered = Vec::with_capacity(items.len());
        for item in items {
            let keep = match item {
                Value::Entity(entity) if script_expr::valid_entity(entity) => {
                    if placement_collection {
                        true
                    } else if placement_filter {
                        tag.is_some_and(|tag| {
                            self.world
                                .entities()
                                .and_then(|__w| __w.has_target_tag(site, entity, tag))
                                == Some(true)
                        })
                    } else if entity_sample == Some(true) {
                        self.spend("entity array candidate")?;
                        let matches_masks = self
                            .world
                            .entities()
                            .and_then(|__w| __w.entity_filter_flags(site, entity))
                            .is_some_and(|flags| {
                                masks.is_some_and(|masks| {
                                    script_expr::matches_entity_masks(masks, flags)
                                })
                            });
                        matches_masks
                            && (condition.is_null() || {
                                let previous = self.parameters.replace(Arc::new(Variables::from(
                                    [(8, Value::Entity(entity))],
                                )));
                                let result = self.evaluate(id, node, condition, Some(key));
                                self.parameters = previous;
                                result.is_some_and(|value| truthy(&value))
                            })
                    } else if !self
                        .world
                        .entities()
                        .is_some_and(|__w| __w.entity_alive(site, entity))
                    {
                        false
                    } else {
                        let target_team = self
                            .world
                            .entities()
                            .and_then(|__w| __w.entity_team(site, entity));
                        let team_ok = match (team_mode, hostile_flag) {
                            (1, 0) => own_team.is_some() && target_team == own_team,
                            (2, _) | (_, 1) => own_team.is_none() || target_team != own_team,
                            _ => true,
                        };
                        team_ok
                            && (condition.is_null() || {
                                let previous = self.parameters.replace(Arc::new(Variables::from(
                                    [(8, Value::Entity(entity))],
                                )));
                                let result = self.evaluate(id, node, condition, Some(key));
                                self.parameters = previous;
                                result.is_some_and(|value| truthy(&value))
                            })
                    }
                }
                Value::Entity(_) | Value::Null => false,
                _ => true,
            };
            if keep {
                filtered.push(item);
            }
        }
        let target_key = source_key(id, output);
        let result = Value::Array(filtered);
        if !same(&self.machine.value(target_key, None), &result) {
            self.write(target_key, result)?;
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn begin_combat_mod(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        let stat = asset_guid(field(
            &node.fields,
            crate::schema::fields::VITALS_TAG_PARAM_B,
        ))
        .unwrap_or(0);
        let multiplicative =
            field(&node.fields, crate::schema::fields::VITALS_TAG_PARAM_A).as_u64() == Some(1);
        let val_field = field(&node.fields, crate::schema::fields::EFFECT_FIELD_50530EAB);
        let value = if val_field.is_null() {
            if multiplicative { 1.0 } else { 0.0 }
        } else {
            let Some(v) = self
                .evaluate(id, node, val_field, None)
                .and_then(pool_number)
                .filter(|v| v.is_finite())
            else {
                self.report(site, Issue::UnsupportedField("combat mod value"));
                return Ok(());
            };
            v
        };
        // `m_941C56C2` marks 50%-capped DR filters (Nano Boost, Take a Breather, Ironclad,
        // Fortify), not CC immunity. True CC immunity comes from `STU_C5D842D8`.
        let cc_immune = false;
        if self.world.combat_mut().is_some_and(|__w| {
            __w.set_combat_mod(
                site,
                Some(crate::script_init::CombatModEntry {
                    stat,
                    multiplicative,
                    value,
                    cc_immune,
                    critical_profile: None,
                }),
            )
        }) {
            if let Some(state) = self.state_mut(key) {
                state.kind = StateKind::CombatModFilter { registered: true };
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn refresh_generic_contact_sweep(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        let Some(reach) = self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::PROXIMITY_PARAM_A),
                None,
            )
            .and_then(pool_number)
            .filter(|r| r.is_finite() && *r > 0.0)
        else {
            return Ok(());
        };
        let origin = match self.evaluate(
            id,
            node,
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_5BC939F0),
            None,
        ) {
            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => Some(v),
            _ => self
                .world
                .spatial()
                .and_then(|__w| __w.body_eye_position(site.entity))
                .or_else(|| self.world.position(site.entity)),
        };
        let direction = match self.evaluate(
            id,
            node,
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_04732804),
            None,
        ) {
            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => {
                let len = v[0].hypot(v[1]).hypot(v[2]);
                if len > 1e-4 {
                    Some([v[0] / len, v[1] / len, v[2] / len])
                } else {
                    self.world
                        .movement()
                        .and_then(|__w| __w.forward(site.entity))
                }
            }
            _ => self
                .world
                .movement()
                .and_then(|__w| __w.forward(site.entity)),
        };
        // `m_53FCEDBF` is the input subject entity/array (e.g. `STU_B5A0CAF0` in `0x0D06:20`,
        // `var 375` punched-target array in `0x0D06:70`) — evaluate for watch registration
        // without overwriting it!
        if self
            .evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::GRAPH_FIELD_53FCEDBF),
                Some(key),
            )
            .is_none()
        {
            // No live subject bound; still proceed with beam query using origin/direction.
        }
        static HOSTILE_FILTER: std::sync::LazyLock<Json> = std::sync::LazyLock::new(
            || serde_json::json!({ crate::schema::fields::ENTITY_FILTER_RELATION: 2, crate::schema::fields::ENTITY_FILTER_CATEGORY: 1 }),
        );
        if let Ok(Some(pt_var)) = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::EFFECT_FIELD_7AD5153D,
        )) {
            if let Some(contact) = self.world.combat().and_then(|__w| {
                __w.generic_beam_contact(
                    site,
                    origin,
                    direction,
                    Some(reach),
                    0.55,
                    &HOSTILE_FILTER,
                )
            }) {
                if let Some(pt) = contact.point {
                    self.write(source_key(id, pt_var), Value::Vector(pt))?;
                }
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub(in crate::script_init) fn tick_constant_accel(
        &mut self,
        key: StateKey,
        node: &Node,
        elapsed_ms: u64,
    ) -> Result<(), InitFault> {
        if self.machine.owner_dead || elapsed_ms == 0 {
            return Ok(());
        }
        let id = key.instance;
        let site = self.site(id, node);
        let dt = (elapsed_ms as f64 / 1000.0).min(0.05);
        let accel = match self.evaluate(
            id,
            node,
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_16882D22),
            None,
        ) {
            Some(Value::Vector(v)) if v.iter().all(|c| c.is_finite()) => v,
            _ => {
                self.report(
                    site,
                    Issue::UnsupportedField("constant acceleration vector"),
                );
                return Ok(());
            }
        };
        let cap_field = field(&node.fields, crate::schema::fields::EFFECT_FIELD_B74245E8);
        let max_up = if cap_field.is_null() {
            None
        } else {
            let Some(v) = self
                .evaluate(id, node, cap_field, None)
                .and_then(pool_number)
                .filter(|v| v.is_finite() && *v > 0.0)
            else {
                self.report(
                    site,
                    Issue::UnsupportedField("constant acceleration speed cap"),
                );
                return Ok(());
            };
            Some(v)
        };
        let frame = self.machine.frame;
        let mut ops = Vec::with_capacity(2);
        ops.push(crate::script_init::VelocityOp::AddVector([
            accel[0] * dt,
            accel[1] * dt,
            accel[2] * dt,
        ]));
        if let Some(max) = max_up {
            ops.push(crate::script_init::VelocityOp::CapSpeed {
                axis: crate::script_init::VelocityAxis::VerticalUp,
                max,
            });
        }
        if !self
            .world
            .movement_mut()
            .is_some_and(|__w| __w.apply_velocity_ops(site, frame, &ops))
        {
            self.report(site, Issue::UnsupportedField("velocity ops service"));
        }
        Ok(())
    }
}
