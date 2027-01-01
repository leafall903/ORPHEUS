use super::*;

impl<'graph, 'world, 'machine> Vm<'graph, 'world, 'machine> {
    #[inline(never)]
    pub(in crate::script_init) fn apply_generic_velocity_ops(
        &mut self,
        id: u16,
        node: &Node,
        caller: Option<StateKey>,
    ) -> bool {
        use crate::compile::{CompiledVelocityAxis, CompiledVelocityOpKind};
        let rows = array_field(&node.fields, crate::schema::fields::DEPLOYABLE_STEP_PARAM_B);
        let compiled_ops = &node.compiled().velocity_ops;
        let mut ops = Vec::with_capacity(compiled_ops.len());
        for compiled in compiled_ops {
            let Some(row) = rows.get(compiled.row_index) else {
                continue;
            };
            let axis = match compiled.axis {
                CompiledVelocityAxis::All => VelocityAxis::All,
                CompiledVelocityAxis::Horizontal => VelocityAxis::Horizontal,
                CompiledVelocityAxis::Vertical => VelocityAxis::Vertical,
                CompiledVelocityAxis::VerticalUp => VelocityAxis::VerticalUp,
            };
            match compiled.kind {
                CompiledVelocityOpKind::AddVector => {
                    if let Some(Value::Vector(v)) = self.evaluate(
                        id,
                        node,
                        field(row, crate::schema::fields::SHAPE_FIELD_9B7A63EA),
                        caller,
                    ) {
                        if v.iter().all(|a| (*a as f32).is_finite()) {
                            ops.push(VelocityOp::AddVector(v));
                        }
                    }
                }
                CompiledVelocityOpKind::SetVector => {
                    if let Some(Value::Vector(v)) = self.evaluate(
                        id,
                        node,
                        field(row, crate::schema::fields::SHAPE_FIELD_9B7A63EA),
                        caller,
                    ) {
                        if v.iter().all(|a| (*a as f32).is_finite()) {
                            ops.push(VelocityOp::SetVector(v));
                        }
                    }
                }
                CompiledVelocityOpKind::SetSpeed => {
                    if let Some(val) = self
                        .evaluate(
                            id,
                            node,
                            field(row, crate::schema::fields::SHAPE_FIELD_9B7A63EA),
                            caller,
                        )
                        .and_then(pool_number)
                        .filter(|v| (*v as f32).is_finite())
                    {
                        ops.push(VelocityOp::SetSpeed { axis, value: val });
                    }
                }
                CompiledVelocityOpKind::CapSpeed => {
                    if let Some(val) = self
                        .evaluate(
                            id,
                            node,
                            field(row, crate::schema::fields::SHAPE_FIELD_9B7A63EA),
                            caller,
                        )
                        .and_then(pool_number)
                        .filter(|v| (*v as f32).is_finite() && *v >= 0.0)
                    {
                        ops.push(VelocityOp::CapSpeed { axis, max: val });
                    }
                }
                CompiledVelocityOpKind::ScaleSpeed => {
                    if let Some(val) = self
                        .evaluate(
                            id,
                            node,
                            field(row, crate::schema::fields::SHAPE_FIELD_9B7A63EA),
                            caller,
                        )
                        .and_then(pool_number)
                        .filter(|v| (*v as f32).is_finite() && *v >= 0.0)
                    {
                        ops.push(VelocityOp::ScaleSpeed { axis, factor: val });
                    }
                }
                CompiledVelocityOpKind::ClampSpeed => {
                    let low = self
                        .evaluate(
                            id,
                            node,
                            field(row, crate::schema::fields::SHAPE_FIELD_8AD739CE),
                            caller,
                        )
                        .and_then(pool_number)
                        .filter(|v| (*v as f32).is_finite() && *v >= 0.0)
                        .unwrap_or(0.0);
                    if let Some(high) = self
                        .evaluate(
                            id,
                            node,
                            field(row, crate::schema::fields::SHAPE_FIELD_8213EB22),
                            caller,
                        )
                        .and_then(pool_number)
                        .filter(|v| (*v as f32).is_finite() && *v >= low)
                    {
                        ops.push(VelocityOp::ClampSpeed {
                            axis,
                            min: low,
                            max: high,
                        });
                    }
                }
                CompiledVelocityOpKind::Unknown => {}
            }
        }
        {
            let __arg0 = self.site(id, node);
            let __arg1 = self.machine.frame;
            self.world
                .movement_mut()
                .is_some_and(|__w| __w.apply_velocity_ops(__arg0, __arg1, &ops))
        }
    }

    pub(in crate::script_init) fn follow_self_action(
        &mut self,
        id: u16,
        node: &Node,
        param_field: &str,
        caller: Option<StateKey>,
        depth: usize,
    ) -> Result<bool, InitFault> {
        let _param = self.evaluate(id, node, field(&node.fields, param_field), caller);
        self.follow(id, node, "m_outPlug", caller, depth)?;
        Ok(true)
    }

    pub(in crate::script_init) fn reset_movement_action(
        &mut self,
        id: u16,
        node: &Node,
        caller: Option<StateKey>,
        depth: usize,
    ) -> Result<bool, InitFault> {
        let mode = field(&node.fields, crate::schema::fields::MODIFY_HEALTH_TYPE)
            .as_u64()
            .expect("validated movement reset mode") as u8;
        let site = self.site(id, node);
        let frame = self.machine.frame;
        if (mode == 0 || mode == 1)
            && !self
                .world
                .movement_mut()
                .is_some_and(|movement| movement.reset_movement_state(site, frame, mode))
        {
            self.report(
                site,
                Issue::UnsupportedField("movement state reset service"),
            );
        }
        self.follow(id, node, "m_outPlug", caller, depth)?;
        Ok(true)
    }

    #[inline(never)]
    pub(in crate::script_init) fn execute_generic_or_unsupported_action(
        &mut self,
        id: u16,
        node: &Node,
        caller: Option<StateKey>,
        depth: usize,
        registration_rejected: bool,
    ) -> Result<bool, InitFault> {
        if !node.is_state() {
            match node.class.as_str() {
                crate::schema::classes::NODE_CLASS_0BDBC7B2 => {
                    // RemoteSetVar: write `m_value` into `m_out_Var` on `m_entity` (or self).
                    let site = self.site(id, node);
                    let target_entity =
                        match self.evaluate(id, node, field(&node.fields, "m_entity"), caller) {
                            Some(Value::Entity(e)) if script_expr::valid_entity(e) => e,
                            _ => site.entity,
                        };
                    if let Some(val) =
                        self.evaluate(id, node, field(&node.fields, "m_value"), caller)
                    {
                        if let Ok(Some(out_var)) =
                            script_expr::lvalue(field(&node.fields, "m_out_Var"))
                        {
                            if target_entity == site.entity {
                                self.write(source_key(id, out_var), val)?;
                            } else if out_var.scope == crate::script_expr::Scope::Entity
                                && !self.world.entities_mut().is_some_and(|__w| {
                                    __w.write_foreign_entity_variable(
                                        site,
                                        target_entity,
                                        out_var.id,
                                        val,
                                    )
                                })
                            {
                                self.report(
                                    site,
                                    Issue::UnsupportedField("foreign entity variable write"),
                                );
                            }
                        }
                    }
                    self.follow(id, node, "m_outPlug", caller, depth)?;
                    return Ok(true);
                }
                crate::schema::classes::SNAPSHOT_PROJECTION_STATE => {
                    // SendGameMessage: dispatch authored GameMessage + params.
                    let site = self.site(id, node);
                    if let Some(msg) = node.game_message_id() {
                        if let Some(params) = self.game_message_parameters(id, node)? {
                            let routed = self
                                .world
                                .messaging_mut()
                                .is_some_and(|__w| __w.route_game_message(site, msg, &params));
                            let queued = self.machine.queue_entries_from(
                                self.graphs,
                                None,
                                Some(site.entity),
                                msg,
                                params,
                                self.machine.now_ms,
                            )?;
                            if !routed && queued == 0 {
                                self.report(
                                    site,
                                    Issue::UnsupportedField("unhandled game message"),
                                );
                            }
                        }
                    }
                    self.follow(id, node, "m_outPlug", caller, depth)?;
                    return Ok(true);
                }
                crate::schema::classes::NODE_CLASS_E0687628 => {
                    // EffectTrigger: evaluate effect asset & emit contact effect if targets resolve.
                    let site = self.site(id, node);
                    let effect_guid = self
                        .evaluate(
                            id,
                            node,
                            field(&node.fields, crate::schema::fields::NODE_FIELD_AC2333F7),
                            caller,
                        )
                        .or_else(|| {
                            self.evaluate(id, node, field(&node.fields, "m_effect"), caller)
                        })
                        .and_then(|v| match v {
                            Value::Asset(g) if g != 0 => Some(g),
                            _ => None,
                        });
                    if let Some(guid) = effect_guid {
                        let targets =
                            match self.evaluate(id, node, field(&node.fields, "m_targets"), caller)
                            {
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
                        if !self.world.combat_mut().is_some_and(|__w| {
                            __w.emit_contact_effect(site, site.entity, guid, &targets)
                        }) {
                            self.report(site, Issue::UnsupportedField("contact effect service"));
                        }
                    }
                    self.follow(id, node, "m_outPlug", caller, depth)?;
                    return Ok(true);
                }
                crate::schema::classes::OBJECTIVE_HEADING_STATE => {
                    if !self.capture_frame_action(id, node) {
                        self.report(self.site(id, node), Issue::UnsupportedField("frame action"));
                    }
                    self.follow(id, node, "m_outPlug", caller, depth)?;
                    return Ok(true);
                }
                crate::schema::classes::NODE_CLASS_9F3FE778 => {
                    self.follow(id, node, "m_outPlug", None, depth)?;
                    return Ok(true);
                }
                // 104319 presentation/continuation actions:
                // - `STU_C817414F`: screen/HUD color overlay trigger (`m_1C413B73: [STU_8BD0ACB3]`, Junk Tire G563[102,104,106]).
                // - `STU_6643BD32`: empty pass-through continuation (Ana G2974[59]).
                // - `STU_EACF8DFB`: dynamic-var presentation trigger (`m_D7DDEEAD`, Ana G2974[60]).
                // - `STU_54414124`: UI/weapon cadence hint (`m_2CF22C22`, `m_8769922E`, `m_C19A378A`, Hog G576[15]).
                crate::schema::classes::NODE_CLASS_C817414F
                | crate::schema::classes::NODE_CLASS_6643BD32
                | crate::schema::classes::NODE_CLASS_EACF8DFB
                | crate::schema::classes::NODE_CLASS_54414124 => {
                    self.follow(id, node, "m_outPlug", caller, depth)?;
                    return Ok(true);
                }
                crate::schema::classes::NODE_CLASS_A90C5991
                | crate::schema::classes::NODE_CLASS_A1DF3B2D
                | crate::schema::classes::NODE_CLASS_D6EB7F8D
                | crate::schema::classes::NODE_CLASS_74B41EA0
                | crate::schema::classes::NODE_CLASS_3218BAEB
                | crate::schema::classes::NODE_CLASS_5EAA04BB
                | crate::schema::classes::NODE_CLASS_DC33334B
                | crate::schema::classes::NODE_CLASS_9D4A25D1
                | crate::schema::classes::NODE_CLASS_7EBA8E5E
                | crate::schema::classes::NODE_CLASS_6E18DEA0 => {
                    if node.remote >= 0
                        && node.is_networked()
                        && !self.capture_frame_action(id, node)
                    {
                        self.report(self.site(id, node), Issue::UnsupportedField("frame action"));
                    }
                    self.follow(id, node, "m_outPlug", caller, depth)?;
                    return Ok(true);
                }
                _ => {}
            }
        }
        if !self.machine.strict {
            self.record_tolerated_unknown(
                self.site(id, node),
                Issue::UnsupportedAction(node.class.clone()),
            );
            self.follow(id, node, "m_outPlug", caller, depth)?;
            return Ok(true);
        }
        self.report_diagnostic(
            self.site(id, node),
            Issue::UnsupportedAction(node.class.clone()),
            registration_rejected,
        );
        Ok(false)
    }

    pub(in crate::script_init) fn cycle_index(
        &mut self,
        id: u16,
        node: &Node,
        depth: usize,
    ) -> Result<bool, InitFault> {
        let site = self.site(id, node);
        let destination = match script_expr::dynamic(field(
            &node.fields,
            crate::schema::fields::NODE_FIELD_339A63DB,
        )) {
            Ok(Some(variable)) => source_key(id, variable),
            Ok(None) => return self.follow(id, node, "m_outPlug", None, depth),
            Err(error) => {
                self.report(site, Issue::Expression(error));
                return Ok(false);
            }
        };
        let Some(count) = self.evaluate(
            id,
            node,
            field(&node.fields, crate::schema::fields::NODE_FIELD_D10618D1),
            None,
        ) else {
            return Ok(false);
        };
        let count = script_expr::to_int(&count, 0);
        let mut selected = None;
        if count > 0 {
            let Some(backwards) = self.evaluate(
                id,
                node,
                field(&node.fields, crate::schema::fields::NODE_FIELD_C78954CB),
                None,
            ) else {
                return Ok(false);
            };
            let step = if truthy(&backwards) { -1 } else { 1 };
            let mut candidate =
                script_expr::to_int(&self.machine.value(destination, None), 0).clamp(0, count - 1);
            for _ in 0..count {
                self.spend("cycle index candidate")?;
                candidate = (candidate + step).rem_euclid(count);
                let condition = field(&node.fields, "m_condition");
                let accepted = self.with_instance_context(site, None, |context| {
                    context.cycle_candidate = Some(candidate);
                    script_expr::evaluate(condition, context)
                });
                match accepted {
                    Ok(value) if truthy(&value) => {
                        selected = Some(candidate);
                        break;
                    }
                    Ok(_) => (),
                    Err(error) => {
                        self.report(site, Issue::Expression(error));
                        return Ok(false);
                    }
                }
            }
        }
        let index = match selected {
            Some(index) => index,
            None if field(&node.fields, crate::schema::fields::NODE_FIELD_A53FE9DA).is_null() => -1,
            None => {
                let Some(failed) = self.evaluate(
                    id,
                    node,
                    field(&node.fields, crate::schema::fields::NODE_FIELD_A53FE9DA),
                    None,
                ) else {
                    return Ok(false);
                };
                script_expr::to_int(&failed, -1)
            }
        };
        self.write(destination, Value::Integer(index))?;
        self.follow(id, node, "m_outPlug", None, depth)?;
        Ok(true)
    }

    pub(in crate::script_init) fn assignment_value(
        &mut self,
        id: u16,
        node: &Node,
        config: &Json,
        initial: Value,
    ) -> Result<Option<Value>, InitFault> {
        if script_expr::assignment_group_source(config).is_some() {
            self.assignment_group(id, node, config)
        } else {
            Ok(self.evaluate_at_with_initial(self.site(id, node), config, None, initial))
        }
    }

    pub(in crate::script_init) fn assignment_group(
        &mut self,
        id: u16,
        node: &Node,
        config: &Json,
    ) -> Result<Option<Value>, InitFault> {
        let mut pending = vec![(config, 0)];
        let mut values = Vec::new();
        while let Some((config, depth)) = pending.pop() {
            let group = script_expr::assignment_group_source(config);
            let wrappers = group.map_or(0, |(_, wrappers)| wrappers);
            for _ in 0..=wrappers {
                self.spend("assignment config group")?;
            }
            let depth = depth + wrappers;
            if depth >= script_expr::MAX_CONFIG_DEPTH {
                self.report(
                    self.site(id, node),
                    Issue::Expression(script_expr::EvalError::NestingExceeded),
                );
                return Ok(None);
            }
            if config.is_null() {
                continue;
            }
            if let Some((configs, _)) = group {
                if configs.is_null() {
                    continue;
                }
                let Some(configs) = configs.as_array() else {
                    self.report(
                        self.site(id, node),
                        Issue::UnsupportedField("assignment config group"),
                    );
                    return Ok(None);
                };
                pending.extend(configs.iter().rev().map(|config| (config, depth + 1)));
                continue;
            }
            let Some(value) = self.evaluate(id, node, config, None) else {
                return Ok(None);
            };
            if value == Value::Null {
                continue;
            }
            let mut items = vec![(value, depth)];
            while let Some((value, depth)) = items.pop() {
                self.spend("assignment value array")?;
                if depth >= script_expr::MAX_CONFIG_DEPTH {
                    self.report(
                        self.site(id, node),
                        Issue::Expression(script_expr::EvalError::NestingExceeded),
                    );
                    return Ok(None);
                }
                if let Value::Array(array) = value {
                    items.extend(array.into_iter().rev().map(|value| (value, depth + 1)));
                } else {
                    values.push(value);
                }
            }
        }
        Ok(Some(Value::Array(values)))
    }

    pub(in crate::script_init) fn store(
        &mut self,
        id: u16,
        node: &Node,
        fields: &Json,
        indexed: bool,
    ) -> Result<bool, InitFault> {
        let config = field(fields, "m_value");
        let site = self.site(id, node);
        let value = self.assignment_value(id, node, config, Value::Integer(0))?;
        let Some(value) = value else { return Ok(false) };
        let destination = match script_expr::destination(field(fields, "m_out_Var")) {
            Ok(Some(target)) => target,
            Ok(None) => return Ok(true),
            Err(error) => {
                self.report(site, Issue::Expression(error));
                return Ok(false);
            }
        };
        let target = source_key(id, destination.variable);
        if !destination.path.is_empty() {
            if self
                .machine
                .links
                .get(&target)
                .is_some_and(|links| !links.is_empty())
            {
                self.report(
                    site,
                    Issue::UnsupportedField("nested destination linked storage"),
                );
                return Ok(false);
            }
            if indexed && (!field(fields, "m_index").is_null() || !field(fields, "m_key").is_null())
            {
                self.report(
                    site,
                    Issue::UnsupportedField("combined expression/index destination"),
                );
                return Ok(false);
            }
            let mut path = Vec::new();
            for part in destination.path {
                path.push(match part {
                    script_expr::DestinationPart::Index(config) => {
                        let Some(index) = self.evaluate(id, node, &config, None) else {
                            return Ok(false);
                        };
                        crate::script_destination::Step::Index(script_expr::to_int(&index, 0) as u16)
                    }
                    script_expr::DestinationPart::Field(field) => crate::script_destination::Step::Field(field),
                });
            }
            let mut root = self.machine.value(target, None);
            let mut cost = 0;
            if let Err(error) =
                crate::script_destination::assign(&mut root, &path, value, &mut cost)
            {
                self.report(site, Issue::UnsupportedField(error));
                return Ok(false);
            }
            self.machine.work_left =
                self.machine
                    .work_left
                    .checked_sub(cost)
                    .ok_or(InitFault::WorkBudget {
                        limit: self.machine.max_work,
                        operation: "nested destination storage",
                    })?;
            self.write(target, root)?;
            return Ok(true);
        }
        if indexed && !field(fields, "m_key").is_null() {
            self.report(site, Issue::UnsupportedField("SetVar map key"));
            return Ok(false);
        }
        let index = field(fields, "m_index");
        if indexed && !index.is_null() {
            let index = if index.is_object() {
                let Some(value) = self.evaluate(id, node, index, None) else {
                    return Ok(false);
                };
                Some(script_expr::to_int(&value, 0))
            } else {
                index
                    .as_i64()
                    .or_else(|| index.as_f64().map(|value| value as i64))
                    .or_else(|| index.as_bool().map(i64::from))
                    .or_else(|| index.as_str()?.trim().parse().ok())
            };
            let Some(index) = index else {
                self.report(site, Issue::UnsupportedField("SetVar array index"));
                return Ok(false);
            };
            if let Ok(index) = usize::try_from(index) {
                let mut items = match self.machine.value(target, None) {
                    Value::Array(items) => items,
                    Value::Null => Vec::new(),
                    value => vec![value],
                };
                if index >= usize::from(u16::MAX) {
                    self.report(
                        site,
                        Issue::UnsupportedField("SetVar array exceeds the wire count"),
                    );
                    return Ok(false);
                }
                if index >= items.len() {
                    let extra = index + 1 - items.len();
                    self.machine.work_left =
                        self.machine
                            .work_left
                            .checked_sub(extra)
                            .ok_or(InitFault::WorkBudget {
                                limit: self.machine.max_work,
                                operation: "SetVar array extension",
                            })?;
                    items.resize(index + 1, Value::Null);
                }
                items[index] = value;
                self.write(target, Value::Array(items))?;
                return Ok(true);
            }
        }
        let foreign_entity = field(fields, "m_out_Var")
            .get("m_entity")
            .filter(|v| !v.is_null())
            .or_else(|| {
                matches!(destination.variable.scope, script_expr::Scope::Entity)
                    .then(|| field(fields, "m_entity"))
                    .filter(|v| !v.is_null())
            })
            .and_then(|cfg| self.evaluate(id, node, cfg, None))
            .and_then(|v| match v {
                Value::Entity(e) if script_expr::valid_entity(e) && e != site.entity => Some(e),
                _ => None,
            });
        if let Some(target_entity) = foreign_entity {
            if self.world.entities_mut().is_some_and(|__w| {
                __w.write_foreign_entity_variable(
                    site,
                    target_entity,
                    destination.variable.id,
                    value.clone(),
                )
            }) {
                return Ok(true);
            }
        }
        self.write(target, value)?;
        Ok(true)
    }

    pub(in crate::script_init) fn client_pulse(
        &mut self,
        id: u16,
        node: &Node,
        count: u8,
    ) -> StateKind {
        if let Some(slot) = equipped_voice_pulse_slot(self.graph(id), node) {
            let site = self.site(id, node);
            if let Some(Value::Integer(slot)) = self.evaluate(id, node, slot, None) {
                if let Ok(slot) = usize::try_from(slot) {
                    let __arg2 = &mut |count| {
                        ((u128::from(self.machine.random_u64()) * count as u128) >> 64) as usize
                    };
                    let queued = self
                        .world
                        .presentation_mut()
                        .is_some_and(|__w| __w.queue_equipped_voice(site, slot, __arg2));
                    if queued {
                        return StateKind::ClientPulse {
                            count,
                            fresh_at: None,
                        };
                    }
                }
            }
        }

        let now = self.machine.now_ms;
        let start = self.machine.snapshot.instances[&id].start_ms;
        StateKind::ClientPulse {
            count: count.wrapping_add(1),
            fresh_at: (now / FRAME_MS > start / FRAME_MS).then_some(now),
        }
    }
}
