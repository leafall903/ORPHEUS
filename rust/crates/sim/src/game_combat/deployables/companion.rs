//! Grounded, independently controlled character summons. The source graph supplies
//! phase durations and the recipient graph supplies the two movement profiles.
use super::*;
use crate::{
    commands::Command,
    game_clock::TICK_PERIOD,
    game_combat::{Death, ObservedShot},
    game_hitscan::{HitDefinition, HitscanShot, Impact},
    mover::Mover,
    mover_posture::IN_AIR,
    mover_settings::MoverSettings,
    scene_assets::BotQueries,
    script_init::ReportedShot,
    script_modifiers::MoverProfile,
    script_runtime::held_button_mask,
};

const CHARGE_DURATION: u64 = 0x0a40_0000_0000_05d4;
const GUN_DURATION: u64 = 0x0a40_0000_0000_05d3;
const UPPERCUT_TAG: u64 = 0x0d80_0000_0000_4489;

struct PhaseSettings {
    charge: MoverSettings,
    idle: MoverSettings,
    uppercut: Uppercut,
    fire: u32,
    range: f64,
}

#[derive(Clone, Copy)]
struct Uppercut {
    damage: f64,
    horizontal: f64,
    lift: f64,
    loadout: Option<u64>,
}

pub(in crate::game_combat) struct Companion {
    settings: PhaseSettings,
    mover: Option<Mover>,
    charge_end: u32,
    gun_duration: u32,
    gun_at: Option<u32>,
    charge_yaw: i32,
}

#[allow(dead_code)]
impl Companion {
    fn from_script(
        graphs: &GraphStore,
        pet: &RoomPet,
        request: &PlayScript,
        tick: u32,
    ) -> Option<Self> {
        let graph = graphs.graph(request.graph)?;
        let ticks = |key| {
            let (_, value) = request.parameters.iter().find(|(id, _)| *id == key)?;
            let seconds = script_expr::to_float(value);
            (seconds.is_finite() && seconds >= 0.0)
                .then(|| (seconds / TICK_PERIOD.as_secs_f64()).ceil() as u32)
        };
        let charge_end = tick.saturating_add(ticks(CHARGE_DURATION)?);
        let gun_duration = ticks(GUN_DURATION)?;
        let mut profiles = graph
            .nodes
            .iter()
            .filter_map(|n| n.field("m_BC5E91CF")?.as_array())
            .flatten()
            .filter(|row| row["$"] == "STU_ED2B22BD")
            .filter_map(|row| MoverProfile::from_stu_component(&row["m_9B7A63EA"]))
            .map(MoverSettings::from);
        let first = profiles.next()?;
        let second = profiles.next()?;
        if profiles.next().is_some() || first.run_forward == second.run_forward {
            return None;
        }
        let (charge, idle) = if first.run_forward > second.run_forward {
            (first, second)
        } else {
            (second, first)
        };
        let strike = graph
            .nodes
            .iter()
            .filter_map(|node| node.field("m_modifyHealth"))
            .find(|hit| {
                hit["m_148F3152"].as_array().is_some_and(|tags| {
                    tags.iter()
                        .any(|t| asset_guid(&t["m_EE3055BD"]["m_identifier"]) == Some(UPPERCUT_TAG))
                })
            })?;
        let [ring] = strike["m_knockbackRings"].as_array()?.as_slice() else {
            return None;
        };
        let uppercut = Uppercut {
            damage: strike["m_amount"]["m_value"].as_f64()?,
            horizontal: strike["m_E33EFEE1"]["m_value"].as_f64()?
                * ring["m_579D7CFF"]["m_value"].as_f64()?,
            lift: strike["m_583C208B"]["m_value"].as_f64()?,
            loadout: asset_guid(&strike["m_loadout"]["m_loadout"]),
        };
        let body = graphs.entity_body(pet.definition)?;
        let button = body.ai_weapon_buttons.get("0")?.as_u64()?;
        let range = body
            .graphs
            .iter()
            .filter_map(|root| graphs.graph(root.graph?))
            .flat_map(|g| &g.nodes)
            .find(|node| node.class == "STUStatescriptStateWeaponVolley")?
            .field("m_FEC435C6")?
            .get("m_value")?
            .as_f64()?;
        Some(Self {
            settings: PhaseSettings {
                charge,
                idle,
                uppercut,
                fire: held_button_mask(u8::try_from(button).ok()?)?,
                range,
            },
            mover: None,
            charge_end,
            gun_duration,
            gun_at: None,
            charge_yaw: pet.yaw,
        })
    }

    pub(super) fn pose(&self) -> Option<Movement> {
        self.mover.as_ref().map(Mover::pose)
    }

    fn stop(&mut self, tick: u32) {
        self.gun_at = Some(tick.saturating_add((1.0 / TICK_PERIOD.as_secs_f64()).ceil() as u32));
        if let Some(mover) = &mut self.mover {
            mover.set_mover_override(Some(self.settings.idle));
        }
    }

    fn can_shoot(&self, tick: u32) -> bool {
        self.gun_at.is_some_and(|ready| tick >= ready)
            && self
                .pose()
                .is_some_and(|p| p.flags & IN_AIR == 0 && p.velocity[0].hypot(p.velocity[2]) < 0.1)
    }
}

#[derive(Clone, Copy)]
struct Aim {
    origin: Vec3,
    direction: Vec3,
    yaw: i32,
    pitch: i32,
}

#[allow(dead_code)]
impl RoomSimulation {
    pub(in crate::game_combat) fn start_summoned_controller(
        &mut self,
        owner: u32,
        pet_wire: u32,
        request: &PlayScript,
        tick: u32,
    ) {
        let Some((graphs, _)) = self.deployable_graphs() else {
            return;
        };
        let Some(ecs_entity) = self.actors_index().pet_entities.get(&pet_wire).copied() else {
            return;
        };
        let Some(mut pet) = self.world.get_mut::<RoomPet>(ecs_entity) else {
            return;
        };
        if pet.owner != owner || pet.companion.is_some() {
            return;
        }
        if let Some(companion) = Companion::from_script(&graphs, &pet, request, tick) {
            pet.companion = Some(companion);
        }
    }

    pub(in crate::game_combat) fn advance_summoned_characters(
        &mut self,
        queries: &BotQueries<'_>,
        tick: u32,
        now: Duration,
    ) {
        let ids: Vec<(u32, Entity)> = self
            .actors_index()
            .pet_entities
            .iter()
            .filter_map(|(&wire, &entity)| {
                self.world
                    .get::<RoomPet>(entity)
                    .is_some_and(|p| p.companion.is_some())
                    .then_some((wire, entity))
            })
            .collect();
        if ids.is_empty() {
            return;
        }
        let Some(frame) = self
            .spatial()
            .spatial_frame
            .as_ref()
            .map(|(_, f)| Arc::clone(f))
        else {
            return;
        };
        let walls: Vec<_> = self
            .solid_wall_capsules()
            .into_iter()
            .map(|(_, pose)| pose)
            .collect();
        let codecs = self.config().script_codecs.clone();
        let graphs = self.deployable_graphs().map(|(g, _)| g);
        let free_for_all = self
            .spatial()
            .spatial_queries
            .as_ref()
            .is_some_and(|q| q.free_for_all);
        for (wire, ecs_entity) in ids {
            let (should_despawn, dead, team, owner, position, yaw) = {
                let Some(pet) = self.world.get::<RoomPet>(ecs_entity) else {
                    continue;
                };
                let Some(controller) = pet.companion.as_ref() else {
                    continue;
                };
                let despawn = controller
                    .gun_at
                    .is_some_and(|t| tick >= t.saturating_add(controller.gun_duration));
                let dead = pet.vitals.as_ref().is_some_and(|v| v.death().is_some());
                (despawn, dead, pet.team, pet.owner, pet.position, pet.yaw)
            };
            if should_despawn {
                self.despawn_room_pet(wire);
                continue;
            }
            if dead {
                continue;
            }
            let aim = {
                let Some(pet) = self.world.get::<RoomPet>(ecs_entity) else {
                    continue;
                };
                let can_shoot = pet.companion.as_ref().is_some_and(|c| c.can_shoot(tick));
                can_shoot
                    .then(|| self.companion_aim(queries, &frame, wire, pet))
                    .flatten()
            };
            let mut uppercut = None;
            let mut pose_and_eye = None;
            if let Some(mut pet) = self.world.get_mut::<RoomPet>(ecs_entity) {
                let pet = &mut *pet;
                let Some(controller) = pet.companion.as_mut() else {
                    continue;
                };
                if controller.mover.is_none() {
                    controller.mover = queries.summoned_mover(
                        controller.settings.charge,
                        team,
                        position,
                        controller.charge_yaw,
                    );
                }
                if controller.gun_at.is_none() && tick >= controller.charge_end {
                    controller.stop(tick);
                }
                let Some(mover) = controller.mover.as_mut() else {
                    continue;
                };
                let charging = controller.gun_at.is_none();
                let command = Command {
                    frame: tick,
                    forward: if charging { 127 } else { 0 },
                    yaw: aim.map_or(if charging { controller.charge_yaw } else { yaw }, |a| {
                        a.yaw
                    }),
                    pitch: aim.map_or(0, |a| a.pitch),
                    buttons: if aim.is_some() {
                        controller.settings.fire
                    } else {
                        0
                    },
                    ..Default::default()
                };
                let previous = position;
                if mover
                    .step_against(
                        frame.ground.triangles(),
                        command,
                        TICK_PERIOD.as_secs_f64(),
                        &walls,
                        |_, _| {},
                    )
                    .is_err()
                {
                    continue;
                }
                let pose = mover.pose();
                let eye_height = mover.eye_height();
                pose_and_eye = Some((command, pose, eye_height));
                if charging {
                    let radius = controller.settings.charge.stand_radius;
                    let height = controller.settings.charge.stand_height;
                    let direction = forward(controller.charge_yaw);
                    let target = frame
                        .candidates()
                        .iter()
                        .filter(|c| {
                            c.entity != owner
                                && c.entity != wire
                                && (free_for_all || c.team != Some(team))
                        })
                        .filter_map(|c| {
                            let t = frame.actor_target_pose(c.entity, c.position);
                            let d = [
                                c.position[0] - pose.position[0],
                                c.position[1] - pose.position[1],
                                c.position[2] - pose.position[2],
                            ];
                            let distance = d[0].hypot(d[2]);
                            if d[1] >= height
                                || d[1] + t.height <= 0.0
                                || distance > radius + t.radius + 0.08
                                || d[0] * direction[0] + d[2] * direction[2] < -0.05
                            {
                                return None;
                            }
                            let chest = [
                                pose.position[0],
                                pose.position[1] + height * 0.5,
                                pose.position[2],
                            ];
                            let to_target = [d[0], d[1] + (t.height - height) * 0.5, d[2]];
                            let ray_length = crate::static_ray::norm(to_target);
                            let visible = ray_length < 0.01
                                || queries
                                    .hitscan_wall(
                                        chest,
                                        to_target.map(|axis| axis / ray_length),
                                        (ray_length - t.radius).max(0.0),
                                    )
                                    .is_ok_and(|wall| wall.is_none());
                            visible.then_some((c.entity, distance))
                        })
                        .min_by(|a, b| a.1.total_cmp(&b.1));
                    let advance = (pose.position[0] - previous[0]) * direction[0]
                        + (pose.position[2] - previous[2]) * direction[2];
                    let blocked = pose.flags & IN_AIR == 0 && advance < 0.01;
                    if let Some((target, _)) = target {
                        uppercut = Some((target, controller.settings.uppercut, direction));
                        controller.stop(tick);
                    } else if blocked {
                        controller.stop(tick);
                    }
                }
                pet.position = pose.position;
                pet.yaw = pose.yaw;
                pet.published_movement = true;
            }
            let mut shots = Vec::new();
            if let Some((command, pose, _eye_height)) = pose_and_eye {
                let comp_opt = self
                    .world
                    .get_mut::<RoomPet>(ecs_entity)
                    .and_then(|mut p| p.component.take());
                if let Some(mut component) = comp_opt {
                    if let Some(mut p) = self
                        .world
                        .get_mut::<crate::room_script_world::components::ScriptPoseComponent>(
                        ecs_entity,
                    ) {
                        p.position = pose.position;
                    }
                    let mut host =
                        crate::room_script_world::RoomScriptWorld::new(&mut self.world, ecs_entity);
                    if component.advance_command(command, &mut host).is_ok() {
                        if let Some(reports) = component.take_reported_shots() {
                            for report in reports {
                                if let Some(aim) = aim {
                                    if let Some(shot) = weapon_shot(
                                        &component,
                                        &mut host,
                                        graphs.as_deref(),
                                        codecs.as_deref(),
                                        report,
                                        aim,
                                    ) {
                                        shots.push(shot);
                                    }
                                }
                            }
                        }
                    }
                    if let Some(mut pet) = self.world.get_mut::<RoomPet>(ecs_entity) {
                        pet.component = Some(component);
                    }
                }
            }
            if let Some((target, strike, dir)) = uppercut {
                if self.companion_damage(
                    owner,
                    target,
                    strike.damage,
                    strike.loadout,
                    None,
                    tick,
                    now,
                ) {
                    let delta = [
                        dir[0] * strike.horizontal,
                        strike.lift,
                        dir[2] * strike.horizontal,
                    ];
                    let _ = self.queue_combat_impulse(target, tick, delta);
                }
            }
            for (shot, presentation) in shots {
                if let Some(presentation) = presentation {
                    let reports = &mut self.services_mut().projectile_reports;
                    let id = reports.next_id;
                    if let Some(next_id) = id.checked_add(1) {
                        reports.next_id = next_id;
                        reports
                            .events
                            .push(super::super::ObservedProjectileEvent::Launched {
                                id,
                                presentation: Arc::new(presentation),
                                count: 1,
                                script_actors: Vec::new(),
                            });
                    }
                }
                let candidates = frame
                    .candidates()
                    .iter()
                    .filter(|c| {
                        c.entity != owner
                            && c.entity != wire
                            && (free_for_all || c.team != Some(team))
                    })
                    .map(|c| (c.entity, frame.actor_target_pose(c.entity, c.position)));
                let hit = shot.resolve(candidates, |origin, direction, reach| {
                    let wall = queries.hitscan_wall(origin, direction, reach)?;
                    let barrier = self.companion_obstruction(wire, team, origin, direction, reach);
                    Ok(wall.into_iter().chain(barrier).min_by(f64::total_cmp))
                });
                if let Ok(Some(impact)) = hit {
                    self.companion_damage(
                        owner,
                        impact.entity,
                        impact.damage,
                        impact.loadout,
                        Some(&impact),
                        tick,
                        now,
                    );
                }
            }
        }
    }

    fn companion_aim(
        &self,
        queries: &BotQueries<'_>,
        frame: &RoomSpatialFrame,
        wire: u32,
        pet: &RoomPet,
    ) -> Option<Aim> {
        let companion = pet.companion.as_ref()?;
        let mover = companion.mover.as_ref()?;
        let origin = [
            pet.position[0],
            pet.position[1] + mover.eye_height(),
            pet.position[2],
        ];
        frame
            .candidates()
            .iter()
            .filter(|c| {
                c.entity != wire
                    && c.entity != pet.owner
                    && (self
                        .spatial()
                        .spatial_queries
                        .as_ref()
                        .is_some_and(|q| q.free_for_all)
                        || c.team != Some(pet.team))
            })
            .filter_map(|c| {
                let t = frame.actor_target_pose(c.entity, c.position);
                let target = [t.feet[0], t.feet[1] + t.height / 2.0, t.feet[2]];
                let delta = std::array::from_fn(|i| target[i] - origin[i]);
                let dist = crate::static_ray::norm(delta);
                if !(0.01..=companion.settings.range).contains(&dist) {
                    return None;
                }
                let direction = delta.map(|v| v / dist);
                let reach = (dist - t.radius).max(0.0);
                if queries
                    .hitscan_wall(origin, direction, reach)
                    .ok()?
                    .is_some()
                    || self
                        .companion_obstruction(wire, pet.team, origin, direction, reach)
                        .is_some()
                {
                    return None;
                }
                let unit = 65_536.0 / std::f64::consts::TAU;
                Some((
                    dist,
                    Aim {
                        origin,
                        direction,
                        yaw: (direction[0].atan2(direction[2]) * unit).round() as i32,
                        pitch: ((-direction[1]).clamp(-1.0, 1.0).asin() * unit).round() as i32,
                    },
                ))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, aim)| aim)
    }

    fn companion_obstruction(
        &self,
        _wire: u32,
        team: u8,
        origin: Vec3,
        direction: Vec3,
        reach: f64,
    ) -> Option<f64> {
        let free_for_all = self
            .spatial()
            .spatial_queries
            .as_ref()
            .is_some_and(|q| q.free_for_all);
        self.probe_barrier_ray(Some(team), free_for_all, origin, direction, reach)
            .map(|hit| hit.2)
    }

    #[allow(clippy::too_many_arguments)]
    fn companion_damage(
        &mut self,
        owner: u32,
        target: u32,
        amount: f64,
        loadout: Option<u64>,
        impact: Option<&Impact>,
        tick: u32,
        now: Duration,
    ) -> bool {
        let death = Death {
            time: now.as_secs_f64(),
            frame: tick,
            killer: owner,
        };
        if let Ok(Some(hit)) = self.apply_health(
            target,
            crate::game_combat::HealthEffect::Damage(amount),
            death,
            now,
            impact,
        ) {
            if hit.delta < 0.0 {
                self.emit_ability_damage_feedback(
                    owner,
                    target,
                    tick,
                    -hit.delta,
                    hit.killed,
                    hit.elim_fire,
                    loadout,
                );
                return !hit.killed;
            }
        }
        false
    }
}

fn forward(yaw: i32) -> Vec3 {
    let (x, z) = (f64::from(yaw) * std::f64::consts::TAU / 65536.0).sin_cos();
    [x, 0.0, z]
}

fn weapon_shot(
    component: &Component,
    host: &mut crate::room_script_world::RoomScriptWorld<'_>,
    graphs: Option<&GraphStore>,
    codecs: Option<&crate::script_codecs::CodecTable>,
    report: ReportedShot,
    aim: Aim,
) -> Option<(HitscanShot, Option<ObservedShot>)> {
    let event = report.event;
    let node = component.shot_node(&event)?;
    let mut eval = |config: &Json| component.evaluate_shot_config(&event, config, host);
    let hit = HitDefinition::from_authored(node.field("m_6396149F")?, &mut eval).ok()??;
    let reach = script_expr::to_float(&eval(node.field("m_FEC435C6")?).ok()?);
    if !(hit.amount > 0.0 && reach.is_finite() && reach > 0.0) {
        return None;
    }
    let presentation = graphs.zip(codecs).and_then(|(graphs, codecs)| {
        let snapshot = component.snapshot()?;
        let mut instances = Vec::new();
        let mut current = Some(event.instance);
        while let Some(id) = current {
            instances.push(id);
            current = snapshot.instances.get(&id)?.parent.map(|p| p.0);
        }
        let projected = crate::script_snapshot_wire::SnapshotEncoder::new(graphs, codecs)
            .scene_instances(snapshot, &instances, None)
            .ok()?;
        let volley = projected.freeze_volley_with_states(
            event,
            report.presentation,
            &report.presentation_states,
        )?;
        Some(ObservedShot::new(
            volley,
            0,
            aim.origin,
            aim.direction,
            event.frame,
            0.0,
        ))
    });
    Some((
        HitscanShot {
            origin: aim.origin,
            direction: aim.direction,
            hit,
            reach,
        },
        presentation,
    ))
}
