use super::*;

pub(crate) fn unhardpointed_root_position(
    graphs: &crate::script_graph::GraphStore,
    definition: u64,
    hardpoint: u64,
    position: Vec3,
) -> Option<Vec3> {
    let body = graphs
        .bodies()
        .get(&definition)
        .or_else(|| graphs.entity_body(definition))?;
    ((hardpoint == 0 || !body.has_model_hardpoints())
        && position.iter().all(|axis| axis.is_finite()))
    .then_some(position)
}

impl RoomSpatialQueries {
    pub(super) fn capture_sight_breakables(
        &self,
    ) -> Option<Arc<crate::collision_scene::BreakableState>> {
        let broken = self.breakables.as_ref()?.broken_placements();
        if broken.is_empty() {
            return None;
        }
        let snapshot = crate::collision_scene::BreakableState::new();
        for placement in broken {
            snapshot.mark_broken(placement);
        }
        Some(Arc::new(snapshot))
    }

    pub(crate) fn break_in_sphere(&self, centre: Vec3, radius: f64) {
        if !centre.into_iter().all(f64::is_finite) || !radius.is_finite() || radius <= 0.0 {
            return;
        }
        if let Some(breakables) = self.breakables.as_deref() {
            for placement in self
                .ground
                .breakables_in_sphere(centre, radius, Some(breakables))
            {
                breakables.mark_broken(placement);
            }
        }
    }
}

impl RoomSpatialFrame {
    pub(crate) fn script_sample_time_ms(&self) -> u64 {
        u64::from(self.captured_tick) * crate::script_runtime::FRAME_MS
    }

    pub(crate) fn profiled_radius_targets(
        &self,
        graphs: &crate::script_graph::GraphStore,
        source: u32,
        center: Vec3,
        radius: f64,
        profile: u64,
    ) -> Option<Vec<crate::script_init::TrackedTarget>> {
        let mask = graphs.static_sight_mask(profile)?;
        let mut targets = Vec::new();
        for candidate in &self.candidates {
            if candidate.entity == source {
                continue;
            }
            let delta = std::array::from_fn(|axis| candidate.position[axis] - center[axis]);
            let distance = crate::static_ray::norm(delta);
            if distance > radius {
                continue;
            }
            let pose = self.actor_target_pose(candidate.entity, candidate.position);
            let surface = HurtPose::from(pose).nearest_surface(center, center)?;
            let visible = surface
                .visible(|direction, reach| {
                    let terrain = self
                        .ground
                        .checked_cast_ray_with_breakables(
                            center,
                            direction,
                            reach,
                            mask,
                            self.sight_breakables.as_deref(),
                        )
                        .ok_or(())?;
                    let receiver = RoomSimulation::probe_barrier_ray_entries_matching(
                        &self.sight_receivers,
                        center,
                        direction,
                        reach,
                        |entry| {
                            entry.wire != source
                                && entry.wire != candidate.entity
                                && graphs
                                    .ray_receiver_flags(entry.definition, profile)
                                    // A neutral placement uses the external-source result.
                                    .is_some_and(|flags| flags[1] & 1 != 0)
                        },
                    );
                    Ok::<_, ()>(
                        terrain
                            .map(|hit| hit.distance)
                            .into_iter()
                            .chain(receiver.map(|(_, _, distance, _)| distance))
                            .reduce(f64::min),
                    )
                })
                .ok()?;
            if visible {
                targets.push(crate::script_init::TrackedTarget::from(candidate.entity));
            }
        }
        targets.sort_unstable_by_key(|target| target.entity);
        Some(targets)
    }

    pub(crate) fn is_retired(&self, wire: u32) -> bool {
        self.retired.contains(&wire)
    }

    pub(crate) fn dead_position(&self, wire: u32) -> Option<Vec3> {
        self.dead_bodies.get(&wire).map(|body| body.position)
    }

    pub(crate) fn body_generation(&self, wire: u32) -> Option<u64> {
        Some(self.script_targets.get(&wire)?.entity.to_bits())
    }

    pub(crate) fn candidates(&self) -> &[SpatialCandidate] {
        &self.candidates
    }

    pub(crate) fn empty_view_targets(
        &self,
        query: &crate::script_init::ViewTargetQuery<'_>,
    ) -> Option<Vec<u32>> {
        self.actor_sample(query.source)?;
        (query.limit == 0
            || self
                .candidates
                .iter()
                .all(|c| c.entity == query.source || self.actor_sample(c.entity).is_none()))
        .then(Vec::new)
    }

    pub(crate) fn has_script_target(&self, entity: u32) -> bool {
        self.script_targets.contains_key(&entity)
    }

    pub(crate) fn actor_pose(&self, entity: u32) -> Option<(Vec3, [i32; 2])> {
        let target = self.script_targets.get(&entity)?;
        Some((target.position, target.angles))
    }

    pub(crate) fn actor_bone_point(
        &self,
        graphs: &crate::script_graph::GraphStore,
        entity: u32,
        bone: u64,
        local: Vec3,
    ) -> Option<Vec3> {
        let target = self.script_targets.get(&entity)?;
        let model_point = if bone == 0 {
            local
        } else {
            let (body, skin) = target.model?;
            graphs.bone_reference_point(body, skin, bone, local)?
        };
        let forward = crate::game_hitscan::direction_for_angles(target.angles[0], 0);
        crate::script_expr::body_space_point(target.position, Some(forward), model_point)
    }

    /// Resolves a bone reference point using the equipped skin first and falling
    /// back to the base skin (`0`) when a skin shares the base skeleton hardpoints.
    pub(crate) fn actor_bone_point_with_base_fallback(
        &self,
        graphs: &crate::script_graph::GraphStore,
        entity: u32,
        bone: u64,
        local: Vec3,
    ) -> Option<Vec3> {
        let target = self.script_targets.get(&entity)?;
        let model_point = if bone == 0 {
            local
        } else {
            let (body, skin) = target.model?;
            graphs
                .bone_reference_point(body, skin, bone, local)
                .or_else(|| {
                    (skin != 0)
                        .then(|| graphs.bone_reference_point(body, 0, bone, local))
                        .flatten()
                })?
        };
        let forward = crate::game_hitscan::direction_for_angles(target.angles[0], 0);
        crate::script_expr::body_space_point(target.position, Some(forward), model_point)
    }

    pub(crate) fn actor_hardpoint_frame(
        &self,
        graphs: &crate::script_graph::GraphStore,
        entity: u32,
        hardpoint: u64,
    ) -> Option<[f64; 16]> {
        let target = self.script_targets.get(&entity)?;
        let (body, skin) = target.model?;
        let model = graphs
            .bodies()
            .get(&body)
            .or_else(|| graphs.entity_body(body))?
            .model_geometry(skin)?;
        // native 1AFCD30 falls back to actor frame for zero/unknown hardpoint keys;
        // known points without exported reference frames remain unavailable
        let local = if hardpoint == 0 || !model.contains(&hardpoint) {
            crate::script_expr::IDENTITY_FRAME
        } else {
            model.reference_frame(hardpoint)?
        };
        crate::script_expr::body_space_frame(
            target.position,
            Some(crate::game_hitscan::direction_for_angles(
                target.angles[0],
                0,
            )),
            local,
        )
    }

    pub(crate) fn actor_unhardpointed_root_position(
        &self,
        graphs: &crate::script_graph::GraphStore,
        entity: u32,
        hardpoint: u64,
    ) -> Option<Vec3> {
        if self.is_retired(entity) {
            return None;
        }
        let target = self.script_targets.get(&entity)?;
        let (definition, _) = target.model?;
        unhardpointed_root_position(graphs, definition, hardpoint, target.position)
    }

    pub(crate) fn actor_hardpoint_position(
        &self,
        graphs: &crate::script_graph::GraphStore,
        entity: u32,
        hardpoint: u64,
    ) -> Option<Vec3> {
        let target = self.script_targets.get(&entity)?;
        let model = target.model.and_then(|(body, skin)| {
            graphs
                .bodies()
                .get(&body)
                .or_else(|| graphs.entity_body(body))?
                .model_geometry(skin)
        });
        if let Some(local) = model.and_then(|m| m.reference_position(hardpoint)) {
            let forward = crate::game_hitscan::direction_for_angles(target.angles[0], 0);
            return crate::script_expr::body_space_point(target.position, Some(forward), local);
        }
        target.eye_position.or_else(|| {
            let pose = self.measured_actor_pose(entity)?;
            Some([pose.feet[0], pose.feet[1] + pose.eye, pose.feet[2]])
        })
    }

    pub(crate) fn actor_velocity(&self, entity: u32) -> Option<Vec3> {
        Some(self.script_targets.get(&entity)?.velocity)
    }

    pub(crate) fn actor_knockback_scale(&self, entity: u32) -> Option<f64> {
        self.knockback_scales.get(&entity).copied()
    }

    pub(crate) fn actor_variable(&self, entity: u32, id: u32) -> Option<crate::script_wire::Value> {
        if let Some(target) = self.script_targets.get(&entity) {
            return target
                .script_state
                .read(id)
                .or(Some(crate::script_wire::Value::Null));
        }
        if let Some(body) = self.dead_bodies.get(&entity) {
            return body
                .script_state
                .read(id)
                .or(Some(crate::script_wire::Value::Null));
        }
        self.retired
            .contains(&entity)
            .then_some(crate::script_wire::Value::Null)
    }

    pub(crate) fn actor_alive(&self, entity: u32) -> bool {
        self.script_targets.contains_key(&entity)
    }

    #[cfg(test)]
    pub(crate) fn actor_script_states(
        &self,
    ) -> impl Iterator<Item = (u32, &crate::script_entity_state::EntityScriptState)> {
        self.script_targets
            .iter()
            .map(|(&wire, target)| (wire, &target.script_state))
    }

    pub(crate) fn is_unowned_body(&self, entity: u32) -> bool {
        self.player_wires.values().any(|&wire| wire == entity)
            || self
                .script_targets
                .get(&entity)
                .is_some_and(|target| target.candidate_index.is_some())
    }

    pub(crate) fn measured_actor_pose(&self, entity: u32) -> Option<TargetPose> {
        self.actor_capsules.as_ref()?.get(&entity).copied()
    }

    pub(crate) fn actor_target_pose(&self, entity: u32, position: Vec3) -> TargetPose {
        self.measured_actor_pose(entity).unwrap_or(TargetPose {
            feet: position,
            height: 1.8,
            radius: 0.4,
            eye: 1.5,
        })
    }

    pub(crate) fn aim_point_visible(&self, origin: Vec3, target: TargetPose) -> bool {
        self.aim_point_visible_from(origin, target, 0.0)
    }

    fn aim_point_visible_from(&self, origin: Vec3, target: TargetPose, clearance: f64) -> bool {
        let [bottom, top] = target.segment();
        let delta = [
            target.feet[0] - origin[0],
            (target.feet[1] + target.eye).min(top[1]) - origin[1],
            target.feet[2] - origin[2],
        ];
        let length = crate::static_ray::norm(delta);
        if length <= 1e-9 {
            return true;
        }
        let direction = delta.map(|axis| axis / length);
        let Some(reach) = crate::static_ray::capsule_entry_distance(
            origin,
            direction,
            length,
            bottom,
            top,
            target.radius,
        ) else {
            return false;
        };
        let reach = reach - clearance;
        reach <= 1e-9
            || self
                .ground
                .checked_cast_ray_with_breakables(
                    std::array::from_fn(|axis| origin[axis] + direction[axis] * clearance),
                    direction,
                    reach,
                    self.terrain_category(),
                    self.breakables.as_deref(),
                )
                .is_some_and(|hit| hit.is_none_or(|hit| hit.distance + 1e-9 >= reach))
    }

    pub(crate) fn placed_radius_targets(
        &self,
        center: Vec3,
        radius: f64,
        visible: bool,
    ) -> Vec<crate::script_init::TrackedTarget> {
        // A placed pivot can sit inside its supporting geometry. Clear the
        // visibility ray's origin while keeping the authored query centered there.
        const PLACEMENT_ORIGIN_CLEARANCE: f64 = 0.20;
        let mut targets: Vec<_> = self
            .candidates()
            .iter()
            .filter(|candidate| self.actor_filter_flags(candidate.entity).is_some())
            .filter_map(|candidate| {
                let pose = self.actor_target_pose(candidate.entity, candidate.position);
                let distance = pose.surface_distance(center, None);
                (distance <= radius
                    && (!visible
                        || self.aim_point_visible_from(center, pose, PLACEMENT_ORIGIN_CLEARANCE)))
                .then_some((distance, candidate.entity))
            })
            .collect();
        targets.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        targets
            .into_iter()
            .map(|(distance, entity)| crate::script_init::TrackedTarget {
                entity,
                surface_distance: Some(distance),
            })
            .collect()
    }

    pub(crate) fn target_aim_direction(&self, origin: Vec3, entity: u32) -> Option<Vec3> {
        let (candidate, _) = self.actor_sample(entity)?;
        let target = self.actor_target_pose(entity, candidate.position);
        let [_, top] = target.segment();
        let delta = [
            target.feet[0] - origin[0],
            (target.feet[1] + target.eye).min(top[1]) - origin[1],
            target.feet[2] - origin[2],
        ];
        let distance = crate::static_ray::norm(delta);
        (distance > 0.0 && self.aim_point_visible(origin, target))
            .then(|| delta.map(|axis| axis / distance))
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn cone_targets(
        &self,
        source: u32,
        origin: Vec3,
        forward: Vec3,
        radius: f64,
        angle: f64,
        cylinder_radius: f64,
        visible: bool,
        relation: u64,
    ) -> Option<Vec<u32>> {
        let own_team = self.actor_sample(source)?.0.team;
        self.cone_targets_from(
            source,
            own_team,
            origin,
            forward,
            radius,
            angle,
            cylinder_radius,
            visible,
            relation,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn cone_targets_from(
        &self,
        source: u32,
        own_team: Option<u8>,
        origin: Vec3,
        forward: Vec3,
        radius: f64,
        angle: f64,
        cylinder_radius: f64,
        visible: bool,
        relation: u64,
    ) -> Option<Vec<u32>> {
        let check_cone = angle < 359.999;
        // Retail `m_A30B383E` is already authored as a half-angle in degrees
        // (e.g. Winston Tesla Cannon = 40 deg each side = 80 deg total cone;
        // Moira Biotic Grasp RMB = 0 deg with `m_16BDE607` lock-on cylinder radius).
        let half_angle_rad = angle.to_radians();
        let cyl = if cylinder_radius.is_finite() && cylinder_radius > 0.0 {
            cylinder_radius
        } else {
            0.0
        };
        let mut matches = Vec::new();
        for candidate in &self.candidates {
            let team_ok = match relation {
                1 => own_team.is_some() && candidate.team == own_team,
                2 => {
                    candidate.entity != source && (own_team.is_none() || candidate.team != own_team)
                }
                _ => candidate.entity != source,
            };
            if !team_ok {
                continue;
            }
            let target = self.actor_target_pose(candidate.entity, candidate.position);
            let [bottom, top] = target.segment();
            let centre_y = 0.5 * (bottom[1] + top[1]);
            // Project the aim ray onto the target's capsule axis [bottom, top] so
            // cylindrical/narrow beams (e.g. Moira Biotic Grasp) match head/torso/legs
            // instead of missing when the eye-height offset exceeds the radius at midpoint.
            let seg_y = if check_cone {
                let dx = target.feet[0] - origin[0];
                let dz = target.feet[2] - origin[2];
                let planar_proj = dx * forward[0] + dz * forward[2];
                let denom = (1.0 - forward[1] * forward[1]).max(1e-6);
                let mid_y_rel = centre_y - origin[1];
                let t_best = (planar_proj + forward[1] * mid_y_rel) / denom;
                (origin[1] + forward[1] * t_best).clamp(bottom[1], top[1])
            } else {
                centre_y
            };
            let delta = [
                target.feet[0] - origin[0],
                seg_y - origin[1],
                target.feet[2] - origin[2],
            ];
            let distance = crate::static_ray::norm(delta);
            if distance <= 1e-6 || distance > radius + target.radius {
                continue;
            }
            let mut angular_error = distance;
            if check_cone {
                let projection: f64 = delta.iter().zip(forward).map(|(a, b)| a * b).sum();
                if projection <= 0.0 {
                    continue;
                }
                let perp_sq = (distance * distance - projection * projection).max(0.0);
                let allowed_radius =
                    target.radius + cyl + projection * half_angle_rad.tan().max(0.0);
                if perp_sq > allowed_radius * allowed_radius {
                    continue;
                }
                // For directional targeting cones (Tactical Visor, Moira RMB, Mercy beam),
                // rank targets closest to the aim axis first, breaking ties by 3D distance.
                angular_error = 1.0 - (projection / distance).clamp(-1.0, 1.0);
            }
            if visible && !self.aim_point_visible(origin, target) {
                continue;
            }
            matches.push((angular_error, distance, candidate.entity));
        }
        matches.sort_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then_with(|| a.1.total_cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        Some(matches.into_iter().map(|(_, _, entity)| entity).collect())
    }

    pub(crate) fn actor_eye_position(&self, entity: u32) -> Option<Vec3> {
        self.actor_sample(entity)?.1.eye_position
    }

    pub(crate) fn actor_controller(&self, body: u32) -> Option<u32> {
        Some(self.actor_sample(body)?.1.controller.unwrap_or(0))
    }

    /// The controller of a living body, or the one a dead body had. A shot can outlive its shooter,
    /// and the victim's script still asks who fired it.
    pub(crate) fn last_controller(&self, body: u32) -> Option<u32> {
        self.actor_controller(body).or_else(|| {
            let dead = self.dead_bodies.get(&body)?;
            Some(dead.controller.unwrap_or(0))
        })
    }

    pub(crate) fn actor_owner(&self, entity: u32) -> Option<u32> {
        if let Some(owner) = self
            .script_targets
            .get(&entity)
            .and_then(|target| target.pet_owner)
        {
            return Some(owner);
        }
        if self.is_unowned_body(entity) || self.is_retired(entity) {
            return Some(0);
        }
        self.last_controller(entity)
    }

    pub(crate) fn actor_creator(&self, entity: u32) -> Option<u32> {
        self.script_targets
            .get(&entity)
            .and_then(|target| target.creator_body)
            .or_else(|| self.actor_owner(entity))
    }

    pub(crate) fn primary_possessor(&self, entity: u32) -> Option<u32> {
        if entity == 0 {
            return Some(0);
        }
        if self.player_wires.contains_key(&entity)
            || self
                .script_targets
                .values()
                .any(|actor| actor.controller == Some(entity))
        {
            return Some(entity);
        }
        let controller = self.script_targets.get(&entity)?.controller.unwrap_or(0);
        (controller == 0 || crate::script_expr::valid_entity(controller)).then_some(controller)
    }

    pub(crate) fn controller_body(&self, controller: u32) -> Option<u32> {
        let &body = self.player_wires.get(&controller)?;
        (self.actor_controller(body) == Some(controller)).then_some(body)
    }

    pub(crate) fn actor_filter_flags(&self, entity: u32) -> Option<u64> {
        let target = self.actor_sample(entity)?.1;
        Some(
            target.filter_flags?
                | if target.health {
                    DAMAGEABLE_BODY_MASK
                } else {
                    0
                },
        )
    }

    pub(crate) fn actor_health(
        &self,
        entity: u32,
        kind: Option<crate::vitals::PoolKind>,
        maximum: bool,
    ) -> Option<f64> {
        let amount = self
            .script_targets
            .get(&entity)?
            .health_snapshot?
            .amount(kind, maximum);
        (amount.is_finite() && amount >= 0.0).then_some(amount)
    }

    /// Opaque room-local identity from the same frozen actor admission as queries.
    pub(crate) fn actor_identity(&self, entity: u32) -> Option<u64> {
        Some(self.actor_sample(entity)?.1.entity.to_bits())
    }

    pub(crate) fn actor_aim_point(&self, entity: u32) -> Option<Vec3> {
        let (candidate, _) = self.actor_sample(entity)?;
        let target = self.actor_target_pose(entity, candidate.position);
        let [_, top] = target.segment();
        Some([
            target.feet[0],
            (target.feet[1] + target.eye).min(top[1]),
            target.feet[2],
        ])
    }

    pub(in crate::game_combat) fn actor_sample(
        &self,
        entity: u32,
    ) -> Option<(&SpatialCandidate, &RoomScriptTarget)> {
        let target = self.script_targets.get(&entity)?;
        let candidate = self.candidates.get(target.candidate_index?)?;
        (candidate.entity == entity).then_some((candidate, target))
    }

    pub(crate) fn entity_facts(&self) -> Option<&BTreeMap<u32, RoomEntityFacts>> {
        self.entity_facts.as_ref()
    }

    pub(crate) fn voice_line_duration(&self, line: u64) -> Option<f64> {
        Some(self.actor_voice.as_deref()?.line_duration(line))
    }

    pub(crate) fn terrain_category(&self) -> u16 {
        crate::scene_assets::weapon_terrain_category(&self.ground)
    }

    pub(crate) fn radial_health_line_clear(
        &self,
        source: u32,
        target: u32,
        origin: Vec3,
        position: Vec3,
    ) -> Option<bool> {
        if !self.ground.segment_clear_with_breakables(
            origin,
            position,
            self.terrain_category(),
            self.sight_breakables.as_deref(),
        )? {
            return Some(false);
        }
        let delta = std::array::from_fn(|axis| position[axis] - origin[axis]);
        let distance = norm(delta);
        if distance <= 1e-9 || self.sight_receivers.is_empty() {
            return Some(true);
        }
        let team = self.actor_sample(source).and_then(|(actor, _)| actor.team);
        Some(!self.receiver_blocks_sight(
            source,
            team,
            target,
            origin,
            delta.map(|v| v / distance),
            distance,
        ))
    }

    /// Query the same captured receivers for scripted area effects and
    /// autonomous targeting. A health pool alone does not block sight.
    pub(super) fn receiver_blocks_sight(
        &self,
        source: u32,
        team: Option<u8>,
        target: u32,
        origin: Vec3,
        direction: Vec3,
        reach: f64,
    ) -> bool {
        RoomSimulation::probe_barrier_ray_entries_matching(
            &self.sight_receivers,
            origin,
            direction,
            reach,
            |entry| {
                entry.wire != source
                    && entry.wire != target
                    && (entry.solid_wall
                        || (team != Some(entry.team)
                            && (entry.attached_barrier || entry.receiver.is_some())))
            },
        )
        .is_some()
    }

    pub(crate) fn line_clear(&self, origin: Vec3, target: Vec3) -> Option<bool> {
        self.ground.segment_clear_with_breakables(
            origin,
            target,
            self.terrain_category(),
            self.breakables.as_deref(),
        )
    }

    pub(crate) fn break_in_sphere(&self, centre: Vec3, radius: f64) {
        if !centre.into_iter().all(f64::is_finite) || !radius.is_finite() || radius <= 0.0 {
            return;
        }
        if let Some(breakables) = self.breakables.as_deref() {
            for placement in self
                .ground
                .breakables_in_sphere(centre, radius, Some(breakables))
            {
                breakables.mark_broken(placement);
            }
        }
    }

    pub(crate) fn break_in_ground_wave(&self, wave: &crate::script_init::GroundWave, reach: f64) {
        if !wave.centre.into_iter().all(f64::is_finite)
            || !wave.yaw.is_finite()
            || !wave.aperture.is_finite()
            || !reach.is_finite()
            || reach <= 0.0
        {
            return;
        }
        let min_y = wave.centre[1] - wave.max_drop.max(0.0) - wave.ground_range.max(0.0);
        let max_y = wave.centre[1] + wave.max_rise.max(0.0) + 1.5;
        if let Some(breakables) = self.breakables.as_deref() {
            for placement in self.ground.breakables_in_ground_wave(
                wave.centre,
                wave.yaw,
                wave.aperture,
                reach,
                min_y,
                max_y,
                Some(breakables),
            ) {
                breakables.mark_broken(placement);
            }
        }
    }

    pub(crate) fn hostile_contact_targets(
        &self,
        source: u32,
        centre: Vec3,
        origin: Vec3,
        radius: f64,
        category: u16,
    ) -> Option<Vec<crate::script_init::ContactTarget>> {
        let source = self.actor_sample(source)?.0;
        let capsules = self.actor_capsules.as_ref()?;
        if !centre.into_iter().chain(origin).all(f64::is_finite)
            || !radius.is_finite()
            || radius <= 0.0
        {
            return None;
        }
        self.break_in_sphere(centre, radius);
        let mut targets = Vec::new();
        for candidate in &self.candidates {
            if candidate.entity == source.entity
                || source.team.is_some_and(|team| candidate.team == Some(team))
                || !self.script_targets.get(&candidate.entity)?.health
            {
                continue;
            }
            let pose = *capsules.get(&candidate.entity)?;
            let surface = HurtPose::from(pose).nearest_surface(centre, origin)?;
            if surface.distance > radius {
                continue;
            }
            if !surface
                .visible(|direction, reach| {
                    self.ground
                        .checked_cast_ray_with_breakables(
                            origin,
                            direction,
                            reach,
                            category,
                            self.breakables.as_deref(),
                        )
                        .map(|hit| hit.map(|hit| hit.distance))
                        .ok_or(())
                })
                .ok()?
            {
                continue;
            }
            if targets.len() == script_requests::MAX_BODY_SCRIPT_REQUESTS {
                return None;
            }
            targets.push(crate::script_init::ContactTarget {
                entity: candidate.entity,
                feet: pose.feet,
            });
        }
        Some(targets)
    }

    pub(crate) fn spray_placement(
        &self,
        origin: Vec3,
        direction: Vec3,
        reach: f64,
    ) -> Option<Option<crate::script_init::SprayPlacement>> {
        const SPRAY_SURFACE: u16 = 0x40;
        self.ground
            .checked_cast_ray_with_breakables(
                origin,
                direction,
                reach,
                SPRAY_SURFACE,
                self.breakables.as_deref(),
            )
            .map(|hit| {
                hit.map(|hit| crate::script_init::SprayPlacement {
                    direction: direction.map(|value| value as f32),
                    point: hit.point.map(|value| value as f32),
                    normal: hit.normal.map(|value| value as f32),
                    attachment: None,
                })
            })
    }

    pub(crate) fn ray_cast(
        &self,
        site: crate::script_init::Site,
        vm_frame: u32,
        origin: Vec3,
        direction: Vec3,
        max_distance: f64,
    ) -> Option<Option<crate::script_expr::SpatialRayHit>> {
        self.profile_ray_cast(
            site,
            vm_frame,
            origin,
            direction,
            max_distance,
            self.terrain_category(),
        )
    }

    #[cfg(test)]
    pub(crate) fn hostile_sphere_candidates(
        &self,
        source: u32,
        centre: Vec3,
        radius: f64,
    ) -> Option<Vec<u32>> {
        if !radius.is_finite() || radius < 0.0 || !centre.into_iter().all(f64::is_finite) {
            return None;
        }
        let team = self.actor_sample(source)?.0.team;
        let poses = self.actor_capsules.as_ref()?;
        let mut result = Vec::new();
        for actor in &self.candidates {
            if actor.entity == source || team.is_some_and(|t| actor.team == Some(t)) {
                continue;
            }
            let capsule = poses.get(&actor.entity)?;
            let [a, b] = capsule.segment();
            if crate::static_ray::segment_distance(centre, a, b) <= radius + capsule.radius {
                result.push(actor.entity);
            }
        }
        Some(result)
    }

    pub(crate) fn profile_ray_cast(
        &self,
        #[cfg_attr(not(any(test, feature = "inspector")), allow(unused_variables))]
        site: crate::script_init::Site,
        #[cfg_attr(not(any(test, feature = "inspector")), allow(unused_variables))] vm_frame: u32,
        origin: Vec3,
        direction: Vec3,
        max_distance: f64,
        category: u16,
    ) -> Option<Option<crate::script_expr::SpatialRayHit>> {
        let result = self
            .ground
            .checked_cast_ray_with_breakables(
                origin,
                direction,
                max_distance,
                category,
                self.breakables.as_deref(),
            )
            .map(|hit| {
                hit.map(|hit| crate::script_expr::SpatialRayHit {
                    distance: hit.distance,
                    point: hit.point,
                    normal: hit.normal,
                })
            });
        #[cfg(any(test, feature = "inspector", feature = "test-support"))]
        {
            let (hit, end) = match result {
                Some(Some(hit)) => ("world", hit.point),
                Some(None) => (
                    "none",
                    crate::static_ray::along(origin, direction, max_distance),
                ),
                None => (
                    "unavailable",
                    crate::static_ray::along(origin, direction, max_distance),
                ),
            };
            self.record_script_ray(site, vm_frame, "script_static", [origin, end], (hit, None));
        }
        result
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn actor_piercing_beam_cast(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f64,
        beam_radius: f64,
        targets: &[u32],
    ) -> Option<Vec<crate::script_expr::SpatialActorRayHit>> {
        let extra_radius = if beam_radius.is_finite() && beam_radius > 0.0 {
            beam_radius
        } else {
            0.0
        };
        let capsules = self.actor_capsules.as_ref()?;
        let wall = self.ground.checked_cast_ray_with_breakables(
            origin,
            direction,
            max_distance,
            self.terrain_category(),
            self.breakables.as_deref(),
        )?;
        let mut hits = Vec::new();
        for &entity in targets {
            let target = self.script_targets.get(&entity)?;
            let candidate = self.candidates.get(target.candidate_index?)?;
            let pose = capsules.get(&entity)?;
            if candidate.entity != entity
                || candidate.position != pose.feet
                || !pose.feet.into_iter().all(f64::is_finite)
                || !pose.height.is_finite()
                || pose.height < 0.0
                || !pose.radius.is_finite()
                || pose.radius <= 0.0
            {
                return None;
            }
            let [bottom, top] = pose.segment();
            let Some(hit) = capsule_entry_hit(
                origin,
                direction,
                max_distance,
                bottom,
                top,
                pose.radius + extra_radius,
            ) else {
                continue;
            };
            if wall.is_some_and(|w| w.distance < hit.distance) {
                continue;
            }
            hits.push(crate::script_expr::SpatialActorRayHit {
                entity,
                distance: hit.distance,
                normal: hit.normal,
            });
        }
        hits.sort_by(|a, b| {
            a.distance
                .total_cmp(&b.distance)
                .then_with(|| a.entity.cmp(&b.entity))
        });
        Some(hits)
    }

    pub(crate) fn profiled_static_ray(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f64,
        category: u16,
    ) -> Option<Option<crate::script_expr::SpatialRayHit>> {
        self.ground
            .checked_cast_ray_with_breakables(
                origin,
                direction,
                max_distance,
                category,
                self.breakables.as_deref(),
            )
            .map(|hit| {
                hit.map(|hit| crate::script_expr::SpatialRayHit {
                    distance: hit.distance,
                    point: hit.point,
                    normal: hit.normal,
                })
            })
    }

    pub(crate) fn actor_ray_cast(
        &self,
        site: crate::script_init::Site,
        vm_frame: u32,
        origin: Vec3,
        direction: Vec3,
        max_distance: f64,
        targets: &[u32],
    ) -> Option<Option<crate::script_expr::SpatialActorRayHit>> {
        self.actor_beam_cast(
            site,
            vm_frame,
            origin,
            direction,
            max_distance,
            0.0,
            targets,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn actor_beam_cast(
        &self,
        #[cfg_attr(not(any(test, feature = "inspector")), allow(unused_variables))]
        site: crate::script_init::Site,
        #[cfg_attr(not(any(test, feature = "inspector")), allow(unused_variables))] vm_frame: u32,
        origin: Vec3,
        direction: Vec3,
        max_distance: f64,
        beam_radius: f64,
        targets: &[u32],
    ) -> Option<Option<crate::script_expr::SpatialActorRayHit>> {
        #[cfg(any(test, feature = "inspector", feature = "test-support"))]
        let mut occluding_point = None;
        let extra_radius = if beam_radius.is_finite() && beam_radius > 0.0 {
            beam_radius
        } else {
            0.0
        };
        // Keep availability and actor admission atomic: a partially checked
        // candidate list still returns unavailable, including in diagnostics.
        let result = (|| {
            let capsules = self.actor_capsules.as_ref()?;
            let wall = self.ground.checked_cast_ray_with_breakables(
                origin,
                direction,
                max_distance,
                self.terrain_category(),
                self.breakables.as_deref(),
            )?;
            let mut nearest: Option<crate::script_expr::SpatialActorRayHit> = None;
            for &entity in targets {
                let target = self.script_targets.get(&entity)?;
                let candidate = self.candidates.get(target.candidate_index?)?;
                let pose = capsules.get(&entity)?;
                if candidate.entity != entity
                    || candidate.position != pose.feet
                    || !pose.feet.into_iter().all(f64::is_finite)
                    || !pose.height.is_finite()
                    || pose.height < 0.0
                    || !pose.radius.is_finite()
                    || pose.radius <= 0.0
                {
                    return None;
                }
                let [bottom, top] = pose.segment();
                if !bottom.into_iter().chain(top).all(f64::is_finite) {
                    return None;
                }
                let Some(hit) = capsule_entry_hit(
                    origin,
                    direction,
                    max_distance,
                    bottom,
                    top,
                    pose.radius + extra_radius,
                ) else {
                    continue;
                };
                let distance = hit.distance;
                if wall.is_some_and(|wall| wall.distance < distance) {
                    #[cfg(any(test, feature = "inspector", feature = "test-support"))]
                    {
                        occluding_point = wall.map(|wall| wall.point);
                    }
                    continue;
                }
                if nearest.as_ref().is_none_or(|hit| {
                    distance < hit.distance || (distance == hit.distance && entity < hit.entity)
                }) {
                    nearest = Some(crate::script_expr::SpatialActorRayHit {
                        entity,
                        distance,
                        normal: hit.normal,
                    });
                }
            }
            Some(nearest)
        })();
        #[cfg(any(test, feature = "inspector", feature = "test-support"))]
        {
            let (hit, end, target) = match result {
                Some(Some(hit)) => (
                    "actor",
                    crate::static_ray::along(origin, direction, hit.distance),
                    Some(hit.entity),
                ),
                Some(None) => match occluding_point {
                    Some(point) => ("world", point, None),
                    None => (
                        "none",
                        crate::static_ray::along(origin, direction, max_distance),
                        None,
                    ),
                },
                None => (
                    "unavailable",
                    crate::static_ray::along(origin, direction, max_distance),
                    None,
                ),
            };
            self.record_script_ray(site, vm_frame, "script_actor", [origin, end], (hit, target));
        }
        result
    }

    #[cfg(any(test, feature = "inspector", feature = "test-support"))]
    pub(in crate::game_combat) fn record_script_ray(
        &self,
        site: crate::script_init::Site,
        vm_frame: u32,
        kind: &'static str,
        [origin, end]: [Vec3; 2],
        (hit, target): (&'static str, Option<u32>),
    ) {
        if !origin.into_iter().chain(end).all(f64::is_finite) {
            return;
        }
        self.debug_rays.push(crate::game_debug::DebugRay {
            tick: self.captured_tick,
            source: site.entity,
            kind,
            origin,
            end,
            hit,
            target,
            critical: false,
            surface: None,
            script: Some(crate::game_debug::DebugScriptRay {
                graph: site.graph,
                instance: site.instance,
                node: site.node,
                vm_frame,
            }),
        });
    }
}

impl RoomSimulation {
    #[cfg(any(test, feature = "inspector", feature = "test-support"))]
    pub fn debug_actors(&self) -> Result<impl ExactSizeIterator<Item = Actor>, CombatError> {
        let states = self.states().collect::<Result<Vec<_>, _>>()?;
        let players = self.player_debug_actors();
        let tick = self.spatial().spatial_frame.as_ref().map_or(0, |(t, _)| *t);
        let active_until = |opt: Option<u32>| opt.is_some_and(|until| tick < until);
        Ok(states
            .into_iter()
            .map(|state| {
                let bot = &state.bot;
                let status = self.actors_index().by_wire.get(&bot.entity).and_then(|&e| {
                    self.world
                        .get::<super::ecs_components::ActorStatusComponent>(e)
                });
                let (_base, armor, shields, temporary_shields, temporary_armor, max_hp) =
                    state.vitals.pool_breakdown();
                let anti_heal = status.is_some_and(|s| active_until(s.anti_heal_until));
                let heal_amp = if anti_heal {
                    0.0
                } else if status.is_some_and(|s| active_until(s.heal_boost_until)) {
                    1.5
                } else {
                    1.0
                };
                Actor {
                    entity: bot.entity,
                    generation: None,
                    kind: ActorKind::Bot,
                    hero_guid: (bot.spawn.hero != 0).then_some(bot.spawn.hero),
                    team: bot.spawn.team,
                    position: bot.position,
                    velocity: bot.velocity,
                    yaw: (bot.yaw * 65_536.0 / std::f64::consts::TAU).round() as i32,
                    pitch: 0,
                    alive: !bot.dead,
                    health: Some(if self.config().combat_active {
                        state.vitals.total()
                    } else {
                        bot.spawn.health
                    }),
                    max_health: Some(if self.config().combat_active {
                        max_hp
                    } else {
                        bot.spawn.health
                    }),
                    armor,
                    shields,
                    temporary_shields,
                    temporary_armor,
                    incoming_damage_mult: 1.0,
                    heal_amp,
                    stunned: status.is_some_and(|s| active_until(s.stunned_until)),
                    sleeping: status.is_some_and(|s| active_until(s.sleep_until)),
                    hacked: status.is_some_and(|s| active_until(s.hacked_until)),
                    invulnerable: status.is_some_and(|s| active_until(s.invulnerable_until)),
                    cc_immune: status.is_some_and(|s| active_until(s.cc_immune_until)),
                    rooted: status.is_some_and(|s| active_until(s.rooted_until)),
                    anti_heal,
                    deflect: None,
                    damage_blocked: 0.0,
                    script_active: bot.patrol_active(),
                    ult_charge: None,
                    buttons: 0,
                    last_contact_clip: bot.last_contact_clip(),
                }
            })
            .chain(players)
            .collect::<Vec<_>>()
            .into_iter())
    }

    pub fn set_junkenstein_defenders(&mut self, defenders: Arc<[u32]>) {
        let handles: Vec<Entity> = self.actors_index().by_wire.values().copied().collect();
        for handle in handles {
            let mut state = self
                .world
                .get_mut::<BotState>(handle)
                .expect("live bot handle");
            if let Some(enemy) = &mut state.enemy {
                enemy.scripts.set_defenders(Arc::clone(&defenders));
            }
        }
    }

    pub fn take_defender_sightings(
        &mut self,
    ) -> Vec<crate::pve_encounter::messages::DefenderSighting> {
        let handles: Vec<Entity> = self.actors_index().by_wire.values().copied().collect();
        handles
            .into_iter()
            .filter_map(|handle| {
                self.world
                    .get_mut::<BotState>(handle)
                    .expect("live bot handle")
                    .into_inner()
                    .enemy
                    .as_mut()
                    .map(|enemy| enemy.scripts.take_sightings())
            })
            .flatten()
            .collect()
    }
}
