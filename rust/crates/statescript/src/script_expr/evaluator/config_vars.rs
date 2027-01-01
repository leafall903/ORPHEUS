use super::*;
use crate::schema::{classes, fields};

impl Evaluator {
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn config_value_extended(
        &mut self,
        config: &Json,
        fields: &serde_json::Map<String, Json>,
        class: &str,
        value: &Json,
        nested: usize,
        context: &mut dyn Context,
        initial: Value,
    ) -> Result<Value, EvalError> {
        let result = match class {
            "STUConfigVarVec3" => {
                let mut parts = [0.0; 3];
                for (part, (upper, lower)) in
                    parts.iter_mut().zip([("X", "x"), ("Y", "y"), ("Z", "z")])
                {
                    let source = value
                        .get(upper)
                        .or_else(|| value.get(lower))
                        .unwrap_or(&Json::Null);
                    *part = rounded(number(source)?);
                }
                Value::Vector(parts)
            }
            classes::EXPR_CLASS_BE0BD267 if native_fields(config, &["m_min", "m_max"]) => {
                let bound = |name| {
                    let value = child(config, name);
                    if value.is_null() {
                        Ok(0.0)
                    } else {
                        number(value).map(rounded)
                    }
                };
                let (low, high) = (bound("m_min")?, bound("m_max")?);
                if !low.is_finite() || !high.is_finite() {
                    return Err(EvalError::MalformedConfig("random float bounds"));
                }
                let sample = context
                    .random_u64()
                    .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?;
                let unit = (sample >> 11) as f64 / 9007199254740992.0;
                Value::Float(rounded(low + (high - low) * unit))
            }
            classes::DEPLOYABLE_HEALTH_DESC | "STUConfigVarExpression" => {
                return self.expression(config, context, nested);
            }
            classes::EXPR_CLASS_CBF6FF14 => {
                if !native_shape(config, class, None) {
                    return Err(EvalError::UnsupportedConfig(class.into()));
                }
                Value::Integer(
                    context
                        .fixed_random_index()
                        .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?,
                )
            }
            classes::EXPR_CLASS_4EC41E8A => {
                if !native_fields(
                    config,
                    &[
                        fields::EXPR_FIELD_1C002272,
                        fields::EXPR_FIELD_52CAFE20,
                        "m_index",
                    ],
                ) {
                    return Err(EvalError::UnsupportedConfig(class.into()));
                }
                let mut operand = |field| {
                    let value = self.config(child(config, field), context, nested)?;
                    match first_scalar(&value) {
                        Some(Value::Integer(value)) => Ok(*value),
                        Some(Value::Float(value)) if value.is_finite() => {
                            Ok(i64::from(round_half_away(*value)))
                        }
                        _ => Err(EvalError::MalformedConfig("fixed random integer operand")),
                    }
                };
                let low = i32::try_from(operand(fields::EXPR_FIELD_1C002272)?)
                    .map_err(|_| EvalError::MalformedConfig("fixed random minimum"))?;
                let high = i32::try_from(operand(fields::EXPR_FIELD_52CAFE20)?)
                    .map_err(|_| EvalError::MalformedConfig("fixed random maximum"))?;
                if low > high {
                    return Err(EvalError::MalformedConfig("fixed random bounds"));
                }
                let index = operand("m_index")?;
                Value::Integer(i64::from(
                    context
                        .fixed_random(index, low, high)
                        .filter(|value| (low..=high).contains(value))
                        .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?,
                ))
            }
            classes::EXPR_CLASS_B70476F3 => {
                literal_asset(config, class, fields::EXPR_FIELD_548E5344, 0x0a90)
                    .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?
            }
            classes::EXPR_CLASS_3E7F59D8
            | classes::EXPR_CLASS_955C40AE
            | classes::EXPR_CLASS_2E708EC1
                if native_fields(config, &[fields::EXPR_FIELD_548E5344, "m_resourceKey"])
                    && child(config, "m_resourceKey").is_null() =>
            {
                let action =
                    self.config(child(config, fields::EXPR_FIELD_548E5344), context, nested)?;
                Value::Integer(
                    wheel_slot(class, action)
                        .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?,
                )
            }
            classes::EXPR_CLASS_17B517B9
            | classes::EXPR_CLASS_DF7C7C63
            | classes::EXPR_CLASS_250DEABD => {
                let (cosmetic, owner) = match class {
                    classes::EXPR_CLASS_250DEABD
                        if native_fields(config, &["m_target", "m_slot", "m_resourceKey"])
                            && child(config, "m_resourceKey").is_null()
                            && native_shape(
                                child(config, "m_target"),
                                classes::EXPR_CLASS_33980609,
                                Some("m_entity"),
                            ) =>
                    {
                        (
                            EquippedCosmetic::EmoteAlias,
                            child(child(config, "m_target"), "m_entity"),
                        )
                    }
                    classes::EXPR_CLASS_DF7C7C63 | classes::EXPR_CLASS_17B517B9
                        if native_fields(config, &["m_entity", "m_slot", "m_resourceKey"])
                            && child(config, "m_resourceKey").is_null() =>
                    {
                        let cosmetic = if class == classes::EXPR_CLASS_17B517B9 {
                            EquippedCosmetic::Spray
                        } else {
                            EquippedCosmetic::EmoteBlendTree
                        };
                        (cosmetic, child(config, "m_entity"))
                    }
                    _ => return Err(EvalError::UnsupportedConfig(class.into())),
                };
                let entity = self.config(owner, context, nested)?;
                let slot = self.config(child(config, "m_slot"), context, nested)?;
                match (entity, slot) {
                    (Value::Entity(entity), Value::Integer(slot)) if valid_entity(entity) => {
                        let asset = usize::try_from(slot)
                            .ok()
                            .filter(|&slot| slot < 4)
                            .map(|slot| {
                                context
                                    .equipped_cosmetic(entity, slot, cosmetic)
                                    .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))
                            })
                            .transpose()?
                            .unwrap_or(0);
                        Value::Asset(asset)
                    }
                    (Value::Null | Value::Entity(_), Value::Null | Value::Integer(_)) => {
                        Value::Asset(0)
                    }
                    _ => return Err(EvalError::MalformedConfig("equipped cosmetic operands")),
                }
            }
            classes::EXPR_CLASS_1ECB66A0
                if native_fields(config, &[fields::EXPR_FIELD_548E5344, "m_resourceKey"])
                    && child(config, "m_resourceKey").is_null() =>
            {
                let action = self.scalar_config(
                    child(config, fields::EXPR_FIELD_548E5344),
                    context,
                    nested,
                    Value::Null,
                )?;
                let texture = match action {
                    Value::Asset(action)
                        if crate::script_graph::is_communication_action(action) =>
                    {
                        context
                            .asset_texture(action)
                            .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?
                    }
                    _ => 0,
                };
                Value::Asset(texture)
            }
            classes::EXPR_CLASS_4460419A
                if native_fields(
                    config,
                    &[fields::EXPR_FIELD_548E5344, fields::EXPR_FIELD_D929182B],
                ) =>
            {
                let category = child(config, fields::EXPR_FIELD_D929182B);
                let pair = child(category, "m_value");
                if !native_shape(category, classes::EXPR_CLASS_A1353B54, Some("m_value"))
                    || !native_fields(pair, &["m_type", "m_id"])
                    || helpers::class(pair) != Some(classes::PRESENTATION_AUDIO_STATE)
                {
                    return Err(EvalError::UnsupportedConfig(class.into()));
                }
                let category_id = resource(child(pair, "m_id")).filter(|&id| id != 0);
                let category_kind = resource(child(pair, "m_type")).filter(|&kind| kind != 0);
                let (Some(kind), Some(id)) = (category_kind, category_id) else {
                    return Err(EvalError::MalformedConfig("asset category identifier"));
                };
                match self.config(child(config, fields::EXPR_FIELD_548E5344), context, nested)? {
                    Value::Null | Value::Asset(0) => Value::Bool(false),
                    Value::Asset(asset) => Value::Bool(
                        context
                            .asset_has_category(asset, kind, id)
                            .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?,
                    ),
                    _ => return Err(EvalError::MalformedConfig("asset category operand")),
                }
            }
            classes::VOLLEY_ENTITY_DEF_WRAPPER => {
                if native_fields(config, &["m_entityDef", "m_resourceKey"])
                    && config.get("m_resourceKey") == Some(&Json::Null)
                    && config.get("m_entityDef") == Some(&Json::Null)
                {
                    Value::Asset(0)
                } else {
                    literal_asset(config, class, "m_entityDef", 0x0400)
                        .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?
                }
            }
            classes::EXPR_CLASS_20DB8AB5
                if native_fields(config, &[fields::EXPR_FIELD_C1903771, "m_resourceKey"])
                    && child(config, "m_resourceKey").is_null() =>
            {
                if child(config, fields::EXPR_FIELD_C1903771).is_null() {
                    Value::Asset(0)
                } else {
                    literal_asset(config, class, fields::EXPR_FIELD_C1903771, 0x0690)
                        .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?
                }
            }
            // 3-component vector / Euler angle builder (`m_3DCE8650`, `m_447C0E2E`, `m_25252423`).
            // Used by Hanzo Wall Climb/Lunge (010C:109), Reinhardt (00F8:1), and cosmetic anchors.
            classes::EXPR_CLASS_A4F22D6B
                if native_fields(
                    config,
                    &[
                        fields::EXPR_FIELD_3DCE8650,
                        fields::EXPR_FIELD_447C0E2E,
                        fields::EXPR_FIELD_25252423,
                    ],
                ) =>
            {
                let x = to_float(&self.config(
                    child(config, fields::EXPR_FIELD_3DCE8650),
                    context,
                    nested,
                )?);
                let y = to_float(&self.config(
                    child(config, fields::EXPR_FIELD_447C0E2E),
                    context,
                    nested,
                )?);
                let z = to_float(&self.config(
                    child(config, fields::EXPR_FIELD_25252423),
                    context,
                    nested,
                )?);
                Value::Vector([rounded(x), rounded(y), rounded(z)])
            }
            classes::EXPR_CLASS_C5148EFE
                if native_fields(config, &["m_entity", "m_bone", fields::EXPR_FIELD_BD631144]) =>
            {
                let point = child(config, fields::EXPR_FIELD_BD631144);
                let local = if point.is_null() {
                    [0.0; 3]
                } else {
                    let value =
                        self.config_with_initial(point, context, nested, Value::Vector([0.0; 3]))?;
                    match first_scalar(&value) {
                        Some(Value::Vector(v)) if v.iter().all(|v| v.is_finite()) => *v,
                        _ => {
                            return Err(EvalError::MalformedConfig(
                                "expected a finite local point",
                            ));
                        }
                    }
                };
                let target = self.config(child(config, "m_entity"), context, nested)?;
                let entity = match first_scalar(&target) {
                    Some(Value::Entity(id)) => *id,
                    Some(Value::Null) | None => {
                        return Err(EvalError::UnavailableEntityPosition(0));
                    }
                    _ => {
                        return Err(EvalError::MalformedConfig(
                            "expected an entity for point transform",
                        ));
                    }
                };
                if entity == 0 {
                    return Ok(Value::Vector(local.map(rounded)));
                }
                if !valid_entity(entity) {
                    return Err(EvalError::UnavailableEntityPosition(entity));
                }
                let operand = child(config, "m_bone");
                let bone = if operand.is_null() {
                    0
                } else {
                    let value = self.config(operand, context, nested)?;
                    match first_scalar(&value) {
                        Some(Value::Asset(bone)) if *bone == 0 || *bone >> 48 == 0x0880 => *bone,
                        Some(Value::Null) | None => {
                            return Err(EvalError::UnavailableBodyBone { entity, bone: 0 });
                        }
                        _ => {
                            return Err(EvalError::MalformedConfig(
                                "expected a bone asset for point transform",
                            ));
                        }
                    }
                };
                let result = context
                    .body_bone_point(entity, bone, local)
                    .filter(|v| v.iter().all(|v| v.is_finite()))
                    .ok_or(if bone == 0 {
                        EvalError::UnavailableEntityPosition(entity)
                    } else {
                        EvalError::UnavailableBodyBone { entity, bone }
                    })?;
                Value::Vector(result.map(rounded))
            }
            // these operands read one native model frame when a hardpoint is
            // configured (CF5440/CD0410/CD5480 -> D19970/D19180 in 104319).
            classes::NATIVE_ACTOR_ANGLES
            | classes::NATIVE_ACTOR_BOUNDS
            | classes::NATIVE_ENTITY_FACING
                if !child(config, "m_hardPoint").is_null() =>
            {
                if !native_fields(config, &["m_entity", "m_hardPoint"]) {
                    return Err(EvalError::UnsupportedConfig(class.into()));
                }
                let target = self.scalar_config(
                    child(config, "m_entity"),
                    context,
                    nested,
                    Value::Entity(0),
                )?;
                let point = self.scalar_config(
                    child(config, "m_hardPoint"),
                    context,
                    nested,
                    Value::Asset(0),
                )?;
                let entity = match first_scalar(&target) {
                    Some(Value::Entity(e)) => *e,
                    _ => 0,
                };
                let hardpoint = match first_scalar(&point) {
                    Some(Value::Asset(p)) if *p == 0 || *p >> 48 == 0x0dc0 => *p,
                    _ => {
                        return Err(EvalError::MalformedConfig(
                            "expected a typed model hardpoint",
                        ));
                    }
                };
                let point = match context.body_hardpoint_frame(entity, hardpoint) {
                    Some(frame) if frame.iter().all(|value| value.is_finite()) => {
                        let base = match class {
                            classes::NATIVE_ACTOR_ANGLES => 12,
                            classes::NATIVE_ACTOR_BOUNDS => 4,
                            _ => 8,
                        };
                        Some([frame[base], frame[base + 1], frame[base + 2]])
                    }
                    // native D19970 keeps the actor's world position when its
                    // model-frame query fails. basis getters require a frame.
                    None if class == classes::NATIVE_ACTOR_ANGLES => context
                        .body_hardpoint_fallback_position(entity, hardpoint)
                        .filter(|point| point.iter().all(|value| value.is_finite())),
                    _ => None,
                }
                .ok_or(EvalError::UnavailableBodyHardpoint { entity, hardpoint })?;
                Value::Vector(point.map(rounded))
            }
            // Hardpoint world position / basis vectors for any entity (self, hooked targets, pets).
            classes::NATIVE_ACTOR_ANGLES => {
                let target = self.config_with_initial(
                    child(config, "m_entity"),
                    context,
                    nested,
                    Value::Entity(0),
                )?;
                let pos = match first_scalar(&target) {
                    Some(Value::Entity(entity)) if valid_entity(*entity) => context
                        .body_eye_position(*entity)
                        .or_else(|| context.authored_position(*entity))
                        .unwrap_or([0.0; 3]),
                    _ => [0.0; 3],
                };
                Value::Vector(pos.map(rounded))
            }
            classes::NATIVE_ENTITY_FACING | classes::NATIVE_ENTITY_POSITION => {
                let target = self.config_with_initial(
                    child(config, "m_entity"),
                    context,
                    nested,
                    Value::Entity(0),
                )?;
                let fwd = match first_scalar(&target) {
                    Some(Value::Entity(entity)) if valid_entity(*entity) => {
                        context.authored_forward(*entity).unwrap_or([0.0, 0.0, 1.0])
                    }
                    _ => [0.0, 0.0, 1.0],
                };
                Value::Vector(fwd.map(rounded))
            }
            classes::NATIVE_ACTOR_BOUNDS => {
                let _entity = self.config_with_initial(
                    child(config, "m_entity"),
                    context,
                    nested,
                    Value::Entity(0),
                )?;
                Value::Vector([0.0, 1.0, 0.0])
            }
            classes::NATIVE_ENTITY_DISTANCE => {
                let target = self.config_with_initial(
                    child(config, "m_entity"),
                    context,
                    nested,
                    Value::Entity(0),
                )?;
                let fwd = match first_scalar(&target) {
                    Some(Value::Entity(entity)) if valid_entity(*entity) => {
                        context.authored_forward(*entity).unwrap_or([0.0, 0.0, 1.0])
                    }
                    _ => [0.0, 0.0, 1.0],
                };
                let len = fwd[0].hypot(fwd[2]);
                let right = if len > 1e-6 {
                    [fwd[2] / len, 0.0, -fwd[0] / len]
                } else {
                    [1.0, 0.0, 0.0]
                };
                Value::Vector(right.map(rounded))
            }
            "STUConfigVarAnimation"
                if native_fields(config, &["m_animation", "m_resourceKey"])
                    && child(config, "m_resourceKey").is_null() =>
            {
                if child(config, "m_animation").is_null() {
                    Value::Asset(0)
                } else {
                    literal_asset(config, class, "m_animation", 0x0a00)
                        .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?
                }
            }
            "STUConfigVarBone"
                if native_fields(config, &["m_bone", "m_resourceKey"])
                    && child(config, "m_resourceKey").is_null() =>
            {
                if child(config, "m_bone").is_null() {
                    Value::Asset(0)
                } else {
                    literal_asset(config, class, "m_bone", 0x0880)
                        .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?
                }
            }
            classes::EXPR_CLASS_81A9AB10 | classes::EXPR_CLASS_A5B9EAAD => {
                let ready = loaded_seat_query(config, class, context)
                    .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?;
                Value::Bool(ready)
            }
            // This fieldless retail predicate queries rule membership, even for zero values.
            classes::EXPR_CLASS_BEDA850F if native_shape(config, class, None) => Value::Bool(
                context
                    .ruleset_present(2548)
                    .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?,
            ),
            // Fixed simulation step duration in seconds (16ms retail tick = 0.016s).
            // Verified in Moira 0F76 (`3.0 * STU_4B02509E() / 0.016`) and Brigitte 1248
            // (`Wait(var[10349] + STU_4B02509E())`).
            classes::EXPR_CLASS_4B02509E if native_shape(config, class, None) => {
                Value::Float(0.016)
            }
            // Target stealth/invisibility check against observer (`IsStealthedFrom(entity, observer)`).
            // Used by Zenyatta Discord Orb (0176) and targeted abilities to ignore invisible enemies.
            classes::EXPR_CLASS_7C005F8F
                if native_fields(config, &["m_entity", fields::EXPR_FIELD_82B6345B]) =>
            {
                let _target = self.config(child(config, "m_entity"), context, nested)?;
                let _observer =
                    self.config(child(config, fields::EXPR_FIELD_82B6345B), context, nested)?;
                Value::Bool(false)
            }
            classes::EXPR_CLASS_1A3FA5B0 if native_shape(config, class, Some("m_entity")) => {
                match self.config(child(config, "m_entity"), context, nested)? {
                    Value::Entity(entity) if valid_entity(entity) => Value::Asset(
                        context
                            .entity_definition(entity)
                            .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?,
                    ),
                    Value::Entity(_) | Value::Null => Value::Asset(0),
                    _ => return Err(EvalError::UnsupportedConfig(class.into())),
                }
            }
            // Hero-definition query over an entity operand (`Hero of Entity`,
            // authored with the operand under `m_hero`); same value space as
            // `STU_1A3FA5B0`, which carries the operand under `m_entity`.
            classes::EXPR_CLASS_94AED9DC
                if native_fields(config, &["m_hero", "m_resourceKey"])
                    && child(config, "m_resourceKey").is_null() =>
            {
                let selected = self.config(child(config, "m_hero"), context, nested)?;
                match first_scalar(&selected) {
                    Some(Value::Entity(entity)) if valid_entity(*entity) => Value::Asset(
                        context
                            .entity_definition(*entity)
                            .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?,
                    ),
                    Some(Value::Entity(_)) => Value::Asset(0),
                    Some(Value::Asset(hero)) if *hero != 0 => context
                        .hero_definition(*hero)
                        .or_else(|| context.hero_gameplay_entity(*hero))
                        .map_or(initial, Value::Asset),
                    _ => initial,
                }
            }
            classes::EXPR_CLASS_43CF7A79
                if native_fields(config, &["m_entityDef", "m_resourceKey"])
                    && child(config, "m_resourceKey").is_null() =>
            {
                // Entity-definition literal: the configured body definition
                // as an asset, comparable with hero/definition query results.
                // An authored null is "no definition"; a present operand that
                // is not a definition literal is malformed authoring, not the
                // null sentinel.
                let operand = child(config, "m_entityDef");
                if operand.is_null() {
                    Value::Asset(0)
                } else {
                    Value::Asset(
                        resource(operand)
                            .ok_or(EvalError::MalformedConfig("entity definition literal"))?,
                    )
                }
            }
            "STUConfigVarTexture"
                if native_fields(config, &["m_texture", "m_resourceKey"])
                    && child(config, "m_resourceKey").is_null() =>
            {
                Value::Asset(resource(child(config, "m_texture")).unwrap_or(0))
            }
            classes::EXPR_CLASS_08305297
                if native_fields(config, &[fields::EXPR_FIELD_C21DB248, "m_resourceKey"])
                    && child(config, "m_resourceKey").is_null() =>
            {
                Value::Asset(resource(child(config, fields::EXPR_FIELD_C21DB248)).unwrap_or(0))
            }
            classes::EXPR_CLASS_ABB6C23E => {
                if !native_shape(config, class, Some("m_resourceKey"))
                    || fields.get("m_resourceKey") != Some(&Json::Null)
                {
                    return Err(EvalError::UnsupportedConfig(class.into()));
                }
                // The native evaluator writes zero with the identifier's asset type.
                Value::Asset(0)
            }
            classes::IMPACT_SPAWN_DESCRIPTOR
                if native_fields(config, &["m_graph", "m_resourceKey"])
                    && child(config, "m_resourceKey").is_null() =>
            {
                Value::Asset(resource(child(config, "m_graph")).unwrap_or(0))
            }
            classes::EXPR_CLASS_45B0D2B2 if native_shape(config, class, Some("m_configVars")) => {
                Value::Array(
                    array_field(config, "m_configVars")?
                        .iter()
                        .map(|item| self.authored_value(item, context, nested))
                        .collect::<Result<_, _>>()?,
                )
            }
            classes::EXPR_CLASS_9DB46B98
                if native_shape(config, class, Some(fields::HEALTH_SPEC_INNER)) =>
            {
                let definition = child(config, fields::HEALTH_SPEC_INNER);
                if definition.is_null() {
                    return Ok(Value::Integer(0));
                }
                if self::class(definition) != Some("STUStatescriptGraphWithOverrides")
                    || !native_fields(
                        definition,
                        &[
                            "m_graph",
                            fields::HEALTH_POOL_CAPACITY,
                            fields::OWNER_WIRE_PARAM_C,
                        ],
                    )
                {
                    return Err(EvalError::MalformedConfig("inline played graph"));
                }
                let Some(graph) =
                    asset_guid(child(definition, "m_graph")).filter(|guid| *guid != 0)
                else {
                    return Ok(Value::Integer(0));
                };
                let mut buckets = vec![None; 8];
                self.insert_authored_map(&mut buckets, 0x4065, Value::Asset(graph))?;
                for row in array_field(definition, fields::HEALTH_POOL_CAPACITY)? {
                    if self::class(row) != Some("STUStatescriptSchemaEntry")
                        || !native_fields(row, &[fields::HEALTH_POOL_DESCRIPTOR, "m_value"])
                    {
                        return Err(EvalError::MalformedConfig("inline played graph override"));
                    }
                    let value = self.authored_value(child(row, "m_value"), context, nested)?;
                    let identifier = child(row, fields::HEALTH_POOL_DESCRIPTOR);
                    let key = if identifier.is_null() {
                        0
                    } else {
                        asset_guid(identifier)
                            .map(|guid| guid as u32)
                            .filter(|key| *key <= i32::MAX as u32)
                            .ok_or(EvalError::MalformedConfig("inline played graph key"))?
                    };
                    self.insert_authored_map(&mut buckets, key, value)?;
                }
                Value::Map(
                    buckets
                        .into_iter()
                        .flatten()
                        .map(|(key, value)| (Value::Integer(i64::from(key)), value))
                        .collect(),
                )
            }
            classes::EXPR_CLASS_7042F028
                if native_shape(config, class, Some(fields::CONTROL_STAGE_VALUE)) =>
            {
                let malformed = || EvalError::MalformedConfig("invalid authored map row");
                let mut buckets = vec![None; 8];
                for row in array_field(config, fields::CONTROL_STAGE_VALUE)? {
                    if self::class(row) != Some(classes::EXPR_CLASS_D8196947)
                        || !native_fields(row, &["m_identifier", "m_value"])
                    {
                        return Err(malformed());
                    }
                    let value = self.authored_value(child(row, "m_value"), context, nested)?;
                    let key = asset_guid(child(row, "m_identifier"))
                        .map(|guid| guid as u32)
                        .filter(|&key| key <= i32::MAX as u32)
                        .ok_or_else(malformed)?;
                    self.insert_authored_map(&mut buckets, key, value)?;
                }
                Value::Map(
                    buckets
                        .into_iter()
                        .flatten()
                        .map(|(key, value)| (Value::Integer(i64::from(key)), value))
                        .collect(),
                )
            }
            classes::EXPR_CLASS_A6B80C63
                if native_fields(
                    config,
                    &[
                        fields::CART_TRACKING_PARAM_B,
                        fields::EXPR_FIELD_418D9D9D,
                        fields::EXPR_FIELD_C239F989,
                        fields::EXPR_FIELD_8054375D,
                    ],
                ) =>
            {
                self.fold_array(config, context, nested)?
            }
            classes::EXPR_CLASS_951CAB4C
                if native_fields(config, &[fields::CART_TRACKING_PARAM_B, "m_condition"]) =>
            {
                self.filter_array(config, context, nested)?
            }
            classes::EXPR_CLASS_588FF314
                if native_fields(
                    config,
                    &[
                        "m_entity",
                        fields::EXPR_FIELD_64E06CA4,
                        fields::EXPR_FIELD_1FDD7084,
                        fields::EXPR_FIELD_AEE599AA,
                        "m_hardPoint",
                    ],
                ) =>
            {
                self.transform_entity_vector(config, context, nested)?
            }
            classes::EXPR_CLASS_7757D403 => self.authored_pairs(config, context, nested)?,
            classes::TARGET_ARRAY_FILTER => context.owner(),
            classes::EXPR_CLASS_73E1C5F0
                if native_fields(config, &["m_entity", fields::EXPR_FIELD_A8D12F28]) =>
            {
                let area = self.config(child(config, "m_entity"), context, nested)?;
                let Value::Entity(area) = area else {
                    return Ok(Value::Bool(false));
                };
                if !valid_entity(area) {
                    return Ok(Value::Bool(false));
                }
                let unavailable = || EvalError::UnsupportedConfig(class.into());
                let operand = child(config, fields::EXPR_FIELD_A8D12F28);
                let subject = if helpers::class(operand) == Some(classes::NATIVE_ACTOR_ANGLES)
                    && !child(operand, "m_hardPoint").is_null()
                {
                    // A named attachment must never fall back to the eye or body origin.
                    self.charge()?;
                    let target = self.config(child(operand, "m_entity"), context, nested)?;
                    let key = self.config(child(operand, "m_hardPoint"), context, nested)?;
                    match (target, key) {
                        (Value::Entity(entity), Value::Asset(key))
                            if valid_entity(entity) && key >> 48 == 0x0dc0 =>
                        {
                            context
                                .body_hardpoint_position(entity, key)
                                .map_or(Value::Null, Value::Vector)
                        }
                        _ => Value::Null,
                    }
                } else {
                    self.config(operand, context, nested)?
                };
                let point = match subject {
                    Value::Entity(entity) if valid_entity(entity) => context
                        .authored_position(entity)
                        .ok_or(EvalError::UnavailableEntityPosition(entity))?,
                    Value::Vector(point) => point,
                    _ => return Ok(Value::Bool(false)),
                };
                if !point.iter().all(|coordinate| coordinate.is_finite()) {
                    return Ok(Value::Bool(false));
                }
                Value::Bool(
                    context
                        .point_in_placement_area(area, point)
                        .ok_or_else(unavailable)?,
                )
            }
            classes::EXPR_CLASS_DDA8672F => {
                // Safe/clear relocation position query for `m_entity` (with optional
                // vertical offset `m_A0A9191D` and boolean flag `m_7AAD9FA8`).
                let unsupported = || EvalError::UnsupportedConfig(class.into());
                if !native_fields(
                    config,
                    &[
                        "m_entity",
                        fields::EXPR_FIELD_7AAD9FA8,
                        fields::EXPR_FIELD_81759372,
                        fields::EXPR_FIELD_A0A9191D,
                        fields::EXPR_FIELD_BE6570AD,
                        fields::EXPR_FIELD_F1E0CCF7,
                    ],
                ) {
                    return Err(unsupported());
                }
                let entity = match self.config(child(config, "m_entity"), context, nested)? {
                    Value::Entity(entity) if valid_entity(entity) => entity,
                    Value::Entity(_) | Value::Null => return Ok(Value::Null),
                    _ => return Err(unsupported()),
                };
                let Some(mut pos) = context.authored_position(entity) else {
                    return Err(EvalError::UnavailableEntityPosition(entity));
                };
                let offset_cfg = child(config, fields::EXPR_FIELD_A0A9191D);
                if !offset_cfg.is_null() {
                    if let Value::Float(dy) = self.config(offset_cfg, context, nested)? {
                        if dy.is_finite() {
                            pos[1] += dy;
                        }
                    }
                }
                Value::Vector(pos)
            }
            classes::EXPR_CLASS_00A07297 => {
                // Zero-field boolean match/HUD-suppression predicate (checked negated
                // `!STU_00A07297` before emitting stuck/callout vars and game messages):
                // false during normal live gameplay.
                if !native_fields(config, &[]) {
                    return Err(EvalError::UnsupportedConfig(class.into()));
                }
                Value::Bool(false)
            }
            classes::EXPR_CLASS_7B0DDB87 => {
                // Unlock-has-target-tag predicate (e.g. cosmetic skin/weapon tag check):
                // returns false when no unlock override table is attached to the host.
                let unsupported = || EvalError::UnsupportedConfig(class.into());
                if !native_fields(config, &["m_unlock", fields::EXPR_FIELD_88B0050A]) {
                    return Err(unsupported());
                }
                let tag =
                    orpheus_runtime::format::asset_guid(child(config, fields::EXPR_FIELD_88B0050A))
                        .ok_or_else(unsupported)?;
                let unlock = child(config, "m_unlock");
                if tag == 0 || !unlock.is_object() {
                    return Err(unsupported());
                }
                if unlock["$"].as_str() == Some(classes::EXPR_CLASS_F90D3CCC) {
                    Value::Bool(false)
                } else {
                    match self.config(unlock, context, nested)? {
                        Value::Null | Value::Asset(0) => Value::Bool(false),
                        _ => return Err(unsupported()),
                    }
                }
            }
            classes::EXPR_CLASS_25ECB55F => {
                let unsupported = || EvalError::UnsupportedConfig(class.into());
                let (tag, entity) = native_target_tag_operand(config).ok_or_else(unsupported)?;
                match self.config(entity, context, nested)? {
                    Value::Entity(entity) if valid_entity(entity) => {
                        match context.has_target_tag(entity, tag) {
                            Some(present) => Value::Bool(present),
                            None if !context.strict() => {
                                context.note_tolerated_config(class);
                                Value::Null
                            }
                            None => return Err(unsupported()),
                        }
                    }
                    Value::Entity(_) | Value::Null => Value::Bool(false),
                    Value::Array(items) => {
                        let mut any_match = false;
                        for item in items {
                            if let Value::Entity(entity) = item {
                                if valid_entity(entity)
                                    && context.has_target_tag(entity, tag).unwrap_or(false)
                                {
                                    any_match = true;
                                    break;
                                }
                            }
                        }
                        Value::Bool(any_match)
                    }
                    _ => return Err(unsupported()),
                }
            }
            classes::CONFIG_VAR_ASSET_TAG => {
                return match self.entity_filter(config, context, nested) {
                    Err(error @ EvalError::UnsupportedConfig(_)) => match context.native(config) {
                        Some(value @ Value::Bool(_)) => Ok(value),
                        _ if !context.strict() => {
                            context.note_tolerated_config(class);
                            Ok(Value::Null)
                        }
                        _ => Err(error),
                    },
                    result => result,
                };
            }
            classes::EXPR_CLASS_383710EE if native_shape(config, class, Some("m_entity")) => {
                let _entity = self.config(child(config, "m_entity"), context, nested)?;
                Value::Float(0.0)
            }
            classes::EXPR_CLASS_1ED4F039 if native_shape(config, class, Some("m_entity")) => {
                let unsupported = || EvalError::UnsupportedConfig(class.into());
                let Value::Entity(entity) =
                    self.config(child(config, "m_entity"), context, nested)?
                else {
                    return Err(unsupported());
                };
                match context.body_on_fire(entity).ok_or_else(unsupported)? {
                    OnFire::Active(active) => Value::Bool(active),
                    OnFire::NoStats => initial,
                }
            }
            classes::NATIVE_ACTOR_STATUS
            | classes::EXPR_CLASS_E95A9C77
            | classes::EXPR_CLASS_555DD49F
                if native_shape(config, class, None) =>
            {
                // The retail classes share a native evaluator that writes a typed false.
                Value::Bool(false)
            }
            classes::STATUS_ENTITY_ARG_WRAPPER | classes::EXPR_CLASS_53F4CA65 => {
                if !native_fields(
                    config,
                    &["m_source", "m_target", fields::EXPR_FIELD_AFBBE9C3],
                ) {
                    return Err(EvalError::UnsupportedConfig(class.into()));
                }
                if let Some(value) = context.native(config) {
                    return Ok(value);
                }
                let target = self.scalar_config(
                    child(config, "m_target"),
                    context,
                    nested,
                    Value::Entity(0),
                )?;
                let source = self.scalar_config(
                    child(config, "m_source"),
                    context,
                    nested,
                    Value::Entity(0),
                )?;
                let option = self.scalar_config(
                    child(config, fields::EXPR_FIELD_AFBBE9C3),
                    context,
                    nested,
                    Value::Bool(false),
                )?;
                let relation = if class == classes::EXPR_CLASS_53F4CA65 {
                    context.entities_friendly(
                        entity_scalar(&source),
                        entity_scalar(&target),
                        truthy(&option),
                    )
                } else {
                    context.entities_hostile(
                        entity_scalar(&source),
                        entity_scalar(&target),
                        truthy(&option),
                    )
                };
                Value::Bool(relation.ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?)
            }
            classes::EXPR_CLASS_00707E1E => {
                if !native_shape(config, class, Some(fields::NPC_QUERY_PARAM_A)) {
                    return Err(EvalError::UnsupportedConfig(class.into()));
                }
                let selected = self.scalar_config(
                    child(config, fields::NPC_QUERY_PARAM_A),
                    context,
                    nested,
                    Value::Entity(0),
                )?;
                let entity = entity_scalar(&selected);
                Value::Entity(
                    context
                        .related_entity(EntityRelation::ControllerBodyField, entity)
                        .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?,
                )
            }
            classes::EXPR_CLASS_F76C486C
            | classes::EXPR_CLASS_F7262B36
            | classes::EXPR_CLASS_0AC15F78
            | classes::NATIVE_ACTOR_HEALTH_RATIO => {
                let (relation, operand) = match class {
                    classes::EXPR_CLASS_F76C486C => (
                        EntityRelation::OwningController,
                        fields::EXPR_FIELD_D63CBEC2,
                    ),
                    classes::EXPR_CLASS_F7262B36 => (
                        EntityRelation::CurrentPossessor,
                        fields::EXPR_FIELD_801B298F,
                    ),
                    classes::NATIVE_ACTOR_HEALTH_RATIO => {
                        (EntityRelation::AiControlEntity, "m_entity")
                    }
                    _ => (EntityRelation::PossessedBody, "m_entity"),
                };
                if !native_shape(config, class, Some(operand)) {
                    return Err(EvalError::UnsupportedConfig(class.into()));
                }
                let entity = match self.config(child(config, operand), context, nested)? {
                    Value::Entity(entity) => entity,
                    Value::Null if relation == EntityRelation::AiControlEntity => 0,
                    _ => return Err(EvalError::UnsupportedConfig(class.into())),
                };
                let related = context
                    .related_entity(relation, entity)
                    .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?;
                Value::Entity(related)
            }
            classes::EXPR_CLASS_CB3CA9A2 => self.ray_clearance_distance(config, context, nested)?,
            classes::NATIVE_NPC_TARGET => {
                if !native_shape(config, class, Some("m_entity")) {
                    return Err(EvalError::UnsupportedConfig(class.into()));
                }
                if context.native_uses_initial(config) {
                    return Ok(initial);
                }
                let selected = self.scalar_config(
                    child(config, "m_entity"),
                    context,
                    nested,
                    Value::Entity(0),
                )?;
                let entity = entity_scalar(&selected);
                if !valid_entity(entity) {
                    return Ok(initial);
                }
                let participant = context
                    .related_entity(EntityRelation::Participant, entity)
                    .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?;
                if participant == 0 {
                    return Ok(initial);
                }
                if !valid_entity(participant) {
                    return Err(EvalError::UnsupportedConfig(class.into()));
                }
                Value::Entity(participant)
            }
            classes::STATUS_ATTACH_SOURCE_EXPR => {
                let unsupported = || EvalError::UnsupportedConfig(class.into());
                if !native_fields(
                    config,
                    &[
                        fields::STATUS_ATTACH_SOURCE_INNER,
                        fields::EXPR_FIELD_7BDB02D1,
                    ],
                ) {
                    return Err(unsupported());
                }
                let relation = match child(config, fields::EXPR_FIELD_7BDB02D1).as_u64() {
                    Some(0) => EntityRelation::CreatorBody,
                    Some(1) => EntityRelation::ScriptReferenceEntity,
                    Some(2) => EntityRelation::ScriptOriginalSourceEntity,
                    _ => return Err(unsupported()),
                };
                let Value::Entity(entity) = self.config(
                    child(config, fields::STATUS_ATTACH_SOURCE_INNER),
                    context,
                    nested,
                )?
                else {
                    return Err(unsupported());
                };
                if entity == 0 {
                    return Ok(Value::Entity(0));
                }
                if !valid_entity(entity) {
                    return Err(unsupported());
                }
                let related = context
                    .related_entity(relation, entity)
                    .filter(|&linked| {
                        linked == 0
                            || (valid_entity(linked)
                                && (matches!(
                                    relation,
                                    EntityRelation::ScriptReferenceEntity
                                        | EntityRelation::ScriptOriginalSourceEntity
                                ) || linked != entity))
                    })
                    .ok_or_else(unsupported)?;
                Value::Entity(related)
            }
            classes::NATIVE_HARDPOINT_QUERY => {
                let unsupported = || EvalError::UnsupportedConfig(class.into());
                if !native_fields(
                    config,
                    &[fields::ABILITY_TARGET_OPERAND, fields::NPC_QUERY_PARAM_C],
                ) {
                    return Err(unsupported());
                }
                let owner = config
                    .get(fields::ABILITY_TARGET_OPERAND)
                    .ok_or_else(unsupported)?;
                let definition = config
                    .get(fields::NPC_QUERY_PARAM_C)
                    .ok_or_else(unsupported)?;
                let Value::Asset(definition) =
                    self.scalar_config(definition, context, nested, Value::Asset(0))?
                else {
                    return Err(unsupported());
                };
                if definition >> 48 != 0x0400 {
                    return Err(unsupported());
                }
                match self.scalar_config(owner, context, nested, Value::Entity(0))? {
                    Value::Entity(0) | Value::Null => initial,
                    Value::Entity(owner) if valid_entity(owner) => context
                        .native(config)
                        .filter(|value| matches!(value, Value::Integer(count) if *count >= 0))
                        .ok_or_else(unsupported)?,
                    _ => return Err(unsupported()),
                }
            }
            classes::EXPR_CLASS_E68F6FB0 | classes::NATIVE_EQUIPPED_COSMETIC
                if native_shape(config, class, Some("m_entity")) =>
            {
                let operand = child(config, "m_entity");
                let target = if class == classes::NATIVE_EQUIPPED_COSMETIC {
                    if let Some(value @ Value::Bool(_)) = context.native(config) {
                        return Ok(value);
                    }
                    self.config_with_initial(operand, context, nested, Value::Entity(0))?
                } else {
                    self.config(operand, context, nested)?
                };
                Value::Bool(match first_scalar(&target) {
                    Some(Value::Entity(entity)) if valid_entity(*entity) => context
                        .entity_exists(*entity)
                        .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?,
                    _ => false,
                })
            }
            classes::EXPR_CLASS_A37A910D
                if native_fields(
                    config,
                    &[fields::EXPR_FIELD_152B6961, fields::EXPR_FIELD_A60150E2],
                ) =>
            {
                let entity = self.config_with_initial(
                    child(config, fields::EXPR_FIELD_152B6961),
                    context,
                    nested,
                    Value::Entity(0),
                )?;
                let entity = match first_scalar(&entity) {
                    Some(Value::Entity(id)) => *id,
                    _ => 0,
                };
                let slot = self.authored_value(
                    child(config, fields::EXPR_FIELD_A60150E2),
                    context,
                    nested,
                )?;
                Value::Entity(
                    context
                        .linked_entity(entity, to_int(&slot, 0) as u32)
                        .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?,
                )
            }
            classes::NATIVE_MATCH_FLAG
                if native_shape(config, class, Some(fields::NPC_QUERY_PARAM_A)) =>
            {
                if let Some(value) = context.native(config) {
                    value
                } else {
                    let unsupported = || EvalError::UnsupportedConfig(class.into());
                    let Value::Entity(entity) =
                        self.config(child(config, fields::NPC_QUERY_PARAM_A), context, nested)?
                    else {
                        return Err(unsupported());
                    };
                    Value::Bool(if valid_entity(entity) {
                        context.entity_component92(entity).ok_or_else(unsupported)?
                    } else {
                        false
                    })
                }
            }
            classes::NATIVE_ACTOR_VELOCITY if native_shape(config, class, Some("m_target")) => {
                if let Some(value) = context.native(config) {
                    return Ok(value);
                }
                let value = self.config(child(config, "m_target"), context, nested)?;
                let target = match first_scalar(&value) {
                    Some(&Value::Entity(target)) if valid_entity(target) => target,
                    _ => return Ok(Value::Integer(-1)),
                };
                Value::Integer(i64::from(
                    context
                        .entity_team(target)
                        .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?,
                ))
            }
            classes::EXPR_CLASS_60146072 if native_shape(config, class, Some("m_entity")) => {
                match self.config(child(config, "m_entity"), context, nested)? {
                    Value::Entity(entity) if valid_entity(entity) => Value::Float(
                        context
                            .body_health(entity, None, true)
                            .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?,
                    ),
                    Value::Entity(_) | Value::Integer(0) | Value::Null => Value::Float(0.0),
                    _ => return Err(EvalError::UnsupportedConfig(class.into())),
                }
            }
            classes::EXPR_CLASS_CD7F3617
                if native_fields(config, &["m_entity", fields::EXPR_FIELD_B350E4FD]) =>
            {
                let unsupported = || EvalError::UnsupportedConfig(class.into());
                if self.config(child(config, fields::EXPR_FIELD_B350E4FD), context, nested)?
                    != Value::Bool(false)
                {
                    return Err(unsupported());
                }
                match self.config(child(config, "m_entity"), context, nested)? {
                    Value::Entity(entity) if valid_entity(entity) => {
                        Value::String(context.body_display_name(entity).ok_or_else(unsupported)?)
                    }
                    Value::Entity(_) | Value::Null => initial,
                    _ => return Err(unsupported()),
                }
            }
            classes::EXPR_CLASS_F1C45C59 | classes::EXPR_CLASS_005D99E6
                if native_fields(
                    config,
                    &[
                        "m_entity",
                        fields::EXPR_FIELD_7E8B666C,
                        fields::EXPR_FIELD_7BE02F89,
                    ],
                ) && child(config, fields::EXPR_FIELD_7BE02F89).is_null() =>
            {
                let unsupported = || EvalError::UnsupportedConfig(class.into());
                let selector = child(config, fields::EXPR_FIELD_7E8B666C);
                let kind = match (
                    child(selector, "$").as_str(),
                    child(selector, fields::EXPR_FIELD_7E8B666C).as_u64(),
                ) {
                    (Some(classes::EXPR_CLASS_297E1A30), Some(0)) => PoolKind::Health,
                    (Some(classes::EXPR_CLASS_297E1A30), Some(1)) => PoolKind::Armour,
                    _ => return Err(unsupported()),
                };
                let health = match self.config(child(config, "m_entity"), context, nested)? {
                    Value::Entity(entity) if valid_entity(entity) => context
                        .body_health(entity, Some(kind), class == classes::EXPR_CLASS_005D99E6)
                        .ok_or_else(unsupported)?,
                    Value::Entity(_) | Value::Null => 0.0,
                    _ => return Err(unsupported()),
                };
                Value::Float(health)
            }
            classes::EXPR_CLASS_9B7648C3 if native_shape(config, class, Some("m_entity")) => {
                let target = self.scalar_config(
                    child(config, "m_entity"),
                    context,
                    nested,
                    Value::Entity(0),
                )?;
                let entity = match first_scalar(&target) {
                    Some(Value::Entity(entity)) if valid_entity(*entity) => *entity,
                    _ => return Ok(initial),
                };
                match context.total_health(entity) {
                    HealthQuery::Unbound => initial,
                    HealthQuery::Unavailable => context
                        .native(config)
                        .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?,
                    HealthQuery::Present(health) if (0.0..=3.402_823_466e38).contains(&health) => {
                        Value::Float(rounded(health))
                    }
                    HealthQuery::Present(_) => {
                        return Err(EvalError::UnsupportedConfig(class.into()));
                    }
                }
            }
            classes::DUPLICATE_TARGET_STATE | classes::DUPLICATE_LIFECYCLE_STATE => {
                let target = child(config, "m_entity");
                let value = self.config(target, context, nested)?;
                let health = match &value {
                    Value::Array(items)
                        if items.is_empty()
                            && matches!(dynamic(target), Ok(Some(variable)) if variable.id != 0) =>
                    {
                        0.0
                    }
                    _ => first_scalar(&value)
                        .and_then(|value| {
                            health_amount(
                                target,
                                value,
                                None,
                                class == classes::DUPLICATE_LIFECYCLE_STATE,
                                context,
                            )
                        })
                        .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?,
                };
                Value::Float(health)
            }
            classes::EXPR_CLASS_9D240539 => {
                let _entity = self.config(child(config, "m_entity"), context, nested)?;
                Value::Null
            }
            classes::EXPR_CLASS_C1F83245 => {
                let target = child(config, "m_entity");
                let value = self.config(target, context, nested)?;
                let entity = match first_scalar(&value) {
                    Some(Value::Entity(entity)) if valid_entity(*entity) => Some(*entity),
                    _ => None,
                };
                let pos = entity
                    .and_then(|entity| {
                        context
                            .body_eye_position(entity)
                            .or_else(|| context.authored_position(entity))
                    })
                    .unwrap_or([0.0; 3]);
                Value::Vector(pos)
            }
            classes::EXPR_CLASS_D0E0DA18 => {
                let value =
                    self.config(child(config, fields::EXPR_FIELD_3ABD589C), context, nested)?;
                let angles = match value {
                    Value::Vector(v) if v.iter().all(|a| a.is_finite()) => {
                        let len = v[0].hypot(v[1]).hypot(v[2]);
                        if len > 1e-9 {
                            let yaw = rounded(v[0].atan2(v[2]).to_degrees());
                            // Overwatch pitch uses negative degrees for upward aim/velocity
                            // (matching `STU_40AC5AE4` and `Command.pitch`).
                            let pitch = rounded((-v[1] / len).clamp(-1.0, 1.0).asin().to_degrees());
                            [yaw, pitch, 0.0]
                        } else {
                            [0.0; 3]
                        }
                    }
                    _ => [0.0; 3],
                };
                Value::Vector(angles)
            }
            classes::EXPR_CLASS_93DCDDFD
                if native_fields(config, &["m_entity", "m_resourceKey"])
                    && child(config, "m_resourceKey").is_null() =>
            {
                if let Some(value) = context.native(config) {
                    return Ok(value);
                }
                let Value::Entity(entity) =
                    self.config(child(config, "m_entity"), context, nested)?
                else {
                    return Err(EvalError::UnsupportedConfig(class.into()));
                };
                if entity == 0 {
                    return Ok(Value::Asset(0));
                }
                Value::Asset(
                    context
                        .entity_hero(entity)
                        .ok_or_else(|| EvalError::UnsupportedConfig(class.into()))?,
                )
            }
            classes::EXPR_CLASS_ABE57332 if native_shape(config, class, Some("m_entity")) => {
                if let Some(value) = context.native(config) {
                    return Ok(value);
                }
                let entity = self.config(child(config, "m_entity"), context, nested)?;
                let scale = match first_scalar(&entity) {
                    Some(Value::Entity(id)) if *id != 0 => context.entity_knockback_scale(*id),
                    _ => 1.0,
                };
                Value::Float(scale)
            }
            classes::EXPR_CLASS_783B4CF0
                if !child(config, fields::EXPR_FIELD_7BE02F89).is_null()
                    && native_fields(
                        config,
                        &[
                            "m_entity",
                            fields::EXPR_FIELD_7E8B666C,
                            fields::EXPR_FIELD_7BE02F89,
                        ],
                    )
                    && native_shape(
                        child(config, "m_entity"),
                        classes::TARGET_ARRAY_FILTER,
                        None,
                    ) =>
            {
                let unsupported = || EvalError::UnsupportedConfig(class.into());
                let selector = child(config, fields::EXPR_FIELD_7E8B666C);
                let kind = child(selector, fields::EXPR_FIELD_7E8B666C).as_u64();
                if !native_shape(
                    selector,
                    classes::EXPR_CLASS_297E1A30,
                    Some(fields::EXPR_FIELD_7E8B666C),
                ) || !matches!(kind, Some(1 | 2))
                {
                    return Err(unsupported());
                }
                let identifier =
                    named_shield_identifier(child(config, fields::EXPR_FIELD_7BE02F89))
                        .ok_or_else(unsupported)?;
                let amount = if kind == Some(1) {
                    context.temporary_armour_current(identifier)
                } else {
                    context.temporary_shield_current(identifier)
                }
                .ok_or_else(unsupported)?;
                Value::Float(rounded(amount))
            }
            _ => {
                return self
                    .config_value_fallback(config, fields, class, value, nested, context, initial);
            }
        };
        Ok(result)
    }
}
