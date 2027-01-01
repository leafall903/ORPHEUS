use super::*;

impl<'graph, 'world, 'machine> Vm<'graph, 'world, 'machine> {
    pub(in crate::script_init) fn refresh_tracked_targets(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let site = self.site(key.instance, node);
        let origin_field = field(&node.fields, crate::schema::fields::GRAPH_FIELD_8DCA77B6);
        let offset_field = field(&node.fields, crate::schema::fields::ENEMY_RANGE_OVERRIDE);
        let origin = if origin_field.is_null() && !offset_field.is_null() {
            0
        } else if let Some(Value::Entity(origin)) =
            self.creation_scalar(key.instance, node, origin_field, Value::Null)?
        {
            origin
        } else {
            self.report(site, Issue::UnsupportedField("tracked target origin"));
            return Ok(());
        };
        let offset = match self.creation_scalar(
            key.instance,
            node,
            offset_field,
            Value::Vector([0.0; 3]),
        )? {
            Some(Value::Vector(value)) => Some(value),
            Some(Value::Entity(entity)) if origin == 0 => self.world.position(entity),
            _ => None,
        };
        let Some(offset) = offset else {
            self.report(site, Issue::UnsupportedField("tracked target offset"));
            return Ok(());
        };
        let Some(radius) = self
            .creation_scalar(
                key.instance,
                node,
                field(&node.fields, "m_radius"),
                Value::Null,
            )?
            .and_then(pool_number)
            .filter(|radius| *radius >= 0.0 && radius.is_finite())
        else {
            self.report(site, Issue::UnsupportedField("tracked target radius"));
            return Ok(());
        };
        let filter = {
            let primary = field(&node.fields, "m_filter");
            if !primary.is_null() {
                primary
            } else {
                field(&node.fields, crate::schema::fields::GRAPH_FIELD_3D667CE3)
            }
        };
        let visible = field(&node.fields, crate::schema::fields::GRAPH_FIELD_32AFE9AA).as_u64()
            == Some(1)
            && (field(&node.fields, crate::schema::fields::GRAPH_FIELD_08285CD6).as_u64()
                != Some(0)
                || !field(&node.fields, crate::schema::fields::GRAPH_FIELD_3D667CE3).is_null());
        let angle_field = field(&node.fields, crate::schema::fields::GRAPH_FIELD_A30B383E);
        if !angle_field.is_null() {
            let Some(angle) = self
                .creation_scalar(key.instance, node, angle_field, Value::Null)?
                .and_then(pool_number)
                .filter(|angle| (0.0..=360.0).contains(angle))
            else {
                self.report(site, Issue::UnsupportedField("tracked target angle"));
                return Ok(());
            };
            let Some(targets) = self.world.spatial().and_then(|__w| {
                __w.cone_targets(site, origin, offset, radius, angle, visible, filter)
            }) else {
                self.report(site, Issue::UnsupportedField("tracked target cone service"));
                return Ok(());
            };
            return self.publish_tracked_targets(key, node, targets);
        }
        let sight_origin_field = field(&node.fields, crate::schema::fields::GRAPH_FIELD_D59188D5);
        let sight_origin = if !visible || sight_origin_field.is_null() {
            None
        } else {
            match self.evaluate(key.instance, node, sight_origin_field, None) {
                Some(Value::Vector(v)) if v.iter().all(|a| a.is_finite()) => Some(v),
                _ => return self.publish_tracked_targets(key, node, Vec::new()),
            }
        };
        let end = field(&node.fields, crate::schema::fields::GRAPH_FIELD_B3A77CD0);
        let end = if end.is_null() {
            None
        } else {
            match self.creation_scalar(key.instance, node, end, Value::Null)? {
                Some(Value::Vector(v)) => Some(v),
                Some(Value::Entity(entity)) if origin == 0 => self.world.position(entity),
                _ => None,
            }
        };
        let candidates: Option<Vec<crate::script_init::TrackedTarget>> = if visible || end.is_some()
        {
            self.world
                .spatial_mut()
                .and_then(|__w| {
                    __w.swept_tracked_targets(
                        site,
                        origin,
                        offset,
                        end,
                        false,
                        radius,
                        sight_origin,
                        visible,
                        filter,
                    )
                })
                .or_else(|| {
                    self.world
                        .spatial_mut()
                        .and_then(|__w| __w.tracked_targets(site, origin, offset, radius, filter))
                        .map(|ids| ids.into_iter().map(Into::into).collect())
                })
        } else {
            self.world
                .spatial_mut()
                .and_then(|__w| __w.tracked_targets(site, origin, offset, radius, filter))
                .map(|ids| ids.into_iter().map(Into::into).collect())
        };
        let Some(candidates) = candidates else {
            self.report(site, Issue::UnsupportedField("tracked target service"));
            return Ok(());
        };
        let mut targets = Vec::new();
        for sample in candidates {
            let candidate = sample.entity;
            self.spend("tracked target condition")?;
            if !script_expr::valid_entity(candidate) {
                self.report(site, Issue::UnsupportedField("tracked target identity"));
                return Ok(());
            }
            let condition = field(filter, "m_condition");
            let accepted = if condition.is_null() {
                true
            } else {
                let previous = self
                    .parameters
                    .replace(Arc::new(Variables::from([(8, Value::Entity(candidate))])));
                let value = self.evaluate(key.instance, node, condition, None);
                self.parameters = previous;
                let Some(value) = value else {
                    return Ok(());
                };
                truthy(&value)
            };
            if accepted {
                targets.push(sample);
            }
        }
        self.publish_tracked_samples(key, node, targets)
    }

    pub(in crate::script_init) fn publish_tracked_targets(
        &mut self,
        key: StateKey,
        node: &Node,
        targets: Vec<u32>,
    ) -> Result<(), InitFault> {
        self.publish_tracked_samples(key, node, targets.into_iter().map(Into::into).collect())
    }

    pub(in crate::script_init) fn publish_tracked_samples(
        &mut self,
        key: StateKey,
        node: &Node,
        samples: Vec<crate::script_init::TrackedTarget>,
    ) -> Result<(), InitFault> {
        if let Some(output) = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::EFFECT_FIELD_CEE20F6F,
        ))
        .map_err(|_| InitFault::InvalidRoot(key.instance))?
        {
            let Some(distances) = samples
                .iter()
                .map(|target| {
                    target
                        .surface_distance
                        .filter(|d| d.is_finite() && *d >= 0.0)
                        .map(|distance| Value::Float(f64::from(distance as f32)))
                })
                .collect::<Option<Vec<_>>>()
            else {
                self.report(
                    self.site(key.instance, node),
                    Issue::UnsupportedField("tracked capsule surface distance"),
                );
                return Ok(());
            };
            self.write(source_key(key.instance, output), Value::Array(distances))?;
        }
        let drop_exited = {
            let cfg = field(&node.fields, crate::schema::fields::GRAPH_FIELD_8CBE558B);
            if cfg.is_null() {
                true
            } else {
                self.evaluate(key.instance, node, cfg, None)
                    .is_none_or(|value| truthy(&value))
            }
        };
        let mut targets: Vec<u32> = if !drop_exited && !self.machine.owner_dead {
            let site = self.site(key.instance, node);
            self.state(key)
                .map(|state| {
                    state
                        .tracked_targets
                        .iter()
                        .copied()
                        .filter(|&entity| {
                            self.world
                                .entities()
                                .is_some_and(|__w| __w.entity_alive(site, entity))
                        })
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        for sample in samples {
            if !targets.contains(&sample.entity) {
                targets.push(sample.entity);
            }
        }
        if let Some(output) = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::TRACK_TARGETS_DETONATE_VAR,
        ))
        .map_err(|_| InitFault::InvalidRoot(key.instance))?
        {
            self.write(
                source_key(key.instance, output),
                Value::Array(
                    targets
                        .iter()
                        .map(|target| Value::Entity(*target))
                        .collect(),
                ),
            )?;
        }
        if let Some(output) = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::TRACK_TARGETS_TRIGGER_VAR,
        ))
        .map_err(|_| InitFault::InvalidRoot(key.instance))?
        {
            self.write(
                source_key(key.instance, output),
                Value::Integer(targets.len() as i64),
            )?;
        }
        self.state_mut(key)
            .expect("tracked target state")
            .tracked_targets = targets;
        self.register_tick(key, self.machine.now_ms);
        Ok(())
    }

    pub(in crate::script_init) fn begin_for_code(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        if !matches!(
            field(&node.fields, crate::schema::fields::SHAPE_FIELD_DC897C87),
            Json::Null
        ) && !matches!(
            field(&node.fields, crate::schema::fields::SHAPE_FIELD_DC897C87).as_u64(),
            Some(0 | 1)
        ) {
            self.report(
                self.site(key.instance, node),
                Issue::UnsupportedField("for-code notification channel"),
            );
            return Ok(());
        }
        if !field(&node.fields, "m_values").is_null()
            && !field(&node.fields, "m_values")
                .as_array()
                .is_some_and(|rows| rows.iter().all(Json::is_object))
        {
            self.report(
                self.site(key.instance, node),
                Issue::UnsupportedField("for-code value rows"),
            );
            return Ok(());
        }
        self.machine.code_states.push(key);
        self.register_tick(key, self.machine.now_ms);
        self.publish_for_code(key, node)
    }

    pub(in crate::script_init) fn publish_for_code(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let Some(channel) = field(&node.fields, crate::schema::fields::SHAPE_FIELD_DC897C87)
            .as_u64()
            .map(|c| c as usize)
        else {
            self.report(
                self.site(key.instance, node),
                Issue::UnsupportedField("for_code channel"),
            );
            return Ok(());
        };
        if channel > 1 {
            return Ok(());
        }
        for row in array_field(&node.fields, "m_values") {
            self.spend("native code value update")?;
            let config = field(row, "m_value");
            if !config.is_null() {
                self.evaluate(key.instance, node, config, None);
            }
            if let Some(identifier) = field(row, "m_identifier")
                .as_str()
                .and_then(parse_guid)
                .filter(|id| *id != 0)
            {
                self.machine.code_pending[channel].push(identifier);
            }
        }
        if channel == 0 {
            self.notify_code(0)?;
        }
        Ok(())
    }

    pub(in crate::script_init) fn notify_code(&mut self, channel: usize) -> Result<(), InitFault> {
        let pending = std::mem::take(&mut self.machine.code_pending[channel]);
        let mut selected = Vec::new();
        for identifier in pending {
            for (token, filter) in self.machine.code_observers.clone() {
                self.spend("native code observer selection")?;
                if filter.is_none_or(|filter| filter == identifier) && !selected.contains(&token) {
                    selected.push(token);
                }
            }
        }
        for token in selected {
            self.spend("native code notification")?;
            if !{
                let __arg0 = self.machine.snapshot.entity;
                self.world
                    .messaging_mut()
                    .is_some_and(|__w| __w.code_changed(__arg0, token))
            } {
                self.report(
                    Site {
                        entity: self.machine.snapshot.entity,
                        instance: 0,
                        graph: 0,
                        node: None,
                    },
                    Issue::UnsupportedField("native code observer"),
                );
            }
        }
        Ok(())
    }

    pub(in crate::script_init) fn unregister_for_code(&mut self, key: StateKey) {
        if let Some(index) = self
            .machine
            .code_states
            .iter()
            .position(|registered| *registered == key)
        {
            self.machine.code_states.swap_remove(index);
        }
    }

    pub(in crate::script_init) fn code_value(
        &mut self,
        identifier: u64,
        mut initial: Value,
    ) -> Result<(bool, Value), InitFault> {
        for key in self.machine.code_states.clone() {
            let node = self
                .graph(key.instance)
                .state(usize::from(key.raw))
                .expect("registered code state");
            for row in array_field(&node.fields, "m_values") {
                self.spend("native code value lookup")?;
                if field(row, "m_identifier").as_str().and_then(parse_guid) == Some(identifier) {
                    let config = field(row, "m_value");
                    let failed_base = field(config, "$").as_str()
                        == Some(crate::schema::classes::EXPR_CLASS_B40ACFBA)
                        && script_expr::native_fields(
                            config,
                            &[crate::schema::fields::EXPR_FIELD_52EA7AB9],
                        );
                    if !config.is_null() && !failed_base {
                        if let Some(value) = self.evaluate(key.instance, node, config, None) {
                            initial = value;
                        }
                    }
                    return Ok((true, initial));
                }
            }
            initial = Value::Null;
        }
        Ok((false, initial))
    }

    pub(in crate::script_init) fn begin_ai_control_override(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let site = self.site(key.instance, node);
        let Some(Value::Entity(target)) = self.creation_scalar(
            key.instance,
            node,
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_00D49978),
            Value::Null,
        )?
        else {
            self.report(site, Issue::UnsupportedField("AI control target"));
            return Ok(());
        };
        let priority = field(&node.fields, "m_priority");
        let (priority, prefer_later) = if priority.is_null() {
            (9999.0, false)
        } else {
            match script_expr::stack_priority(priority) {
                Ok(value) => (f64::from(value.level), value.above_equals),
                Err(error) => {
                    self.report(site, Issue::Expression(error));
                    return Ok(());
                }
            }
        };
        let limits = if node.class == crate::schema::classes::EFFECT_CLASS_473549CA {
            let mut limits = [f64::from(std::f32::consts::PI); 2];
            for (index, name) in [
                crate::schema::fields::EFFECT_FIELD_49EEBB65,
                crate::schema::fields::EFFECT_FIELD_FD4D6C19,
            ]
            .into_iter()
            .enumerate()
            {
                if !field(&node.fields, name).is_null() {
                    let Some(value) = self.creation_scalar(
                        key.instance,
                        node,
                        field(&node.fields, name),
                        Value::Float(limits[index]),
                    )?
                    else {
                        return Ok(());
                    };
                    limits[index] = script_expr::to_float(&value);
                }
            }
            if limits.iter().any(|value| !value.is_finite()) {
                self.report(site, Issue::UnsupportedField("AI control limits"));
                return Ok(());
            }
            Some(limits)
        } else {
            None
        };
        let record = AiControlOverride {
            target,
            limits,
            priority,
            prefer_later,
        };
        match self
            .world
            .spawns_ai_mut()
            .and_then(|__w| __w.ai_control_override(site, record, true))
        {
            Some(true) => {
                self.state_mut(key).expect("active AI control state").kind =
                    StateKind::AiControlOverride {
                        record: Some(record),
                    }
            }
            Some(false) => (),
            None => self.report(site, Issue::UnsupportedField("AI control component")),
        }
        Ok(())
    }

    pub(in crate::script_init) fn update_ai_control_setting(&mut self, key: StateKey, node: &Node) {
        let id = key.instance;
        let Some(scalar) = self.evaluate(
            id,
            node,
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_0468C6D4),
            Some(key),
        ) else {
            return;
        };
        let Some(flag) = self.evaluate(
            id,
            node,
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_D6E83CD4),
            Some(key),
        ) else {
            return;
        };
        let site = self.site(id, node);
        if !self.world.spawns_ai_mut().is_some_and(|__w| {
            __w.set_ai_control_setting(
                site,
                (script_expr::to_float(&scalar) as f32).max(0.1),
                truthy(&flag),
            )
        }) {
            self.report(
                site,
                Issue::UnsupportedField("AI control setting component"),
            );
        }
    }

    pub(in crate::script_init) fn publish_facing_record(
        &mut self,
        node: &Node,
        site: Site,
        record: AiFacing,
        active: bool,
    ) -> Option<bool> {
        if node.declares_facing_claim() {
            self.world
                .movement_mut()
                .and_then(|__w| __w.set_facing_claim(site, record, active))
        } else {
            self.world
                .spawns_ai_mut()
                .and_then(|__w| __w.ai_facing(site, record, active))
        }
    }

    pub(in crate::script_init) fn update_ai_facing(
        &mut self,
        key: StateKey,
        node: &Node,
        previous: Option<AiFacing>,
    ) -> Result<(), InitFault> {
        let site = self.site(key.instance, node);
        let authored = node.declares_facing_claim();
        let (target, priority) = if authored {
            (
                site.entity,
                node.facing_claim_priority()
                    .expect("validated facing claim priority"),
            )
        } else if let Some(previous) = previous {
            (previous.target, previous.priority)
        } else {
            let priority = field(&node.fields, "m_priority");
            if !field(&node.fields, "m_baseEntity").is_null()
                || asset_guid(field(priority, "m_priority")) != Some(0x0c40_0000_0000_0003)
                || !field(priority, "m_resourceKey").is_null()
            {
                self.report(site, Issue::UnsupportedField("AI facing options"));
                return Ok(());
            }
            let Some(Value::Entity(target)) = self.evaluate(
                key.instance,
                node,
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_00D49978),
                None,
            ) else {
                self.report(site, Issue::UnsupportedField("AI facing target"));
                return Ok(());
            };
            (
                target,
                script_expr::stack_priority(priority).expect("validated priority asset"),
            )
        };
        let operand = if authored {
            "direction"
        } else {
            crate::schema::fields::EFFECT_FIELD_7CCD8B4B
        };
        let Some(direction) = self.evaluate(key.instance, node, field(&node.fields, operand), None)
        else {
            if authored {
                self.post(key.instance, Event::Abort(key.raw))?;
            }
            return Ok(());
        };
        let direction = match direction {
            Value::Vector(direction) if direction.iter().all(|axis| axis.is_finite()) => direction,
            _ => {
                self.report(
                    site,
                    Issue::UnsupportedField(if authored {
                        "facing claim direction"
                    } else {
                        "AI facing direction"
                    }),
                );
                if authored {
                    self.post(key.instance, Event::Abort(key.raw))?;
                }
                return Ok(());
            }
        };
        let direction = if authored {
            let scale = direction.into_iter().map(f64::abs).fold(0.0, f64::max);
            if scale == 0.0 {
                self.report(site, Issue::UnsupportedField("facing claim direction"));
                self.post(key.instance, Event::Abort(key.raw))?;
                return Ok(());
            }
            let scaled = direction.map(|axis| axis / scale);
            let magnitude = scaled.iter().map(|axis| axis * axis).sum::<f64>().sqrt();
            scaled.map(|axis| axis / magnitude)
        } else {
            direction
        };
        let record = AiFacing {
            target,
            direction,
            priority,
        };
        match self.publish_facing_record(node, site, record, true) {
            Some(true) => {
                self.state_mut(key).expect("active AI facing").kind =
                    StateKind::AiFacing(Some(record));
                self.register_tick(key, self.machine.now_ms);
            }
            Some(false) => self.post(key.instance, Event::Abort(key.raw))?,
            None => {
                self.report(
                    site,
                    Issue::UnsupportedField(if authored {
                        "facing claim component"
                    } else {
                        "AI facing component"
                    }),
                );
                if authored {
                    self.post(key.instance, Event::Abort(key.raw))?;
                }
            }
        }
        Ok(())
    }

    pub(in crate::script_init) fn begin_display_name(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let site = self.site(key.instance, node);
        let target = field(&node.fields, crate::schema::fields::EFFECT_FIELD_14EDDDA7);
        let name = asset_guid(field(&node.fields, "m_overrideName"))
            .filter(|&id| id >> 48 == 0x0de0 && id & 0xffff_ffff_ffff != 0)
            .unwrap_or(0);
        let shape =
            script_expr::native_shape(target, crate::schema::classes::TARGET_ARRAY_FILTER, None)
                || script_expr::native_shape(
                    target,
                    crate::schema::classes::NATIVE_ACTOR_HEALTH_RATIO,
                    Some("m_entity"),
                );
        if !shape || asset_guid(field(&node.fields, "m_overrideName")) != Some(name) {
            self.report(
                site,
                Issue::UnsupportedField("display name override options"),
            );
            return Ok(());
        }
        let Some(Value::Entity(entity)) = self.evaluate(key.instance, node, target, None) else {
            self.report(
                site,
                Issue::UnsupportedField("display name override target"),
            );
            return Ok(());
        };
        if !script_expr::valid_entity(entity)
            || self
                .world
                .entities()
                .and_then(|__w| __w.entity_component92(site, entity))
                == Some(false)
        {
            return Ok(());
        }
        if !self
            .world
            .entities_mut()
            .is_some_and(|__w| __w.set_display_name(site, entity, name, true))
        {
            self.report(
                site,
                Issue::UnsupportedField("display name override target"),
            );
            return Ok(());
        }
        self.state_mut(key).expect("active display name").kind = StateKind::DisplayName {
            binding: Some((entity, name)),
        };
        Ok(())
    }

    pub(in crate::script_init) fn begin_ai_weapon_override(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let site = self.site(key.instance, node);
        let Some(Value::Entity(target)) = self.creation_scalar(
            key.instance,
            node,
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_00D49978),
            Value::Null,
        )?
        else {
            self.report(site, Issue::UnsupportedField("AI weapon target"));
            return Ok(());
        };
        let Some(slot) = self.creation_scalar(
            key.instance,
            node,
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_D66E7D68),
            Value::Integer(9999),
        )?
        else {
            return Ok(());
        };
        let Some(Value::Asset(identifier)) = self.creation_scalar(
            key.instance,
            node,
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_F2810377),
            Value::Asset(0),
        )?
        else {
            self.report(site, Issue::UnsupportedField("AI weapon identifier"));
            return Ok(());
        };
        let Some(enabled) = self.creation_scalar(
            key.instance,
            node,
            field(&node.fields, crate::schema::fields::EFFECT_FIELD_F8585ABF),
            Value::Null,
        )?
        else {
            return Ok(());
        };
        let priority = field(&node.fields, "m_priority");
        let (priority, prefer_later) = if priority.is_null() {
            (9999.0, false)
        } else {
            let priority = match script_expr::stack_priority(priority) {
                Ok(priority) => priority,
                Err(error) => {
                    self.report(site, Issue::Expression(error));
                    return Ok(());
                }
            };
            (f64::from(priority.level), priority.above_equals)
        };
        let record = AiWeaponOverride {
            target,
            slot: script_expr::to_int(&slot, 9999),
            identifier,
            enabled: truthy(&enabled),
            priority,
            prefer_later,
        };
        match self
            .world
            .spawns_ai_mut()
            .and_then(|__w| __w.ai_weapon_override(site, record, true))
        {
            Some(true) => {
                self.state_mut(key).expect("active AI weapon state").kind =
                    StateKind::AiWeaponOverride {
                        record: Some(record),
                    }
            }
            Some(false) => (),
            None => self.report(site, Issue::UnsupportedField("AI weapon control component")),
        }
        Ok(())
    }

    pub(in crate::script_init) fn check_health_capacity(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let site = self.site(key.instance, node);
        let target = self.evaluate(
            key.instance,
            node,
            field(&node.fields, crate::schema::fields::PROXIMITY_PARAM_C),
            None,
        );
        let amount = self
            .evaluate(key.instance, node, field(&node.fields, "m_amount"), None)
            .and_then(pool_number);
        if target != Some(Value::Entity(site.entity))
            || field(&node.fields, crate::schema::fields::EXPR_FIELD_7E8B666C).as_u64() != Some(0)
            || !amount.is_some_and(|amount| {
                amount > 0.0
                    && self
                        .world
                        .combat()
                        .and_then(|__w| __w.body_health(site, Some(PoolKind::Health), true))
                        == Some(amount)
            })
        {
            self.report(
                site,
                Issue::UnsupportedField("authored NPC health capacity"),
            );
        }
        Ok(())
    }

    pub(in crate::script_init) fn begin_health_pool(
        &mut self,
        key: StateKey,
        node: &Node,
        wave_bonus: bool,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        let target_field = field(&node.fields, crate::schema::fields::PROXIMITY_PARAM_C);
        let target_ok = target_field.is_null()
            || matches!(
                self.evaluate(id, node, target_field, None),
                Some(Value::Entity(target)) if target == site.entity
            );
        if !target_ok {
            self.report(site, Issue::UnsupportedField("health pool target"));
            return Ok(());
        }
        if wave_bonus {
            return self.begin_wave_health(key, node, site);
        }
        let Some(maximum) = self
            .evaluate(id, node, field(&node.fields, "m_amount"), Some(key))
            .and_then(pool_number)
        else {
            self.report(site, Issue::UnsupportedField("health pool capacity"));
            return Ok(());
        };
        if !maximum.is_finite() || maximum < 0.0 {
            self.report(site, Issue::UnsupportedField("health pool capacity"));
            return Ok(());
        }
        if let Some((kind, identifier)) = named_temporary_pool(node, key.raw) {
            let instance = &self.machine.snapshot.instances[&id];
            let stacked = instance.parent.is_none() && instance.retire_after_frame.is_some();
            if maximum == 0.0 {
                self.post(id, Event::Finish(key.raw))?;
                return Ok(());
            }
            let pool_opt = if kind == PoolKind::Armour {
                self.world
                    .combat_mut()
                    .and_then(|__w| __w.add_temporary_armour(site, identifier, maximum))
            } else {
                self.world
                    .combat_mut()
                    .and_then(|__w| __w.add_temporary_shield(site, identifier, maximum, stacked))
            };
            let Some(pool) = pool_opt else {
                self.report(
                    site,
                    Issue::UnsupportedField(if kind == PoolKind::Armour {
                        "temporary armour registration"
                    } else {
                        "temporary shield registration"
                    }),
                );
                return Ok(());
            };
            self.state_mut(key).expect("active temporary shield").kind =
                StateKind::HealthPool { pool: Some(pool) };
            self.register_tick(key, self.machine.now_ms);
            if let Ok(Some(max_var)) = script_expr::lvalue(field(
                &node.fields,
                crate::schema::fields::SHAPE_FIELD_C99FAFDD,
            )) {
                let max_key = source_key(key.instance, max_var);
                let max_val = Value::Float(maximum);
                if !same(&self.machine.value(max_key, None), &max_val) {
                    self.write(max_key, max_val)?;
                }
            }
            return self.publish_health_pool(key, node, maximum);
        }
        let initial = field(&node.fields, crate::schema::fields::SHAPE_FIELD_BCFDD2E9);
        let current = if initial.is_null() {
            maximum
        } else {
            let Some(current) = self.evaluate(id, node, initial, None).and_then(pool_number) else {
                self.report(site, Issue::UnsupportedField("health pool initial amount"));
                return Ok(());
            };
            current
        };
        let Some(kind) = pool_kind(field(
            &node.fields,
            crate::schema::fields::EXPR_FIELD_7E8B666C,
        )) else {
            self.report(site, Issue::UnsupportedField("health pool kind"));
            return Ok(());
        };
        let Some(pool) = self
            .world
            .combat_mut()
            .and_then(|__w| __w.add_health_pool(site, kind, maximum, current))
        else {
            self.report(site, Issue::UnsupportedField("health pool registration"));
            return Ok(());
        };
        self.state_mut(key).expect("active health pool").kind =
            StateKind::HealthPool { pool: Some(pool) };
        self.register_tick(key, self.machine.now_ms);
        self.publish_health_pool(key, node, current)
    }

    pub(in crate::script_init) fn begin_wave_health(
        &mut self,
        key: StateKey,
        node: &Node,
        site: Site,
    ) -> Result<(), InitFault> {
        const DIFFICULTY: u32 = 9948;
        let amount = field(&node.fields, "m_amount");
        let actual = self.world.entity_variable(GAME_MODE_ENTITY, DIFFICULTY);
        let local = self
            .machine
            .value(VarKey::Instance(key.instance, DIFFICULTY), None);
        let Some(Value::Integer(difficulty @ 0..=3)) = actual else {
            self.report(site, Issue::UnsupportedField("wave health difficulty"));
            return Ok(());
        };
        if Some(local) != actual
            || self
                .world
                .combat()
                .and_then(|__w| __w.body_health(site, Some(PoolKind::Health), true))
                .is_none_or(|health| health <= 0.0)
        {
            self.report(
                site,
                Issue::UnsupportedField("wave health difficulty or base health"),
            );
            return Ok(());
        }
        let table = array_field(
            field(amount, crate::schema::fields::CART_TRACKING_PARAM_B),
            "m_configVars",
        );
        let Some(amount) = self
            .evaluate(key.instance, node, &table[difficulty as usize], None)
            .and_then(pool_number)
        else {
            self.report(site, Issue::UnsupportedField("wave health amount"));
            return Ok(());
        };
        if amount == 0.0 && difficulty == 0 {
            return Ok(());
        }
        if amount <= 0.0 {
            self.report(site, Issue::UnsupportedField("wave health amount"));
            return Ok(());
        }
        let Some(pool) = self
            .world
            .combat_mut()
            .and_then(|__w| __w.add_wave_health(site, amount))
        else {
            self.report(site, Issue::UnsupportedField("wave health registration"));
            return Ok(());
        };
        if let Some(pool) = pool {
            self.state_mut(key).expect("active wave health pool").kind =
                StateKind::HealthPool { pool: Some(pool) };
            self.publish_health_totals(site)?;
        }
        Ok(())
    }

    pub(in crate::script_init) fn publish_health_pool(
        &mut self,
        key: StateKey,
        node: &Node,
        current: f64,
    ) -> Result<(), InitFault> {
        if let Ok(Some(output)) = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::SHAPE_FIELD_CEAB19E8,
        )) {
            let output = source_key(key.instance, output);
            let current = Value::Float(current);
            if !same(&self.machine.value(output, None), &current) {
                self.write(output, current)?;
            }
        }
        self.publish_health_totals(self.site(key.instance, node))
    }

    pub(in crate::script_init) fn publish_health_totals(
        &mut self,
        site: Site,
    ) -> Result<(), InitFault> {
        for (variable, maximum) in [
            (OWNER_HEALTH, false),
            (HUD_HEALTH, false),
            (HUD_MAX_HEALTH, true),
        ] {
            if let Some(amount) = self
                .world
                .combat()
                .and_then(|__w| __w.body_health(site, None, maximum))
            {
                let key = VarKey::Entity(variable);
                let value = Value::Float(amount);
                if !same(&self.machine.value(key, None), &value) {
                    self.write(key, value)?;
                }
            }
        }
        Ok(())
    }

    pub(in crate::script_init) fn rejects_stack_value(
        &mut self,
        key: StateKey,
        node: &Node,
        value: &Value,
    ) -> bool {
        if node.declares_stack_claim() && matches!(value, Value::Map(_) | Value::IdentifierMap(_)) {
            self.report(
                self.site(key.instance, node),
                Issue::UnsupportedField("map-valued stack claim"),
            );
            true
        } else {
            false
        }
    }

    pub(in crate::script_init) fn begin_stack(
        &mut self,
        key: StateKey,
        node: &Node,
        depth: usize,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let Some(value) = self.evaluate(
            id,
            node,
            node.stack_value().unwrap_or(&Json::Null),
            Some(key),
        ) else {
            return Ok(());
        };
        if self.rejects_stack_value(key, node, &value) {
            return Ok(());
        }
        let (variable, priority) = if let Some((variable, priority, duration)) = node.stack_claim()
        {
            if let Some(frames) = duration {
                // The top subgraph can synchronously end its owner.
                self.post_after(
                    id,
                    u64::from(frames.get()) * FRAME_MS,
                    Event::Finish(key.raw),
                )?;
            }
            (variable, priority)
        } else {
            let variable = match script_expr::lvalue(field(&node.fields, "m_out_Var")) {
                Ok(Some(variable)) => variable,
                Ok(None) => return Ok(()),
                Err(error) => {
                    self.report(self.site(id, node), Issue::Expression(error));
                    return Ok(());
                }
            };
            let priority = match script_expr::stack_priority(field(&node.fields, "m_priority")) {
                Ok(priority) => priority,
                Err(error) => {
                    self.report(self.site(id, node), Issue::Expression(error));
                    return Ok(());
                }
            };
            (variable, priority)
        };
        let target = source_key(id, variable);
        self.state_mut(key).expect("active stack").linked_variable = Some(target);
        self.insert_link(
            target,
            VariableLink {
                state: key,
                priority,
                output: LinkValue::Fixed(value),
                stack: true,
            },
            depth,
        )
    }
}
