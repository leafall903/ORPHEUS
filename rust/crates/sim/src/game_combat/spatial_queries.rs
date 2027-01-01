use super::*;

impl RoomSimulation {
    pub fn queue_defender_message(&mut self, message: DefenderMessage) -> bool {
        if self.events().defender_messages.len() >= crate::script_init::MAX_INIT_WORK {
            return false;
        }
        self.events_mut().defender_messages.push(message);
        true
    }

    pub fn queue_enemy_result(&mut self, parameters: &crate::script_wire::Variables) {
        let handles: Vec<Entity> = self.actors_index().by_wire.values().copied().collect();
        let mut pending_diags: Vec<String> = Vec::new();
        for handle in handles {
            let state = self
                .world
                .get_mut::<BotState>(handle)
                .expect("live bot handle")
                .into_inner();
            let Some(enemy) = state.enemy.as_mut().filter(|enemy| enemy.fault.is_none()) else {
                continue;
            };
            let body = &mut enemy.scripts.body;
            let graphs = body.graph_store();
            if body.snapshot().is_some_and(|snapshot| {
                snapshot.instances.values().any(|instance| {
                    graphs.graph(instance.graph).is_some_and(|g| {
                        g.entries.iter().filter_map(|&pos| g.node(pos?)).any(|n| {
                            n.game_message_id()
                                == Some(crate::pve_encounter::messages::ENCOUNTER_RESULT)
                        })
                    })
                })
            }) {
                if let Err(error) = body.queue_entity_message_from(
                    crate::world::GAME_MODE_ENTITY,
                    crate::pve_encounter::messages::ENCOUNTER_RESULT,
                    parameters.clone(),
                ) {
                    pending_diags.push(format!(
                        "enemy {} result delivery failed: {error}",
                        enemy.binding.body
                    ));
                    enemy.halt(&mut state.bot, error.to_string());
                }
            }
        }
        for msg in pending_diags {
            self.record_diagnostic(msg);
        }
    }

    pub fn take_defender_messages(&mut self) -> Vec<DefenderMessage> {
        let mut messages = std::mem::take(&mut self.events_mut().defender_messages);
        let handles: Vec<Entity> = self.actors_index().by_wire.values().copied().collect();
        for handle in handles {
            let state = self
                .world
                .get_mut::<BotState>(handle)
                .expect("live bot handle");
            if let Some(enemy) = &mut state.into_inner().enemy {
                messages.extend(enemy.scripts.take_defender_messages());
            }
        }
        messages
    }

    pub fn queue_mode_voice(&mut self, request: crate::pve_encounter::voice::VoiceRequest) {
        self.events_mut().mode_voice_requests.push(request);
    }

    pub fn take_encounter_voice_requests(
        &mut self,
    ) -> Vec<crate::pve_encounter::voice::VoiceRequest> {
        let mut requests = self.take_gate_voice_requests();
        requests.extend(std::mem::take(&mut self.events_mut().mode_voice_requests));
        let handles: Vec<Entity> = self.actors_index().by_wire.values().copied().collect();
        requests.extend(
            handles
                .into_iter()
                .filter_map(|handle| {
                    self.world
                        .get_mut::<BotState>(handle)
                        .expect("live bot handle")
                        .into_inner()
                        .enemy
                        .as_mut()
                        .map(|enemy| enemy.scripts.take_voice_requests())
                })
                .flatten(),
        );
        requests
    }

    pub fn activate_combat(&mut self) {
        self.config_mut().combat_active = true;
    }

    pub(in crate::game_combat) fn record_poses(
        &mut self,
        queries: &BotQueries<'_>,
        tick: u32,
    ) -> Result<(), CombatError> {
        let bots: Vec<(u32, Entity)> = self
            .actors_index()
            .by_wire
            .iter()
            .map(|(&w, &e)| (w, e))
            .collect();
        for (wire, entity) in bots {
            let state = self
                .world
                .get_mut::<BotState>(entity)
                .ok_or(CombatError::MissingBot { wire, entity })?;
            check_bot_identity(wire, &state)?;
            if state.bot.spawn_hitbox_ready(tick) {
                let state = state.into_inner();
                state.history.record(tick, queries.target(&state.bot));
            }
        }
        self.record_player_poses(tick);
        Ok(())
    }

    pub(super) fn actor_combat_modifiers(&self, wire: u32) -> (f64, f64, f64, f64, bool) {
        let (out_dmg, in_dmg, out_heal, in_heal, cc_immune) = self.authored_combat_modifiers(wire);
        let (ws_out, ws_in) = self.workshop_damage_scales(wire);
        (
            out_dmg * ws_out,
            in_dmg * ws_in,
            out_heal,
            in_heal,
            cc_immune,
        )
    }

    fn authored_combat_modifiers(&self, wire: u32) -> (f64, f64, f64, f64, bool) {
        if let Some(&entity) = self.actors_index().players_by_wire.get(&wire) {
            if let Some(player) = self.world.get::<PlayerBodyState>(entity) {
                if let Some(runtime) = player.runtime.as_deref() {
                    return runtime.combat_modifiers();
                }
            }
        }
        if let Some(&entity) = self.actors_index().by_wire.get(&wire) {
            if let Some(bot) = self.world.get::<BotState>(entity) {
                if let Some(script) = bot.stock_script.as_ref() {
                    return script.combat_modifiers();
                }
            }
        }
        if let Some(tags) = self
            .actors_index()
            .pet_entities
            .get(&wire)
            .or_else(|| self.actors_index().deployable_entities.get(&wire))
            .and_then(|&entity| {
                self.world
                    .get::<crate::room_script_world::components::ScriptTagsAndModsComponent>(entity)
            })
        {
            return crate::room_script_world::components::aggregate_combat_modifiers(
                tags.combat_mods.values(),
            );
        }
        (1.0, 1.0, 1.0, 1.0, false)
    }

    fn actor_critical_profile(&self, wire: u32) -> Option<u64> {
        if let Some(&entity) = self.actors_index().players_by_wire.get(&wire) {
            if let Some(profile) = self
                .world
                .get::<PlayerBodyState>(entity)
                .and_then(|s| s.runtime.as_ref())
                .and_then(|r| r.active_critical_profile())
            {
                return Some(profile);
            }
        }
        if let Some(&entity) = self.actors_index().by_wire.get(&wire) {
            if let Some(profile) = self
                .world
                .get::<BotState>(entity)
                .and_then(|s| s.stock_script.as_ref())
                .and_then(|s| s.active_critical_profile())
            {
                return Some(profile);
            }
        }
        self.actors_index()
            .players_by_wire
            .get(&wire)
            .or_else(|| self.actors_index().by_wire.get(&wire))
            .or_else(|| self.actors_index().pet_entities.get(&wire))
            .or_else(|| self.actors_index().deployable_entities.get(&wire))
            .and_then(|&e| {
                self.world
                    .get::<crate::room_script_world::components::ScriptTagsAndModsComponent>(e)
            })
            .and_then(|t| {
                t.combat_mods
                    .values()
                    .rev()
                    .find_map(|entry| entry.critical_profile)
            })
    }

    pub(super) fn actor_body_definition(&self, wire: u32) -> u64 {
        if let Some(&entity) = self.actors_index().players_by_wire.get(&wire) {
            if let Some(state) = self.world.get::<PlayerBodyState>(entity) {
                return state.body_template;
            }
        }
        if let Some(&entity) = self.actors_index().by_wire.get(&wire) {
            if let Some(state) = self.world.get::<BotState>(entity) {
                return state.bot.spawn.body;
            }
        }
        self.actors_index()
            .pet_entities
            .get(&wire)
            .or_else(|| self.actors_index().deployable_entities.get(&wire))
            .and_then(|&e| {
                self.world
                    .get::<crate::room_script_world::components::ScriptSubjectComponent>(e)
                    .map(|s| s.body_definition)
            })
            .unwrap_or(0)
    }

    pub(super) fn actor_critical_profile_multiplier(
        &self,
        source: u32,
        target: u32,
    ) -> Option<f64> {
        let graphs = self.script_graphs()?;
        let profile = self
            .actor_critical_profile(target)
            .or_else(|| self.actor_critical_profile(source))?;
        let override_mult = graphs.critical_multiplier(profile)?;
        let source_body = self.actor_body_definition(source);
        let baseline = graphs.entity_critical_multiplier(source_body)?;
        if baseline.is_finite() && baseline > 0.0 {
            Some(override_mult / baseline)
        } else {
            None
        }
    }

    pub(super) fn check_player_deflect(
        &self,
        target_wire: u32,
        incoming_dir: Vec3,
    ) -> Option<(bool, Vec3, Vec3)> {
        let &entity = self.actors_index().players_by_wire.get(&target_wire)?;
        let player = self.world.get::<PlayerBodyState>(entity)?;
        if !player.alive() {
            return None;
        }
        let deflect = player.runtime.as_deref()?.deflect_state()?;
        let pose = player.mover.pose();
        let aim = crate::game_hitscan::direction_for_angles(pose.yaw, pose.pitch);
        let in_len = crate::static_ray::norm(incoming_dir);
        if in_len > 1e-5 {
            // Incoming projectile travels toward defender, so `-incoming_dir` points back at shooter.
            let dot =
                (-incoming_dir[0] * aim[0] - incoming_dir[1] * aim[1] - incoming_dir[2] * aim[2])
                    / in_len;
            let min_dot = deflect.half_angle_deg.to_radians().cos();
            if dot < min_dot {
                return None;
            }
        }
        let eye = player.script_eye_position().unwrap_or(pose.position);
        Some((deflect.reflect, eye, aim))
    }

    pub(super) fn intersect_absorption_obb(
        origin: Vec3,
        direction: Vec3,
        reach: f64,
        eye: Vec3,
        aim: Vec3,
        range: f64,
        width: f64,
    ) -> Option<f64> {
        let up_ref = if aim[1].abs() > 0.99 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let rx = aim[1] * up_ref[2] - aim[2] * up_ref[1];
        let ry = aim[2] * up_ref[0] - aim[0] * up_ref[2];
        let rz = aim[0] * up_ref[1] - aim[1] * up_ref[0];
        let r_len = rx.hypot(ry).hypot(rz);
        if r_len <= 1e-6 {
            return None;
        }
        let right = [rx / r_len, ry / r_len, rz / r_len];
        let up = [
            right[1] * aim[2] - right[2] * aim[1],
            right[2] * aim[0] - right[0] * aim[2],
            right[0] * aim[1] - right[1] * aim[0],
        ];
        let rel = [origin[0] - eye[0], origin[1] - eye[1], origin[2] - eye[2]];
        let dot = |a: Vec3, b: Vec3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let p = [dot(rel, right), dot(rel, up), dot(rel, aim)];
        let d = [
            dot(direction, right),
            dot(direction, up),
            dot(direction, aim),
        ];
        let mins = [-width, -width, 0.0];
        let maxs = [width, width, range];
        let mut t_min = 0.0_f64;
        let mut t_max = reach;
        for axis in 0..3 {
            if d[axis].abs() < 1e-8 {
                if p[axis] < mins[axis] || p[axis] > maxs[axis] {
                    return None;
                }
            } else {
                let inv = 1.0 / d[axis];
                let mut t1 = (mins[axis] - p[axis]) * inv;
                let mut t2 = (maxs[axis] - p[axis]) * inv;
                if t1 > t2 {
                    std::mem::swap(&mut t1, &mut t2);
                }
                t_min = t_min.max(t1);
                t_max = t_max.min(t2);
                if t_min > t_max {
                    return None;
                }
            }
        }
        (t_min >= 0.0 && t_min <= reach).then_some(t_min)
    }

    pub(super) fn absorption_matrix_volumes(&self) -> Vec<(u32, u8, Vec3, Vec3, f64, f64)> {
        self.actors_index()
            .players_by_wire
            .iter()
            .filter_map(|(&wire, &entity)| {
                let player = self.world.get::<PlayerBodyState>(entity)?;
                if !player.alive() {
                    return None;
                }
                let deflect = player.runtime.as_deref()?.deflect_state()?;
                if deflect.reflect || deflect.range <= 0.0 || deflect.width <= 0.0 {
                    return None;
                }
                let pose = player.mover.pose();
                let eye = player.script_eye_position().unwrap_or(pose.position);
                let aim = crate::game_hitscan::direction_for_angles(pose.yaw, pose.pitch);
                Some((wire, player.team, eye, aim, deflect.range, deflect.width))
            })
            .collect()
    }

    pub(super) fn probe_absorption_matrix_volumes(
        volumes: &[(u32, u8, Vec3, Vec3, f64, f64)],
        shooter: u32,
        shooter_team: Option<u8>,
        ffa: bool,
        origin: Vec3,
        direction: Vec3,
        reach: f64,
    ) -> Option<(u32, f64)> {
        let mut best: Option<(u32, f64)> = None;
        for &(wire, team, eye, aim, range, width) in volumes {
            if wire == shooter || (!ffa && shooter_team == Some(team)) {
                continue;
            }
            let limit = best.map_or(reach, |(_, d)| d);
            if let Some(dist) =
                Self::intersect_absorption_obb(origin, direction, limit, eye, aim, range, width)
            {
                best = Some((wire, dist));
            }
        }
        best
    }

    pub(super) fn probe_absorption_matrix(
        &self,
        shooter: u32,
        shooter_team: Option<u8>,
        ffa: bool,
        origin: Vec3,
        direction: Vec3,
        reach: f64,
    ) -> Option<(u32, f64)> {
        let volumes = self.absorption_matrix_volumes();
        Self::probe_absorption_matrix_volumes(
            &volumes,
            shooter,
            shooter_team,
            ffa,
            origin,
            direction,
            reach,
        )
    }

    pub(super) fn is_biotic_over_time_status_effect(&self, effect_guid: Option<u64>) -> bool {
        let Some(effect_guid) = effect_guid else {
            return false;
        };
        let Some(graph_id) = self.config().status_scripts.graph_for(effect_guid) else {
            return false;
        };
        let Some((store, _)) = self.config().script_graphs.as_ref() else {
            return false;
        };
        let Some(root_graph) = store.graph(graph_id) else {
            return false;
        };
        let has_dual_over_time = |g: &crate::script_graph::Graph| -> bool {
            let mut has_dmg = false;
            let mut has_heal = false;
            for node in &g.nodes {
                if node.class != "STUStatescriptStateModifyHealth" {
                    continue;
                }
                if node
                    .fields
                    .get(crate::schema::fields::SPATIAL_QUERY_RADIUS)
                    .and_then(serde_json::Value::as_u64)
                    != Some(1)
                {
                    continue;
                }
                let kind = crate::schema::json_field_chain(
                    &node.fields,
                    &["m_modifyHealth", crate::schema::fields::MODIFY_HEALTH_TYPE],
                )
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
                if kind == 1 {
                    has_dmg = true;
                } else {
                    has_heal = true;
                }
            }
            has_dmg && has_heal
        };
        if has_dual_over_time(root_graph) {
            return true;
        }
        root_graph.nodes.iter().any(|node| {
            if node.class != "STUStatescriptActionPlayScript" {
                return false;
            }
            node.fields
                .pointer("/m_script/m_graph")
                .and_then(serde_json::Value::as_str)
                .and_then(orpheus_core::parse_guid)
                .map(|guid| (guid & 0xffff_ffff) as u32)
                .and_then(|child_id| store.graph(child_id))
                .is_some_and(has_dual_over_time)
        })
    }

    pub(super) fn actor_team(&self, wire: u32) -> Option<u8> {
        if let Some(&entity) = self.actors_index().by_wire.get(&wire) {
            return self.world.get::<BotState>(entity).map(|s| s.bot.spawn.team);
        }
        if let Some(&entity) = self.actors_index().players_by_wire.get(&wire) {
            return self.world.get::<PlayerBodyState>(entity).map(|s| s.team);
        }
        if let Some(mine) = crate::game_combat::mine_room::live_mine_probes(&self.world)
            .into_iter()
            .find_map(|(mine_wire, mine)| (mine_wire == wire).then_some(mine))
        {
            return Some(mine.team);
        }
        None
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn hitscan(
        &mut self,
        queries: &BotQueries<'_>,
        shot: PosedHitscan,
        context: ShotContext,
        visible: impl Fn(u32) -> bool,
    ) -> Result<Option<BotHit>, CombatError> {
        self.hitscan_with_policy(
            queries,
            shot,
            crate::game_hitscan::HitTargetPolicy::default(),
            context,
            visible,
        )
    }

    pub fn hitscan_with_policy(
        &mut self,
        queries: &BotQueries<'_>,
        shot: PosedHitscan,
        policy: crate::game_hitscan::HitTargetPolicy,
        context: ShotContext,
        visible: impl Fn(u32) -> bool,
    ) -> Result<Option<BotHit>, CombatError> {
        self.hitscan_with_policy_reflections(
            queries,
            shot,
            policy,
            context,
            &visible,
            8,
            0.0,
            crate::game_hitscan::RayAmplification::default(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn hitscan_with_policy_reflections(
        &mut self,
        queries: &BotQueries<'_>,
        shot: PosedHitscan,
        policy: crate::game_hitscan::HitTargetPolicy,
        context: ShotContext,
        visible: &impl Fn(u32) -> bool,
        reflections_left: u8,
        path_distance: f64,
        amplification: crate::game_hitscan::RayAmplification,
    ) -> Result<Option<BotHit>, CombatError> {
        let shooter_owner = policy
            .affects_enemies
            .then(|| {
                self.resolve_player_owner(shot.source)
                    .map(|(owner, _)| owner)
            })
            .flatten();
        if reflections_left == 8 {
            if let Some(owner) = shooter_owner {
                self.services_mut()
                    .scoreboard
                    .record_shot_fired(owner, Self::sim_now_secs(context.tick));
            }
        }
        let view = ViewFrame::from_command(&shot.command, context.quanta);
        let ray = HitscanShot::with_direction(shot.origin, shot.direction, shot.reach, shot.hit);
        // Scene order breaks exact ray ties.
        #[cfg(feature = "lua-mods")]
        let ffa = queries.free_for_all() || self.mod_friendly_fire();
        #[cfg(not(feature = "lua-mods"))]
        let ffa = queries.free_for_all();
        let mut amplification = amplification;
        let surfaces =
            self.amplification_surfaces(shot.source, Some(context.team), ffa, context.tick);
        let mut candidates = Vec::with_capacity(
            self.actors_index().by_wire.len() + self.actors_index().players_by_wire.len(),
        );
        for state in self.states() {
            let state = state?;
            let bot = &state.bot;
            if bot.dead
                || bot.entity == shot.source
                || !bot.spawn_hitbox_ready(context.tick)
                || !visible(bot.entity)
            {
                continue;
            }
            let same_team = !ffa && bot.spawn.team == context.team;
            let allowed = if same_team {
                policy.affects_allies
            } else {
                policy.affects_enemies
            };
            if !allowed {
                continue;
            }
            if let Some(pose) = state.history.at(view, queries.target(bot)) {
                candidates.push((
                    bot.entity,
                    queries.hurt_pose(bot.spawn.body, pose).with_stance(
                        crate::game_hitscan::SkeletalStance {
                            yaw: bot.yaw.round_ties_even() as i32,
                            speed: bot.velocity[0].hypot(bot.velocity[2]),
                            crouched: false,
                            head_protected: false,
                            posture: crate::game_hitscan::HurtPosture::Standard,
                        },
                    ),
                ));
            }
        }
        self.push_player_hitscan_candidates_with_policy(
            shot.source,
            context.team,
            policy,
            queries,
            view,
            &visible,
            &mut candidates,
        );
        if self
            .detonate_owner_deployable_ray(
                shot.source,
                context.team,
                ffa,
                ray.origin,
                ray.direction,
                ray.reach,
                context.tick,
                context.now,
            )
            .is_some()
        {
            return Ok(None);
        }
        let barrier_probe = if policy.affects_enemies && self.has_barrier_probe_targets() {
            self.probe_barrier_ray(
                Some(context.team),
                ffa,
                ray.origin,
                ray.direction,
                ray.reach,
            )
        } else {
            None
        };
        let barrier_reach = barrier_probe.map_or(ray.reach, |(_, _, d, _)| d);
        let matrix_probe = if !policy.healing && policy.affects_enemies {
            self.probe_absorption_matrix(
                shot.source,
                Some(context.team),
                ffa,
                ray.origin,
                ray.direction,
                barrier_reach,
            )
        } else {
            None
        };
        let effective_reach = matrix_probe.map_or(barrier_reach, |(_, d)| d.min(barrier_reach));
        let ray =
            HitscanShot::with_direction(shot.origin, shot.direction, effective_reach, shot.hit);
        #[cfg(any(test, feature = "inspector", feature = "test-support"))]
        let mut blocking_wall = None;
        let mut last_wall = None;
        let mut breakable_hits = Vec::new();
        let Some(mut impact) = ray.resolve_combat(candidates, |origin, direction, reach| {
            let weapon_hit = queries.combat_weapon_ray(origin, direction, reach)?;
            breakable_hits = weapon_hit.breakables;
            last_wall = weapon_hit.wall;
            #[cfg(any(test, feature = "inspector", feature = "test-support"))]
            {
                blocking_wall = weapon_hit.wall.filter(|hit| hit.distance < reach);
            }
            Ok(weapon_hit.wall.map(|hit| hit.distance))
        })?
        else {
            let wall = if last_wall.is_some() || !breakable_hits.is_empty() {
                for (dist, placement) in breakable_hits {
                    let limit = last_wall.map_or(ray.reach, |w| w.distance);
                    if dist <= limit {
                        queries.mark_breakable(placement);
                    }
                }
                last_wall
            } else {
                queries
                    .combat_weapon_ray(ray.origin, ray.direction, ray.reach)
                    .ok()
                    .and_then(|hit| {
                        for (dist, placement) in hit.breakables {
                            let limit = hit.wall.map_or(ray.reach, |w| w.distance);
                            if dist <= limit {
                                queries.mark_breakable(placement);
                            }
                        }
                        hit.wall
                    })
            };
            let wall_dist = wall.map_or(ray.reach, |s| s.distance);
            if let Some((defender, m_dist)) = matrix_probe {
                if m_dist <= wall_dist && m_dist < barrier_reach {
                    let blocked_damage = shot.hit.damage_at(path_distance + m_dist, false);
                    #[cfg(any(test, feature = "inspector", feature = "test-support"))]
                    let defender_owner = self
                        .resolve_player_owner(defender)
                        .map_or(defender, |(o, _)| o);
                    #[cfg(any(test, feature = "inspector", feature = "test-support"))]
                    self.record_debug_defense_event(
                        "absorbed",
                        context.tick,
                        shot.source,
                        defender,
                        defender_owner,
                        blocked_damage,
                        None,
                        crate::static_ray::along(ray.origin, ray.direction, m_dist),
                        false,
                        None,
                    );
                    if let Some((blocker_owner, _)) = self.resolve_player_owner(defender) {
                        let now_secs = Self::sim_now_secs(context.tick);
                        self.services_mut().scoreboard.record_damage_blocked(
                            blocker_owner,
                            blocked_damage,
                            now_secs,
                        );
                    }
                    return Ok(None);
                }
            }
            if let Some((b_wire, b_is_pet, b_dist, _)) = barrier_probe {
                if b_dist <= wall_dist {
                    let mut impact = Impact {
                        boost_sources: Default::default(),
                        tags: shot.hit.tags,
                        entity: b_wire,
                        distance: b_dist,
                        damage: shot.hit.damage_at(path_distance + b_dist, false),
                        critical: false,
                        loadout: shot.hit.loadout,
                        impulse: None,
                        geometry: None,
                    };
                    for crossing in surfaces.crossings(shot.origin, shot.direction, b_dist) {
                        amplification.cross(crossing);
                    }
                    amplification.apply(&mut impact, false);
                    let (out_dmg, _, _, _, _) = self.actor_combat_modifiers(shot.source);
                    self.damage_barrier_or_deployable(
                        b_wire,
                        b_is_pet,
                        impact.damage * out_dmg,
                        shot.source,
                        context.tick,
                        context.now,
                    );
                }
            }
            #[cfg(any(test, feature = "inspector", feature = "test-support"))]
            {
                let wall = blocking_wall.or(wall);
                let (hit, end) = match wall {
                    Some(surface) => ("world", surface.point),
                    None => (
                        "none",
                        crate::static_ray::along(ray.origin, ray.direction, ray.reach),
                    ),
                };
                self.record_debug_ray(crate::game_debug::DebugRay {
                    tick: context.tick,
                    source: shot.source,
                    kind: "hitscan",
                    origin: ray.origin,
                    end,
                    hit,
                    target: None,
                    critical: false,
                    surface: wall.map(|surface| crate::game_debug::DebugRaySurface {
                        geometry: queries.combat_ray_geometry(),
                        mask: surface.mask,
                        surface_flags: surface.surface,
                        normal: surface.normal,
                        cache_source: queries.combat_ray_source(surface),
                    }),
                    script: None,
                });
            }
            let prop_reach = wall.map_or(ray.reach, |surface| surface.distance);
            self.services_mut().interactive_props.hit_prop_by_ray(
                ray.origin,
                ray.direction,
                prop_reach,
                12.0,
            );
            return Ok(None);
        };
        self.services_mut().interactive_props.hit_prop_by_ray(
            ray.origin,
            ray.direction,
            impact.distance,
            12.0,
        );
        for (dist, placement) in breakable_hits {
            if dist <= impact.distance {
                queries.mark_breakable(placement);
            }
        }
        #[cfg(any(test, feature = "inspector", feature = "test-support"))]
        self.record_debug_ray(crate::game_debug::DebugRay {
            tick: context.tick,
            source: shot.source,
            kind: "hitscan",
            origin: ray.origin,
            end: crate::static_ray::along(ray.origin, ray.direction, impact.distance),
            hit: "actor",
            target: Some(impact.entity),
            critical: impact.critical,
            surface: None,
            script: None,
        });
        let is_ally_heal = policy.healing
            || (policy.affects_allies
                && !ffa
                && self.actor_team(impact.entity) == Some(context.team));
        if !is_ally_heal && impact.entity != shot.source {
            if let Some((reflect, _eye, aim)) =
                self.check_player_deflect(impact.entity, shot.direction)
            {
                if !reflect || reflections_left == 0 {
                    if !reflect {
                        let source = impact.entity;
                        #[cfg(any(test, feature = "inspector", feature = "test-support"))]
                        let point =
                            crate::static_ray::along(ray.origin, ray.direction, impact.distance);
                        #[cfg(any(test, feature = "inspector", feature = "test-support"))]
                        let defender_owner =
                            self.resolve_player_owner(source).map_or(source, |(o, _)| o);
                        #[cfg(any(test, feature = "inspector", feature = "test-support"))]
                        self.record_debug_defense_event(
                            "absorbed",
                            context.tick,
                            shot.source,
                            source,
                            defender_owner,
                            impact.damage,
                            None,
                            point,
                            false,
                            None,
                        );
                        if let Some((blocker_owner, _)) = self.resolve_player_owner(source) {
                            let now_secs = Self::sim_now_secs(context.tick);
                            self.services_mut().scoreboard.record_damage_blocked(
                                blocker_owner,
                                impact.damage,
                                now_secs,
                            );
                        }
                    }
                    return Ok(None);
                }
                let remaining = shot.reach - impact.distance;
                if remaining <= 0.0 {
                    return Ok(None);
                }
                let source = impact.entity;
                let point = crate::static_ray::along(ray.origin, ray.direction, impact.distance);
                #[cfg(any(test, feature = "inspector", feature = "test-support"))]
                let defender_owner = self.resolve_player_owner(source).map_or(source, |(o, _)| o);
                #[cfg(any(test, feature = "inspector", feature = "test-support"))]
                self.record_debug_defense_event(
                    "deflected",
                    context.tick,
                    shot.source,
                    source,
                    defender_owner,
                    impact.damage,
                    None,
                    point,
                    false,
                    Some(aim),
                );
                if let Some((blocker_owner, _)) = self.resolve_player_owner(source) {
                    let now_secs = Self::sim_now_secs(context.tick);
                    self.services_mut().scoreboard.record_damage_blocked(
                        blocker_owner,
                        impact.damage,
                        now_secs,
                    );
                }
                let reflected = PosedHitscan {
                    source,
                    origin: crate::static_ray::along(point, aim, 0.001),
                    direction: aim,
                    reach: remaining,
                    ..shot
                };
                let context = ShotContext {
                    team: self.actor_team(source).unwrap_or(context.team),
                    ..context
                };
                return self.hitscan_with_policy_reflections(
                    queries,
                    reflected,
                    policy,
                    context,
                    visible,
                    reflections_left - 1,
                    path_distance + impact.distance,
                    amplification,
                );
            }
        }
        for crossing in surfaces.crossings(shot.origin, shot.direction, impact.distance) {
            amplification.cross(crossing);
        }
        let is_over_time_dart = self.is_biotic_over_time_status_effect(policy.status_effect);
        if path_distance > 0.0 {
            impact.damage = shot
                .hit
                .damage_at(path_distance + impact.distance, impact.critical);
        }
        amplification.apply(&mut impact, is_ally_heal);
        if is_ally_heal {
            let death = Death {
                time: context.now.as_secs_f64(),
                frame: context.tick,
                killer: shot.source,
            };
            let instant_heal = if is_over_time_dart {
                let rem = impact.damage * 0.75;
                if let Some(mut entry) = self.actor_status_mut(impact.entity) {
                    let existing = f64::from(entry.hot_ticks) * entry.hot_per_tick;
                    entry.hot_ticks = 37;
                    entry.hot_per_tick = (existing + rem) / 37.0;
                    entry.hot_source = shot.source;
                }
                impact.damage * 0.25
            } else {
                impact.damage
            };
            if let Some(outcome) = self.apply_health(
                impact.entity,
                HealthEffect::Heal(instant_heal),
                death,
                context.now,
                None,
            )? {
                if outcome.delta > 0.0 {
                    self.deliver_applied_heal(shot.source, impact.entity, outcome.delta);
                }
            }
            return Ok(None);
        }
        if let Some(owner) = shooter_owner {
            self.services_mut()
                .scoreboard
                .record_shot_hit(owner, Self::sim_now_secs(context.tick));
        }
        if is_over_time_dart {
            let mut dot_impact = impact;
            dot_impact.damage = impact.damage * 0.25;
            let rem = impact.damage * 0.75;
            if let Some(mut entry) = self.actor_status_mut(impact.entity) {
                let existing = f64::from(entry.dot_ticks) * entry.dot_per_tick;
                entry.dot_ticks = 37;
                entry.dot_per_tick = (existing + rem) / 37.0;
                entry.dot_source = shot.source;
            }
            if self
                .actors_index()
                .players_by_wire
                .contains_key(&impact.entity)
            {
                return self.apply_player_impact(
                    shot.source,
                    shot.shot_frame,
                    context,
                    &dot_impact,
                );
            }
            return self.apply_bot_impact(shot.source, shot.shot_frame, context, &dot_impact);
        }
        let target_wire = impact.entity;
        let hit_dist = path_distance + impact.distance;
        let applied = if self
            .actors_index()
            .players_by_wire
            .contains_key(&target_wire)
        {
            self.apply_player_impact(shot.source, shot.shot_frame, context, &impact)?
        } else {
            self.apply_bot_impact(shot.source, shot.shot_frame, context, &impact)?
        };
        if applied.is_some() {
            if let Some(kb) = &shot.knockback {
                let kb_scale = self
                    .spatial()
                    .spatial_frame
                    .as_ref()
                    .and_then(|(_, frame)| frame.actor_knockback_scale(target_wire))
                    .unwrap_or(1.0) as f32;
                if let Some(delta) = kb.radial_delta(
                    [shot.direction[0], shot.direction[2]],
                    hit_dist,
                    true,
                    kb_scale,
                ) {
                    self.queue_combat_impulse(target_wire, context.tick, delta)?;
                }
            }
        }
        Ok(applied)
    }

    #[cfg(test)]
    pub fn heal_bots(
        &mut self,
        queries: &BotQueries<'_>,
        team: u8,
        pulses: &[HealingPulse],
    ) -> Result<Vec<EntityUpdate>, CombatError> {
        let start = self.events().scripted_health.len();
        self.heal_allies(queries, team, None, None, pulses)?;
        Ok(self.events_mut().scripted_health.split_off(start))
    }

    pub fn heal_allies(
        &mut self,
        queries: &BotQueries<'_>,
        team: u8,
        skip_player_wire: Option<u32>,
        field_owner: Option<BodyId>,
        pulses: &[HealingPulse],
    ) -> Result<(), CombatError> {
        if queries.free_for_all() || pulses.is_empty() {
            return Ok(());
        }
        self.activate_combat();
        let source = field_owner
            .filter(|&id| self.player_body(id).is_some())
            .and_then(|id| self.sample_health_body(id.entity));
        #[cfg(feature = "lua-mods")]
        let healing_scale = self.mod_healing_scale();
        let source_out_heal =
            field_owner.map_or(1.0, |id| self.actor_combat_modifiers(id.entity).2);
        let current_tick = self
            .spatial()
            .spatial_frame
            .as_ref()
            .map_or(0, |(tick, _)| *tick);
        let mut credited_heals = Vec::new();
        let bots: Vec<(u32, Entity)> = self
            .actors_index()
            .by_wire
            .iter()
            .map(|(&w, &e)| (w, e))
            .collect();
        for (wire, entity) in bots {
            let status_scale = match self.actor_status(wire) {
                Some(status)
                    if status
                        .anti_heal_until
                        .is_some_and(|until| current_tick < until) =>
                {
                    0.0
                }
                Some(status)
                    if status
                        .heal_boost_until
                        .is_some_and(|until| current_tick < until) =>
                {
                    1.5
                }
                _ => 1.0,
            };
            if status_scale <= 0.0 {
                continue;
            }
            let (_, _, _, victim_in_heal, _) = self.actor_combat_modifiers(wire);
            let state = self
                .world
                .get_mut::<BotState>(entity)
                .ok_or(CombatError::MissingBot { wire, entity })?
                .into_inner();
            check_bot_identity(wire, state)?;
            let bot = &state.bot;
            if bot.dead || bot.spawn.team != team {
                continue;
            }
            let amount = HealingPulse::total_at(pulses, queries.target(bot))
                * source_out_heal
                * victim_in_heal
                * status_scale;
            #[cfg(feature = "lua-mods")]
            let amount = amount * healing_scale;
            let healed = state.vitals.heal(amount);
            if healed <= 0.0 {
                continue;
            }
            if let Some(script) = &mut state.stock_script {
                script.on_heal(state.vitals.total());
            }
            let update = bot_health_update(state, false);
            self.events_mut().scripted_health.push(update);
            if let Some(owner_body) = source {
                credited_heals.push((owner_body.wire, wire, healed));
            }
            let target = SampledBody { wire, entity };
            let room_status = self.sample_health_target_room_status(target);
            self.world.resource_scope(
                |world, mut services: bevy_ecs::world::Mut<'_, RoomServicesResource>| {
                    services.health_events.stage(
                        source,
                        target,
                        healed,
                        false,
                        HealthEventContext {
                            world,
                            damage: None,
                        },
                        room_status,
                    );
                },
            );
        }
        for (healer, target, healed) in credited_heals {
            self.deliver_applied_heal(healer, target, healed);
        }
        self.heal_player_bodies(team, skip_player_wire, source, pulses);
        Ok(())
    }

    pub(in crate::game_combat) fn weapon_targets(
        &self,
        queries: &BotQueries<'_>,
        tick: u32,
    ) -> Result<Vec<WeaponTarget>, CombatError> {
        let mut targets = Vec::with_capacity(
            self.actors_index().by_wire.len() + self.actors_index().players_by_wire.len(),
        );
        for state in self.states() {
            let bot = &state?.bot;
            if bot.spawn_hitbox_ready(tick) {
                targets.push(WeaponTarget {
                    wire: bot.entity,
                    team: bot.spawn.team,
                    pose: queries
                        .hurt_pose(bot.spawn.body, queries.target(bot))
                        .with_stance(crate::game_hitscan::SkeletalStance {
                            yaw: bot.yaw.round_ties_even() as i32,
                            speed: bot.velocity[0].hypot(bot.velocity[2]),
                            crouched: false,
                            head_protected: false,
                            posture: crate::game_hitscan::HurtPosture::Standard,
                        }),
                });
            }
        }
        self.extend_player_weapon_targets(queries, &mut targets);
        // Deployed actors expose their authored receiver meshes as ordinary
        // weapon targets; the shared admission rules below gate teams.
        for wire in crate::game_combat::mine_room::live_mine_wires(&self.world) {
            let Some(pose) = crate::game_combat::mine_room::mine_hurt_pose(&self.world, wire)
            else {
                continue;
            };
            let Some(team) = self.actor_team(wire) else {
                continue;
            };
            targets.push(WeaponTarget { wire, team, pose });
        }
        Ok(targets)
    }

    /// Auto-aim poses by wire, taken from the volumes a shot is tested against.
    pub(crate) fn auto_aim_poses(
        &self,
        queries: &BotQueries<'_>,
    ) -> Result<std::collections::BTreeMap<u32, TargetPose>, CombatError> {
        Ok(self
            .weapon_targets(queries, u32::MAX)?
            .into_iter()
            .map(|target| (target.wire, target.pose.auto_aim_pose()))
            .collect())
    }

    pub(in crate::game_combat) fn npc_weapon_targets(
        &self,
        queries: &BotQueries<'_>,
        tick: u32,
    ) -> Result<Vec<WeaponTarget>, CombatError> {
        let targets = self.weapon_targets(queries, tick)?;
        #[cfg(test)]
        let targets = {
            let mut targets = targets;
            targets.extend(
                self.events()
                    .external_targets
                    .iter()
                    .flatten()
                    .filter(|target| target.alive)
                    .map(|target| WeaponTarget {
                        wire: target.entity,
                        team: target.team,
                        pose: target.pose.into(),
                    }),
            );
            targets
        };
        Ok(targets)
    }
}
