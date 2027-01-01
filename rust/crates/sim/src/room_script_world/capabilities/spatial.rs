//! `WorldSpatial` implementation for `RoomScriptWorld`.

use serde_json::Value as Json;

use super::super::{RoomScriptWorld, components, components::*};
use crate::{
    game_combat::{RoomSpatialFrame, dynamic_definitions},
    script_expr::{SpatialActorRayHit, SpatialCandidate, SpatialRayHit},
    script_init::*,
    script_runtime::FRAME_MS,
};

impl WorldSpatial for RoomScriptWorld<'_> {
    fn has_dynamic_map_rigid_bodies(&self, site: Site) -> Option<bool> {
        if dynamic_definitions::is_authorized_site(self.world, site.entity, self.subject) {
            return dynamic_definitions::has_live_bodies(self.world);
        }
        self.ecs_has_dynamic_map_rigid_bodies(site)
    }

    #[allow(clippy::too_many_arguments)]
    fn cone_targets(
        &self,
        site: Site,
        origin: u32,
        offset: [f64; 3],
        radius: f64,
        angle: f64,
        visible: bool,
        filter: &Json,
    ) -> Option<Vec<u32>> {
        self.ecs_cone_targets(site, origin, offset, radius, angle, visible, filter)
    }

    #[allow(clippy::too_many_arguments)]
    fn cone_targets_with_cylinder(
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
        self.ecs_cone_targets_with_cylinder(
            site,
            origin,
            offset,
            radius,
            angle,
            cylinder_radius,
            visible,
            filter,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn cone_targets_directed(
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
        self.ecs_cone_targets_directed(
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
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn cone_targets_with_sight_origin(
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
        self.ecs_cone_targets_with_sight_origin(
            site,
            origin,
            offset,
            radius,
            angle,
            cylinder_radius,
            yaw_deg,
            pitch_deg,
            sight_origin,
            visible,
            filter,
        )
    }

    fn capsule_placement(
        &self,
        site: Site,
        request: crate::script_init::CapsulePlacement,
    ) -> Option<Option<[f64; 3]>> {
        self.spatial_frame()?
            .capsule_placement(site.entity, request)
    }

    fn tracked_targets(
        &mut self,
        site: Site,
        origin: u32,
        offset: [f64; 3],
        radius: f64,
        filter: &Json,
    ) -> Option<Vec<u32>> {
        self.ecs_tracked_targets(site, origin, offset, radius, filter)
    }

    #[allow(clippy::too_many_arguments)]
    fn swept_tracked_targets(
        &mut self,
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
        self.ecs_swept_tracked_targets(
            site,
            origin,
            start_offset,
            end_offset,
            local_space,
            radius,
            sight_origin,
            visible,
            filter,
        )
    }

    fn view_targets(&self, site: Site, query: &ViewTargetQuery<'_>) -> Option<Vec<u32>> {
        self.ecs_view_targets(site, query)
    }

    fn contact_volume_targets(
        &self,
        site: Site,
        volume: ContactVolume,
    ) -> Option<Vec<ContactTarget>> {
        self.ecs_contact_volume_targets(site, volume)
    }

    fn spatial_binding_owner_available(&self, site: Site) -> Option<bool> {
        self.ecs_spatial_binding_owner_available(site)
    }

    fn point_in_placement_area(&self, area: u32, point: [f64; 3]) -> Option<bool> {
        let areas = self.world.get_resource::<PlacementAreas>()?;
        Some(areas.0.get(&area)?.contains(point))
    }

    fn body_eye_position(&self, entity: u32) -> Option<[f64; 3]> {
        self.ecs_body_eye_position(entity)
    }

    fn body_hardpoint_position(&self, entity: u32, hardpoint: u64) -> Option<[f64; 3]> {
        self.ecs_body_hardpoint_position(entity, hardpoint)
    }

    fn body_hardpoint_frame(&self, entity: u32, hardpoint: u64) -> Option<[f64; 16]> {
        self.ecs_body_hardpoint_frame(entity, hardpoint)
    }

    fn body_hardpoint_fallback_position(&self, entity: u32, hardpoint: u64) -> Option<[f64; 3]> {
        self.ecs_body_hardpoint_fallback_position(entity, hardpoint)
    }

    fn placement_hardpoint_position(&self, entity: u32, hardpoint: u64) -> Option<[f64; 3]> {
        if let Some(body) = dynamic_definitions::get(self.world, entity) {
            return body.hardpoint(hardpoint);
        }
        self.pose()?
            .model_hardpoints
            .as_deref()
            .filter(|model| model.has_reference_positions())?;
        self.ecs_body_hardpoint_position(entity, hardpoint)
    }

    fn body_bone_point(&mut self, entity: u32, bone: u64, local: [f64; 3]) -> Option<[f64; 3]> {
        self.ecs_body_bone_point(entity, bone, local)
    }

    fn spray_placement(
        &self,
        reach: f64,
        command_frame: Option<u32>,
    ) -> Option<Option<SprayPlacement>> {
        self.ecs_spray_placement(reach, command_frame)
    }

    fn body_has_hardpoint(&self, site: Site, entity: u32, hardpoint: u64) -> Option<bool> {
        self.ecs_body_has_hardpoint(site, entity, hardpoint)
    }

    fn spatial_candidates(&self) -> Option<&[SpatialCandidate]> {
        self.spatial_frame().map(RoomSpatialFrame::candidates)
    }

    fn spatial_line_clear(&self, origin: [f64; 3], target: [f64; 3]) -> Option<bool> {
        self.spatial_frame()
            .and_then(|f| f.line_clear(origin, target))
    }

    fn radial_health_line_clear(
        &self,
        site: Site,
        target: u32,
        origin: [f64; 3],
        position: [f64; 3],
    ) -> Option<bool> {
        self.spatial_frame()?
            .radial_health_line_clear(site.entity, target, origin, position)
    }
    fn ability_ground_ray(
        &self,
        site: Site,
        frame: u32,
        origin: [f64; 3],
        direction: [f64; 3],
        length: f64,
    ) -> Option<Option<SpatialRayHit>> {
        self.ecs_ability_ground_ray(site, frame, origin, direction, length)
    }

    fn spatial_ray_cast(
        &self,
        site: Site,
        vm_frame: u32,
        origin: [f64; 3],
        direction: [f64; 3],
        max_distance: f64,
    ) -> Option<Option<SpatialRayHit>> {
        self.ecs_spatial_ray_cast(site, vm_frame, origin, direction, max_distance)
    }

    fn profiled_static_ray(
        &self,
        site: Site,
        origin: [f64; 3],
        direction: [f64; 3],
        max_distance: f64,
        category: u16,
    ) -> Option<Option<SpatialRayHit>> {
        self.ecs_profiled_static_ray(site, origin, direction, max_distance, category)
    }

    fn has_profiled_radius_targets(&self, site: Site) -> bool {
        self.publication_subject()
            .is_some_and(|subject| subject.wire == site.entity)
    }

    fn placed_radius_sample(&self, site: Site, sample_ms: u64) -> Option<bool> {
        self.publication_subject()
            .filter(|subject| subject.wire == site.entity)?
            .position?;
        let captured = self
            .world
            .get::<RoomPublicationSample>(self.subject)
            .map(|sample| sample.time_ms)
            .or_else(|| {
                self.spatial_frame()
                    .map(RoomSpatialFrame::script_sample_time_ms)
            });
        // A room capture at the start of a frame is valid when the VM polls
        // later in that frame. Deferred work must not read a future capture.
        Some(captured.is_some_and(|captured| {
            captured <= sample_ms && captured / FRAME_MS == sample_ms / FRAME_MS
        }))
    }

    fn profiled_radius_targets(
        &mut self,
        site: Site,
        sample_ms: u64,
        center: [f64; 3],
        radius: f64,
        profile: u64,
    ) -> Option<Vec<TrackedTarget>> {
        self.has_profiled_radius_targets(site).then_some(())?;
        let frame = self.spatial_frame()?;
        let frame_time = frame.script_sample_time_ms();
        let expected = self
            .world
            .get::<components::RoomPublicationSample>(self.subject)
            .map_or(frame_time, |sample| sample.time_ms);
        (sample_ms == expected).then_some(())?;
        frame.profiled_radius_targets(self.graphs(), site.entity, center, radius, profile)
    }

    fn entity_array_sample(&self, site: Site, sample_ms: u64) -> Option<bool> {
        self.publication_subject()
            .filter(|subject| subject.wire == site.entity)?;
        Some(
            self.world
                .get::<components::RoomPublicationSample>(self.subject)?
                .time_ms
                == sample_ms,
        )
    }

    fn spatial_actor_ray_cast(
        &self,
        site: Site,
        vm_frame: u32,
        origin: [f64; 3],
        direction: [f64; 3],
        max_distance: f64,
        targets: &[u32],
    ) -> Option<Option<SpatialActorRayHit>> {
        self.ecs_spatial_actor_ray_cast(site, vm_frame, origin, direction, max_distance, targets)
    }

    fn live_tag_targets(&self, site: Site, tag: u64) -> Option<Vec<u32>> {
        if !dynamic_definitions::is_authorized_site(self.world, site.entity, self.subject) {
            return None;
        }
        dynamic_definitions::live_targets(self.world, tag)
    }

    fn static_target(&self, tag: u64) -> Option<u32> {
        self.ecs_static_target(tag)
    }

    fn targets_with_tag(&self, site: Site, tag: u64, excluded: u64) -> Option<Vec<u32>> {
        self.ecs_targets_with_tag(site, tag, excluded)
    }

    fn tagged_placements(&self, site: Site, tag: u64) -> Option<&[u32]> {
        self.ecs_tagged_placements(site, tag)
    }

    fn tagged_collection_placements(&self, site: Site, tag: u64) -> Option<Vec<u32>> {
        self.ecs_tagged_collection_placements(site, tag)
    }

    fn tagged_scene_placements(&self, site: Site, tag: u64) -> Option<Vec<u32>> {
        let placements = self.scene_placements(site.entity)?;
        Some(
            placements
                .by_tag
                .get(&tag)
                .into_iter()
                .flat_map(|placements| placements.iter().copied())
                .collect(),
        )
    }

    fn tagged_placement_targets(
        &self,
        site: Site,
        tag: u64,
        center: [f64; 3],
        radius: f64,
    ) -> Option<Vec<u32>> {
        self.publication_subject()
            .filter(|subject| subject.wire == site.entity)?;
        let placements = self.world.get_resource::<RoomTaggedPlacements>()?;
        let radius_squared = radius * radius;
        Some(
            placements
                .by_tag
                .get(&tag)
                .into_iter()
                .flatten()
                .filter_map(|&entity| {
                    let distance_squared = placements
                        .poses
                        .get(&entity)?
                        .position
                        .iter()
                        .zip(center)
                        .map(|(coordinate, center)| (coordinate - center).powi(2))
                        .sum::<f64>();
                    (distance_squared <= radius_squared).then_some(entity)
                })
                .collect(),
        )
    }
}
