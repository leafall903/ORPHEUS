//! `WorldSpatial` capability sub-trait for StateScript hosts.

use serde_json::Value as Json;

use crate::script_expr::{self, SpatialCandidate};

use super::super::world_types::{
    CapsulePlacement, ContactTarget, ContactVolume, Site, TrackedTarget, ViewTargetQuery,
};

pub trait WorldSpatial {
    /// Whether this site's map physics backend has dynamic rigid bodies.
    /// None means the host cannot resolve the site or its backend.
    fn has_dynamic_map_rigid_bodies(&self, _site: Site) -> Option<bool> {
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn cone_targets(
        &self,
        _site: Site,
        _origin: u32,
        _offset: [f64; 3],
        _radius: f64,
        _angle: f64,
        _visible: bool,
        _filter: &Json,
    ) -> Option<Vec<u32>> {
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn cone_targets_with_cylinder(
        &self,
        site: Site,
        origin: u32,
        offset: [f64; 3],
        radius: f64,
        angle: f64,
        _cylinder_radius: f64,
        visible: bool,
        filter: &Json,
    ) -> Option<Vec<u32>> {
        self.cone_targets(site, origin, offset, radius, angle, visible, filter)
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
        _yaw_deg: Option<f64>,
        _pitch_deg: Option<f64>,
        visible: bool,
        filter: &Json,
    ) -> Option<Vec<TrackedTarget>> {
        self.cone_targets_with_cylinder(
            site,
            origin,
            offset,
            radius,
            angle,
            cylinder_radius,
            visible,
            filter,
        )
        .map(|ids| ids.into_iter().map(Into::into).collect())
    }

    /// Shape and visibility may have different authored world-space origins.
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
        if visible && sight_origin.is_some() {
            return None;
        }
        self.cone_targets_directed(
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

    fn tracked_targets(
        &mut self,
        _site: Site,
        _origin: u32,
        _offset: [f64; 3],
        _radius: f64,
        _filter: &Json,
    ) -> Option<Vec<u32>> {
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn swept_tracked_targets(
        &mut self,
        site: Site,
        origin: u32,
        start_offset: [f64; 3],
        _end_offset: Option<[f64; 3]>,
        _local_space: bool,
        radius: f64,
        _sight_origin: Option<[f64; 3]>,
        _visible: bool,
        filter: &Json,
    ) -> Option<Vec<TrackedTarget>> {
        Some(
            self.tracked_targets(site, origin, start_offset, radius, filter)?
                .into_iter()
                .map(TrackedTarget::from)
                .collect(),
        )
    }

    fn has_profiled_radius_targets(&self, _site: Site) -> bool {
        false
    }

    /// True when a static placement has a captured actor sample for this evaluation frame.
    /// False defers the query and None means this host does not supply placement samples.
    fn placed_radius_sample(&self, _site: Site, _sample_ms: u64) -> Option<bool> {
        None
    }

    /// State of a host-provided frozen entity sample. None selects the ordinary array path.
    fn entity_array_sample(&self, _site: Site, _sample_ms: u64) -> Option<bool> {
        None
    }

    /// Find visible candidates at the requested simulation timestamp.
    /// None means no sample is available. An empty list clears the previous result.
    fn profiled_radius_targets(
        &mut self,
        _site: Site,
        _sample_ms: u64,
        _center: [f64; 3],
        _radius: f64,
        _profile: u64,
    ) -> Option<Vec<TrackedTarget>> {
        None
    }

    /// None leaves the view query unavailable. An empty list is a completed query.
    fn view_targets(&self, _site: Site, _query: &ViewTargetQuery<'_>) -> Option<Vec<u32>> {
        None
    }

    fn contact_volume_targets(
        &self,
        _site: Site,
        _volume: ContactVolume,
    ) -> Option<Vec<ContactTarget>> {
        None
    }

    /// Availability of the native auxiliary view owner; false is known absence.
    fn spatial_binding_owner_available(&self, _site: Site) -> Option<bool> {
        None
    }

    /// Membership in the authored AREA attached to a placement, when available.
    fn point_in_placement_area(&self, _area: u32, _point: [f64; 3]) -> Option<bool> {
        None
    }

    /// The current world sample's eye anchor for a known body.
    fn body_eye_position(&self, _entity: u32) -> Option<[f64; 3]> {
        None
    }

    /// World-space position of an authored attachment on this body's selected model.
    fn body_hardpoint_position(&self, _entity: u32, _hardpoint: u64) -> Option<[f64; 3]> {
        None
    }

    /// The native world-space affine frame for a configured model hardpoint.
    fn body_hardpoint_frame(&self, _entity: u32, _hardpoint: u64) -> Option<[f64; 16]> {
        None
    }

    /// Position-only fallback for an admitted actor with unavailable model data.
    fn body_hardpoint_fallback_position(&self, _entity: u32, _hardpoint: u64) -> Option<[f64; 3]> {
        None
    }

    /// AREA membership requires an actual attachment, never an approximate eye anchor.
    fn placement_hardpoint_position(&self, _entity: u32, _hardpoint: u64) -> Option<[f64; 3]> {
        None
    }

    /// A zero bone selects the body frame. A named bone requires its selected model's transform.
    fn body_bone_point(&mut self, _entity: u32, _bone: u64, _local: [f64; 3]) -> Option<[f64; 3]> {
        None
    }

    /// A known model can confirm presence or absence. None means unavailable.
    /// Outer None means no query service. Inner None is a completed miss.
    fn spray_placement(
        &self,
        _reach: f64,
        _command_frame: Option<u32>,
    ) -> Option<Option<crate::script_init::types::SprayPlacement>> {
        None
    }

    fn body_has_hardpoint(&self, _site: Site, _entity: u32, _hardpoint: u64) -> Option<bool> {
        None
    }

    /// None means the current candidate snapshot is unavailable.
    fn spatial_candidates(&self) -> Option<&[SpatialCandidate]> {
        None
    }

    /// Whether static geometry leaves the segment clear. None is unavailable.
    fn spatial_line_clear(&self, _origin: [f64; 3], _target: [f64; 3]) -> Option<bool> {
        None
    }

    /// Hosts with dynamic barriers can also check the path to this recipient.
    fn radial_health_line_clear(
        &self,
        _site: Site,
        _target: u32,
        origin: [f64; 3],
        position: [f64; 3],
    ) -> Option<bool> {
        self.spatial_line_clear(origin, position)
    }

    /// Profile 002C selects static ability collision in build 104319.
    fn ability_ground_ray(
        &self,
        _site: Site,
        _frame: u32,
        _origin: [f64; 3],
        _direction: [f64; 3],
        _length: f64,
    ) -> Option<Option<script_expr::SpatialRayHit>> {
        None
    }

    /// None is unavailable, Some(None) is an available miss.
    fn capsule_placement(
        &self,
        _site: Site,
        _request: CapsulePlacement,
    ) -> Option<Option<[f64; 3]>> {
        None
    }

    /// None is unavailable, Some(None) is an available miss.
    fn spatial_ray_cast(
        &self,
        _site: Site,
        _vm_frame: u32,
        _origin: [f64; 3],
        _direction: [f64; 3],
        _max_distance: f64,
    ) -> Option<Option<script_expr::SpatialRayHit>> {
        None
    }

    /// A static cast using the owner's own collision category.
    fn profiled_static_ray(
        &self,
        _site: Site,
        _origin: [f64; 3],
        _direction: [f64; 3],
        _max_distance: f64,
        _category: u16,
    ) -> Option<Option<script_expr::SpatialRayHit>> {
        None
    }

    /// None is unavailable, Some(None) is an available miss.
    fn spatial_actor_ray_cast(
        &self,
        _site: Site,
        _vm_frame: u32,
        _origin: [f64; 3],
        _direction: [f64; 3],
        _max_distance: f64,
        _targets: &[u32],
    ) -> Option<Option<script_expr::SpatialActorRayHit>> {
        None
    }

    /// A tag query for a unique scene placement, independent of live body tags.
    fn static_target(&self, _tag: u64) -> Option<u32> {
        None
    }

    /// Ordered entities currently carrying the tag at this site, excluding retired
    /// placements and definitions. Return None if that inventory is unavailable.
    fn live_tag_targets(&self, _site: Site, _tag: u64) -> Option<Vec<u32>> {
        None
    }

    fn targets_with_tag(&self, _site: Site, _tag: u64, _excluded: u64) -> Option<Vec<u32>> {
        None
    }

    fn tagged_placements(&self, _site: Site, _tag: u64) -> Option<&[u32]> {
        None
    }

    /// Ordered scene placements for a collection node with authored tag operands.
    fn tagged_collection_placements(&self, site: Site, tag: u64) -> Option<Vec<u32>> {
        self.tagged_placements(site, tag).map(<[u32]>::to_vec)
    }

    /// Ordered static scene placements matching the tag read from an authored variable.
    fn tagged_scene_placements(&self, _site: Site, _tag: u64) -> Option<Vec<u32>> {
        None
    }

    /// Static map placements matching the authored tag and inclusive search radius.
    fn tagged_placement_targets(
        &self,
        _site: Site,
        _tag: u64,
        _center: [f64; 3],
        _radius: f64,
    ) -> Option<Vec<u32>> {
        None
    }
}
