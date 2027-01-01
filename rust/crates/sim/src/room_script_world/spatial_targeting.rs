//! Spatial targeting, beam, raycast, ground-wave, and spray queries
//! for [`super::ecs_host::RoomScriptWorld`].

use serde_json::Value as Json;

use super::RoomScriptWorld;
use crate::{
    game_hitscan::direction_for_angles,
    script_expr::{SpatialActorRayHit, SpatialRayHit},
    script_init::*,
};

impl RoomScriptWorld<'_> {
    pub(super) fn ecs_summoner_beam_contact(&self, site: Site) -> Option<BeamContact> {
        if self.npc_pair().is_some() {
            return self.npc_summoner_beam_contact(site);
        }
        if self.owner_input().is_some() {
            return self.owner_summoner_beam_contact(site);
        }
        let sub = self.subject_comp()?;
        if site.entity != sub.entity {
            return None;
        }
        let ai = self.ai_control()?;
        let wide = self
            .graphs()
            .graph(site.graph)
            .and_then(|g| site.node.and_then(|pos| g.node(pos)))
            .and_then(|n| n.field(crate::schema::fields::ENTITY_FILTER_SOURCE))
            .is_some_and(|v| !v.is_null());
        Some(ai.summoner_rays[usize::from(wide)])
    }

    pub(super) fn ecs_generic_beam_contact(
        &self,
        site: Site,
        origin: Option<[f64; 3]>,
        direction: Option<[f64; 3]>,
        length: Option<f64>,
        radius: f64,
        filter: &Json,
    ) -> Option<GenericBeamContact> {
        if self.npc_pair().is_some() {
            return None;
        }
        if self.owner_input().is_some() {
            return self
                .owner_generic_beam_contact(site, origin, direction, length, radius, filter);
        }
        let sub = self.subject_comp()?;
        if site.entity != sub.entity {
            return None;
        }
        let frame = self.spatial_frame()?;
        let pose = self.pose()?;
        let Some(start) = origin.or(pose.eye_position) else {
            return Some(GenericBeamContact::default());
        };
        let dir = direction.unwrap_or(pose.forward);
        let Some(len) = length.filter(|v| v.is_finite() && *v > 0.0) else {
            return Some(GenericBeamContact::default());
        };
        let team_mode = filter
            .get(crate::schema::fields::ENTITY_FILTER_RELATION)
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let hostile_flag = filter
            .get(crate::schema::fields::ENTITY_FILTER_CATEGORY)
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let relation = match (team_mode, hostile_flag) {
            (1, _) => 1u64,
            (2, _) => 2u64,
            (_, f) if (f & 1) != 0 && (f & 2) == 0 => 2u64,
            (_, f) if (f & 2) != 0 && (f & 1) == 0 => 1u64,
            _ => 0u64,
        };
        let end = [
            start[0] + dir[0] * len,
            start[1] + dir[1] * len,
            start[2] + dir[2] * len,
        ];
        let mut best: Option<(f64, u32, [f64; 3])> = None;
        for candidate in frame.candidates() {
            if candidate.entity == sub.entity || candidate.entity == sub.owner {
                continue;
            }
            let team_ok = match relation {
                1 => candidate.team == sub.team,
                2 => candidate.team != sub.team,
                _ => true,
            };
            if !team_ok {
                continue;
            }
            let target = frame.actor_target_pose(candidate.entity, candidate.position);
            let dist_to_ray = target.surface_distance(start, Some(end));
            if dist_to_ray <= radius.max(0.0) {
                let center = [
                    candidate.position[0],
                    candidate.position[1] + target.height * 0.5,
                    candidate.position[2],
                ];
                let along = ((center[0] - start[0]) * dir[0]
                    + (center[1] - start[1]) * dir[1]
                    + (center[2] - start[2]) * dir[2])
                    .clamp(0.0, len);
                if best.is_none_or(|(prev, _, _)| along < prev) {
                    let hit_pt = [
                        start[0] + dir[0] * along,
                        start[1] + dir[1] * along,
                        start[2] + dir[2] * along,
                    ];
                    best = Some((along, candidate.entity, hit_pt));
                }
            }
        }
        Some(if let Some((distance, entity, point)) = best {
            GenericBeamContact {
                entity: Some(entity),
                hit: true,
                point: Some(point),
                normal: Some([-dir[0], -dir[1], -dir[2]]),
                distance: Some(distance),
            }
        } else {
            GenericBeamContact::default()
        })
    }

    pub(super) fn ecs_entity_alive(&self, site: Site, entity: u32) -> bool {
        if self.owner_input().is_some() {
            return self.owner_entity_alive(site, entity);
        }
        let Some(sub) = self.subject_comp() else {
            return false;
        };
        if site.entity != sub.entity {
            return false;
        }
        if entity == sub.entity {
            return !sub.dead
                && self
                    .vitals_comp()
                    .is_none_or(|v| v.vitals.death().is_none());
        }
        self.spatial_frame()
            .is_some_and(|frame| frame.candidates().iter().any(|c| c.entity == entity))
    }

    pub(super) fn ecs_tracked_targets(
        &self,
        site: Site,
        origin: u32,
        offset: [f64; 3],
        radius: f64,
        filter: &Json,
    ) -> Option<Vec<u32>> {
        if self.npc_pair().is_some() {
            return self.npc_tracked_targets(site, origin, offset, radius, filter);
        }
        if self.owner_input().is_some() {
            return Some(
                self.owner_swept_tracked_targets(
                    site, origin, offset, None, false, radius, None, false, filter,
                )?
                .into_iter()
                .map(|sample| sample.entity)
                .collect(),
            );
        }
        let sub = self.subject_comp()?;
        if site.entity != sub.entity || !radius.is_finite() || radius < 0.0 {
            return None;
        }
        let Some(frame) = self.spatial_frame() else {
            return (radius > 0.0 && sub.owner == 0).then(Vec::new);
        };
        if sub.owner == 0 && self.owner_input().is_none() && self.ai_control().is_some() {
            return (radius > 0.0).then(Vec::new);
        }
        let pose = self.pose()?;
        let base = if origin == 0 {
            [0.0; 3]
        } else if origin == sub.entity {
            pose.position
        } else {
            frame
                .actor_pose(origin)
                .map(|(p, _)| p)
                .unwrap_or(pose.position)
        };
        let center = [
            base[0] + offset[0],
            base[1] + offset[1],
            base[2] + offset[2],
        ];
        let team_mode = filter
            .get(crate::schema::fields::ENTITY_FILTER_RELATION)
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let hostile_flag = filter
            .get(crate::schema::fields::ENTITY_FILTER_CATEGORY)
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let relation = match (team_mode, hostile_flag) {
            (1, _) => 1u64,
            (2, _) => 2u64,
            (_, f) if (f & 1) != 0 && (f & 2) == 0 => 2u64,
            (_, f) if (f & 2) != 0 && (f & 1) == 0 => 1u64,
            _ => 0u64,
        };
        let mut hits = Vec::new();
        for candidate in frame.candidates() {
            let team_ok = match relation {
                1 => candidate.team == sub.team,
                2 => candidate.team != sub.team,
                _ => true,
            };
            if !team_ok {
                continue;
            }
            let target_pose = frame.actor_target_pose(candidate.entity, candidate.position);
            let cap_r = target_pose.radius;
            let [cap_a, cap_b] = target_pose.segment();
            if crate::static_ray::segment_distance(center, cap_a, cap_b) <= radius + cap_r {
                hits.push(candidate.entity);
            }
        }
        Some(hits)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn ecs_cone_targets(
        &self,
        site: Site,
        origin: u32,
        offset: [f64; 3],
        radius: f64,
        angle: f64,
        visible: bool,
        filter: &Json,
    ) -> Option<Vec<u32>> {
        if self.owner_input().is_some() {
            return self.ecs_cone_targets_with_cylinder(
                site, origin, offset, radius, angle, 0.0, visible, filter,
            );
        }
        let sub = self.subject_comp()?;
        (site.entity == sub.entity && radius.is_finite() && radius > 0.0).then(Vec::new)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn ecs_cone_targets_with_cylinder(
        &self,
        site: Site,
        origin: u32,
        offset: [f64; 3],
        radius: f64,
        angle: f64,
        cylinder_radius: f64,
        visible: bool,
        filter: &Json,
    ) -> Option<Vec<u32>> {
        if self.owner_input().is_some() {
            return self
                .owner_cone_targets_directed(
                    site,
                    origin,
                    offset,
                    radius,
                    angle,
                    cylinder_radius,
                    None,
                    None,
                    visible,
                    filter,
                )
                .map(|samples| samples.into_iter().map(|sample| sample.entity).collect());
        }
        self.ecs_cone_targets(site, origin, offset, radius, angle, visible, filter)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn ecs_cone_targets_directed(
        &self,
        site: Site,
        origin: u32,
        offset: [f64; 3],
        radius: f64,
        angle: f64,
        cylinder_radius: f64,
        yaw_deg: Option<f64>,
        pitch_deg: Option<f64>,
        visible: bool,
        filter: &Json,
    ) -> Option<Vec<TrackedTarget>> {
        if self.owner_input().is_some() {
            return self.owner_cone_targets_directed(
                site,
                origin,
                offset,
                radius,
                angle,
                cylinder_radius,
                yaw_deg,
                pitch_deg,
                visible,
                filter,
            );
        }
        if angle < 359.999 {
            return None;
        }
        self.placed_radius_targets(site, origin, offset, radius, visible)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn ecs_cone_targets_with_sight_origin(
        &self,
        site: Site,
        origin: u32,
        offset: [f64; 3],
        radius: f64,
        angle: f64,
        cylinder_radius: f64,
        yaw_deg: Option<f64>,
        pitch_deg: Option<f64>,
        sight_origin: Option<[f64; 3]>,
        visible: bool,
        filter: &Json,
    ) -> Option<Vec<TrackedTarget>> {
        if self.owner_input().is_some() {
            let candidates = self.owner_cone_targets_directed(
                site,
                origin,
                offset,
                radius,
                angle,
                cylinder_radius,
                yaw_deg,
                pitch_deg,
                visible && sight_origin.is_none(),
                filter,
            )?;
            let Some(sight) = sight_origin.filter(|_| visible) else {
                return Some(candidates);
            };
            if let Some(owner) = self.owner_input() {
                if owner.deadeye_scene.collision.is_some()
                    || !owner.deadeye_scene.targets.is_empty()
                {
                    return Some(
                        candidates
                            .into_iter()
                            .filter(|sample| {
                                owner
                                    .deadeye_scene
                                    .targets
                                    .iter()
                                    .find(|target| target.entity == sample.entity)
                                    .is_some_and(|target| {
                                        owner.deadeye_scene.aim_point_visible(sight, target.pose)
                                    })
                            })
                            .collect(),
                    );
                }
            }
            let frame = self.spatial_frame()?;
            return Some(
                candidates
                    .into_iter()
                    .filter(|sample| {
                        frame
                            .actor_pose(sample.entity)
                            .is_some_and(|(position, _)| {
                                frame.aim_point_visible(
                                    sight,
                                    frame.actor_target_pose(sample.entity, position),
                                )
                            })
                    })
                    .collect(),
            );
        }
        if self.subject_comp().is_none() {
            if angle < 359.999 || sight_origin.is_some() {
                return None;
            }
            return self.placed_radius_targets(site, origin, offset, radius, visible);
        }
        let sub = self.subject_comp()?;
        if site.entity != sub.entity
            || !radius.is_finite()
            || radius < 0.0
            || !offset.into_iter().all(f64::is_finite)
            || sight_origin.is_some_and(|p| !p.into_iter().all(f64::is_finite))
        {
            return None;
        }
        let frame = self.spatial_frame()?;
        let own_angles = self
            .pose()
            .map(|p| [p.movement.yaw, p.movement.pitch])
            .or_else(|| frame.actor_pose(sub.entity).map(|(_, angles)| angles))
            .unwrap_or([0, 0]);
        let (point, angles) = if origin == 0 {
            (offset, own_angles)
        } else {
            let (position, angles) = if origin == sub.entity {
                (self.pose().map_or([0.0; 3], |p| p.position), own_angles)
            } else {
                frame.actor_pose(origin)?
            };
            (
                std::array::from_fn(|axis| position[axis] + offset[axis]),
                angles,
            )
        };
        let units = |degrees: f64| (degrees * (65_536.0 / 360.0)).round() as i32;
        let yaw = match yaw_deg {
            Some(degrees) if origin != 0 => angles[0].wrapping_add(units(degrees)),
            Some(degrees) => units(degrees),
            None => angles[0],
        };
        let pitch = pitch_deg
            .map_or(angles[1], |degrees| -units(degrees))
            .clamp(-16_384, 16_384);
        let forward = crate::game_hitscan::direction_for_angles(yaw, pitch);
        let candidates = frame.cone_targets_from(
            sub.entity,
            sub.team,
            point,
            forward,
            radius,
            angle,
            cylinder_radius,
            visible && sight_origin.is_none(),
            0,
        )?;
        Some(
            candidates
                .into_iter()
                .filter(|&entity| {
                    let masks = [
                        crate::schema::fields::ENTITY_FILTER_ALIVE_MASK,
                        crate::schema::fields::ENTITY_FILTER_INCLUDE_SELF,
                        crate::schema::fields::ENTITY_FILTER_TYPE_MASK,
                    ]
                    .map(|name| filter[name].as_u64().unwrap_or(0));
                    let relationships = [
                        crate::schema::fields::ENTITY_FILTER_TAGS,
                        crate::schema::fields::ENTITY_FILTER_RELATION,
                        crate::schema::fields::ENTITY_FILTER_CATEGORY,
                    ]
                    .map(|name| filter[name].as_u64().unwrap_or(0));
                    if relationships.iter().any(|&mask| mask & !7 != 0) {
                        return false;
                    }
                    let flags = self.ecs_entity_filter_flags(site, entity).unwrap_or(0);
                    let admitted = if relationships.iter().all(|&mask| mask == 0) {
                        let [any, all, exclude] = masks;
                        (any == 0 || any == 0x3fff_ffff || flags & any != 0)
                            && flags & all == all
                            && flags & exclude == 0
                    } else {
                        let hostile = self
                            .ecs_entities_hostile(site, sub.entity, entity, false)
                            .unwrap_or(false);
                        crate::script_expr::matches_native_filter_masks(
                            flags,
                            masks,
                            relationships,
                            hostile,
                            sub.entity == entity,
                        )
                    };
                    if !admitted {
                        return false;
                    }
                    let Some(sight) = sight_origin.filter(|_| visible) else {
                        return true;
                    };
                    frame.actor_pose(entity).is_some_and(|(position, _)| {
                        frame.aim_point_visible(sight, frame.actor_target_pose(entity, position))
                    })
                })
                .map(|entity| TrackedTarget {
                    entity,
                    surface_distance: frame
                        .measured_actor_pose(entity)
                        .map(|pose| pose.surface_distance(point, None)),
                })
                .collect(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn ecs_swept_tracked_targets(
        &self,
        site: Site,
        origin: u32,
        start_offset: [f64; 3],
        end_offset: Option<[f64; 3]>,
        local_space: bool,
        radius: f64,
        sight_origin: Option<[f64; 3]>,
        visible: bool,
        filter: &Json,
    ) -> Option<Vec<TrackedTarget>> {
        if self.owner_input().is_some() {
            return self.owner_swept_tracked_targets(
                site,
                origin,
                start_offset,
                end_offset,
                local_space,
                radius,
                sight_origin,
                visible,
                filter,
            );
        }
        if self.publication_subject().is_some() {
            // A static placement supplies a pivot but has no sweep pose.
            if end_offset.is_some() || (local_space && start_offset != [0.0; 3]) {
                return None;
            }
            return self.placed_radius_targets(site, origin, start_offset, radius, visible);
        }
        let sub = self.subject_comp()?;
        if site.entity != sub.entity || !radius.is_finite() || radius < 0.0 {
            return None;
        }
        let Some(frame) = self.spatial_frame() else {
            return (radius > 0.0 && sub.owner == 0).then(Vec::new);
        };
        if sub.owner == 0 && self.owner_input().is_none() && self.ai_control().is_some() {
            return (radius > 0.0).then(Vec::new);
        }
        let pose = self.pose()?;
        let base = if origin == 0 {
            [0.0; 3]
        } else if origin == sub.entity {
            pose.position
        } else {
            frame
                .actor_pose(origin)
                .map(|(p, _)| p)
                .unwrap_or(pose.position)
        };
        let center = [
            base[0] + start_offset[0],
            base[1] + start_offset[1],
            base[2] + start_offset[2],
        ];
        let team_mode = filter
            .get(crate::schema::fields::ENTITY_FILTER_RELATION)
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let hostile_flag = filter
            .get(crate::schema::fields::ENTITY_FILTER_CATEGORY)
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let relation = match (team_mode, hostile_flag) {
            (1, _) => 1u64,
            (2, _) => 2u64,
            (_, f) if (f & 1) != 0 && (f & 2) == 0 => 2u64,
            (_, f) if (f & 2) != 0 && (f & 1) == 0 => 1u64,
            _ => 0u64,
        };
        let mut hits = Vec::new();
        for candidate in frame.candidates() {
            let team_ok = match relation {
                1 => candidate.team == sub.team,
                2 => candidate.team != sub.team,
                _ => true,
            };
            if !team_ok {
                continue;
            }
            let target_pose = frame
                .measured_actor_pose(candidate.entity)
                .unwrap_or_else(|| frame.actor_target_pose(candidate.entity, candidate.position));
            let end = end_offset.map(|v| [base[0] + v[0], base[1] + v[1], base[2] + v[2]]);
            let dist = target_pose.surface_distance(center, end);
            if dist <= radius
                && (!visible
                    || frame.aim_point_visible(sight_origin.unwrap_or(center), target_pose))
            {
                hits.push(TrackedTarget {
                    entity: candidate.entity,
                    surface_distance: Some(dist),
                });
            }
        }
        hits.sort_by(|a, b| {
            a.surface_distance
                .unwrap_or(f64::INFINITY)
                .total_cmp(&b.surface_distance.unwrap_or(f64::INFINITY))
                .then_with(|| a.entity.cmp(&b.entity))
        });
        Some(hits)
    }

    fn placed_radius_targets(
        &self,
        site: Site,
        origin: u32,
        offset: [f64; 3],
        radius: f64,
        visible: bool,
    ) -> Option<Vec<TrackedTarget>> {
        let subject = self.publication_subject()?;
        if site.entity != subject.wire || origin != subject.wire {
            return None;
        }
        let pivot = subject.position?;
        let center = std::array::from_fn(|axis| pivot[axis] + offset[axis]);
        // The VM applies its own entity masks and condition to these samples.
        Some(
            self.spatial_frame()?
                .placed_radius_targets(center, radius, visible),
        )
    }

    pub(super) fn ecs_view_targets(
        &self,
        site: Site,
        query: &ViewTargetQuery<'_>,
    ) -> Option<Vec<u32>> {
        if self.owner_input().is_some() {
            return self.owner_view_targets(site, query);
        }
        let sub = self.subject_comp()?;
        (site.entity == sub.entity).then(Vec::new)
    }

    pub(super) fn ecs_contact_volume_targets(
        &self,
        site: Site,
        volume: ContactVolume,
    ) -> Option<Vec<ContactTarget>> {
        if self.owner_input().is_some() {
            return self.owner_contact_volume_targets(site, volume);
        }
        None
    }

    pub(super) fn ecs_ability_ground_ray(
        &self,
        site: Site,
        frame: u32,
        origin: [f64; 3],
        direction: [f64; 3],
        length: f64,
    ) -> Option<Option<SpatialRayHit>> {
        const ABILITY_GROUND_RAY_PROFILE: u16 = 0x1fdf;
        self.spatial_frame()?.profile_ray_cast(
            site,
            frame,
            origin,
            direction,
            length,
            ABILITY_GROUND_RAY_PROFILE,
        )
    }

    pub(super) fn ecs_spatial_ray_cast(
        &self,
        site: Site,
        vm_frame: u32,
        origin: [f64; 3],
        direction: [f64; 3],
        max_distance: f64,
    ) -> Option<Option<SpatialRayHit>> {
        self.spatial_frame()?
            .ray_cast(site, vm_frame, origin, direction, max_distance)
    }

    pub(super) fn ecs_profiled_static_ray(
        &self,
        site: Site,
        origin: [f64; 3],
        direction: [f64; 3],
        max_distance: f64,
        category: u16,
    ) -> Option<Option<SpatialRayHit>> {
        if self.owner_input().is_some() {
            return self.owner_profiled_static_ray(site, origin, direction, max_distance, category);
        }
        self.spatial_frame()?
            .profiled_static_ray(origin, direction, max_distance, category)
    }

    pub(super) fn ecs_spatial_actor_ray_cast(
        &self,
        site: Site,
        vm_frame: u32,
        origin: [f64; 3],
        direction: [f64; 3],
        max_distance: f64,
        targets: &[u32],
    ) -> Option<Option<SpatialActorRayHit>> {
        self.spatial_frame()?.actor_ray_cast(
            site,
            vm_frame,
            origin,
            direction,
            max_distance,
            targets,
        )
    }

    pub(super) fn ecs_hook_pull_geometry(&self, site: Site) -> Option<HookPullGeometry> {
        if self.owner_input().is_some() {
            return self.owner_hook_pull_geometry(site);
        }
        None
    }

    pub(super) fn ecs_spray_placement(
        &self,
        reach: f64,
        command_frame: Option<u32>,
    ) -> Option<Option<SprayPlacement>> {
        if self.owner_input().is_some() {
            return self.owner_spray_placement(reach, command_frame);
        }
        let pose = self.pose()?;
        let view = command_frame.and_then(|frame| {
            pose.command_views
                .iter()
                .rev()
                .find(|view| view.frame == frame)
        });
        let (eye, direction) = match view {
            Some(view) => (view.eye, view.direction),
            None => (
                pose.eye_position?,
                direction_for_angles(pose.movement.yaw, pose.movement.pitch),
            ),
        };
        self.spatial_frame()?.spray_placement(eye, direction, reach)
    }

    pub(super) fn ecs_ground_wave_targets(
        &self,
        site: Site,
        wave: &GroundWave,
        reach: f64,
    ) -> Option<Vec<u32>> {
        if self.owner_input().is_some() {
            return self.owner_ground_wave_targets(site, wave, reach);
        }
        let sub = self.subject_comp()?;
        if site.entity != sub.entity {
            return None;
        }
        self.spatial_frame()?
            .ground_wave_targets(site.entity, wave, reach)
    }

    pub(super) fn ecs_shockwave_targets(&self, site: Site, reach: f64) -> Option<Vec<u32>> {
        if self.owner_input().is_some() {
            return self.owner_shockwave_targets(site, reach);
        }
        None
    }

    pub(super) fn ecs_select_landing(&self, site: Site, reach: Option<f64>) -> LandingSelection {
        if self.owner_input().is_some() {
            return self.owner_select_landing(site, reach);
        }
        LandingSelection::Unhandled
    }
}
