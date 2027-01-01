use std::{collections::BTreeSet, sync::Arc, time::Duration};

use orpheus_collision::{
    contact_hull::box_hull,
    contact_math::ContactFrame,
    contact_world::{ContactWorld, StaticGeometry, StaticShape},
};

use super::{
    BarrierProbeEntry, PlayerBodyState, RoomSimulation, Vec3, receivers, take_entity_health,
};
use crate::{game_combat::CombatError, vitals::Death};

type SolidWallEntry = (u32, [f64; 3], i32, [f32; 3], f64);

/// Dynamic convex-box solid-wall layer composed on top of the active room `ContactWorld`.
pub(in crate::game_combat) struct DynamicWallContacts {
    layer: Arc<ContactWorld>,
    base_ptr: usize,
    walls: Vec<SolidWallEntry>,
}

impl DynamicWallContacts {
    pub(in crate::game_combat) fn layer(&self) -> &Arc<ContactWorld> {
        &self.layer
    }
}

fn actor_inside_oriented_wall(
    actor_feet: [f64; 3],
    actor_radius: f64,
    wall_pos: [f64; 3],
    wall_yaw: i32,
    half_extents: [f32; 3],
    center_y: f64,
) -> Option<f64> {
    let wall_bottom = wall_pos[1] + center_y - f64::from(half_extents[1]);
    let wall_top = wall_pos[1] + center_y + f64::from(half_extents[1]);
    if actor_feet[1] < wall_bottom - 0.05 || actor_feet[1] >= wall_top {
        return None;
    }
    let dx = actor_feet[0] - wall_pos[0];
    let dz = actor_feet[2] - wall_pos[2];
    let angle = f64::from(wall_yaw) * std::f64::consts::TAU / 65_536.0;
    let (sin_y, cos_y) = angle.sin_cos();
    let local_x = dx * cos_y + dz * sin_y;
    let local_z = -dx * sin_y + dz * cos_y;
    (local_x.abs() <= f64::from(half_extents[0]) + actor_radius
        && local_z.abs() <= f64::from(half_extents[2]) + actor_radius)
        .then_some(wall_top)
}

impl RoomSimulation {
    /// Count all living solid-wall structures (e.g. Mei Ice Wall pillars).
    #[cfg(test)]
    pub(in crate::game_combat) fn living_solid_wall_count(&self) -> usize {
        self.iter_pets()
            .filter(|(_, pet)| {
                pet.solid_wall && pet.vitals.as_ref().is_none_or(|v| v.death().is_none())
            })
            .count()
    }

    /// Synchronize all living `solid_wall` `RoomPet`s into the active `ContactWorld`
    /// layer as convex box `StaticGeometry::Hull` shapes, carrying any live player
    /// caught inside a newly spawned pillar upward against the previous world so
    /// ceilings stop the lift naturally.
    pub(in crate::game_combat) fn sync_dynamic_wall_contacts(
        &mut self,
        dt: f64,
    ) -> Result<(), CombatError> {
        let mut walls: Vec<SolidWallEntry> = Vec::new();
        for (wire, pet) in self.iter_pets() {
            if pet.solid_wall && pet.vitals.as_ref().is_none_or(|v| v.death().is_none()) {
                let (half_extents, center_y) = pet.solid_wall_bounds.ok_or_else(|| {
                    CombatError::ObjectiveContacts(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!(
                            "solid_wall pet 0x{wire:08x} (def 0x{:016x}) missing CASC solid_wall_bounds",
                            pet.definition
                        ),
                    ))
                })?;
                walls.push((wire, pet.position, pet.yaw, half_extents, center_y));
            }
        }

        if walls.is_empty() && self.services().dynamic_wall_contacts.is_none() {
            return Ok(());
        }

        let base_world = self
            .services()
            .payload_contacts
            .as_ref()
            .map(|c| Arc::clone(c.world()))
            .or_else(|| self.services().base_contacts.clone());

        let Some(base_world) = (match base_world {
            Some(world) => Some(world),
            None if !walls.is_empty() => {
                Some(Arc::new(ContactWorld::new(Vec::new()).map_err(|e| {
                    CombatError::ObjectiveContacts(std::io::Error::other(e))
                })?))
            }
            None => None,
        }) else {
            return Ok(());
        };

        if walls.is_empty() {
            let player_entities: Vec<_> = self
                .actors_index()
                .players_by_wire
                .values()
                .copied()
                .collect();
            for entity in player_entities {
                if let Some(mut player) = self.world.get_mut::<PlayerBodyState>(entity) {
                    player.mover.set_contact_layer(Arc::clone(&base_world));
                }
            }
            let bot_entities: Vec<_> = self.actors_index().by_wire.values().copied().collect();
            for entity in bot_entities {
                if let Some(mut state) = self.world.get_mut::<crate::game_combat::BotState>(entity)
                {
                    state.bot.set_contact_layer(Arc::clone(&base_world));
                }
            }
            self.services_mut().dynamic_wall_contacts = None;
            return Ok(());
        }

        let base_ptr = Arc::as_ptr(&base_world) as usize;
        if let Some(existing) = self.services().dynamic_wall_contacts.as_ref() {
            if existing.base_ptr == base_ptr && existing.walls == walls {
                return Ok(());
            }
        }

        let prev_layer = self
            .services()
            .dynamic_wall_contacts
            .as_ref()
            .map(|c| Arc::clone(&c.layer))
            .unwrap_or_else(|| Arc::clone(&base_world));
        let prev_wires: BTreeSet<u32> = self
            .services()
            .dynamic_wall_contacts
            .as_ref()
            .map(|c| c.walls.iter().map(|&(w, _, _, _, _)| w).collect())
            .unwrap_or_default();

        let mut shapes = Vec::with_capacity(walls.len());
        for &(_, pos, yaw, half_extents, center_y) in &walls {
            let half_angle = (f64::from(yaw) * std::f64::consts::TAU / 65_536.0) * 0.5;
            let (sin_h, cos_h) = half_angle.sin_cos();
            let frame = ContactFrame {
                translation: [pos[0] as f32, (pos[1] + center_y) as f32, pos[2] as f32],
                rotation: [0.0, sin_h as f32, 0.0, cos_h as f32],
            };
            let hull = box_hull(half_extents, orpheus_physics::surface_mask::MOVER_CATEGORY);
            shapes.push(
                StaticShape::new(StaticGeometry::Hull(Arc::new(hull)), Some(frame))
                    .map_err(|e| CombatError::ObjectiveContacts(std::io::Error::other(e)))?,
            );
        }
        let new_world = Arc::new(
            ContactWorld::with_layer(Arc::clone(&base_world), shapes)
                .map_err(|e| CombatError::ObjectiveContacts(std::io::Error::other(e)))?,
        );

        let newly_spawned: Vec<([f64; 3], i32, [f32; 3], f64)> = walls
            .iter()
            .filter(|(wire, _, _, _, _)| !prev_wires.contains(wire))
            .map(|&(_, pos, yaw, half_extents, center_y)| (pos, yaw, half_extents, center_y))
            .collect();

        let player_entities: Vec<_> = self
            .actors_index()
            .players_by_wire
            .values()
            .copied()
            .collect();
        for entity in player_entities {
            if let Some(mut player) = self.world.get_mut::<PlayerBodyState>(entity) {
                let feet = player.mover.pose().position;
                let (_, radius) = player.mover.capsule();
                let mut best_lift: Option<f64> = None;
                for &(wall_pos, wall_yaw, half_extents, center_y) in &newly_spawned {
                    if let Some(wall_top) = actor_inside_oriented_wall(
                        feet,
                        radius,
                        wall_pos,
                        wall_yaw,
                        half_extents,
                        center_y,
                    ) {
                        if best_lift.is_none_or(|prev| wall_top > prev) {
                            best_lift = Some(wall_top);
                        }
                    }
                }
                if let Some(top) = best_lift {
                    player
                        .mover
                        .set_room_contacts(
                            Arc::clone(&new_world),
                            Some(([0.0, top - feet[1], 0.0], &prev_layer)),
                            dt,
                        )
                        .map_err(|e| CombatError::ObjectiveContacts(std::io::Error::other(e)))?;
                } else {
                    player.mover.set_contact_layer(Arc::clone(&new_world));
                }
            }
        }

        let bot_entities: Vec<_> = self.actors_index().by_wire.values().copied().collect();
        for entity in bot_entities {
            if let Some(mut state) = self.world.get_mut::<crate::game_combat::BotState>(entity) {
                let feet = state.bot.position;
                let radius = state.bot.collision_radius();
                let mut best_lift: Option<f64> = None;
                for &(wall_pos, wall_yaw, half_extents, center_y) in &newly_spawned {
                    if let Some(wall_top) = actor_inside_oriented_wall(
                        feet,
                        radius,
                        wall_pos,
                        wall_yaw,
                        half_extents,
                        center_y,
                    ) {
                        if best_lift.is_none_or(|prev| wall_top > prev) {
                            best_lift = Some(wall_top);
                        }
                    }
                }
                let carry = best_lift.map(|top| ([0.0, top - feet[1], 0.0], &prev_layer));
                state
                    .bot
                    .carry_on_contact_layer(Arc::clone(&new_world), carry, dt)
                    .map_err(|e| CombatError::ObjectiveContacts(std::io::Error::other(e)))?;
            }
        }

        self.services_mut().dynamic_wall_contacts = Some(DynamicWallContacts {
            layer: new_world,
            base_ptr,
            walls,
        });
        Ok(())
    }

    /// Whether any barrier-probe target exists: pets, indexed deployables or
    /// live deployed actors (deployed actors keep their own identity range
    /// and component, outside the two indices). The hitscan and projectile
    /// paths skip the barrier probe when this is false, so a live mine must
    /// be visible here or hostile bullets pass straight through it.
    pub(in crate::game_combat) fn has_barrier_probe_targets(&self) -> bool {
        !self.actors_index().pet_entities.is_empty()
            || !self.actors_index().deployable_entities.is_empty()
            || !crate::game_combat::mine_room::live_mine_wires(&self.world).is_empty()
    }

    pub(in crate::game_combat) fn barrier_probe_entries(&self) -> Vec<BarrierProbeEntry> {
        let mut out = Vec::with_capacity(
            self.actors_index().pet_entities.len() + self.actors_index().deployable_entities.len(),
        );
        for (wire, mine) in crate::game_combat::mine_room::live_mine_probes(&self.world) {
            out.push(BarrierProbeEntry {
                wire,
                definition: 0,
                is_pet: false,
                team: mine.team,
                // Intercept class, not the authored solid flag: the mine is
                // hurt (and intercepts the ray) only under the hostility
                // rule, so an allied or own ray passes it untouched.
                solid_wall: false,
                attached_barrier: false,
                has_proximity: false,
                max_health: 0.0,
                position: mine.position,
                yaw: mine.yaw,
                pitch: mine.pitch,
                local_offset: None,
                receiver: Some(mine.receiver),
            });
        }
        let seen_mine: Vec<u32> = out.iter().map(|entry| entry.wire).collect();
        for (wire, pet) in self.iter_pets() {
            if seen_mine.contains(&wire) {
                continue;
            }
            let Some(vitals) = pet.vitals.as_ref() else {
                continue;
            };
            if vitals.death().is_some() || pet.hidden_by_script {
                continue;
            }
            out.push(BarrierProbeEntry {
                wire,
                definition: pet.definition,
                is_pet: true,
                team: pet.team,
                solid_wall: pet.solid_wall,
                attached_barrier: pet.attach.is_some() && vitals.maximum() >= 200.0,
                has_proximity: false,
                max_health: vitals.maximum(),
                position: pet.position,
                yaw: pet.yaw,
                pitch: pet.pitch,
                local_offset: pet.local_offset,
                receiver: pet.receiver.clone(),
            });
        }
        for (wire, dep) in self.iter_deployables() {
            if seen_mine.contains(&wire) {
                continue;
            }
            let Some(vitals) = dep.vitals.as_ref() else {
                continue;
            };
            if vitals.death().is_some() {
                continue;
            }
            out.push(BarrierProbeEntry {
                wire,
                definition: dep.definition,
                is_pet: false,
                team: dep.team,
                solid_wall: false,
                attached_barrier: false,
                has_proximity: dep.proximity.is_some(),
                max_health: vitals.maximum(),
                position: dep.position,
                yaw: dep.yaw,
                pitch: 0,
                local_offset: None,
                receiver: dep.receiver.clone(),
            });
        }
        // Treat stationary invulnerable players (e.g. Mei Cryo-Freeze) as solid LOS blockers
        // so allies behind them are shielded from AoE/explosions such as D.Va Self-Destruct.
        for (&wire, &entity) in &self.actors_index().players_by_wire {
            let Some(player) = self
                .world
                .get::<crate::game_combat::player::PlayerBodyState>(entity)
            else {
                continue;
            };
            if !player.alive() {
                continue;
            }
            let invuln = player.runtime.as_ref().is_some_and(|r| {
                r.target_tags()
                    .presence(crate::game_combat::health::INVULNERABLE_TAG)
                    == Some(true)
            });
            if !invuln {
                continue;
            }
            let pose = player.mover.pose();
            if pose.velocity[0].hypot(pose.velocity[2]) > 0.5 {
                continue;
            }
            out.push(BarrierProbeEntry {
                wire,
                definition: 0,
                is_pet: true,
                team: player.team,
                solid_wall: true,
                attached_barrier: false,
                has_proximity: false,
                max_health: f64::MAX,
                position: pose.position,
                yaw: pose.yaw,
                pitch: 0,
                local_offset: None,
                receiver: None,
            });
        }
        out
    }

    pub(crate) fn probe_barrier_ray(
        &self,
        attacker_team: Option<u8>,
        ffa: bool,
        origin: Vec3,
        direction: Vec3,
        max_dist: f64,
    ) -> Option<(u32, bool, f64, Vec3)> {
        let entries = self.barrier_probe_entries();
        Self::probe_barrier_ray_entries(&entries, attacker_team, ffa, origin, direction, max_dist)
    }

    pub(in crate::game_combat) fn probe_barrier_ray_entries(
        entries: &[BarrierProbeEntry],
        attacker_team: Option<u8>,
        ffa: bool,
        origin: Vec3,
        direction: Vec3,
        max_dist: f64,
    ) -> Option<(u32, bool, f64, Vec3)> {
        Self::probe_barrier_ray_entries_matching(entries, origin, direction, max_dist, |entry| {
            entry.solid_wall || ffa || attacker_team != Some(entry.team)
        })
    }

    pub(in crate::game_combat) fn probe_barrier_ray_entries_matching(
        entries: &[BarrierProbeEntry],
        origin: Vec3,
        direction: Vec3,
        max_dist: f64,
        mut admits: impl FnMut(&BarrierProbeEntry) -> bool,
    ) -> Option<(u32, bool, f64, Vec3)> {
        if max_dist <= 0.0 || !max_dist.is_finite() {
            return None;
        }
        let mut best: Option<(u32, bool, f64, Vec3)> = None;
        for entry in entries {
            if !admits(entry) {
                continue;
            }
            let hit = if let Some(receiver) = &entry.receiver {
                if !receiver.policy.has_default_response() {
                    continue;
                }
                let position = if entry.is_pet && entry.attached_barrier {
                    receivers::attached_origin(
                        entry.position,
                        entry.yaw,
                        entry.local_offset.unwrap_or([0.0; 3]),
                    )
                } else {
                    entry.position
                };
                receiver.cast(
                    position,
                    entry.yaw,
                    entry.pitch,
                    origin,
                    direction,
                    max_dist,
                )
            } else if entry.is_pet && entry.attached_barrier {
                // Oriented barrier panel in front of the owner (e.g. Reinhardt / Brigitte shields).
                let yaw = f64::from(entry.yaw) * std::f64::consts::TAU / 65_536.0;
                let (sin_y, cos_y) = yaw.sin_cos();
                let fwd = [sin_y, 0.0, cos_y];
                let right = [cos_y, 0.0, -sin_y];
                let offset = entry.local_offset.unwrap_or([0.0, 1.15, 1.1]);
                let fwd_dist = offset[2].max(0.85);
                let center = [
                    entry.position[0] + right[0] * offset[0] + fwd[0] * fwd_dist,
                    entry.position[1] + offset[1],
                    entry.position[2] + right[2] * offset[0] + fwd[2] * fwd_dist,
                ];
                let (half_w, half_h) = if entry.max_health >= 800.0 {
                    (2.8, 1.65)
                } else {
                    (0.95, 1.15)
                };
                let denom = direction[0] * fwd[0] + direction[2] * fwd[2];
                if denom.abs() > 1e-5 {
                    let t = ((center[0] - origin[0]) * fwd[0] + (center[2] - origin[2]) * fwd[2])
                        / denom;
                    if t >= 0.0 && t <= max_dist {
                        let p = [
                            origin[0] + direction[0] * t,
                            origin[1] + direction[1] * t,
                            origin[2] + direction[2] * t,
                        ];
                        let dx = p[0] - center[0];
                        let dy = p[1] - center[1];
                        let dz = p[2] - center[2];
                        let along_r = dx * right[0] + dz * right[2];
                        if along_r.abs() <= half_w && dy.abs() <= half_h {
                            let normal = if denom < 0.0 {
                                fwd
                            } else {
                                [-fwd[0], 0.0, -fwd[2]]
                            };
                            Some((t, normal))
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else if entry.is_pet {
                let (radius, height): (f64, f64) = if entry.solid_wall {
                    (0.78, 3.4)
                } else if entry.max_health >= 250.0 {
                    (1.9, 2.5)
                } else {
                    (0.65, 1.4)
                };
                let bottom = [
                    entry.position[0],
                    entry.position[1] + radius.min(0.6),
                    entry.position[2],
                ];
                let top = [
                    entry.position[0],
                    entry.position[1] + height,
                    entry.position[2],
                ];
                crate::static_ray::capsule_entry_distance(
                    origin, direction, max_dist, bottom, top, radius,
                )
                .map(|dist| {
                    let hit_pt = crate::static_ray::along(origin, direction, dist);
                    let nx = hit_pt[0] - entry.position[0];
                    let nz = hit_pt[2] - entry.position[2];
                    let nlen = nx.hypot(nz).max(1e-5);
                    (dist, [nx / nlen, 0.0, nz / nlen])
                })
            } else {
                let (radius, bottom_y, height) = if entry.has_proximity {
                    (0.28, 0.0, 0.35)
                } else if entry.max_health >= 250.0 {
                    (1.6, 0.3, 2.3)
                } else {
                    (0.55, 0.3, 1.1)
                };
                let bottom = [
                    entry.position[0],
                    entry.position[1] + bottom_y,
                    entry.position[2],
                ];
                let top = [
                    entry.position[0],
                    entry.position[1] + height,
                    entry.position[2],
                ];
                crate::static_ray::capsule_entry_distance(
                    origin, direction, max_dist, bottom, top, radius,
                )
                .map(|dist| {
                    let hit_pt = crate::static_ray::along(origin, direction, dist);
                    let nx = hit_pt[0] - entry.position[0];
                    let nz = hit_pt[2] - entry.position[2];
                    let nlen = nx.hypot(nz).max(1e-5);
                    (dist, [nx / nlen, 0.0, nz / nlen])
                })
            };
            if let Some((dist, normal)) = hit {
                if best.is_none_or(|(_, _, prev, _)| dist < prev) {
                    best = Some((entry.wire, entry.is_pet, dist, normal));
                }
            }
        }
        best
    }

    pub(crate) fn damage_barrier_or_deployable(
        &mut self,
        wire: u32,
        is_pet: bool,
        damage: f64,
        source: u32,
        tick: u32,
        now: Duration,
    ) -> f64 {
        self.damage_barrier_or_deployable_with_options(
            wire,
            is_pet,
            damage,
            source,
            tick,
            now,
            &crate::script_init::HitTags::EMPTY,
            crate::vitals::ArmorRule::Standard,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::game_combat) fn damage_barrier_or_deployable_with_options(
        &mut self,
        wire: u32,
        is_pet: bool,
        damage: f64,
        source: u32,
        tick: u32,
        now: Duration,
        tags: &crate::script_init::HitTags,
        armor_rule: crate::vitals::ArmorRule,
    ) -> f64 {
        if damage <= 0.0 || !damage.is_finite() {
            return 0.0;
        }
        let death = Death {
            time: now.as_secs_f64(),
            frame: tick,
            killer: source,
        };
        let source_team = self.actor_team(source);
        let ffa = self.config().free_for_all;
        if crate::game_combat::mine_room::mine_is_live(&self.world, wire) {
            // Deployed actors own their ECS health pool and the authored
            // end-state binding; their terminal lifecycle is recorded by
            // `damage_mine_ecs`, not the generic prop bookkeeping. All
            // three channels reach here with the source's outgoing damage
            // modifiers already applied (hitscan/blast call sites), so the
            // mine pool sees the same barrier-admitted amount every other
            // prop does.
            return crate::game_combat::mine_room::damage_mine_ecs(
                &mut self.world,
                wire,
                damage,
                source,
                source_team,
                ffa,
                death,
            );
        }
        let mut diag: Option<String> = None;
        let options = crate::vitals::DamageOptions {
            armor_rule,
            health_floor: None,
        };
        let applied = if is_pet {
            self.pet_mut(wire).and_then(|mut pet| {
                let owner = pet.owner;
                let is_barrier = pet.is_barrier;
                let position = pet.position;
                let wire_vitals = pet.create_components.1;
                let vitals = pet.vitals.as_mut()?;
                if vitals.death().is_some() {
                    return None;
                }
                let max_hp = vitals.maximum();
                let outcome = vitals.damage_with_options(damage, death, tags, options);
                let remaining = vitals.total();
                let health_update = (outcome.dealt > 0.0 || outcome.killed)
                    .then(|| take_entity_health(wire, vitals, wire_vitals))
                    .flatten();
                // Notify the pet's StateScript VM of received damage (e.g. Zarya bubble
                // 0x0256[9] -> energy & ult charge).
                if outcome.dealt > 0.0 {
                    if let Some(component) = pet.component.as_mut() {
                        let mut params = crate::script_wire::Variables::new();
                        params.insert(0x13, crate::script_wire::Value::Float(outcome.dealt));
                        params.insert(0x12, crate::script_wire::Value::Entity(source));
                        if let Err(error) = component.queue_room_message_from(
                            source,
                            crate::script_init::RoomMessage {
                                id: 0x0240_0000_0000_0011,
                                parameters: params,
                            },
                        ) {
                            diag = Some(format!("pet {wire:08X} damage message: {error}"));
                        }
                    }
                }
                Some((
                    outcome,
                    max_hp,
                    remaining,
                    position,
                    owner,
                    is_barrier,
                    health_update,
                ))
            })
        } else {
            self.deployable_mut(wire).and_then(|mut dep| {
                let owner = dep.owner;
                let is_barrier = dep.receiver.is_some();
                let position = dep.position;
                let wire_vitals = dep.create_components.1;
                let vitals = dep.vitals.as_mut()?;
                if vitals.death().is_some() {
                    return None;
                }
                let max_hp = vitals.maximum();
                let outcome = vitals.damage_with_options(damage, death, tags, options);
                let remaining = vitals.total();
                let health_update = (outcome.dealt > 0.0 || outcome.killed)
                    .then(|| take_entity_health(wire, vitals, wire_vitals))
                    .flatten();
                if outcome.dealt > 0.0 {
                    if let Some(component) = dep.component.as_mut() {
                        let mut params = crate::script_wire::Variables::new();
                        params.insert(0x13, crate::script_wire::Value::Float(outcome.dealt));
                        params.insert(0x12, crate::script_wire::Value::Entity(source));
                        if let Err(error) = component.queue_room_message_from(
                            source,
                            crate::script_init::RoomMessage {
                                id: 0x0240_0000_0000_0011,
                                parameters: params,
                            },
                        ) {
                            diag = Some(format!("deployable {wire:08X} damage message: {error}"));
                        }
                    }
                }
                Some((
                    outcome,
                    max_hp,
                    remaining,
                    position,
                    owner,
                    is_barrier,
                    health_update,
                ))
            })
        };
        if let Some(msg) = diag {
            self.record_diagnostic(msg);
        }
        #[cfg_attr(
            not(any(test, feature = "inspector", feature = "test-support")),
            allow(unused_variables)
        )]
        let Some((outcome, max_hp, remaining, position, prop_owner, is_barrier, health_update)) =
            applied
        else {
            return 0.0;
        };
        self.events_mut().scripted_health.extend(health_update);
        if outcome.dealt > 0.0 && is_barrier && source != prop_owner {
            #[cfg(any(test, feature = "inspector", feature = "test-support"))]
            self.record_debug_defense_event(
                if outcome.killed {
                    "barrier_broken"
                } else {
                    "barrier_blocked"
                },
                tick,
                source,
                wire,
                prop_owner,
                outcome.dealt,
                Some(remaining),
                position,
                false,
                None,
            );
            let now_secs = Self::sim_now_secs(tick);
            if let Some((blocker_owner, _)) = self.resolve_player_owner(prop_owner) {
                self.services_mut().scoreboard.record_damage_blocked(
                    blocker_owner,
                    outcome.dealt,
                    now_secs,
                );
            }
            if let Some((attacker_owner, _)) = self.resolve_player_owner(source) {
                self.services_mut().scoreboard.record_barrier_damage(
                    attacker_owner,
                    outcome.dealt,
                    now_secs,
                );
            }
        }
        if outcome.killed && !is_barrier && source != prop_owner {
            let points = if max_hp >= 500.0 { 50 } else { 25 };
            self.award_retail_score_event(
                source,
                points,
                crate::game_progression::SCORE_LABEL_PET_ELIMINATION,
                tick,
            );
        }
        outcome.dealt
    }

    pub(in crate::game_combat) fn heal_barrier_or_deployable(
        &mut self,
        wire: u32,
        amount: f64,
    ) -> f64 {
        if amount <= 0.0 || !amount.is_finite() {
            return 0.0;
        }
        let healed = if crate::game_combat::mine_room::mine_is_live(&self.world, wire) {
            // Deployed actors keep their pool in the script vitals component;
            // the same shared producer carries the cumulative update.
            let dealt = crate::game_combat::mine_room::heal_mine_ecs(&mut self.world, wire, amount);
            Some((dealt, None))
        } else if let Some(mut pet) = self.pet_mut(wire) {
            let wire_vitals = pet.create_components.1;
            pet.vitals
                .as_mut()
                .filter(|v| v.death().is_none())
                .map(|vitals| {
                    let dealt = vitals.heal(amount);
                    let update = (dealt > 0.0)
                        .then(|| take_entity_health(wire, vitals, wire_vitals))
                        .flatten();
                    (dealt, update)
                })
        } else if let Some(mut dep) = self.deployable_mut(wire) {
            let wire_vitals = dep.create_components.1;
            dep.vitals
                .as_mut()
                .filter(|v| v.death().is_none())
                .map(|vitals| {
                    let dealt = vitals.heal(amount);
                    let update = (dealt > 0.0)
                        .then(|| take_entity_health(wire, vitals, wire_vitals))
                        .flatten();
                    (dealt, update)
                })
        } else {
            None
        };
        let Some((dealt, update)) = healed else {
            return 0.0;
        };
        self.events_mut().scripted_health.extend(update);
        dealt
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::game_combat) fn intercept_barrier_ray(
        &mut self,
        attacker_team: Option<u8>,
        ffa: bool,
        origin: Vec3,
        direction: Vec3,
        max_dist: f64,
        damage: f64,
        source: u32,
        tick: u32,
        now: Duration,
    ) -> Option<(u32, f64)> {
        let (wire, is_pet, dist, _) =
            self.probe_barrier_ray(attacker_team, ffa, origin, direction, max_dist)?;
        let out_dmg = self.actor_combat_modifiers(source).0;
        self.damage_barrier_or_deployable(wire, is_pet, damage * out_dmg, source, tick, now);
        Some((wire, dist))
    }
}
