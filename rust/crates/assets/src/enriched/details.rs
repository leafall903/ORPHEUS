use super::*;

pub(super) struct ExtractedHurtPoses {
    pub(super) standing: Vec<EngineCapsule>,
    pub(super) crouched: Option<Vec<EngineCapsule>>,
    pub(super) sentry: Option<Vec<EngineCapsule>>,
    pub(super) ball: Option<Vec<EngineCapsule>>,
}

#[derive(Clone, Copy)]
pub(super) enum HurtShapeGeom {
    Sphere {
        center: [f32; 3],
        radius: f32,
    },
    Capsule {
        a: [f32; 3],
        b: [f32; 3],
        radius: f32,
    },
}

#[derive(Clone, Copy)]
pub(super) struct HurtShapeDesc {
    pub(super) bone_id: u32,
    pub(super) critical: bool,
    pub(super) geom: HurtShapeGeom,
}

pub(super) fn transform_hurt_shapes(
    shapes: &[HurtShapeDesc],
    bone_by_id: &HashMap<u32, usize>,
    mats: &[Mat4],
) -> Vec<EngineCapsule> {
    let mut out_list = Vec::new();
    for shape in shapes {
        let m = bone_by_id
            .get(&shape.bone_id)
            .and_then(|&idx| mats.get(idx))
            .copied()
            .unwrap_or(Mat4::IDENTITY);
        match shape.geom {
            HurtShapeGeom::Sphere { center, radius } => {
                let c = m.transform_coord(center);
                if valid_vec(c) {
                    let p = [
                        r3(f64::from(c[0])),
                        r3(f64::from(c[1]).max(0.02)),
                        r3(f64::from(c[2])),
                    ];
                    out_list.push(EngineCapsule {
                        a: p,
                        b: p,
                        radius: r3(f64::from(radius)),
                        critical: shape.critical,
                    });
                }
            }
            HurtShapeGeom::Capsule { a, b, radius } => {
                let wa = m.transform_coord(a);
                let wb = m.transform_coord(b);
                if valid_vec(wa) && valid_vec(wb) {
                    out_list.push(EngineCapsule {
                        a: [
                            r3(f64::from(wa[0])),
                            r3(f64::from(wa[1]).max(0.02)),
                            r3(f64::from(wa[2])),
                        ],
                        b: [
                            r3(f64::from(wb[0])),
                            r3(f64::from(wb[1]).max(0.02)),
                            r3(f64::from(wb[2])),
                        ],
                        radius: r3(f64::from(radius)),
                        critical: shape.critical,
                    });
                }
            }
        }
    }
    out_list
}

fn parse_hurt_shape_descs(mstu_asset: &Asset, shapes: &[Value]) -> Vec<HurtShapeDesc> {
    let mut out = Vec::new();
    for item in shapes {
        let Some(shape) = mstu_asset.resolve(item) else {
            continue;
        };
        let Some(holder) = shape.get("m_9B0424EB").and_then(|v| mstu_asset.resolve(v)) else {
            continue;
        };
        if holder.class != STU_HURT_HOLDER {
            continue;
        }
        let region = holder.guid("m_EE483487");
        if region == 0x0DA0_0000_0000_0015 {
            continue;
        }
        let critical = region == 0x0DA0_0000_0000_000D;
        let bone_id = shape.i64("m_30F925F4").unwrap_or(0) as u32;
        let Some(geom) = shape.get("m_B7C8314A").and_then(|v| mstu_asset.resolve(v)) else {
            continue;
        };
        if geom.class == STU_SHAPE_SPHERE {
            let rad = geom.f32("m_radius").unwrap_or(0.0);
            if rad > 0.01 && rad.is_finite() {
                let center = geom.vec3("m_A8D12F28").unwrap_or([0.0, 0.0, 0.0]);
                out.push(HurtShapeDesc {
                    bone_id,
                    critical,
                    geom: HurtShapeGeom::Sphere {
                        center,
                        radius: rad,
                    },
                });
            }
        } else if geom.class == STU_SHAPE_CAPSULE {
            let rad = geom.f32("m_radius").unwrap_or(0.0);
            if rad > 0.01 && rad.is_finite() {
                let a = geom.vec3("m_10EFDE90").unwrap_or([0.0, 0.0, 0.0]);
                let b = geom.vec3("m_C320C90B").unwrap_or([0.0, 0.0, 0.0]);
                out.push(HurtShapeDesc {
                    bone_id,
                    critical,
                    geom: HurtShapeGeom::Capsule { a, b, radius: rad },
                });
            }
        } else if geom.class == STU_SHAPE_TAPERED_CAPSULE {
            let r1 = geom.f32("m_3B0F697B").unwrap_or(0.0);
            let r2 = geom.f32("m_E0F24251").unwrap_or(0.0);
            let rad = r1.max(r2);
            if rad > 0.01 && rad.is_finite() {
                let a = geom.vec3("m_10EFDE90").unwrap_or([0.0, 0.0, 0.0]);
                let b = geom.vec3("m_C320C90B").unwrap_or([0.0, 0.0, 0.0]);
                out.push(HurtShapeDesc {
                    bone_id,
                    critical,
                    geom: HurtShapeGeom::Capsule { a, b, radius: rad },
                });
            }
        }
    }
    out
}

fn body_ball_roll_anim_aliases(install: &Install, asset: &Asset, ent: &Object) -> Vec<u64> {
    let mut out = Vec::new();
    let Some(Value::Map(entries)) = ent.get("m_componentMap") else {
        return out;
    };
    for &(_, idx_opt) in entries {
        let Some(idx) = idx_opt else {
            continue;
        };
        let Some(comp) = asset.instances.get(idx).and_then(Option::as_ref) else {
            continue;
        };
        if !comp.is_a(STU_STATESCRIPT_COMPONENT) {
            continue;
        }
        let Some(Value::Array(items)) = comp.get("m_B634821A") else {
            continue;
        };
        for item in items {
            let Some(go) = asset.resolve(item) else {
                continue;
            };
            let g = go.guid("m_graph");
            if g == 0 {
                continue;
            }
            let Ok(ga) = install.stu(g) else {
                continue;
            };
            let has_ball_roll = ga
                .instances
                .iter()
                .flatten()
                .any(|ins| ins.class == STU_BALL_ROLL_STATE);
            if !has_ball_roll {
                continue;
            }
            for ins in ga.instances.iter().flatten() {
                if ins.class != STU_STATESCRIPT_STATE_ANIM {
                    continue;
                }
                if let Some(a_obj) = ins.get("m_11E0A658").and_then(|v| ga.resolve(v)) {
                    let alias = a_obj.guid("m_animAlias");
                    if alias != 0 && !out.contains(&alias) {
                        out.push(alias);
                    }
                }
            }
        }
    }
    out
}

fn extract_pose_hurt_capsules(
    install: &Install,
    anim_guid: u64,
    skel: &Skeleton,
    bind_world: &[Mat4],
    shape_descs: &[HurtShapeDesc],
    bone_by_id: &HashMap<u32, usize>,
    clear_critical: bool,
) -> Option<Vec<EngineCapsule>> {
    let mats = try_compute_pose_bone_world(install, anim_guid, skel, bind_world)?;
    let mut caps = transform_hurt_shapes(shape_descs, bone_by_id, &mats);
    if caps.is_empty() {
        return None;
    }
    if clear_critical {
        for c in &mut caps {
            c.critical = false;
        }
    }
    Some(caps)
}

pub(super) fn extract_engine_hurt_profiles_from_model(
    install: &Install,
    model_guid: u64,
    blend_tree_set_guid: u64,
    ball_anim_aliases: &[u64],
) -> (Option<ExtractedHurtPoses>, u64) {
    let Ok(bytes) = install.game().read(model_guid) else {
        return (None, 0);
    };
    let Some(chunk_map) = chunks(&bytes) else {
        return (None, 0);
    };
    let skel = chunk_map.get(b"mskl").and_then(|c| Skeleton::parse(c));
    let mstu = chunk_map.get(b"MSTU").and_then(|c| parse_model_stu(c));
    let Some(mstu_asset) = mstu else {
        return (None, 0);
    };
    let Some(stu_model) = mstu_asset.instance(STU_MODEL) else {
        return (None, 0);
    };
    let alt_model = stu_model.guid("m_37ED05D0");
    let Some(skel) = skel else {
        return (None, alt_model);
    };
    let Some(Value::Array(shapes)) = stu_model.get("m_CB4D298D") else {
        return (None, alt_model);
    };

    let bind_world = &skel.world;
    let mut bone_by_id = HashMap::new();
    for (i, &id) in skel.ids.iter().enumerate() {
        bone_by_id.insert(id, i);
    }
    let shape_descs = parse_hurt_shape_descs(&mstu_asset, shapes);
    let (_, idle_world) =
        try_compute_idle_bone_world(install, blend_tree_set_guid, &skel, bind_world);

    let bind_caps = transform_hurt_shapes(&shape_descs, &bone_by_id, bind_world);
    let standing = if let Some(idle_mats) = &idle_world {
        let idle_caps = transform_hurt_shapes(&shape_descs, &bone_by_id, idle_mats);
        let idle_max_y = idle_caps
            .iter()
            .map(|c| c.a[1].max(c.b[1]) + c.radius)
            .fold(f64::NEG_INFINITY, f64::max);
        let bind_max_y = bind_caps
            .iter()
            .map(|c| c.a[1].max(c.b[1]) + c.radius)
            .fold(f64::NEG_INFINITY, f64::max);
        if idle_caps.len() >= bind_caps.len()
            && !idle_caps.is_empty()
            && is_standing(idle_max_y, bind_max_y)
        {
            idle_caps
        } else {
            bind_caps
        }
    } else {
        bind_caps
    };

    // Structural crouch lookup via the universal CASC Crouch STUAnimCategory (`0x8000_0004` / `0x0004`).
    let root_alias = find_root_anim_alias(install, blend_tree_set_guid);
    let crouched = if !standing.is_empty() && root_alias != 0 {
        let crouch_anim = find_anim_guid_for_category(
            install,
            blend_tree_set_guid,
            root_alias,
            CROUCH_ANIM_CATEGORY,
        );
        extract_pose_hurt_capsules(
            install,
            crouch_anim,
            &skel,
            bind_world,
            &shape_descs,
            &bone_by_id,
            false,
        )
    } else {
        None
    };

    // Structural sentry/turret stance lookup via `SENTRY_ANIM_CATEGORY` (`0x008D`).
    let sentry = if !standing.is_empty() {
        let sentry_anim =
            find_anim_guid_for_category_in_set(install, blend_tree_set_guid, SENTRY_ANIM_CATEGORY);
        extract_pose_hurt_capsules(
            install,
            sentry_anim,
            &skel,
            bind_world,
            &shape_descs,
            &bone_by_id,
            false,
        )
    } else {
        None
    };

    // Structural ball-roll form lookup via `STU_C537444C` graph `STUStatescriptStateAnim` aliases.
    let ball = if !standing.is_empty() && !ball_anim_aliases.is_empty() {
        ball_anim_aliases.iter().find_map(|&alias| {
            let ball_anim = find_anim_guid_for_alias(install, blend_tree_set_guid, alias);
            extract_pose_hurt_capsules(
                install,
                ball_anim,
                &skel,
                bind_world,
                &shape_descs,
                &bone_by_id,
                true,
            )
        })
    } else {
        None
    };

    (
        Some(ExtractedHurtPoses {
            standing,
            crouched,
            sentry,
            ball,
        }),
        alt_model,
    )
}

pub(super) fn extract_engine_hurt_profiles(
    install: &Install,
    body_guid: u64,
) -> Option<ExtractedHurtPoses> {
    let asset = install.stu(body_guid).ok()?;
    let ent = asset.instance(STU_ENTITY_DEF)?;
    let mc = match ent.get("m_componentMap") {
        Some(Value::Map(entries)) => entries.iter().find_map(|&(_, idx_opt)| {
            let obj = asset.instances.get(idx_opt?)?.as_ref()?;
            obj.is_a(STU_MODEL_COMPONENT).then_some(obj)
        }),
        _ => None,
    }?;
    let model_guid = mc.guid("m_model");
    if model_guid == 0 {
        return None;
    }
    let blend_set = find_blend_tree_set_guid(&asset, ent, mc);
    let ball_aliases = body_ball_roll_anim_aliases(install, &asset, ent);
    let (primary, alt_model) =
        extract_engine_hurt_profiles_from_model(install, model_guid, blend_set, &ball_aliases);
    if let Some(poses) = &primary {
        if !poses.standing.is_empty() {
            return primary;
        }
    }
    if alt_model != 0 {
        let (alt, _) =
            extract_engine_hurt_profiles_from_model(install, alt_model, blend_set, &ball_aliases);
        if let Some(poses) = &alt {
            if !poses.standing.is_empty() {
                return alt;
            }
        }
    }
    primary
}

pub(super) fn summarize_legacy_capsule(caps: &[&EngineCapsule], is_head: bool) -> LegacyCapsule {
    if is_head {
        let min_y = caps
            .iter()
            .map(|c| c.a[1].min(c.b[1]))
            .fold(f64::INFINITY, f64::min);
        let max_y = caps
            .iter()
            .map(|c| c.a[1].max(c.b[1]))
            .fold(f64::NEG_INFINITY, f64::max);
        let avg_z = caps.iter().map(|c| (c.a[2] + c.b[2]) * 0.5).sum::<f64>() / (caps.len() as f64);
        let max_r = caps
            .iter()
            .map(|c| c.radius)
            .fold(f64::NEG_INFINITY, f64::max);
        return LegacyCapsule {
            lower: r3(min_y),
            upper: r3(max_y),
            radius: r3(max_r.max(0.12)),
            forward_offset: r3(avg_z),
        };
    }
    let min_y = caps
        .iter()
        .map(|c| c.a[1].min(c.b[1]))
        .fold(f64::INFINITY, f64::min);
    let max_y = caps
        .iter()
        .map(|c| c.a[1].max(c.b[1]))
        .fold(f64::NEG_INFINITY, f64::max);
    let core: Vec<&&EngineCapsule> = caps
        .iter()
        .filter(|c| ((c.a[0] + c.b[0]) * 0.5).abs() < 0.25)
        .collect();
    let rad = if !core.is_empty() {
        core.iter()
            .map(|c| c.radius)
            .fold(f64::NEG_INFINITY, f64::max)
    } else {
        caps.iter()
            .map(|c| c.radius)
            .fold(f64::NEG_INFINITY, f64::max)
    };
    LegacyCapsule {
        lower: r3(min_y),
        upper: r3(max_y.max(min_y)),
        radius: r3(rad),
        forward_offset: 0.0,
    }
}

pub(super) fn legacy_capsule_json(c: &LegacyCapsule) -> JsonValue {
    let mut obj = JsonMap::new();
    obj.insert("lower".into(), json!(c.lower));
    obj.insert("upper".into(), json!(c.upper));
    obj.insert("radius".into(), json!(c.radius));
    if c.forward_offset.abs() > 0.004 {
        obj.insert("forward_offset".into(), json!(c.forward_offset));
    }
    JsonValue::Object(obj)
}

pub(super) fn engine_capsules_json(caps: &[EngineCapsule]) -> JsonValue {
    JsonValue::Array(
        caps.iter()
            .map(|c| {
                let mut o = JsonMap::new();
                o.insert("a".into(), json!([c.a[0], c.a[1], c.a[2]]));
                o.insert("b".into(), json!([c.b[0], c.b[1], c.b[2]]));
                o.insert("radius".into(), json!(c.radius));
                if c.critical {
                    o.insert("critical".into(), json!(true));
                }
                JsonValue::Object(o)
            })
            .collect(),
    )
}

/// The hit tester places both profiles relative to the mover's feet. Some
/// crouch clips tuck both legs above that origin. For a body that normally
/// touches the ground, remove only the clearance below the entire pose.
/// Do not ground hovering rigs or change the shape of any individual limb.
fn ground_crouch(standing: &[EngineCapsule], crouched: &mut [EngineCapsule]) {
    let floor = |caps: &[EngineCapsule]| {
        caps.iter()
            .filter(|cap| !cap.critical)
            .map(|cap| cap.a[1].min(cap.b[1]) - cap.radius)
            .reduce(f64::min)
    };
    let (Some(idle), Some(gap)) = (floor(standing), floor(crouched)) else {
        return;
    };
    if idle > 0.0 || gap <= 0.0 {
        return;
    }
    for cap in crouched {
        cap.a[1] = r3(cap.a[1] - gap);
        cap.b[1] = r3(cap.b[1] - gap);
    }
}

pub(super) fn derive_combat_hurt_volumes(install: &Install, out: &Path) -> Result<Output> {
    let mut all_bodies: BTreeSet<u64> = BTreeSet::new();
    let mut playable_bodies = BTreeSet::new();

    let hero_guids = install.guids(HERO_TYPE);
    for (_h_guid, result) in install.stu_all(&hero_guids) {
        let Ok(asset) = result else {
            continue;
        };
        let Some(hero) = asset.instance(STU_HERO) else {
            continue;
        };
        let ent = hero.guid("m_gameplayEntity");
        if ent == 0 {
            continue;
        }
        all_bodies.insert(ent);
        if hero.u64("m_62746D34").unwrap_or(0) > 0 {
            playable_bodies.insert(ent);
        }
    }

    // Discover all combat bodies carrying STU_CHARACTER_MOVER or authored hurtbox shapes.
    let movers = load_mover_dims(install, out, &playable_bodies);
    all_bodies.extend(movers.keys().copied());
    all_bodies.extend(install.guids(ENTITY_TYPE));

    let mut out_bodies = JsonMap::new();
    for body_guid in all_bodies {
        let key = guid_hex(body_guid);
        let mover_dims = movers.get(&body_guid).copied();
        let Some(mut poses) = extract_engine_hurt_profiles(install, body_guid).or_else(|| {
            let d = mover_dims?;
            let r = r3(d.stand_r.max(0.05));
            let stand_upper = r3((d.stand_h - d.stand_r).max(d.stand_r).max(r));
            let standing = vec![EngineCapsule {
                a: [0.0, r, 0.0],
                b: [0.0, stand_upper, 0.0],
                radius: r,
                critical: false,
            }];
            let crouched = (d.crouch_h.is_finite() && d.crouch_h + 0.05 < d.stand_h).then(|| {
                let cr = r3(d.crouch_r.max(0.05));
                let crouch_upper = r3((d.crouch_h - d.crouch_r).max(d.crouch_r).max(cr));
                vec![EngineCapsule {
                    a: [0.0, cr, 0.0],
                    b: [0.0, crouch_upper, 0.0],
                    radius: cr,
                    critical: false,
                }]
            });
            Some(ExtractedHurtPoses {
                standing,
                crouched,
                sentry: None,
                ball: None,
            })
        }) else {
            continue;
        };
        if poses.standing.is_empty() {
            continue;
        }
        if mover_dims.is_some_and(|dims| dims.crouch_h < dims.stand_h) {
            if let Some(crouched) = &mut poses.crouched {
                ground_crouch(&poses.standing, crouched);
            }
        }
        let pose_to_json = |shapes: &[EngineCapsule]| -> JsonMap<String, JsonValue> {
            let head_caps: Vec<&EngineCapsule> = shapes.iter().filter(|c| c.critical).collect();
            let mut body_caps: Vec<&EngineCapsule> =
                shapes.iter().filter(|c| !c.critical).collect();
            if body_caps.is_empty() {
                body_caps = shapes.iter().collect();
            }
            let body_summary = summarize_legacy_capsule(&body_caps, false);
            let head_summary =
                (!head_caps.is_empty()).then(|| summarize_legacy_capsule(&head_caps, true));
            let mut entry = JsonMap::new();
            entry.insert("body".into(), legacy_capsule_json(&body_summary));
            entry.insert(
                "head".into(),
                head_summary
                    .as_ref()
                    .map(legacy_capsule_json)
                    .unwrap_or(JsonValue::Null),
            );
            entry.insert("capsules".into(), engine_capsules_json(shapes));
            entry
        };

        let mut entry = pose_to_json(&poses.standing);
        if let Some(crouched) = poses.crouched.as_deref().filter(|c| !c.is_empty()) {
            entry.insert("crouched".into(), JsonValue::Object(pose_to_json(crouched)));
        }
        if let Some(sentry) = poses.sentry.as_deref().filter(|c| !c.is_empty()) {
            entry.insert("sentry".into(), JsonValue::Object(pose_to_json(sentry)));
        }
        if let Some(ball) = poses.ball.as_deref().filter(|c| !c.is_empty()) {
            entry.insert("ball".into(), JsonValue::Object(pose_to_json(ball)));
        }
        out_bodies.insert(key, JsonValue::Object(entry));
    }

    Ok(Output::json(
        COMBAT_HURT_VOLUMES,
        &json!({ "version": 1, "bodies": out_bodies }),
    ))
}

// ==================== 3. COMBAT VOICE (MULTIKILL + HURT/DEATH) ====================

pub(super) fn make_cue(stimulus: u64, lines: &[String]) -> JsonValue {
    json!({
        "stimulus": guid_hex(stimulus),
        "lines": lines,
    })
}

pub(super) fn derive_combat_voice(install: &Install) -> Result<Output> {
    let mut target_stims: HashSet<u64> = MULTIKILL_STIMULI.into_iter().collect();
    target_stims.insert(STIMULUS_MINOR_HURT);
    target_stims.insert(STIMULUS_SEVERE_HURT);
    target_stims.insert(STIMULUS_DEATH);

    let mut multikill_lines: HashMap<u64, Vec<String>> = HashMap::new();
    let mut lines_by_set: BTreeMap<u64, HashMap<u64, Vec<String>>> = BTreeMap::new();
    let mut effort_by_set: BTreeMap<u64, HashMap<u64, Vec<String>>> = BTreeMap::new();

    let set_guids = install.guids(VOICE_SET_TYPE);
    for (set_key, result) in install.stu_all(&set_guids) {
        let Ok(asset) = result else {
            continue;
        };
        let Some(set) = asset.instance(STU_VOICE_SET) else {
            continue;
        };
        let Some(Value::Array(rows)) = set.get("m_voiceLineInstances") else {
            continue;
        };
        if rows.is_empty() {
            continue;
        }
        let Some(Value::Array(line_guids)) = set.get("m_voiceLineGuids") else {
            continue;
        };
        if line_guids.len() != rows.len() {
            continue;
        }

        let mut uncond_found: HashMap<u64, Vec<String>> = HashMap::new();
        let mut effort_found: HashMap<u64, Vec<String>> = HashMap::new();

        for (row_val, key_val) in rows.iter().zip(line_guids.iter()) {
            let Some(row_inst) = asset.resolve(row_val) else {
                continue;
            };
            let Some(rt) = row_inst
                .get("m_voiceLineRuntime")
                .and_then(|v| asset.resolve(v))
            else {
                continue;
            };
            let active = rt.u64("m_active").unwrap_or(0);
            let weight = rt.f32("m_weight").unwrap_or(0.0);
            if active == 0 || !weight.is_finite() || weight <= 0.0 {
                continue;
            }
            let stim = rt.guid("m_stimulus");
            if !target_stims.contains(&stim) {
                continue;
            }
            let line_guid = match *key_val {
                Value::UInt(u) | Value::Guid(u) => u,
                _ => continue,
            };
            if guid_type(line_guid) != VOICE_LINE_TYPE {
                continue;
            }

            let mut is_unconditional = false;
            let mut is_effort = false;
            match rt.get("m_criteria") {
                None | Some(Value::Null) => is_unconditional = true,
                Some(crit_val) => {
                    if let Some(wrapper) = asset.resolve(crit_val) {
                        if wrapper.class == STU_CRITERIA_WRAPPER {
                            match wrapper.get("m_criteria") {
                                None | Some(Value::Null) => is_unconditional = true,
                                Some(inner_val) => {
                                    if let Some(pred) = asset.resolve(inner_val) {
                                        if pred.is_a(STU_CRITERIA_STATESCRIPT)
                                            && pred.guid("m_identifier") == EFFORT_CRITERION
                                        {
                                            is_effort = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let hex = guid_hex(line_guid);
            if is_effort {
                let list = effort_found.entry(stim).or_default();
                if !list.contains(&hex) {
                    list.push(hex);
                }
            } else if is_unconditional {
                let list = uncond_found.entry(stim).or_default();
                if !list.contains(&hex) {
                    list.push(hex);
                }
            }
        }

        if !effort_found.is_empty() {
            effort_by_set.insert(set_key, effort_found);
        }
        if uncond_found.is_empty() {
            continue;
        }
        if multikill_lines.len() < MULTIKILL_STIMULI.len()
            && MULTIKILL_STIMULI
                .iter()
                .all(|s| uncond_found.get(s).is_some_and(|l| !l.is_empty()))
        {
            multikill_lines.clear();
            for s in MULTIKILL_STIMULI {
                multikill_lines.insert(s, uncond_found[&s].clone());
            }
        }
        lines_by_set.insert(set_key, uncond_found);
    }

    if multikill_lines.is_empty() {
        for found in lines_by_set.values() {
            for s in MULTIKILL_STIMULI {
                if let std::collections::hash_map::Entry::Vacant(entry) = multikill_lines.entry(s) {
                    if let Some(l) = found.get(&s) {
                        if !l.is_empty() {
                            entry.insert(l.clone());
                        }
                    }
                }
            }
        }
    }

    let mut multikills_obj = JsonMap::new();
    for (i, stim) in MULTIKILL_STIMULI.iter().enumerate() {
        if let Some(lines) = multikill_lines.get(stim) {
            if !lines.is_empty() {
                multikills_obj.insert((i + 2).to_string(), make_cue(*stim, lines));
            }
        }
    }

    let mut playable_bodies: HashSet<u64> = HashSet::new();
    let mut bodies_to_check: BTreeSet<u64> = BTreeSet::new();
    let hero_guids = install.guids(HERO_TYPE);
    for (_h_guid, result) in install.stu_all(&hero_guids) {
        let Ok(asset) = result else {
            continue;
        };
        let Some(hero) = asset.instance(STU_HERO) else {
            continue;
        };
        let ent = hero.guid("m_gameplayEntity");
        if ent != 0 {
            bodies_to_check.insert(ent);
            if hero.u64("m_62746D34").unwrap_or(0) > 0 {
                playable_bodies.insert(ent);
            }
        }
    }
    bodies_to_check.extend(install.guids(ENTITY_TYPE));
    let bot_body_set: HashSet<u64> = bodies_to_check
        .iter()
        .copied()
        .filter(|b| !playable_bodies.contains(b))
        .collect();

    let body_list: Vec<u64> = bodies_to_check.iter().copied().collect();
    let body_voice_sets: HashMap<u64, u64> = install
        .stu_all(&body_list)
        .into_iter()
        .filter_map(|(body, result)| {
            let asset = result.ok()?;
            let comp = asset.instance(STU_VOICE_SET_COMPONENT)?;
            let vs = comp.guid("m_voiceDefinition");
            (vs != 0).then_some((body, vs))
        })
        .collect();

    let mut hurt_by_body = JsonMap::new();
    for body_guid in bodies_to_check {
        let Some(&voice_set) = body_voice_sets.get(&body_guid) else {
            continue;
        };
        let effort = effort_by_set.get(&voice_set);
        let uncond = lines_by_set.get(&voice_set);
        if effort.is_none() && uncond.is_none() {
            continue;
        }
        let is_bot = bot_body_set.contains(&body_guid);
        let pick = |stim: u64| -> Option<&Vec<String>> {
            if let Some(list) = uncond.and_then(|m| m.get(&stim)) {
                if !list.is_empty() {
                    return Some(list);
                }
            }
            if !is_bot {
                if let Some(list) = effort.and_then(|m| m.get(&stim)) {
                    if !list.is_empty() {
                        return Some(list);
                    }
                }
            }
            None
        };
        let mut table = JsonMap::new();
        if let Some(minor) = pick(STIMULUS_MINOR_HURT) {
            table.insert("minor".into(), make_cue(STIMULUS_MINOR_HURT, minor));
        }
        if let Some(severe) = pick(STIMULUS_SEVERE_HURT) {
            table.insert("severe".into(), make_cue(STIMULUS_SEVERE_HURT, severe));
        }
        if let Some(death) = pick(STIMULUS_DEATH) {
            table.insert(
                if is_bot { "bot_death" } else { "death" }.into(),
                make_cue(STIMULUS_DEATH, death),
            );
        }
        if !table.is_empty() {
            hurt_by_body.insert(guid_hex(body_guid), JsonValue::Object(table));
        }
    }

    let mut root = JsonMap::new();
    root.insert("multikill_window_ticks".into(), json!(125));
    root.insert("multikills".into(), JsonValue::Object(multikills_obj));
    root.insert("hurt_cooldown_ticks".into(), json!(45));
    if !hurt_by_body.is_empty() {
        root.insert("hurt_by_body".into(), JsonValue::Object(hurt_by_body));
    }

    Ok(Output::json(COMBAT_VOICE, &JsonValue::Object(root)))
}

// ==================== 4. COMMUNICATION WHEEL CATEGORIES & TEXTURES ====================

#[derive(Serialize)]
pub(super) struct WheelCategoryPair {
    #[serde(rename = "type")]
    kind: String,
    id: String,
}

#[derive(Serialize)]
pub(super) struct WheelCatalogDoc<T: Serialize> {
    version: u32,
    build: u32,
    assets: T,
}

/// Derive `asset_categories_174.json` and `asset_textures_174.json` for the
/// communication wheel metadata embedded into `game_graphs_174.json.gz`.
pub fn derive_wheel_assets(install: &Install) -> Result<Vec<Output>> {
    let comm_action_type = guid_type(0x0A90_0000_0000_0001);
    let mut categories: BTreeMap<String, Vec<WheelCategoryPair>> = BTreeMap::new();
    let comm_guids = install.guids(comm_action_type);
    for (guid, result) in install.stu_all(&comm_guids) {
        let Ok(asset) = result else {
            continue;
        };
        let Some(action) = asset.instance(STU_COMM_ACTION) else {
            continue;
        };
        let mut rows = Vec::new();
        let mut seen = HashSet::new();
        if let Some(Value::Array(items)) = action.get("m_categories") {
            for item in items {
                let Some(cat) = asset.resolve(item) else {
                    continue;
                };
                let Some(val) = cat.get("m_value").and_then(|v| asset.resolve(v)) else {
                    continue;
                };
                let type_id = val.guid("m_type");
                let cat_id = val.guid("m_id");
                if type_id == 0 || cat_id == 0 {
                    continue;
                }
                if seen.insert((type_id, cat_id)) {
                    rows.push(WheelCategoryPair {
                        kind: guid_hex(type_id),
                        id: guid_hex(cat_id),
                    });
                }
            }
        }
        categories.insert(guid_hex(guid), rows);
    }

    let mut textures: BTreeMap<String, String> = BTreeMap::new();
    let settings_guids = install.guids(GENERIC_SETTINGS_TYPE);
    for (_guid, result) in install.stu_all(&settings_guids) {
        let Ok(asset) = result else {
            continue;
        };
        let Some(settings) = asset.instance(STU_COMM_TEXTURES) else {
            continue;
        };
        let Some(Value::Array(entries)) = settings.get("m_35CA5DCD") else {
            continue;
        };
        for item in entries {
            let Some(entry) = asset.resolve(item) else {
                continue;
            };
            let action_id = entry.guid("m_1D286093");
            let texture_id = entry.guid("m_40E0AC9D");
            if (action_id >> 32) != 0x0A90_0000 || (action_id & 0xFFFF_FFFF) == 0 {
                continue;
            }
            if (texture_id >> 48) != 0x0C00 || texture_id == 0x0C00_0000_0000_0000 {
                continue;
            }
            textures.insert(guid_hex(action_id), guid_hex(texture_id));
        }
    }

    let cat_doc = WheelCatalogDoc {
        version: 1,
        build: TARGET_BUILD,
        assets: categories,
    };
    let tex_doc = WheelCatalogDoc {
        version: 1,
        build: TARGET_BUILD,
        assets: textures,
    };
    Ok(vec![
        Output::json_compact("asset_categories_174.json", &cat_doc),
        Output::json_compact("asset_textures_174.json", &tex_doc),
    ])
}

pub(super) fn parse_hex_guid(text: &str) -> Option<u64> {
    let trimmed = text.trim();
    let hex = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))?;
    u64::from_str_radix(hex, 16).ok()
}

pub(super) fn opt_f64(obj: &JsonValue, primary: &str, secondary: &str) -> Option<f64> {
    obj.get(primary)
        .and_then(JsonValue::as_f64)
        .or_else(|| obj.get(secondary).and_then(JsonValue::as_f64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BoneFirstFrame;

    #[test]
    fn grounded_crouch_preserves_the_rig_and_skips_hovering_bodies() {
        let fixture: JsonValue = serde_json::from_str(include_str!(
            "../../../../../fixtures/behavior/crouch-ground-contact-v1.json"
        ))
        .unwrap();
        let capsule = |y: f64, critical| EngineCapsule {
            a: [0.1, y, -0.2],
            b: [0.2, y + 0.25, 0.3],
            radius: 0.125,
            critical,
        };
        for case in fixture["cases"].as_array().unwrap() {
            let idle = capsule(case["standing"].as_f64().unwrap(), false);
            let body = capsule(case["crouched"].as_f64().unwrap(), false);
            let head = capsule(body.a[1] + 1.0, true);
            let mut pose = [head, body];
            ground_crouch(&[idle], &mut pose);
            let y = case["expected"].as_f64().unwrap();
            for (actual, expected) in pose.iter().zip([capsule(y + 1.0, true), capsule(y, false)]) {
                assert_eq!(actual.a, expected.a);
                assert_eq!(actual.b, expected.b);
                assert_eq!(actual.radius, expected.radius);
                assert_eq!(actual.critical, expected.critical);
            }
        }
    }

    #[test]
    fn crouch_hurt_capsules_come_from_real_skeletal_bone_pose() {
        let skel = Skeleton {
            bones_abs: 2,
            hierarchy: vec![-1, 0],
            ids: vec![1, 2],
            world: vec![
                Mat4::translation([0.0, 1.0, 0.0]),
                Mat4::translation([0.0, 1.7, 0.0]),
            ],
        };
        let shapes = vec![
            HurtShapeDesc {
                bone_id: 1,
                critical: false,
                geom: HurtShapeGeom::Capsule {
                    a: [0.0, -0.3, 0.0],
                    b: [0.0, 0.3, 0.0],
                    radius: 0.25,
                },
            },
            HurtShapeDesc {
                bone_id: 2,
                critical: true,
                geom: HurtShapeGeom::Sphere {
                    center: [0.0, 0.0, 0.0],
                    radius: 0.16,
                },
            },
        ];
        let bone_by_id = HashMap::from([(1, 0), (2, 1)]);

        let standing_mats = compute_bone_world_from_tracks(&skel, &skel.world, &HashMap::new());
        let standing_caps = transform_hurt_shapes(&shapes, &bone_by_id, &standing_mats);

        // Rotate pelvis forward by 30 deg around +X and drop pelvis Y from 1.0 to 0.72.
        let half = (30.0f32.to_radians()) * 0.5;
        let crouch_tracks = HashMap::from([(
            1,
            BoneFirstFrame {
                position: Some([0.0, 0.72, 0.0]),
                rotation: Some([half.sin(), 0.0, 0.0, half.cos()]),
                scale: None,
            },
        )]);
        let crouch_mats = compute_bone_world_from_tracks(&skel, &skel.world, &crouch_tracks);
        let crouch_caps = transform_hurt_shapes(&shapes, &bone_by_id, &crouch_mats);

        let stand_head = standing_caps.iter().find(|c| c.critical).unwrap();
        let crouch_head = crouch_caps.iter().find(|c| c.critical).unwrap();
        assert!((stand_head.a[1] - 1.7).abs() < 1e-3);
        // Expected crouched head: (0, 0.7, 0) rotated by +30deg X + (0, 0.72, 0) => y = 0.72 + 0.7*cos30, z = 0.7*sin30.
        let expected_y = 0.72 + 0.7 * 30.0f64.to_radians().cos();
        let expected_z = 0.7 * 30.0f64.to_radians().sin();
        assert!(
            (crouch_head.a[1] - expected_y).abs() < 0.005,
            "crouch head Y {} != {expected_y}",
            crouch_head.a[1]
        );
        assert!(
            (crouch_head.a[2] - expected_z).abs() < 0.005,
            "crouch head Z {} != {expected_z}",
            crouch_head.a[2]
        );
    }
}

/// An idle this much lower than the bind pose is a seated or prone body, not
/// the stance it is fought in.
fn is_standing(idle_top: f64, bind_top: f64) -> bool {
    idle_top >= bind_top * 0.6
}

#[cfg(test)]
mod stance_tests {
    use super::is_standing;

    #[test]
    fn a_leaning_idle_stands_and_a_collapsed_one_does_not() {
        assert!(is_standing(1.55, 1.73));
        assert!(is_standing(1.15, 1.54));
        assert!(!is_standing(0.73, 1.96));
    }
}
