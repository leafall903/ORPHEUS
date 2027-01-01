//! Split impacts share a settlement path for rays and projectiles.
use super::{HealthEffect, RoomSimulation};

#[derive(Clone, Copy, Debug)]
pub(in crate::game_combat) struct PeriodicHit {
    pub(super) source: u32,
    pub(in crate::game_combat) ticks: u16,
    pub(super) per_tick: HealthEffect,
}

impl PeriodicHit {
    pub(in crate::game_combat) fn is_heal(&self) -> bool {
        matches!(self.per_tick, HealthEffect::Heal(_))
    }

    fn remaining(&self) -> f64 {
        let amount = match self.per_tick {
            HealthEffect::Heal(value) | HealthEffect::Damage(value) => value,
        };
        amount * f64::from(self.ticks)
    }
}

impl RoomSimulation {
    /// Return the immediate quarter of a split impact. Only a refresh by the
    /// same source with the same polarity can redistribute the unpaid portion.
    pub(in crate::game_combat) fn begin_periodic_hit(
        &mut self,
        source: u32,
        target: u32,
        tick: u32,
        effect: HealthEffect,
    ) -> f64 {
        const TICKS: u16 = 37;
        let healing = matches!(effect, HealthEffect::Heal(_));
        if !healing && self.actor_is_invulnerable(target, tick) {
            return 0.0;
        }
        let amount = match effect {
            HealthEffect::Heal(value) | HealthEffect::Damage(value) => value,
        };
        if let Some(mut status) = self.actor_status_mut(target) {
            let hits = &mut status.periodic_hits;
            let index = hits
                .iter()
                .position(|h| h.source == source && h.is_heal() == healing);
            let pending = index.map_or(0., |i| hits[i].remaining());
            let rate = (pending + amount * 0.75) / f64::from(TICKS);
            let hit = PeriodicHit {
                source,
                ticks: TICKS,
                per_tick: if healing {
                    HealthEffect::Heal(rate)
                } else {
                    HealthEffect::Damage(rate)
                },
            };
            if let Some(i) = index {
                hits[i] = hit;
            } else {
                hits.push(hit);
            }
        }
        amount * 0.25
    }
}
