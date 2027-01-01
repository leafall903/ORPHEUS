use super::*;

impl RoomSimulation {
    pub(in crate::game_combat) fn despawn_room_pet(&mut self, pet_id: u32) {
        let graphs = self.deployable_graphs().map(|(graphs, _)| graphs);
        let mut stack = vec![pet_id];
        let mut seen = std::collections::HashSet::new();
        while let Some(current) = stack.pop() {
            if !seen.insert(current) {
                continue;
            }
            let pair = self
                .pet(current)
                .filter(|pet| pet.can_pair(graphs.as_deref()))
                .map(|pet| (pet.owner, pet.definition, pet.team));
            let children: Vec<u32> = self
                .iter_pets()
                .filter(|(id, p)| {
                    p.parent_pet == Some(current)
                        || p.owner == current
                        || (*id != current
                            && pair.is_some_and(|(owner, definition, team)| {
                                owner == p.owner
                                    && team == p.team
                                    && RoomPet::paired_definitions(
                                        graphs.as_deref(),
                                        definition,
                                        p.definition,
                                    )
                            })
                            && p.can_pair(graphs.as_deref()))
                })
                .map(|(id, _)| id)
                .collect();
            stack.extend(children);
            let child_deployables: Vec<u32> = self
                .iter_deployables()
                .filter(|(_, d)| d.owner == current)
                .map(|(id, _)| id)
                .collect();
            for dep_id in child_deployables {
                if self.remove_deployable_entity(dep_id).is_some() {
                    Arc::make_mut(&mut self.actors_index_mut().retired_entity_ids).insert(dep_id);
                    self.events_mut().retired_enemies.push(dep_id);
                }
            }
            if self.remove_pet_entity(current).is_some() {
                Arc::make_mut(&mut self.actors_index_mut().retired_entity_ids).insert(current);
                self.events_mut().retired_enemies.push(current);
            }
        }
    }

    /// Step generic room-authoritative deployable & lifecycle mechanics each tick:
    /// - Mercy Resurrect soul anchor expiry
    /// - Echo Duplicate expiry revert
    /// - Proximity mines (`Proximity` lowered from retail StateScript)
    /// - Autonomous combat pets (Turrets / B.O.B.)
    pub(in crate::game_combat) fn step_hero_mechanics(&mut self, tick: u32, now: Duration) {
        let dt = crate::game_clock::TICK_PERIOD.as_secs_f64();

        self.step_resurrect_channels(tick, now);

        // 1. Expire old fallen-ally Soul Anchors (10s window).
        let expired_anchors: Vec<Entity> = self
            .world
            .iter_entities()
            .filter_map(|e| {
                e.get::<SoulAnchorComponent>()
                    .is_some_and(|a| tick >= a.expires_tick)
                    .then_some(e.id())
            })
            .collect();
        for entity in expired_anchors {
            self.world.despawn(entity);
        }

        // 2. Expire timed Echo Duplicates -> revert cleanly to original hero body.
        let expired_dups: Vec<u32> = self
            .world
            .iter_entities()
            .filter_map(|e| {
                let dup = e.get::<DuplicateStateComponent>()?;
                (tick >= dup.expires_tick).then_some(dup.owner)
            })
            .collect();
        for owner in expired_dups {
            if let Some(dup) = self.remove_active_duplicate(owner) {
                self.finish_body_duplicate_revert(owner, dup, tick);
            }
        }

        let frame_arc = self
            .spatial()
            .spatial_frame
            .as_ref()
            .map(|(_, f)| Arc::clone(f));

        // 3. Proximity mines & autonomous combat pets.
        if let Some(frame) = frame_arc {
            // 4a. Proximity damage retains its existing bounds independently of the observer.
            let mut triggered_mines = Vec::new();
            for (dep_wire, dep) in self.iter_deployables() {
                let Some(profile) = &dep.proximity else {
                    continue;
                };
                if dep.vitals.as_ref().is_some_and(|v| v.death().is_some())
                    || tick.saturating_sub(dep.spawned_tick) < profile.arm_ticks
                    || profile
                        .inhibit
                        .and_then(|id| frame.actor_variable(dep_wire, id))
                        .is_some_and(|v| crate::script_expr::truthy(&v))
                {
                    continue;
                }
                let center = dep.position;
                let mut triggered = false;
                let mut victims = Vec::new();
                for c in frame.candidates() {
                    if c.entity == dep.owner
                        || c.entity == dep_wire
                        || (!self.config().free_for_all && c.team == Some(dep.team))
                    {
                        continue;
                    }
                    let target = frame.actor_target_pose(c.entity, c.position);
                    let distance = target.surface_distance(center, None);
                    if distance > profile.trigger_radius.max(profile.damage_radius)
                        || !frame.aim_point_visible(center, target)
                    {
                        continue;
                    }
                    triggered |= distance <= profile.trigger_radius;
                    if distance <= profile.damage_radius {
                        victims.push((c.entity, target.feet, distance));
                    }
                }
                if triggered {
                    frame.break_in_sphere(center, profile.damage_radius);
                    triggered_mines.push((
                        dep_wire,
                        dep.owner,
                        center,
                        profile.hit,
                        profile.impulse.clone(),
                        profile.status_effect,
                        victims,
                    ));
                }
            }
            for (wire, owner, center, hit, impulse, status_effect, victims) in triggered_mines {
                if self.remove_deployable_entity(wire).is_some() {
                    Arc::make_mut(&mut self.actors_index_mut().retired_entity_ids).insert(wire);
                    self.events_mut().retired_enemies.push(wire);
                }
                let death = Death {
                    time: now.as_secs_f64(),
                    frame: tick,
                    killer: owner,
                };
                for (entity, position, distance) in victims {
                    let damage = hit.damage_at(distance, false);
                    let velocity = impulse
                        .as_ref()
                        .and_then(|force| force.delta(center, position, distance, true, 1.0));
                    let impact = crate::game_hitscan::Impact {
                        boost_sources: Default::default(),
                        tags: hit.tags,
                        entity,
                        distance,
                        damage,
                        critical: false,
                        loadout: hit.loadout,
                        impulse: velocity,
                        geometry: None,
                    };
                    if let Ok(Some(outcome)) = self.apply_health(
                        entity,
                        crate::game_combat::HealthEffect::Damage(damage),
                        death,
                        now,
                        Some(&impact),
                    ) {
                        if outcome.delta < 0.0 {
                            self.emit_ability_damage_feedback(
                                death.killer,
                                entity,
                                tick,
                                -outcome.delta,
                                outcome.killed,
                                outcome.elim_fire,
                                impact.loadout,
                            );
                        }
                    }
                    if let Some(velocity) = velocity {
                        if let Err(err) = self.queue_combat_impulse(entity, tick, velocity) {
                            self.record_diagnostic(format!("pet impulse {entity:08X}: {err:?}"));
                        }
                    }
                    if let Some((effect, ticks)) = status_effect {
                        let attached =
                            self.attach_timed_recipient_effect(owner, entity, effect, tick, ticks);
                        let is_root = self
                            .config()
                            .status_scripts
                            .graph_for(effect)
                            .zip(self.config().script_graphs.as_ref())
                            .is_some_and(|(gid, (graphs, _))| {
                                graphs.graph(gid).is_some_and(|g| {
                                    g.nodes.iter().any(|n| {
                                        n.class == crate::schema::classes::MOVEMENT_MODIFIER_STATE
                                            && n.field(crate::schema::fields::DEPLOYABLE_STEP_PARAM_B)
                                                .and_then(Json::as_array)
                                                .is_some_and(|arr| {
                                                    arr.iter().any(|entry| {
                                                        entry[crate::schema::fields::DEPLOYABLE_STEP_PARAM_A].as_u64() == Some(32)
                                                    })
                                                })
                                    })
                                })
                            });
                        if attached && is_root {
                            let until = tick.saturating_add(ticks);
                            if let Some(mut status) = self.actor_status_mut(entity) {
                                status.rooted_until =
                                    Some(status.rooted_until.map_or(until, |c| c.max(until)));
                            }
                        }
                    }
                }
            }

            let mut ai_hits: Vec<(u32, u32, f64, Option<Vec3>)> = Vec::new();
            let free_for_all = self.config().free_for_all;
            let pet_pairs: Vec<(u32, Entity)> = self
                .actors_index()
                .pet_entities
                .iter()
                .map(|(&w, &e)| (w, e))
                .collect();
            let pet_cc_disabled: std::collections::HashSet<u32> = pet_pairs
                .iter()
                .filter_map(|&(w, _)| {
                    self.actor_status(w)
                        .is_some_and(|s| {
                            s.sleep_until.is_some_and(|t| t > tick)
                                || s.stunned_until.is_some_and(|t| t > tick)
                                || s.hacked_until.is_some_and(|t| t > tick)
                        })
                        .then_some(w)
                })
                .collect();
            for (pet_wire, pet_entity) in pet_pairs {
                let cc_locked = self.actor_status(pet_wire).is_some_and(|s| {
                    s.sleep_until.is_some_and(|until| tick < until)
                        || s.stunned_until.is_some_and(|until| tick < until)
                        || s.hacked_until.is_some_and(|until| tick < until)
                });
                if cc_locked {
                    continue;
                }
                let out_dmg_scale = self.actor_combat_modifiers(pet_wire).0;
                let Some(mut pet) = self.world.get_mut::<RoomPet>(pet_entity) else {
                    continue;
                };
                if pet.attach.is_some() || pet.solid_wall || pet.receiver.is_some() {
                    continue;
                }
                let Some(kind) = pet.autonomous_kind else {
                    continue;
                };
                if pet.vitals.as_ref().is_some_and(|v| v.death().is_some()) {
                    continue;
                }
                let is_bob = kind == AutonomousPetKind::ChargingCompanion;
                let _is_turret = kind == AutonomousPetKind::Turret;
                if pet_cc_disabled.contains(&pet_wire) {
                    pet.charge_ticks = 0;
                    continue;
                }
                if is_bob && pet.charge_ticks > 0 {
                    pet.charge_ticks -= 1;
                    let rad = f64::from(pet.yaw) * std::f64::consts::TAU / 65_536.0;
                    let (sin_y, cos_y) = rad.sin_cos();
                    let dir = [sin_y, 0.0, cos_y];
                    let step = 15.0 * dt;
                    let origin = frame.actor_target_pose(pet_wire, pet.position).center();
                    let site = Site {
                        entity: pet_wire,
                        instance: 0,
                        graph: 0,
                        node: None,
                    };
                    let hit_wall = frame
                        .ray_cast(site, tick, origin, dir, step + 0.85)
                        .flatten()
                        .is_some();
                    if hit_wall {
                        pet.charge_ticks = 0;
                    } else {
                        frame.break_in_sphere(pet.position, 1.5);
                        pet.position[0] += dir[0] * step;
                        pet.position[2] += dir[2] * step;
                        pet.published_movement = true;
                        for c in frame.candidates() {
                            if c.entity == pet.owner || c.entity == pet_wire {
                                continue;
                            }
                            if !free_for_all && c.team == Some(pet.team) {
                                continue;
                            }
                            let dist = (c.position[0] - pet.position[0])
                                .hypot(c.position[2] - pet.position[2]);
                            if dist <= 2.1 && (c.position[1] - pet.position[1]).abs() <= 2.2 {
                                ai_hits.push((
                                    pet.owner,
                                    c.entity,
                                    120.0 * out_dmg_scale,
                                    Some([dir[0] * 4.0, 9.5, dir[2] * 4.0]),
                                ));
                                pet.charge_ticks = 0;
                                break;
                            }
                        }
                    }
                    continue;
                }

                if pet.ai_fire_cooldown > 0 {
                    pet.ai_fire_cooldown -= 1;
                    continue;
                }
                let origin = frame.actor_target_pose(pet_wire, pet.position).center();
                let site = Site {
                    entity: pet_wire,
                    instance: 0,
                    graph: 0,
                    node: None,
                };
                let mut best: Option<(f64, u32, f64, f64)> = None;
                for c in frame.candidates() {
                    if c.entity == pet.owner || c.entity == pet_wire {
                        continue;
                    }
                    if !free_for_all && c.team == Some(pet.team) {
                        continue;
                    }
                    let tpos = frame.actor_target_pose(c.entity, c.position).center();
                    let dx = tpos[0] - origin[0];
                    let dy = tpos[1] - origin[1];
                    let dz = tpos[2] - origin[2];
                    let dist = dx.hypot(dy).hypot(dz);
                    if dist <= 0.1 || dist > 40.0 || best.is_some_and(|(prev, ..)| dist >= prev) {
                        continue;
                    }
                    let dir = [dx / dist, dy / dist, dz / dist];
                    let reach = dist - 0.3;
                    if frame
                        .ray_cast(site, tick, origin, dir, reach)
                        .flatten()
                        .is_some()
                        || frame.receiver_blocks_sight(
                            pet_wire,
                            (!free_for_all).then_some(pet.team),
                            c.entity,
                            origin,
                            dir,
                            reach,
                        )
                    {
                        continue;
                    }
                    best = Some((dist, c.entity, dx, dz));
                }
                if let Some((_, target, dx, dz)) = best {
                    let yaw_rad = dx.atan2(dz);
                    let new_yaw = (yaw_rad * 65_536.0 / std::f64::consts::TAU).round() as i32;
                    if new_yaw != pet.yaw {
                        pet.yaw = new_yaw;
                        pet.published_movement = true;
                    }
                    pet.ai_fire_cooldown = if is_bob { 8 } else { 15 };
                    ai_hits.push((pet.owner, target, 14.0 * out_dmg_scale, None));
                } else {
                    pet.ai_fire_cooldown = 6;
                }
            }
            for (owner, target, dmg, impulse) in ai_hits {
                let death = Death {
                    time: now.as_secs_f64(),
                    frame: tick,
                    killer: owner,
                };
                if let Ok(Some(outcome)) = self.apply_health(
                    target,
                    crate::game_combat::HealthEffect::Damage(dmg),
                    death,
                    now,
                    None,
                ) {
                    if outcome.delta < 0.0 {
                        self.emit_ability_damage_feedback(
                            owner,
                            target,
                            tick,
                            -outcome.delta,
                            outcome.killed,
                            outcome.elim_fire,
                            None,
                        );
                    }
                }
                if let Some(imp) = impulse {
                    if let Err(err) = self.queue_combat_impulse(target, tick, imp) {
                        self.record_diagnostic(format!("bob charge impulse {target:08X}: {err:?}"));
                    }
                }
            }
        }
    }

    /// Activate Echo Duplicate (`STUStatescriptStateCreateEntity` -> `STU_0AC15F78`):
    /// look up `target_wire`'s hero body definition, schedule body swap into that hero,
    /// and register the 15s / 0-HP revert back to `original_body`.
    pub(in crate::game_combat) fn activate_echo_duplicate(
        &mut self,
        echo_wire: u32,
        target_wire: u32,
        original_body: u64,
        tick: u32,
    ) {
        let Some(owner) = self
            .actors_index()
            .players_by_wire
            .get(&echo_wire)
            .and_then(|&ent| self.world.get::<super::PlayerBodyState>(ent))
            .map(|p| p.owner)
        else {
            return;
        };
        let target_body = self
            .actors_index()
            .players_by_wire
            .get(&target_wire)
            .and_then(|&ent| self.world.get::<super::PlayerBodyState>(ent))
            .map(|p| p.body_template)
            .or_else(|| {
                self.actors_index()
                    .by_wire
                    .get(&target_wire)
                    .and_then(|&ent| self.world.get::<super::BotState>(ent))
                    .map(|b| b.bot.spawn.body)
            });
        let Some(target_body) = target_body.filter(|&b| b != 0 && b != original_body) else {
            return;
        };
        let valid_body = self
            .deployable_graphs()
            .is_some_and(|(g, _)| g.entity_body(target_body).is_some());
        if !valid_body {
            return;
        }
        if !self.start_body_duplicate(owner, original_body, tick) {
            return;
        }
        self.insert_pending_duplicate_revert(owner, target_body);
    }

    /// Mercy Resurrect: revive the nearest fallen ally soul anchor (player or
    /// friendly bot) within 5.0m by clearing their respawn timer immediately.
    pub(in crate::game_combat) fn try_resurrect_nearest_ally(
        &mut self,
        healer_wire: u32,
        healer_team: u8,
        healer_pos: Vec3,
        tick: u32,
        now: Duration,
        initiate_range: f64,
    ) -> Option<SoulAnchorComponent> {
        let (anchor_entity, anchor) = self
            .world
            .iter_entities()
            .filter_map(|e| {
                let a = e.get::<SoulAnchorComponent>()?;
                if a.team != healer_team || tick >= a.expires_tick {
                    return None;
                }
                let d = (a.position[0] - healer_pos[0])
                    .hypot(a.position[2] - healer_pos[2])
                    .hypot(a.position[1] - healer_pos[1]);
                (d <= initiate_range).then_some((e.id(), *a, d))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(e, a, _)| (e, a))?;
        self.world.despawn(anchor_entity);
        self.complete_resurrect_anchor(healer_wire, anchor, now);
        Some(anchor)
    }

    /// Begin a resurrect channel with explicit initiate range, tether break, and duration.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::game_combat) fn begin_resurrect_channel(
        &mut self,
        healer_wire: u32,
        healer_team: u8,
        healer_pos: Vec3,
        tick: u32,
        duration_ticks: u32,
        initiate_range: f64,
        max_tether_dist: f64,
    ) -> bool {
        if self.world.iter_entities().any(|e| {
            e.get::<crate::game_combat::ecs_components::ResurrectChannelComponent>()
                .is_some_and(|c| c.healer == healer_wire)
        }) {
            return false;
        }
        let Some((_anchor_entity, anchor)) = self
            .world
            .iter_entities()
            .filter_map(|e| {
                let a = e.get::<SoulAnchorComponent>()?;
                if a.team != healer_team || tick >= a.expires_tick {
                    return None;
                }
                let d = (a.position[0] - healer_pos[0])
                    .hypot(a.position[2] - healer_pos[2])
                    .hypot(a.position[1] - healer_pos[1]);
                (d <= initiate_range).then_some((e.id(), *a, d))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(e, a, _)| (e, a))
        else {
            return false;
        };
        self.world.spawn(
            crate::game_combat::ecs_components::ResurrectChannelComponent {
                healer: healer_wire,
                anchor,
                start_tick: tick,
                end_tick: tick.saturating_add(duration_ticks),
                max_tether_dist,
            },
        );
        true
    }

    pub(in crate::game_combat) fn step_resurrect_channels(&mut self, tick: u32, now: Duration) {
        let channels: Vec<(
            Entity,
            crate::game_combat::ecs_components::ResurrectChannelComponent,
        )> = self
            .world
            .iter_entities()
            .filter_map(|e| {
                e.get::<crate::game_combat::ecs_components::ResurrectChannelComponent>()
                    .copied()
                    .map(|ch| (e.id(), ch))
            })
            .collect();
        if channels.is_empty() {
            return;
        }
        let frame = self
            .spatial()
            .spatial_frame
            .as_ref()
            .map(|(_, f)| Arc::clone(f));
        for (entity, ch) in channels {
            let healer_dead = self.actor_entity_for_wire(ch.healer).is_none_or(|e| {
                self.world.get::<BotState>(e).is_some_and(|b| b.bot.dead)
                    || self
                        .world
                        .get::<PlayerBodyState>(e)
                        .is_some_and(|p| p.vitals().is_some_and(|v| v.death().is_some()))
            });
            let healer_stunned = self.actor_status(ch.healer).is_some_and(|s| {
                s.stunned_until.is_some_and(|t| t > tick)
                    || s.sleep_until.is_some_and(|t| t > tick)
                    || s.hacked_until.is_some_and(|t| t > tick)
            });
            let out_of_range = frame
                .as_deref()
                .and_then(|f| f.actor_pose(ch.healer))
                .is_some_and(|(pos, _)| {
                    let d = (ch.anchor.position[0] - pos[0])
                        .hypot(ch.anchor.position[2] - pos[2])
                        .hypot(ch.anchor.position[1] - pos[1]);
                    d > ch.max_tether_dist
                });
            if healer_dead || healer_stunned || out_of_range {
                self.world.despawn(entity);
                continue;
            }
            if tick >= ch.end_tick {
                self.world.despawn(entity);
                self.complete_resurrect_anchor(ch.healer, ch.anchor, now);
            }
        }
    }

    fn complete_resurrect_anchor(
        &mut self,
        healer_wire: u32,
        anchor: SoulAnchorComponent,
        now: Duration,
    ) {
        if let Some(bot_wire) = anchor.bot {
            if let Ok(Some(state)) = self.state_mut(bot_wire) {
                if state.bot.dead {
                    state.resurrect_pending = Some((anchor.position, state.bot.yaw, healer_wire));
                    state.respawn_at = Some(now);
                }
            }
        } else {
            self.schedule_player_resurrect(anchor.body, anchor.position, now);
        }
        let stale: Vec<Entity> = self
            .world
            .iter_entities()
            .filter_map(|e| {
                let a = e.get::<SoulAnchorComponent>()?;
                (a.body == anchor.body && a.bot == anchor.bot).then_some(e.id())
            })
            .collect();
        for entity in stale {
            self.world.despawn(entity);
        }
    }

    /// Register an active body transform (duplicate) strictly from the
    /// original body's authored StateScript transform contract and live vitals.
    /// Returns `false` if the graph contract or live player vitals are absent.
    pub(in crate::game_combat) fn start_body_duplicate(
        &mut self,
        owner: u32,
        original_body: u64,
        tick: u32,
    ) -> bool {
        let Some((graphs, _)) = self.deployable_graphs() else {
            return false;
        };
        let Some(contract) =
            duplicate::DuplicateTransformContract::from_body(&graphs, original_body)
        else {
            return false;
        };
        let Some((pre_duplicate_hp, pre_duplicate_max_hp)) = self
            .player_body_by_owner(owner)
            .and_then(|s| s.vitals().map(|v| (v.total(), v.maximum())))
        else {
            return false;
        };
        let revert_floor_hp = contract
            .revert_hp_floor_ratio
            .map(|r| pre_duplicate_hp.max(pre_duplicate_max_hp * r))
            .or(Some(pre_duplicate_hp));
        if let Some(scale) = contract.ult_charge_scale {
            if let Some(state) = self.player_body_by_owner_mut(owner) {
                if let Some(rt) = state.runtime.as_deref_mut() {
                    rt.set_ult_charge_scale(scale);
                }
            }
        }
        self.insert_active_duplicate(DuplicateStateComponent {
            owner,
            original_body,
            expires_tick: tick.saturating_add(contract.duration_ticks),
            pre_duplicate_hp,
            ult_charge_scale: contract.ult_charge_scale.unwrap_or(1.0),
            revert_floor_hp,
            revert_invuln_ticks: contract.revert_invuln_ticks,
        });
        true
    }

    pub(in crate::game_combat) fn finish_body_duplicate_revert(
        &mut self,
        owner: u32,
        dup: DuplicateStateComponent,
        tick: u32,
    ) {
        let player_wire = if let Some(state) = self.player_body_by_owner_mut(owner) {
            if let Some(rt) = state.runtime.as_deref_mut() {
                rt.set_ult_charge_scale(1.0);
            }
            if let Some(floor_hp) = dup.revert_floor_hp {
                if let Some(cur) = state.vitals().map(|v| v.total()) {
                    if cur < floor_hp {
                        state.heal(floor_hp - cur);
                    }
                }
            }
            Some(state.id.entity)
        } else {
            None
        };
        if let Some(wire) = player_wire {
            if dup.revert_invuln_ticks > 0 {
                let until = tick.saturating_add(dup.revert_invuln_ticks);
                if let Some(mut entry) = self.actor_status_mut(wire) {
                    entry.invulnerable_until =
                        Some(entry.invulnerable_until.map_or(until, |c| c.max(until)));
                }
            }
        }
        self.insert_pending_duplicate_revert_with_hp(
            owner,
            dup.original_body,
            dup.revert_floor_hp,
            dup.revert_invuln_ticks,
        );
    }

    pub(crate) fn apply_pending_duplicate_revert(
        &mut self,
        body_id: crate::game_replication::BodyId,
        pending: crate::game_combat::PendingDuplicateRevertComponent,
        tick: u32,
    ) {
        if let Some(state) = self.player_body_mut(body_id) {
            if let Some(floor_hp) = pending.revert_floor_hp {
                if let Some(cur) = state.vitals().map(|v| v.total()) {
                    if cur < floor_hp {
                        state.heal(floor_hp - cur);
                    }
                }
            }
            if let Some(rt) = state.runtime.as_deref_mut() {
                rt.set_ult_charge_scale(1.0);
            }
        }
        if pending.revert_invuln_ticks > 0 {
            let until = tick.saturating_add(pending.revert_invuln_ticks);
            if let Some(mut entry) = self.actor_status_mut(body_id.entity) {
                entry.invulnerable_until =
                    Some(entry.invulnerable_until.map_or(until, |c| c.max(until)));
            }
        }
    }

    pub(crate) fn take_pending_duplicate_revert_entry(
        &mut self,
        owner: u32,
    ) -> Option<crate::game_combat::PendingDuplicateRevertComponent> {
        self.remove_pending_duplicate_revert_entry(owner)
    }

    #[cfg(test)]
    pub(crate) fn take_pending_duplicate_revert_with_hp(
        &mut self,
        owner: u32,
    ) -> Option<(u64, Option<f64>)> {
        self.remove_pending_duplicate_revert_with_hp(owner)
    }

    #[cfg(test)]
    pub(crate) fn take_pending_duplicate_revert(&mut self, owner: u32) -> Option<u64> {
        self.remove_pending_duplicate_revert(owner)
    }

    pub(in crate::game_combat) fn drain_deployable_script_requests(
        &mut self,
    ) -> Vec<(u32, Vec<RoomScriptRequest>)> {
        let mut out = Vec::new();
        let pet_entries: Vec<(u32, Entity)> = self
            .actors_index()
            .pet_entities
            .iter()
            .map(|(&w, &e)| (w, e))
            .collect();
        for (wire, entity) in pet_entries {
            let Some(owner) = self.world.get::<RoomPet>(entity).map(|p| p.owner) else {
                continue;
            };
            if let Some(mut outbox) =
                self.world
                    .get_mut::<crate::room_script_world::components::ScriptRequestsOutboxComponent>(
                        entity,
                    )
            {
                let mut reqs = outbox.script_requests.take();
                if !reqs.is_empty() {
                    let sender = super::super::SampledBody { wire, entity };
                    for req in &mut reqs {
                        req.retain_authored_sender(sender);
                    }
                    out.push((owner, reqs));
                }
            }
        }
        let dep_entries: Vec<(u32, Entity)> = self
            .actors_index()
            .deployable_entities
            .iter()
            .map(|(&w, &e)| (w, e))
            .collect();
        for (wire, entity) in dep_entries {
            let Some(owner) = self.world.get::<RoomDeployable>(entity).map(|d| d.owner) else {
                continue;
            };
            if let Some(mut outbox) =
                self.world
                    .get_mut::<crate::room_script_world::components::ScriptRequestsOutboxComponent>(
                        entity,
                    )
            {
                let mut reqs = outbox.script_requests.take();
                if !reqs.is_empty() {
                    let sender = super::super::SampledBody { wire, entity };
                    for req in &mut reqs {
                        req.retain_authored_sender(sender);
                    }
                    out.push((owner, reqs));
                }
            }
        }
        out
    }

    #[cfg(test)]
    pub(crate) fn active_room_pets(&self) -> usize {
        self.actors_index().pet_entities.len()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn active_room_deployables(&self) -> usize {
        self.actors_index().deployable_entities.len()
    }

    #[cfg(test)]
    pub(in crate::game_combat) fn advance_deployables(&mut self, tick: u32) {
        let now =
            Duration::from_secs_f64(f64::from(tick) * crate::game_clock::TICK_PERIOD.as_secs_f64());
        self.advance_deployables_at(tick, now);
    }

    pub(in crate::game_combat) fn advance_deployables_at(&mut self, tick: u32, now: Duration) {
        self.step_status_effects(tick);
        self.step_aura_los_timeouts(tick);
        self.step_burn_zones(tick, now);
        self.advance_scheduled_voices(tick);
        self.advance_progression_and_replay(tick);
        self.step_hero_mechanics(tick, now);
        let frame = self
            .spatial()
            .spatial_frame
            .as_ref()
            .map(|(_, f)| Arc::clone(f));

        // Step active room pets (barriers, turrets, walls, teleporters).
        if !self.actors_index().pet_entities.is_empty() {
            let mut dead_pets = Vec::new();
            let attached_poses: Vec<(u32, Vec3, i32, i32)> = self
                .iter_pets()
                .filter_map(|(id, pet)| {
                    if pet.control_mover.is_some() {
                        return None;
                    }
                    let parent = pet.attach.or_else(|| {
                        if pet.receiver.is_some() && !pet.solid_wall {
                            pet.relative_model_pose
                                .as_ref()
                                .and_then(|m| m.parent.map(|(e, _)| e))
                        } else {
                            None
                        }
                    })?;
                    let (pos, angles) = frame.as_deref()?.actor_pose(parent)?;
                    Some((id, pos, angles[0], angles[1]))
                })
                .collect();
            for (id, pos, yaw, pitch) in attached_poses {
                if let Some(mut pet) = self.pet_mut(id) {
                    pet.position = pos;
                    pet.yaw = yaw;
                    pet.pitch = pitch;
                }
            }
            let pet_pairs: Vec<(u32, Entity)> = self
                .actors_index()
                .pet_entities
                .iter()
                .map(|(&w, &e)| (w, e))
                .collect();
            for (id, entity) in pet_pairs {
                let (mut component_opt, pet_pos, pet_yaw, pet_vitals) = {
                    let Some(mut pet) = self.world.get_mut::<RoomPet>(entity) else {
                        continue;
                    };
                    if pet.control_mover.is_some() {
                        // Temporarily possessed pets are stepped exclusively by
                        // `advance_temporary_control` (command-driven mover + VM).
                        (None, pet.position, pet.yaw, None)
                    } else {
                        let speed = pet.velocity[0].hypot(pet.velocity[2]);
                        let unattached_dome = pet.attach.is_none()
                            && !pet.solid_wall
                            && !pet.hidden_by_script
                            && pet.receiver.is_some()
                            && pet.vitals.as_ref().is_some_and(|v| v.maximum() >= 250.0);
                        if unattached_dome && (speed > 0.1 || pet.velocity[1].abs() > 0.05) {
                            let dt = crate::game_clock::TICK_PERIOD.as_secs_f64();
                            pet.velocity[1] -= 9.8 * dt;
                            let step = [
                                pet.velocity[0] * dt,
                                pet.velocity[1] * dt,
                                pet.velocity[2] * dt,
                            ];
                            let next_y = pet.position[1] + step[1];
                            let grounded = pet.velocity[1] <= 0.0
                                && frame.as_deref().is_some_and(|f| {
                                    let site = Site {
                                        entity: id,
                                        instance: 0,
                                        graph: 0,
                                        node: None,
                                    };
                                    f.ray_cast(
                                        site,
                                        tick,
                                        [pet.position[0], pet.position[1] + 0.5, pet.position[2]],
                                        [0.0, -1.0, 0.0],
                                        (0.5 - step[1]).max(0.55),
                                    )
                                    .flatten()
                                    .is_some()
                                });
                            if grounded {
                                pet.velocity = [0.0; 3];
                                pet.published_movement = true;
                            } else {
                                pet.position[0] += step[0];
                                pet.position[1] = next_y;
                                pet.position[2] += step[2];
                                pet.velocity[0] *= 0.98;
                                pet.velocity[2] *= 0.98;
                                pet.published_movement = true;
                            }
                        } else if unattached_dome
                            && pet.velocity == [0.0; 3]
                            && pet.charge_ticks == 0
                        {
                            // Trigger gravity for mid-air Barrier Projector domes spawned with zero velocity.
                            let airborne = frame.as_deref().is_some_and(|f| {
                                let site = Site {
                                    entity: id,
                                    instance: 0,
                                    graph: 0,
                                    node: None,
                                };
                                f.ray_cast(
                                    site,
                                    tick,
                                    [pet.position[0], pet.position[1] + 0.2, pet.position[2]],
                                    [0.0, -1.0, 0.0],
                                    0.35,
                                )
                                .flatten()
                                .is_none()
                            });
                            if airborne {
                                let dt = crate::game_clock::TICK_PERIOD.as_secs_f64();
                                pet.velocity[1] = -9.8 * dt;
                            }
                        } else if speed > 0.1 {
                            let dt = crate::game_clock::TICK_PERIOD.as_secs_f64();
                            let step = [
                                pet.velocity[0] * dt,
                                pet.velocity[1] * dt,
                                pet.velocity[2] * dt,
                            ];
                            let step_len = step[0].hypot(step[1]).hypot(step[2]);
                            let blocked = step_len > 1e-4
                                && frame.as_deref().is_some_and(|f| {
                                    let origin =
                                        [pet.position[0], pet.position[1] + 0.9, pet.position[2]];
                                    let dir = [
                                        step[0] / step_len,
                                        step[1] / step_len,
                                        step[2] / step_len,
                                    ];
                                    let site = Site {
                                        entity: id,
                                        instance: 0,
                                        graph: 0,
                                        node: None,
                                    };
                                    f.ray_cast(site, tick, origin, dir, step_len + 0.7)
                                        .flatten()
                                        .is_some()
                                });
                            if blocked {
                                pet.velocity = [0.0; 3];
                            } else {
                                pet.position[0] += step[0];
                                pet.position[1] += step[1];
                                pet.position[2] += step[2];
                                pet.velocity[0] *= 0.97;
                                pet.velocity[2] *= 0.97;
                                if let Some(floor_hit) = frame.as_deref().and_then(|f| {
                                    let site = Site {
                                        entity: id,
                                        instance: 0,
                                        graph: 0,
                                        node: None,
                                    };
                                    f.ray_cast(
                                        site,
                                        tick,
                                        [pet.position[0], pet.position[1] + 0.5, pet.position[2]],
                                        [0.0, -1.0, 0.0],
                                        1.0,
                                    )
                                    .flatten()
                                }) {
                                    let floor_y = pet.position[1] + 0.5 - floor_hit.distance;
                                    if pet.position[1] <= floor_y + 0.02 {
                                        pet.position[1] = floor_y;
                                        pet.velocity[1] = 0.0;
                                    } else {
                                        pet.velocity[1] -= 9.81 * dt;
                                    }
                                } else {
                                    pet.velocity[1] -= 9.81 * dt;
                                }
                                pet.published_movement = true;
                            }
                        }
                        (
                            pet.component.take(),
                            pet.position,
                            pet.yaw,
                            pet.vitals.clone(),
                        )
                    }
                };
                if let Some(mut component) = component_opt.take() {
                    let graphs = self.deployable_graphs().map(|(graphs, _)| graphs);
                    if let Some(mut env) = self
                    .world
                    .get_resource_mut::<crate::room_script_world::components::ScriptEnvResource>(
                ) {
                    env.frame = tick;
                    env.spatial_frame = frame.clone();
                }
                    if let Some(mut pose) =
                        self.world
                            .get_mut::<crate::room_script_world::components::ScriptPoseComponent>(
                                entity,
                            )
                    {
                        pose.position = pet_pos;
                        pose.movement.yaw = pet_yaw;
                    }
                    if let Some(vitals) = pet_vitals.as_ref().filter(|v| v.maximum() > 0.0) {
                        if let Some(mut sv) = self
                            .world
                            .get_mut::<crate::room_script_world::components::ScriptVitalsComponent>(
                                entity,
                            )
                        {
                            sv.vitals = vitals.clone();
                        }
                    }
                    let mut host =
                        crate::room_script_world::RoomScriptWorld::new(&mut self.world, entity);
                    let adv = component.advance_unposed(tick, false, &mut host);
                    if adv.is_ok() {
                        let pose_update = graphs.as_deref().and_then(|graphs| {
                            pet_model_attachment::evaluate_pet_script_controls(
                                &component, graphs, &mut host,
                            )
                        });
                        if let Some(shots) = component.take_reported_shots() {
                            if !shots.is_empty() {
                                queue_deployable_volley_hits(&component, &mut host, &shots, tick);
                            }
                        }
                        if let Some(mut pet) = self.world.get_mut::<RoomPet>(entity) {
                            if let Some((hidden, rel_pose, pos_override, yaw_override)) =
                                pose_update
                            {
                                pet.observe_script_hidden(hidden);
                                let forbids_parent = resolve_entity_create_components(
                                    graphs.as_deref(),
                                    pet.definition,
                                )
                                .forbids_parent_attachment();
                                let rel_pose = if forbids_parent {
                                    rel_pose.filter(|m| m.parent.is_none())
                                } else {
                                    rel_pose
                                };
                                if pet.relative_model_pose != rel_pose {
                                    pet.relative_model_pose = rel_pose;
                                    pet.published_movement = true;
                                }
                                if let Some(p) = pos_override {
                                    if pet.attach.is_none() {
                                        if pet.receiver.is_some()
                                            && !pet.solid_wall
                                            && pet
                                                .vitals
                                                .as_ref()
                                                .is_some_and(|v| v.maximum() >= 200.0)
                                            && pet
                                                .relative_model_pose
                                                .as_ref()
                                                .is_some_and(|m| m.parent.is_some())
                                        {
                                            let rad = f64::from(yaw_override.unwrap_or(pet.yaw))
                                                * std::f64::consts::TAU
                                                / 65_536.0;
                                            let (sy, cy) = rad.sin_cos();
                                            pet.position = [p[0] + sy * 1.0, p[1], p[2] + cy * 1.0];
                                        } else {
                                            pet.position = p;
                                        }
                                        pet.published_movement = true;
                                    }
                                }
                                if let Some(y) = yaw_override {
                                    pet.yaw = y;
                                }
                            }
                            pet.component = Some(component);
                        }
                    }
                }
                let script_dead = self
                    .world
                    .get::<crate::room_script_world::components::ScriptSubjectComponent>(entity)
                    .is_some_and(|s| s.dead);
                let synced_vitals = self
                    .world
                    .get::<crate::room_script_world::components::ScriptVitalsComponent>(entity)
                    .map(|sv| sv.vitals.clone());
                let health_info = self.world.get_mut::<RoomPet>(entity).and_then(|mut pet| {
                    if let Some(sv) = synced_vitals {
                        if sv.maximum() > 0.0
                            && pet.vitals.as_ref().is_none_or(|existing| existing != &sv)
                        {
                            pet.vitals = Some(sv);
                        }
                    }
                    let wire_vitals = pet.create_components.1;
                    pet.vitals.as_mut().map(|vitals| {
                        (
                            vitals.clone(),
                            take_entity_health(id, vitals, wire_vitals),
                            vitals.death().is_some(),
                        )
                    })
                });
                if let Some((latest_vitals, health_update, died)) = health_info {
                    if latest_vitals.maximum() > 0.0 {
                        if let Some(mut sv) = self
                            .world
                            .get_mut::<crate::room_script_world::components::ScriptVitalsComponent>(
                                entity,
                            )
                        {
                            sv.vitals = latest_vitals.clone();
                        }
                        if let Some(mut comp) = self
                            .world
                            .get_mut::<RoomPet>(entity)
                            .and_then(|mut p| p.component.take())
                        {
                            let mut host = crate::room_script_world::RoomScriptWorld::new(
                                &mut self.world,
                                entity,
                            );
                            let mut diags: Vec<String> = Vec::new();
                            for (var, val) in [
                                (crate::script_init::OWNER_HEALTH, latest_vitals.total()),
                                (crate::script_init::HUD_HEALTH, latest_vitals.total()),
                                (
                                    crate::script_init::ENTITY_MAX_HEALTH,
                                    latest_vitals.maximum(),
                                ),
                            ] {
                                if let Err(err) = comp.set_entity_variable(
                                    var,
                                    crate::script_wire::Value::Float(val),
                                    &mut host,
                                ) {
                                    diags.push(format!("pet var {var}: {err}"));
                                }
                            }
                            if let Some(mut p) = self.world.get_mut::<RoomPet>(entity) {
                                p.component = Some(comp);
                            }
                            for msg in diags {
                                self.record_diagnostic(msg);
                            }
                        }
                    }
                    self.events_mut().scripted_health.extend(health_update);
                    if died || script_dead {
                        dead_pets.push(id);
                    }
                } else if script_dead {
                    dead_pets.push(id);
                }
            }
            for id in dead_pets {
                self.despawn_room_pet(id);
            }
        }
        if let Err(err) =
            self.sync_dynamic_wall_contacts(crate::game_clock::TICK_PERIOD.as_secs_f64())
        {
            self.record_diagnostic(format!("sync_dynamic_wall_contacts: {err}"));
        }

        if self.actors_index().deployable_entities.is_empty() {
            return;
        }
        let graphs_and_codecs = self
            .config()
            .script_graphs
            .as_ref()
            .map(|(g, _)| Arc::clone(g))
            .zip(self.config().script_codecs.as_ref().map(Arc::clone))
            .or_else(|| {
                self.config()
                    .stock_bots
                    .as_ref()
                    .map(|c| (Arc::clone(&c.graphs), Arc::clone(&c.codecs)))
            });
        let encoder = graphs_and_codecs.as_ref().map(|(graphs, codecs)| {
            crate::script_snapshot_wire::SnapshotEncoder::new(graphs, codecs)
        });
        let mut expired = Vec::new();
        let dep_pairs: Vec<(u32, Entity)> = self
            .actors_index()
            .deployable_entities
            .iter()
            .map(|(&w, &e)| (w, e))
            .collect();
        let mut sentry_shots = Vec::new();
        for (id, entity) in dep_pairs {
            let (mut component_opt, dep_pos, mut dep_yaw, dep_vitals) = self
                .world
                .get_mut::<RoomDeployable>(entity)
                .map_or((None, [0.0; 3], 0, None), |mut d| {
                    (d.component.take(), d.position, d.yaw, d.vitals.clone())
                });
            if let Some(mut component) = component_opt.take() {
                let sentry = graphs_and_codecs
                    .as_ref()
                    .zip(frame.as_deref())
                    .zip(self.world.get::<RoomDeployable>(entity))
                    .filter(|(((graphs, _), _), dep)| sentry::is_sentry(graphs, dep.definition))
                    .map(|((_, frame), dep)| {
                        let source = sentry::Source {
                            entity: id,
                            owner: dep.owner,
                            team: dep.team,
                        };
                        (source, self.sentry_aim(frame, tick, source, dep_pos))
                    });
                if let Some((_, Some(aim))) = sentry {
                    dep_yaw = aim.yaw;
                    if let Some(mut dep) = self.world.get_mut::<RoomDeployable>(entity) {
                        dep.yaw = aim.yaw;
                    }
                    self.world
                        .entity_mut(entity)
                        .insert(sentry::SentryHeading(aim));
                }
                if let Some(mut env) = self
                    .world
                    .get_resource_mut::<crate::room_script_world::components::ScriptEnvResource>(
                ) {
                    env.frame = tick;
                    env.spatial_frame = frame.clone();
                }
                if let Some(mut pose) = self
                    .world
                    .get_mut::<crate::room_script_world::components::ScriptPoseComponent>(
                    entity,
                ) {
                    pose.position = dep_pos;
                    pose.movement.yaw = dep_yaw;
                }
                if let Some(vitals) = dep_vitals.as_ref().filter(|v| v.maximum() > 0.0) {
                    if let Some(mut sv) =
                        self.world
                            .get_mut::<crate::room_script_world::components::ScriptVitalsComponent>(
                                entity,
                            )
                    {
                        sv.vitals = vitals.clone();
                    }
                }
                let mut host =
                    crate::room_script_world::RoomScriptWorld::new(&mut self.world, entity);
                let adv = match sentry {
                    Some((_, aim)) => {
                        component.advance_command(sentry::command(tick, dep_yaw, aim), &mut host)
                    }
                    None => component.advance_unposed(tick, false, &mut host).map(drop),
                };
                if adv.is_ok() {
                    if let Some(shots) = component
                        .take_reported_shots()
                        .filter(|shots| !shots.is_empty())
                    {
                        match (sentry, &graphs_and_codecs) {
                            (Some((source, Some(aim))), Some((graphs, codecs))) => {
                                sentry_shots.extend(sentry::shots(
                                    &component, &mut host, graphs, codecs, shots, source, aim,
                                ));
                            }
                            (Some(_), _) => {}
                            _ => queue_deployable_volley_hits(&component, &mut host, &shots, tick),
                        }
                    }
                }
                if let Some(mut deployable) = self.world.get_mut::<RoomDeployable>(entity) {
                    deployable.component = Some(component);
                }
            }
            let subject_entity = self
                .world
                .get::<crate::room_script_world::components::ScriptSubjectComponent>(entity)
                .map(|s| s.entity);
            let graphs_ref = graphs_and_codecs.as_ref().map(|(g, _)| g.as_ref());
            if let Some(mut dep) = self.world.get_mut::<RoomDeployable>(entity) {
                dep.advance_script_motion(
                    frame.as_deref(),
                    graphs_ref,
                    subject_entity,
                    tick,
                    crate::game_clock::TICK_PERIOD.as_secs_f64(),
                );
            }
            use crate::room_script_world::components::{
                ScriptSubjectComponent as Subject, ScriptVitalsComponent as Vitals,
            };
            let script_dead = self.world.get::<Subject>(entity).is_some_and(|s| s.dead);
            let synced_vitals = self.world.get::<Vitals>(entity).map(|sv| sv.vitals.clone());
            let Some(mut deployable) = self.world.get_mut::<RoomDeployable>(entity) else {
                continue;
            };
            let deployable = &mut *deployable;
            if let Some(sv) = synced_vitals {
                if sv.maximum() > 0.0 && deployable.vitals.as_ref() != Some(&sv) {
                    deployable.vitals = Some(sv);
                }
            }
            if let (Some(effects), Some(encoder)) = (&deployable.armed_effects, &encoder) {
                if deployable.observer_baseline.is_none()
                    && tick.saturating_sub(deployable.spawned_tick) >= effects.ticks
                    && effects.enabled(deployable.component.as_ref().and_then(Component::snapshot))
                {
                    let snapshot = effects.snapshot(id);
                    if let Ok(payload) = encoder.full(&snapshot) {
                        deployable.observer_baseline =
                            Some(crate::script_snapshot_wire::StaticSceneBaseline {
                                snapshot,
                                payload,
                            });
                    }
                }
            }
            let wire_vitals = deployable.create_components.1;
            let health_update = deployable
                .vitals
                .as_mut()
                .and_then(|vitals| take_entity_health(id, vitals, wire_vitals));
            let is_expired = script_dead || deployable.is_expired(tick);
            self.events_mut().scripted_health.extend(health_update);
            if is_expired {
                expired.push(id);
            }
        }
        if let Some(frame) = frame.as_deref().filter(|_| !sentry_shots.is_empty()) {
            self.settle_sentry_shots(frame, sentry_shots, tick, now);
        }
        for id in expired {
            if self.remove_deployable_entity(id).is_some() {
                Arc::make_mut(&mut self.actors_index_mut().retired_entity_ids).insert(id);
                self.events_mut().retired_enemies.push(id);
            }
        }
    }
}
