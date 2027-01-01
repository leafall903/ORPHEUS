//! Owner-input-backed player ability, pet/possession, aura, targeting, and native
//! StateScript host helpers on [`RoomScriptWorld`].
//!
//! Activated purely by orthogonal component presence (`self.owner_input().is_some()`),
//! reading and mutating `ScriptSubjectComponent`, `ScriptPoseComponent`,
//! `ScriptVitalsComponent`, `ScriptTagsAndModsComponent`, `ScriptOwnerInputComponent`,
//! `ScriptRequestsOutboxComponent`, and `ScriptEnvResource`.

use serde_json::Value as Json;

use super::RoomScriptWorld;
use crate::{
    game_content::TUTORIAL_MODE,
    game_hitscan::direction_for_angles,
    pve_encounter::messages::{DefenderSighting, SIGHTING, SIGHTING_TAGS, SightingSource},
    schema::{classes, fields},
    script_expr::{EntityRelation, native_shape, valid_entity},
    script_init::{
        CapsulePlacement, HookPullGeometry, LandingSelection, MAX_INIT_WORK, PetSpawn, PlayScript,
        RoomMessage, Site, ViewSightProfile, ViewTargetQuery,
    },
    script_wire::{Value, Variables},
    world::GAME_MODE_ENTITY,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EntityVectorQuery {
    Forward,
    Right,
    Up,
    EyePosition,
}

const ENTITY_VECTOR_QUERIES: &[(&str, EntityVectorQuery)] = &[
    (classes::NATIVE_ENTITY_POSITION, EntityVectorQuery::Forward),
    (classes::NATIVE_ENTITY_FACING, EntityVectorQuery::Forward),
    (classes::NATIVE_ENTITY_DISTANCE, EntityVectorQuery::Right),
    (classes::NATIVE_ACTOR_BOUNDS, EntityVectorQuery::Up),
    (classes::NATIVE_ACTOR_ANGLES, EntityVectorQuery::EyePosition),
];

impl EntityVectorQuery {
    fn from_stu_class(class: &str) -> Option<Self> {
        ENTITY_VECTOR_QUERIES
            .iter()
            .find(|&&(name, _)| name == class)
            .map(|&(_, kind)| kind)
    }
}

impl RoomScriptWorld<'_> {
    pub(super) fn is_owner_site(&self, site: Site) -> bool {
        self.owner_input().is_some()
            && self
                .subject_comp()
                .is_some_and(|s| site.entity == s.entity && valid_entity(s.entity))
    }

    pub(super) fn owner_own_filter_flags(&self) -> u64 {
        let Some(sub) = self.subject_comp() else {
            return 0;
        };
        let mut flags = sub.body_filter;
        if self
            .graphs()
            .mode_scripts(self.mode())
            .is_some_and(|s| s.is_pve_encounter())
        {
            flags |= 1;
            if self
                .vitals_comp()
                .is_some_and(|v| v.vitals.death().is_some())
            {
                flags |= 0x10;
            }
        }
        flags
    }

    pub(crate) fn owner_primary_hero_body(&self) -> Option<u64> {
        let hero = self.subject_comp()?.hero;
        self.graphs().bodies().iter().find_map(|(&guid, body)| {
            (body.hero.as_deref().and_then(orpheus_core::parse_guid) == Some(hero)).then_some(guid)
        })
    }

    fn authored_pet_max_health(&self, graph_index: u32) -> Option<f64> {
        let graph = self.graphs().graph(graph_index)?;
        for node in &graph.nodes {
            if let Some(entries) = node
                .fields
                .get(fields::SNAPSHOT_ARMING_VAR)
                .or_else(|| node.fields.get(fields::OWNER_ABILITY_PARAM_B))
                .and_then(Json::as_array)
            {
                for entry in entries {
                    if entry
                        .pointer("/m_out_Var/m_identifier")
                        .and_then(Json::as_u64)
                        == Some(587)
                    {
                        if let Some(v) = entry
                            .pointer("/m_value/m_value")
                            .and_then(Json::as_f64)
                            .filter(|v| v.is_finite() && *v > 1.0)
                        {
                            return Some(v);
                        }
                    }
                }
            }
        }
        None
    }

    pub(super) fn owner_hook_pull_geometry(&self, site: Site) -> Option<HookPullGeometry> {
        if !self.is_owner_site(site)
            || self
                .vitals_comp()
                .is_some_and(|v| v.vitals.death().is_some())
        {
            return None;
        }
        let settings = &self.pose()?.mover_settings;
        let radius = settings.stand_radius.max(0.02);
        Some(HookPullGeometry {
            radius,
            segment: (settings.stand_height - settings.stand_pogo - 2.0 * radius).max(0.1 * radius),
            step_down: settings.step_down,
            slope_cos: settings.max_slope.to_radians().cos(),
        })
    }

    pub(super) fn owner_shockwave_targets(&self, site: Site, reach: f64) -> Option<Vec<u32>> {
        if !self.is_owner_site(site) {
            return None;
        }
        let frame = self.spatial_frame()?;
        let sub = self.subject_comp()?;
        let origin = self.pose()?.position;
        let radius = if reach.is_finite() && reach > 0.0 {
            reach
        } else {
            8.0
        };
        frame.break_in_sphere(origin, radius);
        let my_team = u8::try_from((sub.body_filter >> 23) & 31)
            .ok()
            .filter(|&bits| bits > 0)
            .map(|bits| bits.trailing_zeros() as u8);
        let mut out = Vec::new();
        for c in frame.candidates() {
            if c.entity == sub.entity {
                continue;
            }
            if my_team.is_some() && c.team == my_team {
                continue;
            }
            let dx = c.position[0] - origin[0];
            let dy = c.position[1] - origin[1];
            let dz = c.position[2] - origin[2];
            if dx.hypot(dz) <= radius && dy.abs() <= 4.0 {
                out.push(c.entity);
            }
        }
        Some(out)
    }

    pub(super) fn owner_select_landing(&self, site: Site, reach: Option<f64>) -> LandingSelection {
        if !self.is_owner_site(site) {
            return LandingSelection::Unhandled;
        }
        let Some(pose) = self.pose() else {
            return LandingSelection::Unhandled;
        };
        let Some(frame) = self.spatial_frame() else {
            return LandingSelection::Point(pose.position);
        };
        let Some(origin) = pose.eye_position else {
            return LandingSelection::Invalid;
        };
        let target_pose = frame.actor_target_pose(site.entity, pose.position);
        let dir = direction_for_angles(pose.movement.yaw, pose.movement.pitch);
        let node_opt = self
            .graphs()
            .graph(site.graph)
            .and_then(|g| site.node.and_then(|pos| g.node(pos)));
        let Some(reach) = reach
            .or_else(|| {
                node_opt.and_then(|n| {
                    n.field("m_range.m_value")
                        .or_else(|| n.field("m_distance.m_value"))
                        .or_else(|| n.field("m_radius.m_value"))
                        .or_else(|| {
                            crate::schema::node_field_chain(n, &[fields::OWNER_SCALAR_A, "m_value"])
                        })
                        .and_then(Json::as_f64)
                })
            })
            .filter(|&r| r.is_finite() && r > 0.0)
        else {
            return LandingSelection::Invalid;
        };
        let is_surface_wall_selector = node_opt.is_some_and(|n| {
            n.class == classes::NATIVE_ABILITY_SLOT
                && crate::schema::node_field_chain(n, &[fields::OWNER_SCALAR_B, "m_value"])
                    .and_then(Json::as_f64)
                    == Some(0.0)
                && crate::schema::node_field_chain(n, &[fields::OWNER_SCALAR_C, "m_value"])
                    .and_then(Json::as_f64)
                    == Some(0.0)
        });
        let vm_frame = pose.movement.frame.unwrap_or(0);
        let max_slope_cos = pose
            .mover_settings
            .max_slope
            .to_radians()
            .clamp(0.0, 1.5707845)
            .cos();
        if is_surface_wall_selector {
            let probe = match frame.ray_cast(site, vm_frame, origin, dir, reach).flatten() {
                Some(hit) if hit.normal[1] >= max_slope_cos => hit.point,
                Some(hit) => {
                    let backoff = if hit.normal[1] < 0.5 { 0.95 } else { 0.35 };
                    [
                        hit.point[0] + hit.normal[0] * backoff,
                        hit.point[1] + hit.normal[1] * backoff,
                        hit.point[2] + hit.normal[2] * backoff,
                    ]
                }
                None => crate::static_ray::along(origin, dir, reach),
            };
            let down_origin = [probe[0], probe[1] + target_pose.eye, probe[2]];
            return match frame
                .ray_cast(site, vm_frame, down_origin, [0.0, -1.0, 0.0], reach * 2.0)
                .flatten()
            {
                Some(floor) if floor.normal[1] >= max_slope_cos => {
                    LandingSelection::Point(floor.point)
                }
                _ => LandingSelection::Invalid,
            };
        }
        let step_up = pose.mover_settings.step_up.max(0.1);
        let radius = target_pose.radius.max(0.1);
        let height = target_pose.height.max(radius * 2.0);

        // Capsule-aware multi-ray forward probe (lateral fan × vertical band) so thin
        // railing slats/gaps cannot be slipped through by a single eye ray.
        let horiz_len = dir[0].hypot(dir[2]);
        let right = if horiz_len > 1e-5 {
            [dir[2] / horiz_len, 0.0, -dir[0] / horiz_len]
        } else {
            [1.0, 0.0, 0.0]
        };
        let lateral_offsets = [-radius * 0.75, 0.0, radius * 0.75];
        let vertical_offsets = [step_up, height * 0.5, origin[1] - pose.position[1]];
        let mut nearest_hit: Option<crate::script_expr::SpatialRayHit> = None;
        for &vy in &vertical_offsets {
            for &lx in &lateral_offsets {
                let ray_origin = [
                    pose.position[0] + right[0] * lx,
                    pose.position[1] + vy,
                    pose.position[2] + right[2] * lx,
                ];
                if let Some(hit) = frame
                    .ray_cast(site, vm_frame, ray_origin, dir, reach)
                    .flatten()
                {
                    let is_closer = nearest_hit.is_none_or(|prev| hit.distance < prev.distance);
                    if is_closer {
                        nearest_hit = Some(hit);
                    }
                }
            }
        }

        let candidate_raw = match nearest_hit {
            Some(hit) if hit.normal[1] >= max_slope_cos => {
                // Keep the hit along the primary eye-ray projection so a side wall hit on
                // an offset ray doesn't snap the landing laterally.
                let dist = (hit.distance - radius * 0.15).max(0.0);
                let projected = crate::static_ray::along(origin, dir, dist);
                [projected[0], hit.point[1], projected[2]]
            }
            Some(hit) => {
                // Back off along the blocking surface normal by slightly more than the capsule radius.
                let backoff = radius * 1.05;
                let probe = [
                    hit.point[0] + hit.normal[0] * backoff,
                    hit.point[1] + hit.normal[1] * backoff,
                    hit.point[2] + hit.normal[2] * backoff,
                ];
                // Do not blindly jump upward by target_pose.eye (which teleports over railings
                // when aiming upward from beneath a ledge/railing). Only lift up to step_up,
                // further clamped by any ceiling/railing overhang above `probe`.
                let safe_lift = frame
                    .ray_cast(site, vm_frame, probe, [0.0, 1.0, 0.0], step_up)
                    .flatten()
                    .map_or(step_up, |up| (up.distance - 0.05).max(0.0));
                let down_origin = [probe[0], probe[1] + safe_lift, probe[2]];
                let Some(floor) = frame
                    .ray_cast(site, vm_frame, down_origin, [0.0, -1.0, 0.0], reach * 2.0)
                    .flatten()
                else {
                    return LandingSelection::Invalid;
                };
                if floor.normal[1] < max_slope_cos {
                    return LandingSelection::Invalid;
                }
                floor.point
            }
            None => {
                let probe = crate::static_ray::along(origin, dir, reach);
                let safe_lift = frame
                    .ray_cast(site, vm_frame, probe, [0.0, 1.0, 0.0], step_up)
                    .flatten()
                    .map_or(step_up, |up| (up.distance - 0.05).max(0.0));
                let down_origin = [probe[0], probe[1] + safe_lift, probe[2]];
                let Some(floor) = frame
                    .ray_cast(site, vm_frame, down_origin, [0.0, -1.0, 0.0], reach * 2.0)
                    .flatten()
                else {
                    return LandingSelection::Invalid;
                };
                if floor.normal[1] < max_slope_cos {
                    return LandingSelection::Invalid;
                }
                floor.point
            }
        };

        // Validate full capsule clearance at the candidate landing point.
        let validated = match frame.capsule_placement(
            site.entity,
            CapsulePlacement {
                point: candidate_raw,
                height,
                radius,
                vertical_offset: 0.0,
                allow_adjustment: false,
            },
        ) {
            Some(Some(pos)) => pos,
            Some(None) => return LandingSelection::Invalid,
            None => candidate_raw,
        };

        // Path continuity / anti-tunneling check: reject landings across an intact
        // solid partition (e.g., railing or thin wall) at body or step-up height.
        let check_heights = [step_up, height * 0.5];
        for h in check_heights {
            let start = [pose.position[0], pose.position[1] + h, pose.position[2]];
            let end = [validated[0], validated[1] + h, validated[2]];
            if frame.line_clear(start, end) == Some(false) {
                return LandingSelection::Invalid;
            }
        }

        // Cliff-edge / railing-edge support inset check: verify walkable ground exists
        // both directly under the landing point and inset by radius * 0.5 along approach.
        let app_dx = validated[0] - pose.position[0];
        let app_dz = validated[2] - pose.position[2];
        let app_dist = app_dx.hypot(app_dz);
        if app_dist > radius * 0.5 {
            let inset_dist = radius * 0.5;
            let inset_pt = [
                validated[0] - (app_dx / app_dist) * inset_dist,
                validated[1] + step_up,
                validated[2] - (app_dz / app_dist) * inset_dist,
            ];
            let inset_ok = frame
                .ray_cast(site, vm_frame, inset_pt, [0.0, -1.0, 0.0], step_up + 0.6)
                .flatten()
                .is_some_and(|hit| {
                    hit.normal[1] >= max_slope_cos
                        && (hit.point[1] - validated[1]).abs() <= step_up + 0.5
                });
            if !inset_ok {
                return LandingSelection::Invalid;
            }
        }

        LandingSelection::Point(validated)
    }

    pub(super) fn owner_view_targets(
        &self,
        site: Site,
        query: &ViewTargetQuery<'_>,
    ) -> Option<Vec<u32>> {
        if !self.is_owner_site(site) || query.source != site.entity {
            return None;
        }
        let frame = self.spatial_frame()?;
        if query.sight.is_none() && query.profile != 0 {
            if let Some(empty) = frame.empty_view_targets(query) {
                return Some(empty);
            }
            let fallback = ViewSightProfile {
                static_mask: self
                    .graphs()
                    .static_ray_category(query.profile)
                    .unwrap_or_else(|| frame.terrain_category()),
                block_actor_flags: 0,
                samples: vec![0.5],
            };
            return frame.view_targets(&ViewTargetQuery {
                sight: Some(&fallback),
                ..*query
            });
        }
        frame.view_targets(query)
    }

    pub(super) fn owner_spawn_pet(&mut self, site: Site, spawn: PetSpawn) -> Option<u32> {
        if !self.is_owner_site(site)
            || self
                .vitals_comp()
                .is_some_and(|v| v.vitals.death().is_some())
        {
            return None;
        }
        let pet_id = crate::game_combat::next_pet_wire_id();
        if spawn.possessable && self.graphs().entity_body(spawn.definition).is_some() {
            self.tags_mods_mut()?
                .spawned_possessables
                .insert(pet_id, spawn.definition);
            // A body boards at once during its startup. One summoned in play
            // (Call Mech) falls first, and its own script reports the landing
            // the owner waits for before boarding.
            if self.env().frame == 0 || self.env().spatial_frame.is_none() {
                return Some(pet_id);
            }
        }
        let (entity, own_pos, yaw) = {
            let sub = self.subject_comp()?;
            let pose = self.pose()?;
            (sub.entity, pose.position, pose.movement.yaw)
        };
        let spawn_yaw = spawn
            .direction
            .filter(|d| d[0].hypot(d[2]) > 1e-4)
            .map(|d| (d[0].atan2(d[2]) * 65_536.0 / std::f64::consts::TAU).round() as i32)
            .unwrap_or(yaw);
        let pos = spawn.position.unwrap_or(own_pos);
        let authored_pools = self
            .graphs()
            .entity_body(spawn.definition)
            .and_then(|body| {
                crate::game_pools::authored_pools(self.graphs(), body)
                    .ok()
                    .flatten()
            });
        let max_health = authored_pools
            .map(|p| p.total())
            .filter(|h| *h > 0.0)
            .or_else(|| self.authored_pet_max_health(site.graph));
        let create_flags = self.graphs().entity_create_components(spawn.definition);
        let effective_attach = if create_flags.forbids_parent_attachment() {
            None
        } else {
            spawn.attach
        };
        let local_offset = effective_attach.map(|_| {
            if let Some(world_pos) = spawn.position {
                let dx = world_pos[0] - own_pos[0];
                let dy = (world_pos[1] - own_pos[1]).clamp(0.0, 2.2);
                let dz = world_pos[2] - own_pos[2];
                let rad = f64::from(yaw) * std::f64::consts::TAU / 65_536.0;
                let (sin, cos) = rad.sin_cos();
                let local_x = (dx * cos - dz * sin).clamp(-2.0, 2.0);
                let mut local_z = (dx * sin + dz * cos).clamp(-2.0, 2.0);
                let y = if spawn.bone_attached {
                    if local_z < 0.85 {
                        local_z = 1.35;
                    }
                    dy.clamp(1.05, 1.45)
                } else {
                    dy
                };
                if spawn.bone_attached {
                    [0.0, y, local_z]
                } else {
                    [local_x, y, local_z]
                }
            } else if spawn.bone_attached {
                let eye_h = self
                    .pose()
                    .and_then(|p| p.eye_position.map(|e| e[1] - p.position[1]))
                    .unwrap_or(0.0);
                [0.0, eye_h, 0.0]
            } else {
                [0.0, 0.0, 0.0]
            }
        });
        let cached_hp = max_health
            .or_else(|| self.vitals_comp().map(|v| v.vitals.maximum()))
            .unwrap_or(0.0);
        self.tags_mods_mut()?
            .pet_positions
            .insert(pet_id, (pos, cached_hp));
        let native_pose = spawn
            .bone_local_offset(self)
            .zip(effective_attach)
            .zip(spawn.bone)
            .map(|((position, parent), bone)| crate::world::Movement {
                position,
                parent: Some((parent, bone as u32)),
                ..crate::world::Movement::default()
            });
        let frame = self.env().spatial_frame.clone();
        if let Some(outbox) = self.requests_mut() {
            outbox.script_requests.queue_spawn_pet_for_owner(
                frame.as_deref(),
                entity,
                pet_id,
                spawn.pet_owner,
                spawn.definition,
                effective_attach,
                pos,
                spawn_yaw,
                max_health,
                local_offset,
                native_pose,
            );
        }
        Some(pet_id)
    }

    pub(super) fn owner_despawn_pet(&mut self, site: Site, pet_entity: u32) -> bool {
        if !self.is_owner_site(site) {
            return false;
        }
        let Some(entity) = self.subject_comp().map(|s| s.entity) else {
            return false;
        };
        if let Some(tags) = self.tags_mods_mut() {
            tags.pet_positions.remove(&pet_entity);
            tags.spawned_possessables.remove(&pet_entity);
            if valid_entity(pet_entity) {
                tags.bound_projectiles.insert(pet_entity);
            }
        }
        let frame = self.env().spatial_frame.clone();
        if let (Some(frame), Some(outbox)) = (frame.as_deref(), self.requests_mut()) {
            outbox
                .script_requests
                .queue_despawn_pet(frame, entity, pet_entity);
        }
        true
    }

    pub(super) fn owner_request_possess_entity(&mut self, site: Site, target: u32) -> bool {
        if !self.is_owner_site(site) {
            return false;
        }
        let Some(body_def) = self.subject_comp().map(|s| s.body_definition) else {
            return false;
        };
        let Some(definition) = self
            .tags_mods()
            .and_then(|t| t.spawned_possessables.get(&target).copied())
        else {
            return false;
        };
        if definition != body_def
            && (self.graphs().bodies().contains_key(&definition)
                || self.graphs().entity_body(definition).is_some())
        {
            if let Some(tags) = self.tags_mods_mut() {
                tags.pending_body_swap = Some(definition);
                return true;
            }
        }
        false
    }

    pub(super) fn owner_observe_local_game_message(&mut self, site: Site, message: u64) {
        if !self.is_owner_site(site) || !self.env().unpossess_messages.contains(&message) {
            return;
        }
        let Some(body_def) = self.subject_comp().map(|s| s.body_definition) else {
            return;
        };
        if let Some(primary) = self.owner_primary_hero_body() {
            if primary != body_def {
                if let Some(tags) = self.tags_mods_mut() {
                    tags.pending_body_swap = Some(primary);
                }
            }
        }
    }

    pub(super) fn owner_request_corpse_retirement(&mut self, site: Site, entity: u32) -> bool {
        if !self.is_owner_site(site) || !valid_entity(entity) {
            return false;
        }
        let Some((own_entity, body_def)) =
            self.subject_comp().map(|s| (s.entity, s.body_definition))
        else {
            return false;
        };
        if entity == own_entity {
            if let Some(primary) = self.owner_primary_hero_body() {
                if primary != body_def {
                    if let Some(tags) = self.tags_mods_mut() {
                        tags.pending_body_swap = Some(primary);
                        return true;
                    }
                }
            }
            return false;
        }
        let is_pet = self.tags_mods().is_some_and(|t| {
            t.pet_positions.contains_key(&entity) || t.spawned_possessables.contains_key(&entity)
        });
        if is_pet {
            return self.owner_despawn_pet(site, entity);
        }
        false
    }

    pub(super) fn owner_duplicate_target_entity(&mut self, site: Site, target: u32) -> bool {
        if !self.is_owner_site(site) || !valid_entity(target) {
            return false;
        }
        let Some((entity, body_def)) = self.subject_comp().map(|s| (s.entity, s.body_definition))
        else {
            return false;
        };
        if target == entity {
            return false;
        }
        let frame = self.env().spatial_frame.clone();
        let Some(frame) = frame.as_deref() else {
            return false;
        };
        self.requests_mut().is_some_and(|o| {
            o.script_requests
                .queue_start_duplicate(frame, entity, target, body_def)
        })
    }

    pub(super) fn owner_set_target_aura(
        &mut self,
        site: Site,
        targets: &[u32],
        effect: u64,
        param: Option<f64>,
        parameters: &Variables,
        elapsed_ms: u64,
    ) -> bool {
        if !self.is_owner_site(site) {
            return false;
        }
        let Some((entity, body_filter, position)) = self.subject_comp().and_then(|s| {
            let pos = self.pose()?.position;
            Some((s.entity, s.body_filter, pos))
        }) else {
            return false;
        };
        let frame = self.env().spatial_frame.clone();
        if targets.is_empty() {
            let removed = self
                .tags_mods_mut()
                .and_then(|t| t.active_auras.remove(&site));
            let hack_params = (effect != 0 && param.is_none())
                .then(|| {
                    let forward = self
                        .pose()
                        .map(|p| direction_for_angles(p.movement.yaw, p.movement.pitch))
                        .unwrap_or([0.0, 0.0, 1.0]);
                    let node = self
                        .graphs()
                        .graph(site.graph)
                        .and_then(|g| site.node.and_then(|pos| g.node(pos)));
                    let hack_range = node
                        .and_then(|n| {
                            n.field("m_radius.m_value")
                                .or_else(|| {
                                    crate::schema::node_field_chain(
                                        n,
                                        &[fields::WEAPON_REACH, "m_value"],
                                    )
                                })
                                .and_then(Json::as_f64)
                        })
                        .filter(|&r| r.is_finite() && r > 0.0)?;
                    let duration_secs = node
                        .and_then(|n| {
                            n.field("m_duration.m_value")
                                .or_else(|| n.field("m_timeout.m_value"))
                                .and_then(Json::as_f64)
                        })
                        .filter(|&d| d.is_finite() && d > 0.0)?;
                    let duration_ticks = (duration_secs
                        / crate::game_clock::TICK_PERIOD.as_secs_f64())
                    .ceil() as u32;
                    Some((forward, hack_range, duration_ticks))
                })
                .flatten();
            if let (Some(frame), Some(outbox)) = (frame.as_deref(), self.requests_mut()) {
                if let Some((prev, prev_effect, _)) = removed {
                    for prev_target in prev {
                        if valid_entity(prev_target) {
                            outbox.script_requests.queue_detach_aura_status(
                                frame,
                                prev_target,
                                site,
                                prev_effect,
                            );
                        }
                    }
                }
                if let Some((forward, hack_range, duration_ticks)) = hack_params {
                    outbox.script_requests.queue_hack_health_pack(
                        frame,
                        entity,
                        position,
                        forward,
                        hack_range,
                        duration_ticks,
                    );
                }
            }
            return true;
        }
        let previously_latched = self
            .tags_mods()
            .and_then(|t| t.active_auras.get(&site))
            .map(|(prev, _, _)| prev.clone())
            .unwrap_or_default();
        if let Some(tags) = self.tags_mods_mut() {
            tags.active_auras
                .insert(site, (targets.to_vec(), effect, param));
        }
        let Some(frame) = frame.as_deref() else {
            return true;
        };
        let Some(outbox) = self.requests_mut() else {
            return true;
        };
        for &prev_target in &previously_latched {
            if valid_entity(prev_target) && !targets.contains(&prev_target) {
                outbox
                    .script_requests
                    .queue_detach_aura_status(frame, prev_target, site, effect);
            }
        }
        let dt = (elapsed_ms as f64 / 1000.0).min(0.05);
        let own_team = crate::match_scene::team_from_spawn_filter(body_filter);
        for &target in targets {
            if !valid_entity(target) {
                continue;
            }
            if !previously_latched.contains(&target) {
                outbox.script_requests.queue_attach_aura_status(
                    frame,
                    target,
                    site,
                    effect,
                    parameters.clone(),
                );
            }
            let is_ally = target == entity
                || frame
                    .candidates()
                    .iter()
                    .find(|c| c.entity == target)
                    .is_some_and(|c| own_team.is_some() && c.team == own_team);
            if is_ally && dt > 0.0 && effect == 0 {
                if let Some(rate) = param.filter(|r| r.is_finite() && *r > 1.0 && *r <= 300.0) {
                    outbox
                        .script_requests
                        .queue_health(frame, target, rate * dt);
                }
            }
        }
        true
    }

    pub(super) fn owner_send_message(
        &mut self,
        site: Site,
        target: u32,
        message: u64,
        parameters: &Variables,
    ) -> bool {
        if !self.is_owner_site(site) {
            return false;
        }
        let Some((entity, controller, body_filter)) = self
            .subject_comp()
            .map(|s| (s.entity, s.controller, s.body_filter))
        else {
            return false;
        };
        if self
            .graphs()
            .mode_scripts(self.mode())
            .is_some_and(|s| s.is_pve_encounter())
            && message == SIGHTING
            && self
                .owner_input()
                .is_some_and(|o| o.defenders.contains(&target) && o.sightings.len() < MAX_INIT_WORK)
        {
            let position = self.pose().map_or([0.0; 3], |p| p.position);
            let tags = SIGHTING_TAGS.map(|tag| self.ecs_has_target_tag(site, entity, tag));
            if let Some(owner) = self.owner_input_mut() {
                owner.sightings.push(DefenderSighting {
                    target,
                    source: SightingSource {
                        entity,
                        position,
                        tags,
                        filter_flags: Some(body_filter),
                    },
                    parameters: parameters.clone(),
                });
                return true;
            }
        }
        let frame = self.env().spatial_frame.clone();
        if (target == GAME_MODE_ENTITY || target == controller) && frame.is_some() {
            return true;
        }
        if valid_entity(target) {
            if let (Some(frame), Some(outbox)) = (frame.as_deref(), self.requests_mut()) {
                outbox.script_requests.queue_authored_message(
                    frame,
                    target,
                    RoomMessage {
                        id: message,
                        parameters: parameters.clone(),
                    },
                );
                return true;
            }
        }
        false
    }

    pub(super) fn owner_route_game_message(
        &mut self,
        site: Site,
        message: u64,
        parameters: &Variables,
    ) -> bool {
        if !self.is_owner_site(site) {
            return false;
        }
        let Some(entity) = self.subject_comp().map(|s| s.entity) else {
            return false;
        };
        let frame = self.env().spatial_frame.clone();
        if let (Some(frame), Some(outbox)) = (frame.as_deref(), self.requests_mut()) {
            outbox.script_requests.queue_broadcast_others(
                frame,
                entity,
                RoomMessage {
                    id: message,
                    parameters: parameters.clone(),
                },
            );
        }
        true
    }

    pub(super) fn owner_play_script(
        &mut self,
        site: Site,
        target: u32,
        request: PlayScript,
    ) -> bool {
        if !self.is_owner_site(site) {
            return false;
        }
        let Some(entity) = self.subject_comp().map(|s| s.entity) else {
            return false;
        };
        let graphs = std::sync::Arc::clone(&self.env().graphs);
        let frame = self.env().spatial_frame.clone();
        if valid_entity(target) {
            if let Some(ticks) =
                crate::game_combat::extract_play_script_stun_ticks(&graphs, &request)
            {
                if let (Some(frame), Some(outbox)) = (frame.as_deref(), self.requests_mut()) {
                    outbox.script_requests.queue_stun(frame, target, ticks);
                }
            }
        }
        if target != entity && valid_entity(target) {
            if graphs.graph(request.graph).is_some() && !graphs.is_client_only_graph(request.graph)
            {
                if let Some(outbox) = self.requests_mut() {
                    if frame.as_deref().is_some_and(|frame| {
                        outbox.script_requests.queue_play_script(
                            frame,
                            site,
                            target,
                            request.clone(),
                        )
                    }) || outbox.script_requests.queue_pending_pet_play(
                        site,
                        target,
                        request.clone(),
                    ) {
                        return true;
                    }
                }
            }
            if self.tags_mods().is_some_and(|t| {
                t.pet_positions.contains_key(&target)
                    || t.spawned_possessables.contains_key(&target)
            }) {
                return true;
            }
        }
        graphs.is_client_only_graph(request.graph) || graphs.graph(request.graph).is_some()
    }

    pub(super) fn owner_queue_equipped_voice(
        &mut self,
        site: Site,
        slot: usize,
        choose: &mut dyn FnMut(usize) -> usize,
    ) -> bool {
        let Some(effect) = self
            .owner_input()
            .and_then(|o| o.wheel_cosmetics.voice_effects.get(slot).copied())
        else {
            return false;
        };
        let frame = self.env().spatial_frame.clone();
        let Some((cue, listeners)) = frame.as_deref().and_then(|frame| {
            frame.actor_voice_request(
                site.entity,
                crate::game_combat::ActorVoiceQuery::EquippedEffect(effect),
                choose,
            )
        }) else {
            return false;
        };
        self.ecs_queue_room_cue(site, &listeners, cue)
    }

    pub(super) fn owner_related_entity(
        &self,
        site: Site,
        relation: EntityRelation,
        entity: u32,
    ) -> Option<u32> {
        let sub = self.subject_comp()?;
        if !self.is_owner_site(site)
            || !valid_entity(sub.controller)
            || sub.controller == sub.entity
        {
            return None;
        }
        let pose = self.pose()?;
        let host = crate::entity_script_host::EntityHostIdentity {
            body: sub.entity,
            controller: sub.controller,
            team: 0,
            position: pose.position,
            movement: pose.movement,
        };
        if let Some(resolved) = crate::entity_script_host::EntityScriptHost::resolve_relation(
            host,
            relation,
            entity,
            sub.in_transfer_startup,
        ) {
            return Some(resolved);
        }
        if matches!(relation, EntityRelation::OwningController)
            && self.spatial_frame().is_some_and(|frame| {
                !valid_entity(entity) || frame.is_unowned_body(entity) || frame.is_retired(entity)
            })
        {
            return Some(0);
        }
        match relation {
            EntityRelation::OwningController => self.spatial_frame()?.actor_owner(entity),
            EntityRelation::CurrentPossessor => {
                let frame = self.spatial_frame()?;
                if !valid_entity(entity) {
                    Some(0)
                } else {
                    frame.actor_owner(entity).or(Some(0))
                }
            }
            EntityRelation::CreatorBody => self.spatial_frame()?.actor_creator(entity),
            EntityRelation::Participant => {
                if !valid_entity(entity) {
                    Some(0)
                } else if let Some(frame) = self.spatial_frame() {
                    frame
                        .actor_creator(entity)
                        .or_else(|| frame.actor_owner(entity))
                        .or(Some(entity))
                } else {
                    Some(entity)
                }
            }
            EntityRelation::PossessedBody if !valid_entity(entity) => Some(0),
            EntityRelation::ControllerBodyField
                if entity == sub.controller || entity == sub.entity || !valid_entity(entity) =>
            {
                Some(0)
            }
            EntityRelation::AiControlEntity
                if entity == sub.controller
                    || (entity == sub.entity && !sub.in_transfer_startup) =>
            {
                Some(sub.controller)
            }
            EntityRelation::AiControlEntity
                if entity == sub.entity || self.spatial_frame().is_some() =>
            {
                Some(0)
            }
            _ => None,
        }
    }

    pub(super) fn owner_native(&self, site: Site, config: &Json) -> Option<Value> {
        let sub = self.subject_comp()?;
        let pose = self.pose()?;
        let is_owner = self.is_owner_site(site);
        // The evaluator has already validated the definition and owner operands.
        if is_owner
            && config["$"] == classes::NATIVE_HARDPOINT_QUERY
            && native_shape(
                &config[fields::ABILITY_TARGET_OPERAND],
                classes::NATIVE_ACTOR_HEALTH_RATIO,
                Some("m_entity"),
            )
            && native_shape(
                &config[fields::ABILITY_TARGET_OPERAND]["m_entity"],
                classes::TARGET_ARRAY_FILTER,
                None,
            )
        {
            return Some(Value::Integer(0));
        }
        if is_owner
            && config.get("m_hardPoint").is_none_or(Json::is_null)
            && config
                .get("m_entity")
                .is_some_and(|entity| native_shape(entity, classes::TARGET_ARRAY_FILTER, None))
        {
            if let Some(kind) = config
                .get("$")
                .and_then(Json::as_str)
                .and_then(EntityVectorQuery::from_stu_class)
            {
                let yaw = f64::from(pose.movement.yaw) * std::f64::consts::TAU / 65_536.0;
                let (sin, cos) = yaw.sin_cos();
                let vector = match kind {
                    EntityVectorQuery::Forward => [sin, 0.0, cos],
                    EntityVectorQuery::Right => [cos, 0.0, -sin],
                    EntityVectorQuery::Up => [0.0, 1.0, 0.0],
                    EntityVectorQuery::EyePosition => pose.eye_position.unwrap_or(pose.position),
                };
                return Some(Value::Vector(vector.map(|v| f64::from(v as f32))));
            }
        }
        if is_owner {
            if crate::pve_encounter::messages::sighting_selector(config) {
                if let Some(owner) = self.owner_input() {
                    if !owner.defenders.is_empty() {
                        return Some(crate::pve_encounter::messages::recipients(&owner.defenders));
                    }
                }
                if let Some(frame) = self.spatial_frame() {
                    let bits = (sub.body_filter >> 23) & 31;
                    let own_team = (bits != 0).then(|| bits.trailing_zeros() as u8);
                    let allies: Vec<Value> = frame
                        .candidates()
                        .iter()
                        .filter(|c| {
                            c.entity != sub.entity && own_team.is_some() && c.team == own_team
                        })
                        .map(|c| Value::Entity(c.entity))
                        .collect();
                    return Some(Value::Array(allies));
                }
            }
            if crate::pve_encounter::messages::self_team_query(config) {
                let team = (sub.body_filter >> 23) & 31;
                return Some(Value::Integer(if team == 0 {
                    -1
                } else {
                    i64::from(team.trailing_zeros())
                }));
            }
        }
        match config.get("$")?.as_str()? {
            classes::NATIVE_ENTITY_STATE_QUERY => Some(Value::Entity(sub.entity)),
            classes::NATIVE_ABILITY_STATE => {
                const THROTTLE_UNIT: f32 = 1.0 / 127.0;
                let [right, forward] = pose
                    .throttles
                    .map(|byte| f64::from(f32::from(byte) * THROTTLE_UNIT));
                Some(Value::Vector([right, forward, 0.0]))
            }
            classes::NATIVE_ABILITY_RESOURCE
                if is_owner
                    && self.mode() != 0
                    && self
                        .owner_related_entity(site, EntityRelation::OwningController, sub.entity)
                        .is_some()
                    && crate::script_expr::native_fields(
                        config,
                        &[fields::OWNER_ABILITY_PARAM_A, "m_value"],
                    )
                    && config[fields::OWNER_ABILITY_PARAM_A].as_u64() == Some(1) =>
            {
                let inner = config.get("m_value")?;
                if !native_shape(inner, classes::NATIVE_ENTITY_TEAM, Some("m_resourceKey"))
                    || inner.get("m_resourceKey") != Some(&Json::Null)
                {
                    return None;
                }
                self.owner_native(site, inner)
            }
            classes::NATIVE_ENTITY_TEAM => Some(Value::Asset(self.mode())),
            classes::NATIVE_ABILITY_TARGET if is_owner => Some(Value::Float(
                crate::mover_settings::MoverSettings::default().run_forward,
            )),
            classes::ENTITY_TAG_METADATA
                if is_owner
                    && native_shape(config, classes::ENTITY_TAG_METADATA, None)
                    && self.ecs_entity_exists(GAME_MODE_ENTITY) == Some(true) =>
            {
                Some(Value::Entity(GAME_MODE_ENTITY))
            }
            classes::NATIVE_EQUIPPED_COSMETIC
                if is_owner
                    && self.ecs_entity_exists(GAME_MODE_ENTITY) == Some(false)
                    && native_shape(
                        config,
                        classes::NATIVE_EQUIPPED_COSMETIC,
                        Some("m_entity"),
                    )
                    && config.get("m_entity").is_some_and(|mode| {
                        native_shape(mode, classes::ENTITY_TAG_METADATA, None)
                    }) =>
            {
                Some(Value::Bool(false))
            }
            classes::NATIVE_ACTOR_STATUS => Some(Value::Bool(false)),
            classes::NATIVE_ABILITY_LANDING
                if is_owner && native_shape(config, classes::NATIVE_ABILITY_LANDING, None) =>
            {
                Some(Value::Bool(false))
            }
            classes::NATIVE_ACTOR_GROUNDED
                if is_owner
                    && config
                        .get(fields::EXPRESSION_VALUE_PARAM)
                        .is_some_and(|owner| {
                            native_shape(owner, classes::TARGET_ARRAY_FILTER, None)
                        }) =>
            {
                let bits = (sub.body_filter >> 23) & 31;
                let own_team = (bits != 0).then(|| bits.trailing_zeros() as u8);
                Some(self.ally_entities(config, sub.entity, own_team, pose.position))
            }
            classes::NATIVE_ACTOR_VELOCITY
                if is_owner
                    && config.get("m_target").is_some_and(|owner| {
                        native_shape(owner, classes::TARGET_ARRAY_FILTER, None)
                    }) =>
            {
                Some(Value::Null)
            }
            classes::NATIVE_ANCHOR_QUERY
                if is_owner
                    && self.mode() != 0
                    && native_shape(config, classes::NATIVE_ANCHOR_QUERY, None) =>
            {
                Some(Value::Bool(self.mode() == TUTORIAL_MODE))
            }
            classes::NATIVE_ACTOR_GROUNDED
                if is_owner
                    && self.mode() != 0
                    && crate::script_expr::is_zeroed_owner_selector(config) =>
            {
                Some(Value::Null)
            }
            _ => None,
        }
    }

    /// The team-mates of `entity` that an `STU_ED45C5E8` selector reaches.
    pub(super) fn ally_entities(
        &self,
        config: &Json,
        entity: u32,
        team: Option<u8>,
        position: [f64; 3],
    ) -> Value {
        let max_range =
            crate::schema::json_field_chain(config, &[fields::NATIVE_OPERAND_A, "m_value"])
                .and_then(Json::as_f64)
                .unwrap_or(0.0);
        let Some((frame, team)) = self.spatial_frame().zip(team) else {
            return Value::Array(Vec::new());
        };
        let in_range = |other: [f64; 3]| {
            let [dx, dy, dz]: [f64; 3] = std::array::from_fn(|axis| other[axis] - position[axis]);
            max_range <= 0.0 || dx.hypot(dy).hypot(dz) <= max_range
        };
        Value::Array(
            frame
                .candidates()
                .iter()
                .filter(|c| c.entity != entity && c.team == Some(team) && in_range(c.position))
                .map(|c| Value::Entity(c.entity))
                .collect(),
        )
    }
}

#[cfg(test)]
mod landing_tests {
    use std::sync::Arc;

    use crate::{
        collision_cache::{CollisionCache, Mesh, Triangle},
        collision_scene::CollisionScene,
        game_combat::RoomSimulation,
        room_script_world::{
            RoomScriptWorld,
            components::{
                ScriptEnvResource, ScriptOwnerInputComponent, ScriptPoseComponent,
                ScriptSubjectComponent,
            },
        },
        script_graph::{GraphStore, RoomSpatialNeeds},
        script_init::{LandingSelection, Site},
    };
    use serde_json::json;

    const OWNER_ENTITY: u32 = 0xa000_0099;

    fn landing_graph() -> Arc<GraphStore> {
        Arc::new(
            GraphStore::from_json(
                br#"{
                    "version":1,
                    "missing":[],
                    "bodies":{},
                    "graphs":[{
                        "index":1,
                        "header":{
                            "m_nodesBitCount":4,
                            "m_statesBitCount":4,
                            "m_remoteSyncNodesBitCount":4,
                            "m_syncVarsBitCount":4
                        },
                        "fields":{},
                        "items":2,
                        "containers":{},
                        "unknown_nodes":[],
                        "states":[1],
                        "entries":[],
                        "remote":[],
                        "sync_vars":[],
                        "nodes":[{
                            "pos":1,
                            "class":"STUStatescriptStateSelectLanding",
                            "uid":1,
                            "rid":0,
                            "remote":0,
                            "state":0,
                            "client_only":false,
                            "server_only":false,
                            "fields":{"m_range":{"m_value":15.0}}
                        }]
                    }]
                }"#,
            )
            .unwrap(),
        )
    }

    fn make_scene(vertices: Vec<[f32; 3]>, faces: Vec<[i32; 3]>) -> Arc<CollisionScene> {
        let mask = 0x18u16 | 0x1fdfu16;
        let cache = CollisionCache {
            header: serde_json::from_value(json!({
                "meshes": [[vertices.len(), faces.len()]],
                "hulls": 0,
                "models": 0,
                "placements": 0,
                "identifiers": []
            }))
            .unwrap(),
            meshes: vec![Mesh {
                vertices,
                triangles: faces
                    .into_iter()
                    .map(|corners| Triangle {
                        corners,
                        wings: [-1; 3],
                        mask,
                        surface: 0,
                    })
                    .collect(),
            }],
            hulls: vec![],
            models: vec![],
            placements: vec![],
        };
        Arc::new(CollisionScene::movement_probe(&cache, &Default::default()).unwrap())
    }

    fn run_landing(
        scene: Arc<CollisionScene>,
        feet: [f64; 3],
        eye_y: f64,
        yaw: i32,
        pitch: i32,
    ) -> LandingSelection {
        let mut room = RoomSimulation::new(Vec::new()).unwrap();
        room.enable_spatial_queries(false, scene, RoomSpatialNeeds::Queries);
        let frame = room.capture_spatial_frame(1).unwrap().unwrap();
        let graphs = landing_graph();
        let mut env = ScriptEnvResource::new(graphs, 0);
        env.spatial_frame = Some(frame);
        let mut world = bevy_ecs::world::World::new();
        world.insert_resource(env);
        let mut pose = ScriptPoseComponent {
            position: feet,
            eye_position: Some([feet[0], feet[1] + eye_y, feet[2]]),
            ..Default::default()
        };
        pose.movement.yaw = yaw;
        pose.movement.pitch = pitch;
        pose.movement.frame = Some(1);
        let subject = world
            .spawn((
                ScriptSubjectComponent {
                    entity: OWNER_ENTITY,
                    ..Default::default()
                },
                pose,
                ScriptOwnerInputComponent::default(),
            ))
            .id();
        let host = RoomScriptWorld::new(&mut world, subject);
        host.owner_select_landing(
            Site {
                entity: OWNER_ENTITY,
                instance: 1,
                graph: 1,
                node: Some(1),
            },
            None,
        )
    }

    #[test]
    fn railing_landing_rejects_cliff_pass_through() {
        // Platform spans z in [-5, 4] at y=0, unbreakable railing at z=4 (y in [0, 1.3]),
        // open void beyond z=4.
        let scene = make_scene(
            vec![
                [-10.0, 0.0, -5.0],
                [-10.0, 0.0, 4.0],
                [10.0, 0.0, 4.0],
                [10.0, 0.0, -5.0],
                [-10.0, 0.0, 4.0],
                [-10.0, 1.3, 4.0],
                [10.0, 1.3, 4.0],
                [10.0, 0.0, 4.0],
            ],
            vec![[0, 1, 2], [0, 2, 3], [4, 5, 6], [4, 6, 7]],
        );
        // Standing at z=2 aiming straight forward (+Z) slightly downward at the railing/void.
        let res = run_landing(scene, [0.0, 0.0, 2.0], 1.5, 0, -2500);
        match res {
            LandingSelection::Invalid => {}
            LandingSelection::Point(p) => {
                assert!(
                    p[2] < 4.0,
                    "landing must never pass through the railing at z=4 into void: {p:?}"
                );
                assert!(
                    p[1] >= -0.25,
                    "landing must stay on platform floor, not below cliff: {p:?}"
                );
            }
            other => panic!("unexpected landing result: {other:?}"),
        }
    }

    #[test]
    fn railing_landing_from_below_rejects_upward_teleport_over_railing() {
        // Lower ledge at z in [-5, 0], y=-2.5; upper arena at z in [0, 15], y=0.0;
        // unbreakable railing at z=0 (y in [0, 1.4]).
        let scene = make_scene(
            vec![
                [-10.0, -2.5, -5.0],
                [-10.0, -2.5, 0.0],
                [10.0, -2.5, 0.0],
                [10.0, -2.5, -5.0],
                [-10.0, 0.0, 0.0],
                [-10.0, 0.0, 15.0],
                [10.0, 0.0, 15.0],
                [10.0, 0.0, 0.0],
                [-10.0, 0.0, 0.0],
                [-10.0, 1.4, 0.0],
                [10.0, 1.4, 0.0],
                [10.0, 0.0, 0.0],
            ],
            vec![
                [0, 1, 2],
                [0, 2, 3],
                [4, 5, 6],
                [4, 6, 7],
                [8, 9, 10],
                [8, 10, 11],
            ],
        );
        // Standing below the railing at z=-1.5, y=-2.5 aiming upward into the arena (+Z).
        let res = run_landing(scene, [0.0, -2.5, -1.5], 1.5, 0, 5000);
        match res {
            LandingSelection::Invalid => {}
            LandingSelection::Point(p) => {
                assert!(
                    p[2] < 0.0,
                    "upward cast from below railing must not teleport landing past z=0 into arena: {p:?}"
                );
            }
            other => panic!("unexpected landing result: {other:?}"),
        }
    }

    #[test]
    fn open_floor_landing_selects_valid_point() {
        // Large flat open floor z in [-5, 25] at y=0, no railings.
        let scene = make_scene(
            vec![
                [-10.0, 0.0, -5.0],
                [-10.0, 0.0, 25.0],
                [10.0, 0.0, 25.0],
                [10.0, 0.0, -5.0],
            ],
            vec![[0, 1, 2], [0, 2, 3]],
        );
        // Aim forward (+Z) downward toward the floor ahead.
        let res = run_landing(scene, [0.0, 0.0, 0.0], 1.5, 0, -4000);
        match res {
            LandingSelection::Point(p) => {
                assert!(
                    p[2] > 1.0 && p[2] < 16.0,
                    "expected valid forward landing: {p:?}"
                );
                assert!(
                    p[1].abs() < 0.25,
                    "expected floor elevation near y=0: {p:?}"
                );
            }
            other => panic!("expected valid open-floor landing, got {other:?}"),
        }
    }
}
