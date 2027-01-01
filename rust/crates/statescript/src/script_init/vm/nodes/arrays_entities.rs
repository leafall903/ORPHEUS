use super::*;

impl<'graph, 'world, 'machine> Vm<'graph, 'world, 'machine> {
    pub(in crate::script_init) fn refresh_living_body_array(
        &mut self,
        key: StateKey,
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let node = self
            .graph(id)
            .state(usize::from(key.raw))
            .expect("active encounter array filter");
        let Ok(Some(output)) = script_expr::dynamic(field(
            &node.fields,
            crate::schema::fields::CART_TRACKING_PARAM_C,
        )) else {
            unreachable!("validated encounter array output");
        };
        let Some(source) = self.evaluate(
            id,
            node,
            field(&node.fields, crate::schema::fields::CART_TRACKING_PARAM_B),
            Some(key),
        ) else {
            return Ok(());
        };
        let mut pending = match source {
            Value::Array(values) => values,
            Value::Null => Vec::new(),
            value => vec![value],
        };
        pending.reverse();
        let mut living = Vec::new();
        while let Some(value) = pending.pop() {
            self.spend("encounter body array candidate")?;
            match value {
                Value::Array(values) => pending.extend(values.into_iter().rev()),
                Value::Entity(entity) => match self
                    .world
                    .entities()
                    .and_then(|__w| __w.encounter_body_alive(entity))
                {
                    Some(true) => living.push(value),
                    Some(false) => (),
                    None => {
                        self.report(
                            self.site(id, node),
                            Issue::UnsupportedField("encounter body lifetime"),
                        );
                        return Ok(());
                    }
                },
                _ => living.push(value),
            }
        }
        let target = source_key(id, output);
        let result = Value::Array(living);
        if self.machine.value(target, None) != result {
            self.write(target, result)?;
        }
        Ok(())
    }

    pub(in crate::script_init) fn array_scalar(
        &mut self,
        id: u16,
        node: &Node,
        mut config: &Json,
        caller: Option<StateKey>,
        initial: Value,
    ) -> Option<Value> {
        for _ in 0..MAX_PLUG_DEPTH {
            if config["$"].as_str() != Some(crate::schema::classes::CONFIG_VAR_ENTITY_REF) {
                return self.evaluate_at_with_initial(self.site(id, node), config, caller, initial);
            }
            config = match array_field(config, "m_configVars").first() {
                Some(config) => config,
                None => return Some(initial),
            };
        }
        self.report(
            self.site(id, node),
            Issue::Expression(EvalError::NestingExceeded),
        );
        None
    }

    pub(in crate::script_init) fn insert_array(
        &mut self,
        id: u16,
        node: &Node,
        caller: Option<StateKey>,
        depth: usize,
    ) -> Result<bool, InitFault> {
        let output = field(&node.fields, crate::schema::fields::EFFECT_FIELD_26E3B366);
        let source = field(&node.fields, "m_value");
        if output.is_null() || source.is_null() {
            self.follow(id, node, "m_outPlug", caller, depth)?;
            return Ok(true);
        }
        let target = match script_expr::dynamic(output) {
            Ok(Some(target)) => target,
            Ok(None)
                if matches!(
                    output["$"].as_str(),
                    Some(
                        "STUConfigVarBool"
                            | "STUConfigVarInt"
                            | "STUConfigVarFloat"
                            | "STUConfigVarLogicalButton"
                            | crate::schema::classes::PRESENTATION_HUD_ATTACHMENT
                            | crate::schema::classes::EXPR_CLASS_297E1A30
                    )
                ) =>
            {
                self.follow(id, node, "m_outPlug", caller, depth)?;
                return Ok(true);
            }
            _ => {
                self.report(
                    self.site(id, node),
                    Issue::UnsupportedField("array insertion output target"),
                );
                return Ok(false);
            }
        };
        let index_cfg = field(&node.fields, "m_index");
        let index = if index_cfg.is_null() {
            -1
        } else {
            let Some(value) = self.array_scalar(id, node, index_cfg, caller, Value::Integer(-1))
            else {
                return Ok(false);
            };
            array_insertion_index(&value)
        };
        if index > 200 {
            self.report(
                self.site(id, node),
                Issue::UnsupportedField("array insertion native limit diagnostic"),
            );
            return Ok(false);
        }
        let key_cfg = field(&node.fields, "m_key");
        if !key_cfg.is_null() {
            let Some(key) = self.array_scalar(id, node, key_cfg, caller, Value::Integer(0)) else {
                return Ok(false);
            };
            if target.id == 0
                || matches!(
                    key,
                    Value::Null
                        | Value::Bool(_)
                        | Value::Integer(_)
                        | Value::Float(_)
                        | Value::Array(_)
                        | Value::Map(_)
                        | Value::IdentifierMap(_)
                )
            {
                self.follow(id, node, "m_outPlug", caller, depth)?;
                return Ok(true);
            }
            self.report(
                self.site(id, node),
                Issue::UnsupportedField("array insertion keyed row storage"),
            );
            return Ok(false);
        }
        if target.id == 0 {
            self.follow(id, node, "m_outPlug", caller, depth)?;
            return Ok(true);
        }
        let target = source_key(id, target);
        if self
            .machine
            .links
            .get(&target)
            .is_some_and(|links| !links.is_empty())
        {
            self.report(
                self.site(id, node),
                Issue::UnsupportedField("array insertion linked variable checkpoint"),
            );
            return Ok(false);
        }
        let before = self.machine.value(target, None);
        let mut items = match stored(&self.machine.snapshot, target) {
            Value::Array(items) => items,
            _ => vec![],
        };
        let original_count = items.len();
        let index = usize::try_from(index).ok();
        if let Some(index) = index {
            while items.len() < index {
                self.spend("array insertion zero gap")?;
                items.push(Value::Integer(0));
            }
        }
        let mut insertion = ArrayInsertion {
            target,
            items,
            index: index.filter(|index| *index < original_count),
            unique: configured(node, crate::schema::fields::NODE_FIELD_8AD67B20),
        };
        // Providers see each mutation, while watchers see one final release.
        for _ in &insertion.items {
            self.spend("array insertion publication")?;
        }
        self.set_base(target, Value::Array(insertion.items.clone()));
        let diagnostics = self.machine.snapshot.diagnostics.len();
        if node.class == crate::schema::classes::SNAPSHOT_PROJECTION_HELPER {
            if let Some(value) = self.evaluate_at_with_initial(
                self.site(id, node),
                source,
                caller,
                Value::Integer(0),
            ) {
                self.insert_array_value(&mut insertion, value, false, 0)?;
            }
        } else {
            self.insert_array_source(id, node, caller, source, &mut insertion, 0)?;
        }
        if self.machine.snapshot.diagnostics.len() != diagnostics {
            return Ok(false);
        }
        self.notify_value(target, &before, None)?;
        if insertion.items.len() > 200 {
            self.report(
                self.site(id, node),
                Issue::UnsupportedField("array insertion native limit diagnostic"),
            );
            return Ok(false);
        }
        self.follow(id, node, "m_outPlug", caller, depth)?;
        Ok(true)
    }

    pub(in crate::script_init) fn insert_array_source(
        &mut self,
        id: u16,
        node: &Node,
        caller: Option<StateKey>,
        config: &Json,
        insertion: &mut ArrayInsertion,
        depth: usize,
    ) -> Result<bool, InitFault> {
        self.spend("array insertion source config")?;
        if depth >= MAX_PLUG_DEPTH {
            return Err(InitFault::PlugDepth);
        }
        if config.is_null() {
            return Ok(false);
        }
        if config["$"].as_str() == Some(crate::schema::classes::CONFIG_VAR_ENTITY_REF) {
            for config in array_field(config, "m_configVars") {
                if self.insert_array_source(id, node, caller, config, insertion, depth + 1)? {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        if let Ok(Some(variable)) = script_expr::dynamic(config) {
            if source_key(id, variable) == insertion.target && !insertion.items.is_empty() {
                return Ok(true); // Native iterator has reached its own destination start.
            }
        }
        let Some(value) = self.evaluate(id, node, config, caller) else {
            return Ok(true);
        };
        if value != Value::Null {
            self.insert_array_value(insertion, value, true, depth)?;
        }
        Ok(false)
    }

    pub(in crate::script_init) fn insert_array_value(
        &mut self,
        insertion: &mut ArrayInsertion,
        value: Value,
        flatten: bool,
        depth: usize,
    ) -> Result<(), InitFault> {
        self.spend("array insertion source row")?;
        if depth >= MAX_PLUG_DEPTH {
            return Err(InitFault::PlugDepth);
        }
        if flatten {
            if let Value::Array(items) = value {
                for value in items {
                    self.insert_array_value(insertion, value, true, depth + 1)?;
                }
                return Ok(());
            }
        }
        if insertion.unique {
            for item in &insertion.items {
                self.spend("array insertion equality")?;
                if equal(item, &value) {
                    return Ok(());
                }
            }
        }
        if let Some(index) = &mut insertion.index {
            for _ in *index..insertion.items.len() {
                self.spend("array insertion ordered shift")?;
            }
            insertion.items.insert(*index, value);
            *index += 1;
        } else {
            insertion.items.push(value);
        }
        for _ in &insertion.items {
            self.spend("array insertion publication")?;
        }
        self.set_base(insertion.target, Value::Array(insertion.items.clone()));
        Ok(())
    }

    pub(in crate::script_init) fn select_recent_input(
        &mut self,
        key: StateKey,
        node: &Node,
        depth: usize,
    ) -> Result<(), InitFault> {
        let site = self.site(key.instance, node);
        let Ok(Some(output)) = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::NODE_FIELD_C51AF683,
        )) else {
            self.report(site, Issue::UnsupportedField("spawn history output"));
            return Ok(());
        };
        let Some(lifetime) = self.evaluate(
            key.instance,
            node,
            field(&node.fields, crate::schema::fields::NODE_FIELD_82317B5F),
            None,
        ) else {
            return Ok(());
        };
        if !matches!(lifetime, Value::Integer(_) | Value::Float(_))
            || !script_expr::to_float(&lifetime).is_finite()
        {
            self.report(site, Issue::UnsupportedField("spawn history lifetime"));
            return Ok(());
        }
        let lifetime = script_expr::to_float(&lifetime);
        let Some(values) = self.evaluate(
            key.instance,
            node,
            field(&node.fields, crate::schema::fields::CART_TRACKING_PARAM_B),
            None,
        ) else {
            return Ok(());
        };
        let candidates = match values {
            Value::Array(values) => values,
            Value::Null => Vec::new(),
            value => vec![value],
        };
        if candidates.iter().any(|value| match value {
            Value::Vector(point) => !point.iter().all(|axis| axis.is_finite()),
            Value::Entity(entity) => !script_expr::valid_entity(*entity),
            _ => true,
        }) {
            self.report(site, Issue::UnsupportedField("spawn history candidates"));
            return Ok(());
        }
        let lifetime_ms = (lifetime * 1000.0).round() as i64;
        let now = self.machine.now_ms;
        let history = &mut self
            .state_mut(key)
            .expect("active recent input state")
            .recent_inputs;
        for index in (0..history.len()).rev() {
            if i128::from(now) - i128::from(history[index].1) > i128::from(lifetime_ms) {
                history.swap_remove(index);
            }
        }
        let selected = if candidates.is_empty() {
            Value::Null
        } else {
            if history.len() >= candidates.len() {
                let oldest = history
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, item)| item.1)
                    .map(|(index, _)| index)
                    .expect("populated history");
                history.swap_remove(oldest);
            }
            let bound = candidates.len() as u64;
            let threshold = bound.wrapping_neg() % bound;
            let first = loop {
                self.spend("spawn candidate random selection")?;
                let draw = self.machine.random_u64();
                if draw >= threshold {
                    break (draw % bound) as usize;
                }
            };
            let history = &mut self
                .state_mut(key)
                .expect("active recent input state")
                .recent_inputs;
            let mut slot = first;
            while history.iter().any(|&(used, _)| used == slot) {
                slot = (slot + 1) % candidates.len();
                if slot == first {
                    break;
                }
            }
            if lifetime_ms > 0 {
                if let Some(item) = history.iter_mut().find(|item| item.0 == slot) {
                    item.1 = now;
                } else {
                    history.push((slot, now));
                }
            }
            candidates[slot].clone()
        };
        self.write(source_key(key.instance, output), selected)?;
        self.follow(
            key.instance,
            node,
            crate::schema::fields::NODE_FIELD_1405CDCB,
            Some(key),
            depth,
        )?;
        Ok(())
    }

    pub(in crate::script_init) fn creation_scalar(
        &mut self,
        id: u16,
        node: &Node,
        mut config: &Json,
        initial: Value,
    ) -> Result<Option<Value>, InitFault> {
        for _ in 0..MAX_PLUG_DEPTH {
            self.spend("entity creation scalar")?;
            if config.is_null() {
                return Ok(Some(initial));
            }
            if script_expr::native_shape(
                config,
                crate::schema::classes::CONFIG_VAR_ENTITY_REF,
                Some("m_configVars"),
            ) {
                config = config
                    .get("m_configVars")
                    .and_then(Json::as_array)
                    .and_then(|values| values.first())
                    .unwrap_or(&Json::Null);
            } else {
                return Ok(self.evaluate_at_with_initial(
                    self.site(id, node),
                    config,
                    None,
                    initial,
                ));
            }
        }
        self.report(
            self.site(id, node),
            Issue::UnsupportedField("entity creation config depth"),
        );
        Ok(None)
    }

    pub(in crate::script_init) fn create_entity(
        &mut self,
        id: u16,
        node: &Node,
        depth: usize,
    ) -> Result<bool, InitFault> {
        let site = self.site(id, node);
        let hero = field(&node.fields, crate::schema::fields::NODE_FIELD_A1A715A6);
        let mut unsupported = vec![
            crate::schema::fields::NODE_FIELD_F7621CAB,
            crate::schema::fields::NODE_FIELD_40AF7E2D,
            crate::schema::fields::NODE_FIELD_EC1E473E,
            crate::schema::fields::PET_ATTACH_PARAM_A,
            crate::schema::fields::PET_ATTACH_PARAM_D,
            crate::schema::fields::EFFECT_FIELD_AA26E7DD,
            crate::schema::fields::NODE_FIELD_A3A50DF2,
            crate::schema::fields::NODE_FIELD_373DBF32,
            crate::schema::fields::NODE_FIELD_E2BF1226,
            crate::schema::fields::NODE_FIELD_0FDD45BB,
            crate::schema::fields::NODE_FIELD_481C68E7,
        ];
        if hero.is_null() {
            unsupported.extend([
                crate::schema::fields::NODE_FIELD_3EBF988B,
                crate::schema::fields::NODE_FIELD_F8E56B94,
                crate::schema::fields::NODE_FIELD_DE3B4F01,
                crate::schema::fields::NODE_FIELD_D7F85181,
                crate::schema::fields::NODE_FIELD_246C47AF,
            ]);
        } else {
            unsupported.push("m_entityDef");
        }
        let output = field(&node.fields, crate::schema::fields::NODE_FIELD_E95B313B);
        let target = script_expr::lvalue(output);
        let clear = |value: &Json| {
            value.is_null() || value.as_bool() == Some(false) || value.as_i64() == Some(0)
        };
        let definition_flag = field(&node.fields, crate::schema::fields::NODE_FIELD_607F6292);
        // The native definition callback forwards the evaluated angle independently of this byte.
        let flags_valid = clear(field(
            &node.fields,
            crate::schema::fields::NODE_FIELD_A086DB58,
        )) && clear(field(
            &node.fields,
            crate::schema::fields::NODE_FIELD_294B652A,
        )) && (clear(definition_flag)
            || hero.is_null()
                && (definition_flag.as_u64() == Some(1)
                    || definition_flag.as_bool() == Some(true)));
        let mode = field(&node.fields, crate::schema::fields::NODE_FIELD_51AB9D21);
        if unsupported
            .iter()
            .any(|name| !field(&node.fields, name).is_null())
            || !flags_valid
            || !(mode.is_null() || mode.as_i64() == Some(5))
            || !matches!(&target, Ok(Some(_))) && !output.is_null()
        {
            self.report(site, Issue::UnsupportedField("entity creation options"));
            return Ok(false);
        }
        let target = target.ok().flatten();
        let Some(position) =
            self.creation_scalar(id, node, field(&node.fields, "m_position"), Value::Null)?
        else {
            return Ok(false);
        };
        let position = match position {
            Value::Vector(position) => Some(position),
            Value::Entity(entity) => self
                .world
                .movement_mut()
                .and_then(|__w| __w.creation_position(entity)),
            _ => None,
        };
        let Some(position) = position.filter(|point| point.iter().all(|axis| axis.is_finite()))
        else {
            self.report(site, Issue::UnsupportedField("entity creation transform"));
            return Ok(false);
        };
        let kind = if hero.is_null() {
            let Some(Value::Asset(definition)) = self.creation_scalar(
                id,
                node,
                field(&node.fields, "m_entityDef"),
                Value::Asset(0),
            )?
            else {
                self.report(site, Issue::UnsupportedField("entity creation resource"));
                return Ok(false);
            };
            if definition >> 48 != 0x0400 || definition & 0x0000_ffff_ffff_ffff == 0 {
                self.report(site, Issue::UnsupportedField("entity creation resource"));
                return Ok(false);
            }
            let Some(yaw_radians) = self
                .creation_scalar(
                    id,
                    node,
                    field(&node.fields, crate::schema::fields::NODE_FIELD_1C558638),
                    Value::Float(0.0),
                )?
                .and_then(pool_number)
                .filter(|yaw| (*yaw as f32).is_finite())
            else {
                self.report(site, Issue::UnsupportedField("entity creation transform"));
                return Ok(false);
            };
            CreationKind::Definition {
                definition,
                yaw_radians,
            }
        } else {
            let Some(Value::Asset(hero)) = self.creation_scalar(id, node, hero, Value::Asset(0))?
            else {
                self.report(site, Issue::UnsupportedField("hero creation identity"));
                return Ok(false);
            };
            let Some(Value::Integer(team @ 0..=1)) = self.creation_scalar(
                id,
                node,
                field(&node.fields, crate::schema::fields::NODE_FIELD_3EBF988B),
                Value::Null,
            )?
            else {
                self.report(site, Issue::UnsupportedField("hero creation team"));
                return Ok(false);
            };
            let Some(yaw) = self.creation_scalar(
                id,
                node,
                field(&node.fields, crate::schema::fields::NODE_FIELD_1C558638),
                Value::Float(0.0),
            )?
            else {
                return Ok(false);
            };
            if hero >> 48 != 0x02e0
                || hero & 0x0000_ffff_ffff_ffff == 0
                || !matches!(yaw, Value::Float(_) | Value::Integer(_))
                || !script_expr::to_float(&yaw).is_finite()
            {
                self.report(
                    site,
                    Issue::UnsupportedField("hero creation identity or transform"),
                );
                return Ok(false);
            }
            let mut flags = [Value::Null, Value::Null];
            for (slot, name) in flags.iter_mut().zip([
                crate::schema::fields::NODE_FIELD_F8E56B94,
                crate::schema::fields::NODE_FIELD_DE3B4F01,
            ]) {
                let Some(value) =
                    self.creation_scalar(id, node, field(&node.fields, name), Value::Null)?
                else {
                    return Ok(false);
                };
                *slot = value;
            }
            let mut resources = [None; 2];
            for (slot, (name, kind)) in resources.iter_mut().zip([
                (crate::schema::fields::NODE_FIELD_D7F85181, 0x0400),
                (crate::schema::fields::NODE_FIELD_246C47AF, 0x0a50),
            ]) {
                let Some(value) =
                    self.creation_scalar(id, node, field(&node.fields, name), Value::Asset(0))?
                else {
                    return Ok(false);
                };
                match value {
                    Value::Null | Value::Asset(0) => (),
                    Value::Asset(asset) if asset >> 48 == kind => *slot = Some(asset),
                    _ => {
                        self.report(site, Issue::UnsupportedField("hero creation resource"));
                        return Ok(false);
                    }
                }
            }
            CreationKind::Hero {
                hero,
                team: team as u8,
                yaw: script_expr::to_float(&yaw),
                flags,
                controller: resources[0],
                skin: resources[1],
            }
        };
        match self.world.spawns_ai_mut().map_or_else(
            || Err("capability unavailable".into()),
            |__w| __w.create_entity(site, &EntityCreation { position, kind }),
        ) {
            Ok(Some(entity)) if script_expr::valid_entity(entity) && entity != site.entity => {
                if let Some(target) = target {
                    self.write(source_key(id, target), Value::Entity(entity))?;
                }
            }
            Ok(None) => (),
            result => {
                self.report(
                    site,
                    Issue::EntityCreation(match result {
                        Err(error) => error,
                        _ => "entity creation returned an invalid binding".into(),
                    }),
                );
                return Ok(false);
            }
        }
        self.follow(id, node, "m_outPlug", None, depth)?;
        Ok(true)
    }

    pub(in crate::script_init) fn begin_spawn_search(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<(), InitFault> {
        let site = self.site(key.instance, node);
        let destination = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::NODE_FIELD_8FEA3023,
        ));
        if !matches!(destination, Ok(Some(_)))
            || [
                "m_priority",
                crate::schema::fields::NODE_FIELD_2B717EC8,
                crate::schema::fields::NODE_FIELD_1BCC45B9,
            ]
            .iter()
            .any(|name| !field(&node.fields, name).is_null())
            || node
                .links(crate::schema::fields::NODE_FIELD_7D31C943)
                .next()
                .is_some()
        {
            self.report(site, Issue::UnsupportedField("spawn search configuration"));
            return Ok(());
        }
        let request = (|| {
            let mut input = |name, default| {
                self.evaluate(key.instance, node, field(&node.fields, name), None)
                    .map(|value| if value == Value::Null { default } else { value })
            };
            let position = input("m_position", Value::Vector([0.0; 3]))?;
            let Value::Vector(mut direction) = input(
                crate::schema::fields::NODE_FIELD_ADC02DA1,
                Value::Vector([0.0; 3]),
            )?
            else {
                return None;
            };
            let radius = script_expr::to_float(&input("m_radius", Value::Float(1_000_000.0))?)
                .min(1_000_000.0);
            let angle = script_expr::to_float(&input(
                crate::schema::fields::GRAPH_FIELD_A30B383E,
                Value::Float(360.0),
            )?);
            let minimum = script_expr::to_int(
                &input(
                    crate::schema::fields::NODE_FIELD_EC1B83C7,
                    Value::Integer(1),
                )?,
                1,
            )
            .max(1);
            let maximum = script_expr::to_int(
                &input(
                    crate::schema::fields::NODE_FIELD_7084DA43,
                    Value::Integer(1),
                )?,
                1,
            )
            .max(minimum);
            let scale = script_expr::to_float(&input(
                crate::schema::fields::NODE_FIELD_F649CC6C,
                Value::Float(1.0),
            )?)
            .max(0.5);
            if truthy(&input(
                crate::schema::fields::NODE_FIELD_DAD5978F,
                Value::Bool(false),
            )?) || script_expr::to_int(
                &input(
                    crate::schema::fields::NODE_FIELD_7762F430,
                    Value::Integer(-1),
                )?,
                -1,
            ) != -1
                || scale != 0.5
                || !(0.0 < radius && radius <= 70.0)
                || maximum > 300
                || !angle.is_finite()
                || !direction.iter().all(|v| v.is_finite())
            {
                return None;
            }
            let position = match position {
                Value::Entity(entity) if script_expr::valid_entity(entity) => {
                    self.world.position(entity)?
                }
                Value::Vector(position) => position,
                _ => return None,
            };
            if !position.iter().all(|v| v.is_finite()) {
                return None;
            }
            let length = direction[0].hypot(direction[1]).hypot(direction[2]);
            if length > 0.0 {
                direction = direction.map(|value| f64::from((value / length) as f32));
            }
            Some(SpawnSearch {
                position,
                direction,
                radius,
                half_angle: f64::from(
                    (angle * f64::from((std::f64::consts::PI / 360.0) as f32)) as f32,
                ),
                minimum: minimum as usize,
                maximum: maximum as usize,
            })
        })();
        let Some(request) = request else {
            self.report(site, Issue::UnsupportedField("spawn search inputs"));
            return Ok(());
        };
        self.state_mut(key).expect("active search").spawn_search = Some(request);
        Ok(())
    }

    pub(in crate::script_init) fn finish_spawn_search(
        &mut self,
        search: SpawnSearchKey,
        positions: Vec<[f64; 3]>,
    ) -> Result<(), InitFault> {
        let key = StateKey {
            instance: search.instance,
            raw: search.raw,
        };
        let Some(state) = self.state_mut(key).filter(|state| {
            state.active
                && state.activation == search.activation
                && state.start_ms == search.start_ms
        }) else {
            return Ok(());
        };
        let Some(request) = state.spawn_search else {
            return Ok(());
        };
        if !(request.minimum..=request.maximum).contains(&positions.len())
            || !positions.iter().flatten().all(|v| v.is_finite())
        {
            return Ok(());
        }
        state.spawn_search = None;
        let node = self
            .graph(key.instance)
            .state(usize::from(key.raw))
            .expect("active search graph state");
        let output = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::NODE_FIELD_8FEA3023,
        ))
        .expect("validated search output")
        .expect("validated search destination");
        self.write(
            source_key(key.instance, output),
            Value::Array(positions.into_iter().map(Value::Vector).collect()),
        )?;
        self.exit_subgraph(
            key.instance,
            node,
            crate::schema::fields::NODE_FIELD_F9D59C3A,
            1,
        )?;
        self.post(key.instance, Event::Finish(key.raw))
    }

    /// Deliver one owner move result to the state that authored the request.
    /// Standard state teardown clears the request and runs the authored plugs.
    pub(in crate::script_init) fn deliver_move_result(
        &mut self,
        key: MoveToKey,
        outcome: MoveOutcome,
    ) -> Result<(), InitFault> {
        let state_key = StateKey {
            instance: key.instance,
            raw: key.raw,
        };
        if self.machine.owner_dead
            || !self
                .state(state_key)
                .is_some_and(|state| state.accepts_move_result(key))
        {
            return Ok(());
        }
        // The public reference host maps successful travel to FINISH and
        // obstructed travel to ABORT (match.py, body_command).
        self.end(state_key, outcome == MoveOutcome::Arrived, 0)?;
        self.machine.delivered_move_result = Some(key);
        Ok(())
    }

    pub(in crate::script_init) fn begin_static_target(
        &mut self,
        key: StateKey,
        node: &Node,
    ) -> Result<bool, InitFault> {
        let id = key.instance;
        if participant_filter(node).is_some() {
            return self.collect_targets(id, node);
        }
        let site = self.site(id, node);
        let target = match script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::MEMBERSHIP_TRANSITION_PARAM,
        )) {
            Ok(Some(output)) => source_key(id, output),
            Ok(None) => {
                self.report(site, Issue::UnsupportedField("static target output"));
                return Ok(false);
            }
            Err(error) => {
                self.report(site, Issue::Expression(error));
                return Ok(false);
            }
        };
        if let Some((tag, excluded)) = excluded_target_tags(node) {
            let Some(entities) = self
                .world
                .spatial()
                .and_then(|__w| __w.targets_with_tag(site, tag, excluded))
            else {
                self.report(
                    site,
                    Issue::UnsupportedField("tagged targets with exclusions"),
                );
                return Ok(false);
            };
            self.write(
                target,
                Value::Array(entities.into_iter().map(Value::Entity).collect()),
            )?;
            return Ok(true);
        }
        if let Some((primary, required)) = required_target_operands(node) {
            let primary = self.evaluate(id, node, primary, Some(key));
            let required = self.evaluate(id, node, required, Some(key));
            let (Some(primary), Some(required)) = (primary, required) else {
                return Ok(false);
            };
            let entities = match (primary, required) {
                (Value::Asset(primary), Value::Asset(required))
                    if primary >> 48 == 0x0d60 && required >> 48 == 0x0d60 =>
                {
                    self.world
                        .spatial()
                        .and_then(|__w| __w.tagged_collection_placements(site, primary))
                        .zip(
                            self.world
                                .spatial()
                                .and_then(|__w| __w.tagged_collection_placements(site, required)),
                        )
                        .map(|(primary, required)| {
                            primary
                                .into_iter()
                                .filter(|entity| required.contains(entity))
                                .map(Value::Entity)
                                .collect()
                        })
                }
                (Value::Asset(primary), Value::Null) if primary >> 48 == 0x0d60 => self
                    .world
                    .spatial()
                    .and_then(|__w| __w.tagged_collection_placements(site, primary))
                    .map(|entities| entities.into_iter().map(Value::Entity).collect()),
                (Value::Null, _) => Some(Vec::new()),
                _ => None,
            };
            let Some(entities) = entities else {
                self.report(site, Issue::UnsupportedField("required placement tags"));
                return Ok(false);
            };
            self.write(target, Value::Array(entities))?;
            return Ok(true);
        }
        let config = static_target_operand(node).expect("unfiltered static target");
        let Some(value) = self.evaluate(id, node, config, None) else {
            return Ok(false);
        };
        let entity = match value {
            Value::Asset(tag) if tag >> 48 == 0x0d60 => {
                self.world.spatial().and_then(|__w| __w.static_target(tag))
            }
            _ => None,
        };
        let entities = match entity.filter(|&id| script_expr::valid_entity(id)) {
            Some(entity) => Some(vec![entity]),
            // A player body has no encounter anchors. Its room placements answer
            // instead, and none of them carrying the tag is an authored empty
            // result (Call Mech's proximity test counts the array first).
            None => match value {
                Value::Asset(tag) if tag >> 48 == 0x0d60 => self
                    .world
                    .spatial()
                    .and_then(|__w| __w.tagged_scene_placements(site, tag)),
                _ => None,
            },
        };
        let Some(entities) = entities else {
            self.report(site, Issue::UnsupportedField("unique static target"));
            return Ok(false);
        };
        self.write(
            target,
            Value::Array(entities.into_iter().map(Value::Entity).collect()),
        )?;
        Ok(true)
    }

    pub(in crate::script_init) fn collect_targets(
        &mut self,
        id: u16,
        node: &Node,
    ) -> Result<bool, InitFault> {
        let site = self.site(id, node);
        let Ok(Some(output)) = script_expr::lvalue(field(
            &node.fields,
            crate::schema::fields::MEMBERSHIP_TRANSITION_PARAM,
        )) else {
            self.report(
                site,
                Issue::UnsupportedField("participant collection output"),
            );
            return Ok(false);
        };
        let (entities, issue) = if let Some(filter) = participant_filter(node) {
            (
                self.world
                    .entities()
                    .and_then(|__w| __w.participant_targets(site, filter)),
                "scene participant filter",
            )
        } else if let Some(tag) = placement_collection_tag(node) {
            (
                self.world
                    .spatial()
                    .and_then(|__w| __w.tagged_placements(site, tag))
                    .map(<[u32]>::to_vec),
                "scene target collection",
            )
        } else if let Some(operand) = scene_placement_collection(node) {
            let targets = match self.evaluate(id, node, operand, None) {
                Some(Value::Asset(tag)) if tag >> 48 == 0x0d60 => self
                    .world
                    .spatial()
                    .and_then(|__w| __w.tagged_scene_placements(site, tag)),
                Some(Value::Null | Value::Asset(0)) => Some(Vec::new()),
                _ => None,
            };
            (targets, "scene placement tag")
        } else if let Some(operand) = dynamic_placement_collection(node) {
            let targets = match self.evaluate(id, node, operand, None) {
                Some(Value::Asset(tag)) if tag >> 48 == 0x0d60 => self
                    .world
                    .spatial()
                    .and_then(|__w| __w.tagged_placements(site, tag))
                    .map(<[u32]>::to_vec),
                Some(Value::Null) => Some(Vec::new()),
                _ => None,
            };
            (targets, "computed scene target collection")
        } else {
            (None, "scene target collection")
        };
        let Some(entities) = entities else {
            self.report(site, Issue::UnsupportedField(issue));
            return Ok(false);
        };
        self.write(
            source_key(id, output),
            Value::Array(entities.into_iter().map(Value::Entity).collect()),
        )?;
        Ok(true)
    }

    pub(in crate::script_init) fn has_no_ai_control_target(
        &mut self,
        id: u16,
        node: &Node,
    ) -> bool {
        let site = self.site(id, node);
        node.is_networked()
            && node.remote == -1
            && script_expr::native_shape(
                field(&node.fields, crate::schema::fields::EFFECT_FIELD_00D49978),
                crate::schema::classes::TARGET_ARRAY_FILTER,
                None,
            )
            && self.world.entities_mut().and_then(|__w| {
                __w.related_entity(site, EntityRelation::AiControlEntity, site.entity)
            }) == Some(0)
    }

    pub(in crate::script_init) fn update_movement_sample(
        &mut self,
        key: StateKey,
        node: &Node,
        depth: usize,
    ) -> Result<(), InitFault> {
        let frame = self.machine.frame;
        let Some(state) = self.state_mut(key) else {
            return Ok(());
        };
        let StateKind::MovementSample {
            flags: previous,
            pose_frame: previous_pose_frame,
            sampled_at,
        } = &mut state.kind
        else {
            return Ok(());
        };
        if *sampled_at == Some(frame) {
            return Ok(());
        }
        let (previous, previous_pose_frame) = (*previous, *previous_pose_frame);
        *sampled_at = Some(frame);
        let site = self.site(key.instance, node);
        let Some(sample) = self
            .world
            .movement()
            .and_then(|__w| __w.movement_sample(site))
            .filter(|sample| sample.flags < 1 << 13)
        else {
            self.report(site, Issue::UnsupportedField("owner movement sample"));
            return Ok(());
        };
        let changed = previous ^ sample.flags;
        self.state_mut(key).expect("active movement sample").kind = StateKind::MovementSample {
            flags: sample.flags,
            pose_frame: sample.pose_frame,
            sampled_at: Some(frame),
        };
        for (bit, name) in MOVEMENT_BOOLEAN_OUTPUTS.iter().enumerate() {
            let mask = 1 << bit;
            if changed & mask == 0 {
                continue;
            }
            if let Some(variable) = script_expr::lvalue(field(&node.fields, name))
                .expect("validated movement sample output")
            {
                self.write(
                    source_key(key.instance, variable),
                    Value::Bool(sample.flags & mask != 0),
                )?;
            }
        }
        let was_airborne = previous & 1 != 0;
        let airborne = sample.flags & 1 != 0;
        // Gap frames can retain the last pose. A restart requires a fresh
        // movement record with an authoritative zero air-tick count.
        let airborne_restart = was_airborne
            && airborne
            && sample.air_ticks == 0
            && sample.pose_frame.is_some()
            && sample.pose_frame != previous_pose_frame;
        if was_airborne
            && (!airborne || airborne_restart)
            && node
                .links(crate::schema::fields::NODE_FIELD_2102C541)
                .next()
                .is_some()
        {
            self.follow(
                key.instance,
                node,
                crate::schema::fields::NODE_FIELD_2102C541,
                Some(key),
                depth + 1,
            )?;
        }
        if airborne
            && (!was_airborne || airborne_restart)
            && self.state(key).is_some_and(|state| state.active)
            && node
                .links(crate::schema::fields::NODE_FIELD_E37BC6C2)
                .next()
                .is_some()
        {
            self.follow(
                key.instance,
                node,
                crate::schema::fields::NODE_FIELD_E37BC6C2,
                Some(key),
                depth + 1,
            )?;
        }
        Ok(())
    }

    /// Execute a generic retail `STUStatescriptStateRayCast` or `STU_08D6BA6E`
    /// action raycast and write its authored output variables.
    pub(in crate::script_init) fn run_authored_raycast(
        &mut self,
        id: u16,
        node: &Node,
        caller: Option<StateKey>,
    ) -> Result<(), InitFault> {
        let site = self.site(id, node);
        let origin = self
            .evaluate(id, node, field(&node.fields, "m_startPosWS"), caller)
            .and_then(|value| match value {
                Value::Vector(v) if v.iter().all(|a| a.is_finite()) => Some(v),
                _ => None,
            });
        let direction = self
            .evaluate(id, node, field(&node.fields, "m_dirWS"), caller)
            .and_then(|value| match value {
                Value::Vector(v) if v.iter().all(|a| a.is_finite()) => {
                    let len = v[0].hypot(v[1]).hypot(v[2]);
                    (len > 1e-6).then(|| v.map(|a| a / len))
                }
                _ => None,
            });
        let length = self
            .evaluate(id, node, field(&node.fields, "m_castLength"), caller)
            .and_then(pool_number)
            .filter(|len| len.is_finite() && *len > 0.0)
            .unwrap_or(0.0);

        let radius = self
            .evaluate(id, node, field(&node.fields, "m_castRadius"), caller)
            .and_then(pool_number)
            .filter(|r| r.is_finite() && *r > 0.0)
            .unwrap_or(0.0);

        let hit = match (origin, direction) {
            (Some(origin), Some(direction)) if length > 0.0 => {
                let cast_one = |start: [f64; 3]| {
                    {
                        let __arg1 = self.machine.frame;
                        self.world.spatial().and_then(|__w| {
                            __w.ability_ground_ray(site, __arg1, start, direction, length)
                        })
                    }
                    .or_else(|| {
                        let __arg1 = self.machine.frame;
                        self.world.spatial().and_then(|__w| {
                            __w.spatial_ray_cast(site, __arg1, start, direction, length)
                        })
                    })
                    .flatten()
                };
                let mut best = cast_one(origin);
                if radius > 0.0 {
                    let up = if direction[1].abs() < 0.99 {
                        [0.0, 1.0, 0.0]
                    } else {
                        [1.0, 0.0, 0.0]
                    };
                    let rx = direction[1] * up[2] - direction[2] * up[1];
                    let ry = direction[2] * up[0] - direction[0] * up[2];
                    let rz = direction[0] * up[1] - direction[1] * up[0];
                    let rlen = rx.hypot(ry).hypot(rz).max(1e-6);
                    let right = [rx / rlen * radius, ry / rlen * radius, rz / rlen * radius];
                    let fx = right[1] * direction[2] - right[2] * direction[1];
                    let fy = right[2] * direction[0] - right[0] * direction[2];
                    let fz = right[0] * direction[1] - right[1] * direction[0];
                    let flen = fx.hypot(fy).hypot(fz).max(1e-6);
                    let fwd = [fx / flen * radius, fy / flen * radius, fz / flen * radius];
                    for offset in [
                        right,
                        [-right[0], -right[1], -right[2]],
                        fwd,
                        [-fwd[0], -fwd[1], -fwd[2]],
                    ] {
                        let start = [
                            origin[0] + offset[0],
                            origin[1] + offset[1],
                            origin[2] + offset[2],
                        ];
                        if let Some(cand) = cast_one(start) {
                            if best.as_ref().is_none_or(|cur| cand.distance < cur.distance) {
                                best = Some(cand);
                            }
                        }
                    }
                }
                best
            }
            _ => None,
        };

        let mut write_opt = |field_name: &str, value: Value| -> Result<(), InitFault> {
            let cfg = field(&node.fields, field_name);
            if !cfg.is_null() {
                if let Ok(Some(var)) = script_expr::lvalue(cfg) {
                    self.write(source_key(id, var), value)?;
                }
            }
            Ok(())
        };

        write_opt("m_out_HitSomething", Value::Bool(hit.is_some()))?;
        if let Some(hit) = hit {
            write_opt("m_out_HitPointWS", Value::Vector(hit.point))?;
            write_opt("m_out_HitNormal", Value::Vector(hit.normal))?;
            write_opt("m_out_HitEntity", Value::Null)?;
        } else {
            write_opt("m_out_HitEntity", Value::Null)?;
        }
        Ok(())
    }
}
