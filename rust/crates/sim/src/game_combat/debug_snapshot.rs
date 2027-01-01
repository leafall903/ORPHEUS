//! Read-only debug snapshots for actors, pets, barriers, explosions, and defense events.

use super::{RoomSimulation, ecs_components::ActorStatusComponent, player::PlayerBodyState};
use crate::game_debug::{
    Actor, ActorKind, DebugBarrier, DebugDefenseEvent, DebugDeflectState, DebugExplosion, DebugPet,
    MAX_DEBUG_BARRIERS, MAX_DEBUG_PETS,
};

impl RoomSimulation {
    pub fn record_debug_explosion(&self, tick: u32, owner: u32, position: [f64; 3], radius: f64) {
        if !position.iter().all(|v| v.is_finite()) || !radius.is_finite() {
            return;
        }
        self.spatial().debug_explosions.push(DebugExplosion {
            tick,
            owner,
            position,
            radius,
        });
    }

    pub fn debug_explosions(&self) -> Vec<DebugExplosion> {
        self.spatial().debug_explosions.snapshot()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_debug_defense_event(
        &self,
        kind: &'static str,
        tick: u32,
        source: u32,
        defender: u32,
        defender_owner: u32,
        damage: f64,
        remaining_health: Option<f64>,
        point: [f64; 3],
        is_projectile: bool,
        redirected_dir: Option<[f64; 3]>,
    ) {
        if !point.iter().all(|v| v.is_finite()) || !damage.is_finite() {
            return;
        }
        self.spatial().debug_defense_events.push(DebugDefenseEvent {
            kind,
            tick,
            source,
            defender,
            defender_owner,
            damage,
            remaining_health,
            point,
            is_projectile,
            redirected_dir,
        });
    }

    pub fn debug_defense_events(&self) -> Vec<DebugDefenseEvent> {
        self.spatial().debug_defense_events.snapshot()
    }

    pub(in crate::game_combat) fn build_player_debug_actor(
        &self,
        ecs_entity: bevy_ecs::entity::Entity,
        player: &PlayerBodyState,
    ) -> Actor {
        let pose = player.mover.pose();
        let vitals = player.vitals();
        let (armor, shields, temporary_shields, temporary_armor, max_health) =
            vitals.map_or((0.0, 0.0, 0.0, 0.0, None), |v| {
                let (_base, a, s, ts, ta, max) = v.pool_breakdown();
                (a, s, ts, ta, Some(max))
            });
        let tick = self.spatial().spatial_frame.as_ref().map_or(0, |(t, _)| *t);
        let status = self.world.get::<ActorStatusComponent>(ecs_entity);
        let active_until = |opt: Option<u32>| opt.is_some_and(|until| tick < until);
        let (in_dmg_mult, in_heal_mult, cc_from_mod) =
            player.runtime.as_ref().map_or((1.0, 1.0, false), |r| {
                let (_, in_dmg, _, in_heal, cc) = r.combat_modifiers();
                (in_dmg, in_heal, cc)
            });
        let recalling = player
            .runtime
            .as_ref()
            .is_some_and(|r| r.is_recalling() || r.is_model_suppressed());
        let hacked_from_vm = player.runtime.as_ref().is_some_and(|r| r.is_hacked());
        let deflect = player.runtime.as_ref().and_then(|r| {
            r.deflect_state().map(|d| DebugDeflectState {
                reflect: d.reflect,
                half_angle_deg: d.half_angle_deg,
                range: d.range,
                width: d.width,
            })
        });
        let invulnerable_tag = player.runtime.as_ref().is_some_and(|r| {
            r.target_tags().presence(super::health::INVULNERABLE_TAG) == Some(true)
        });
        let damage_blocked = self
            .services()
            .scoreboard
            .player(player.owner)
            .map_or(0.0, |s| s.damage_blocked);
        Actor {
            entity: player.id.entity,
            generation: Some(player.id.generation),
            kind: ActorKind::Player,
            hero_guid: Some(player.hero),
            team: player.team,
            position: pose.position,
            velocity: pose.velocity,
            yaw: pose.yaw,
            pitch: pose.pitch,
            alive: vitals.is_none_or(|v| v.death().is_none()),
            health: vitals.map(crate::vitals::Vitals::total),
            max_health,
            armor,
            shields,
            temporary_shields,
            temporary_armor,
            incoming_damage_mult: in_dmg_mult,
            heal_amp: if in_heal_mult <= 0.01 {
                0.0
            } else {
                in_heal_mult
            },
            stunned: player.mover.is_stunned()
                || status.is_some_and(|s| active_until(s.stunned_until)),
            sleeping: status.is_some_and(|s| active_until(s.sleep_until)),
            hacked: hacked_from_vm || status.is_some_and(|s| active_until(s.hacked_until)),
            invulnerable: invulnerable_tag
                || recalling
                || in_dmg_mult <= 0.001
                || status.is_some_and(|s| active_until(s.invulnerable_until)),
            cc_immune: cc_from_mod || status.is_some_and(|s| active_until(s.cc_immune_until)),
            rooted: player.mover.is_rooted()
                || status.is_some_and(|s| active_until(s.rooted_until)),
            anti_heal: in_heal_mult <= 0.01
                || status.is_some_and(|s| active_until(s.anti_heal_until)),
            deflect,
            damage_blocked,
            script_active: player.runtime.is_some(),
            ult_charge: player
                .runtime
                .as_deref()
                .map(|r| r.ult_charge_percent() as f32),
            buttons: player.last_buttons,
            last_contact_clip: None,
        }
    }

    pub fn debug_pets(&self) -> Vec<DebugPet> {
        let mut pets: Vec<DebugPet> = self
            .iter_pets()
            .map(|(entity, pet)| DebugPet {
                entity,
                definition: pet.definition,
                owner: pet.pet_owner().unwrap_or(pet.owner),
                position: pet.position,
                velocity: pet.velocity,
                yaw: pet.yaw,
                attached_to: pet.attach,
                possessed_by: pet.control_mover.is_some().then_some(pet.owner),
            })
            .chain(
                self.world
                    .iter_entities()
                    .filter_map(|e| e.get::<super::mine_room::DeployedMineComponent>())
                    .map(|mine| DebugPet {
                        entity: mine.entity,
                        definition: mine.definition,
                        owner: mine.owner,
                        position: mine.position,
                        velocity: [0.0; 3],
                        yaw: mine.receiver_yaw,
                        attached_to: None,
                        possessed_by: None,
                    }),
            )
            .chain(self.iter_deployables().map(|(entity, dep)| DebugPet {
                entity,
                definition: dep.definition,
                owner: dep.owner,
                position: dep.position,
                velocity: [0.0; 3],
                yaw: dep.yaw,
                attached_to: None,
                possessed_by: None,
            }))
            .collect();
        pets.sort_unstable_by_key(|p| p.entity);
        pets.truncate(MAX_DEBUG_PETS);
        pets
    }

    pub fn debug_barriers(&self) -> Vec<DebugBarrier> {
        let unit = std::f64::consts::TAU / 65_536.0;
        let normal_of = |yaw: i32, pitch: i32| {
            let (sy, cy) = (f64::from(yaw) * unit).sin_cos();
            let (sp, cp) = (f64::from(pitch) * unit).sin_cos();
            [sy * cp, -sp, cy * cp]
        };
        let mut barriers = Vec::new();
        for (wire, pet) in self.iter_pets() {
            let Some(vitals) = pet.vitals.as_ref() else {
                continue;
            };
            if vitals.death().is_some() {
                continue;
            }
            let max_health = vitals.maximum();
            let health = vitals.total();
            let attached_barrier = pet.attach.is_some() && max_health >= 200.0;
            if !attached_barrier && !pet.solid_wall && pet.receiver.is_none() && max_health < 200.0
            {
                continue;
            }
            let (parent_entity, parent_bone) = pet
                .relative_model_pose
                .as_ref()
                .or(pet.spawn_model_pose.as_ref())
                .and_then(|m| m.parent)
                .map(|(e, b)| (Some(e), Some(b)))
                .unwrap_or_else(|| (pet.attach, pet.attach.map(|_| 0)));
            let (shape, half_extents, radius, height) = if let Some(ref recv) = pet.receiver {
                let he = recv.local_bounds().map(|(min, max)| {
                    [
                        (max[0] - min[0]) * 0.5,
                        (max[1] - min[1]) * 0.5,
                        (max[2] - min[2]) * 0.5,
                    ]
                });
                ("mesh", he, None, None)
            } else if pet.solid_wall {
                ("wall_pillar", None, Some(0.78), Some(3.4))
            } else if attached_barrier {
                let (hw, hh) = if max_health >= 800.0 {
                    (2.8, 1.65)
                } else {
                    (0.95, 1.15)
                };
                ("panel", Some([hw, hh, 0.05]), None, None)
            } else {
                let (r, h) = if max_health >= 250.0 {
                    (1.9, 2.5)
                } else {
                    (0.65, 1.4)
                };
                ("capsule", None, Some(r), Some(h))
            };
            barriers.push(DebugBarrier {
                entity: wire,
                owner: pet.pet_owner().unwrap_or(pet.owner),
                team: pet.team,
                definition: pet.definition,
                is_pet: true,
                solid_wall: pet.solid_wall,
                attached_barrier,
                hidden_by_script: pet.hidden_by_script,
                parent_entity,
                parent_bone,
                local_offset: pet.local_offset,
                parent_pet: pet.parent_pet,
                center: pet.position,
                normal: normal_of(pet.yaw, pet.pitch),
                yaw: pet.yaw,
                pitch: pet.pitch,
                shape,
                half_extents,
                radius,
                height,
                health,
                max_health,
            });
        }
        for (wire, dep) in self.iter_deployables() {
            let Some(vitals) = dep.vitals.as_ref() else {
                continue;
            };
            let max_health = vitals.maximum();
            if vitals.death().is_some() || (dep.receiver.is_none() && max_health < 250.0) {
                continue;
            }
            let (shape, half_extents, radius, height) = if let Some(ref recv) = dep.receiver {
                let he = recv.local_bounds().map(|(min, max)| {
                    [
                        (max[0] - min[0]) * 0.5,
                        (max[1] - min[1]) * 0.5,
                        (max[2] - min[2]) * 0.5,
                    ]
                });
                ("mesh", he, None, None)
            } else {
                ("capsule", None, Some(1.6), Some(2.3))
            };
            barriers.push(DebugBarrier {
                entity: wire,
                owner: dep.owner,
                team: dep.team,
                definition: dep.definition,
                is_pet: false,
                solid_wall: false,
                attached_barrier: false,
                hidden_by_script: false,
                parent_entity: None,
                parent_bone: None,
                local_offset: None,
                parent_pet: None,
                center: dep.position,
                normal: normal_of(dep.yaw, 0),
                yaw: dep.yaw,
                pitch: 0,
                shape,
                half_extents,
                radius,
                height,
                health: vitals.total(),
                max_health,
            });
        }
        barriers.sort_unstable_by_key(|b| b.entity);
        barriers.truncate(MAX_DEBUG_BARRIERS);
        barriers
    }
}
