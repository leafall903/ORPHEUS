use std::time::Duration;

use super::{RoomSimulation, Vec3};
use crate::vitals::{ArmorRule, Death};

/// Generic persistent ground burn/hazard zone driven by CASC/deployable effects.
#[derive(bevy_ecs::component::Component, Clone, Debug)]
pub struct PersistentBurnZone {
    pub owner: u32,
    pub team: u8,
    pub center: Vec3,
    pub radius: f64,
    pub dps: f64,
    pub remaining_ticks: u32,
}

impl RoomSimulation {
    #[allow(dead_code)]
    pub(in crate::game_combat) fn spawn_burn_zone(
        &mut self,
        owner: u32,
        team: u8,
        center: Vec3,
        radius: f64,
        dps: f64,
        duration_ticks: u32,
    ) {
        if radius <= 0.0 || dps <= 0.0 || duration_ticks == 0 {
            return;
        }
        self.world.spawn(PersistentBurnZone {
            owner,
            team,
            center,
            radius,
            dps,
            remaining_ticks: duration_ticks,
        });
    }

    pub(super) fn step_burn_zones(&mut self, tick: u32, now: Duration) {
        let mut query = self
            .world
            .query::<(bevy_ecs::entity::Entity, &mut PersistentBurnZone)>();
        let mut active_zones = Vec::new();
        let mut expired = Vec::new();
        for (entity, mut zone) in query.iter_mut(&mut self.world) {
            if zone.remaining_ticks == 0 {
                expired.push(entity);
                continue;
            }
            zone.remaining_ticks -= 1;
            active_zones.push((zone.owner, zone.team, zone.center, zone.radius, zone.dps));
            if zone.remaining_ticks == 0 {
                expired.push(entity);
            }
        }
        for entity in expired {
            self.world.despawn(entity);
        }
        if active_zones.is_empty() {
            return;
        }
        let ffa = self.config().free_for_all;
        let dt = crate::game_clock::TICK_PERIOD.as_secs_f64();
        let candidates: Vec<(u32, Option<u8>, Vec3)> = self
            .spatial()
            .spatial_frame
            .as_ref()
            .map(|(_, frame)| {
                frame
                    .candidates()
                    .iter()
                    .map(|c| (c.entity, c.team, c.position))
                    .collect()
            })
            .unwrap_or_default();
        for (owner, team, center, radius, dps) in active_zones {
            let damage = dps * dt;
            let death = Death {
                time: now.as_secs_f64(),
                frame: tick,
                killer: owner,
            };
            for &(target, target_team, pos) in &candidates {
                if !ffa && target_team == Some(team) && target != owner {
                    continue;
                }
                if target == owner {
                    continue;
                }
                let dx = pos[0] - center[0];
                let dz = pos[2] - center[2];
                let dy = pos[1] - center[1];
                if dx.hypot(dz) <= radius && dy.abs() <= 1.5 {
                    let _ = self.apply_health_with_armor(
                        target,
                        crate::game_combat::HealthEffect::Damage(damage),
                        death,
                        now,
                        None,
                        ArmorRule::Ignore,
                    );
                }
            }
        }
    }
}
