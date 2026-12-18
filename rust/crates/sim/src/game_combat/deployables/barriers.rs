use std::time::Duration;

use super::{BarrierProbeEntry, RoomSimulation, Vec3, receivers, take_entity_health};
use crate::vitals::Death;

impl RoomSimulation {
    /// Return solid blocking capsules for all living wall pillars so players
    /// cannot clip through them and can stand on top of them.
    pub(in crate::game_combat) fn solid_wall_capsules(
        &self,
    ) -> Vec<(u32, crate::contact_cache::CapsulePose)> {
        self.iter_pets()
            .filter(|(_, pet)| {
                pet.solid_wall && pet.vitals.as_ref().is_none_or(|v| v.death().is_none())
            })
            .map(|(wire, pet)| {
                (
                    wire,
                    crate::contact_cache::CapsulePose {
                        position: pet.position.map(|v| v as f32),
                        radius: 0.78,
                        top: 2.6,
                    },
                )
            })
            .collect()
    }

    pub(in crate::game_combat) fn barrier_probe_entries(&self) -> Vec<BarrierProbeEntry> {
        let mut out = Vec::with_capacity(
            self.actors_index().pet_entities.len() + self.actors_index().deployable_entities.len(),
        );
        for (wire, pet) in self.iter_pets() {
            let Some(vitals) = pet.vitals.as_ref() else {
                continue;
            };
            if vitals.death().is_some() {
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
        out
    }

    pub(in crate::game_combat) fn probe_barrier_ray(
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
                let (radius, height): (f64, f64) = if entry.max_health >= 250.0 {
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

    pub(in crate::game_combat) fn damage_barrier_or_deployable(
        &mut self,
        wire: u32,
        is_pet: bool,
        damage: f64,
        source: u32,
        tick: u32,
        now: Duration,
    ) -> f64 {
        if damage <= 0.0 || !damage.is_finite() {
            return 0.0;
        }
        let death = Death {
            time: now.as_secs_f64(),
            frame: tick,
            killer: source,
        };
        let applied = if is_pet {
            self.pet_mut(wire).and_then(|mut pet| {
                let owner = pet.owner;
                let is_barrier = pet.attach.is_some()
                    || pet.solid_wall
                    || pet
                        .vitals
                        .as_ref()
                        .is_some_and(|v| v.maximum() >= 450.0 && pet.ai_fire_cooldown == 0);
                let wire_vitals = pet.create_components.1;
                let vitals = pet.vitals.as_mut()?;
                if vitals.death().is_some() {
                    return None;
                }
                let max_hp = vitals.maximum();
                let outcome = vitals.damage(damage, death);
                let health_update = (outcome.dealt > 0.0 || outcome.killed)
                    .then(|| take_entity_health(wire, vitals, wire_vitals))
                    .flatten();
                Some((outcome, max_hp, owner, is_barrier, health_update))
            })
        } else {
            self.deployable_mut(wire).and_then(|mut dep| {
                let owner = dep.owner;
                let is_barrier = dep
                    .vitals
                    .as_ref()
                    .is_some_and(|v| v.maximum() >= 450.0 && dep.proximity.is_none());
                let wire_vitals = dep.create_components.1;
                let vitals = dep.vitals.as_mut()?;
                if vitals.death().is_some() {
                    return None;
                }
                let max_hp = vitals.maximum();
                let outcome = vitals.damage(damage, death);
                let health_update = (outcome.dealt > 0.0 || outcome.killed)
                    .then(|| take_entity_health(wire, vitals, wire_vitals))
                    .flatten();
                Some((outcome, max_hp, owner, is_barrier, health_update))
            })
        };
        let Some((outcome, max_hp, prop_owner, is_barrier, health_update)) = applied else {
            return 0.0;
        };
        self.events_mut().scripted_health.extend(health_update);
        if outcome.dealt > 0.0 && is_barrier && source != prop_owner {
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
        let healed = if let Some(mut pet) = self.pet_mut(wire) {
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
        self.damage_barrier_or_deployable(wire, is_pet, damage, source, tick, now);
        Some((wire, dist))
    }
}
