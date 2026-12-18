//! Ground probe for the retail character mover.
//!
//! Centre probes combine the static triangle index and live room shapes.
//! The contact world disc sweep handles edges outside the centre ray.

use std::sync::Arc;

use orpheus_collision::collision_cache::Hull;

use crate::{
    collision_index::{GroundHit, TriangleIndex},
    collision_scene::BreakableState,
    contact_body::CharacterBody,
    contact_cache::CapsulePose,
    contact_gjk::{PointSetSize, sweep::MeshProbe},
    contact_math::{ContactFrame, TINY, Vec3, add, cross, dot, rotate, scale, sub, unrotate},
    contact_triangle::SKIN,
    contact_world::{ContactWorld, StaticGeometry, StaticShape, WorldHit},
    mover_kinematics::top_speed,
    mover_settings::MoverSettings,
};

const MOVER: u16 = crate::surface_mask::MOVER_CATEGORY;
pub const NOT_GROUND: u16 = crate::surface_mask::NOT_GROUND;
const DISC_RADIUS: f32 = 0.015;
const FACE_REACH: f32 = 0.05;
const FACE_SLACK: f32 = 1.192_092_9e-5;
const RAY_NUDGE: f32 = 0.005;
const RAY_SPREAD: f32 = 0.02;
const RAY_BELOW: f32 = 0.04;
const RAY_TURN: [f32; 2] = [0.951_056_54, 0.309_016_97];
const FLAT_TINY: f32 = 1.175_494_4e-36;
const PLANE_STEEP: f32 = 1.192_092_9e-4;
const SUPPORT_NORMAL_ALIGNMENT: f32 = 0.999;

pub struct GroundProbe {
    slope_cos: f64,
    slope_tan: f64,
    slope_cos32: f32,
    disc: Vec<Vec3>,
}

#[derive(Clone, Copy)]
pub struct ProbePose {
    pub feet: [f64; 3],
    pub velocity: [f64; 3],
    pub spring: f32,
    pub crouched: bool,
    pub airborne: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProbeResult {
    pub ground: Option<GroundHit>,
    pub non_ground_under: bool,
    /// Contact-world shape index when the chosen support came from a live shape.
    pub supporting_shape: Option<u32>,
    /// The original plane while the mover brings its feet up to capsule support.
    pub(crate) landing_recovery: Option<GroundHit>,
}

struct LandingContact<'a> {
    body: &'a CharacterBody,
    previous_support: Option<GroundHit>,
}

impl GroundProbe {
    pub fn new(base: &MoverSettings) -> Result<Self, PointSetSize> {
        let slope = base.max_slope.to_radians().clamp(0.0, 1.5707845);
        let angle =
            ((base.max_slope * f64::from(0.017_453_292_f32)) as f32).clamp(0.0, 1.570_784_4);
        let count = base.ground_circle_rays;
        if count >= u32::from(u8::MAX) {
            return Err(PointSetSize);
        }
        let mut disc = Vec::new();
        if count != 0 {
            let angle = std::f32::consts::TAU / count as f32;
            let sine = f64::from(angle).sin() as f32;
            let cosine = f64::from(angle).cos() as f32;
            let rim = base.ground_circle_radius as f32 - DISC_RADIUS;
            let (mut s, mut c) = (0.0, 1.0);
            disc.reserve(count as usize + 1);
            for _ in 0..count {
                disc.push([s * rim, DISC_RADIUS, c * rim]);
                (s, c) = (c * sine + s * cosine, c * cosine - s * sine);
            }
            disc.push([0.0; 3]);
        }
        Ok(Self {
            slope_cos: slope.cos(),
            slope_tan: slope.tan(),
            slope_cos32: f64::from(angle).cos() as f32,
            disc,
        })
    }

    pub fn probe(
        &self,
        rays: &TriangleIndex,
        world: &ContactWorld,
        settings: &MoverSettings,
        pose: ProbePose,
        dt: f64,
        category: u16,
    ) -> Result<ProbeResult, PointSetSize> {
        self.probe_with_breakables(rays, world, settings, pose, dt, category, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn probe_with_breakables(
        &self,
        rays: &TriangleIndex,
        world: &ContactWorld,
        settings: &MoverSettings,
        pose: ProbePose,
        dt: f64,
        category: u16,
        breakables: Option<&BreakableState>,
    ) -> Result<ProbeResult, PointSetSize> {
        self.probe_inner(rays, world, settings, pose, dt, category, breakables, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn probe_body(
        &self,
        rays: &TriangleIndex,
        body: &CharacterBody,
        settings: &MoverSettings,
        pose: ProbePose,
        dt: f64,
        category: u16,
        previous_support: Option<GroundHit>,
    ) -> Result<ProbeResult, PointSetSize> {
        self.probe_inner(
            rays,
            body.world(),
            settings,
            pose,
            dt,
            category,
            body.breakables(),
            Some(LandingContact {
                body,
                previous_support,
            }),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn probe_inner(
        &self,
        rays: &TriangleIndex,
        world: &ContactWorld,
        settings: &MoverSettings,
        pose: ProbePose,
        dt: f64,
        category: u16,
        breakables: Option<&BreakableState>,
        landing: Option<LandingContact<'_>>,
    ) -> Result<ProbeResult, PointSetSize> {
        let [x, feet_y, z] = pose.feet;
        let (radius, _) = capsule(settings, pose.crouched);
        let pogo = pogo(settings, pose.crouched);
        let top = feet_y + pogo + f64::from(pose.spring) + f64::from(radius);
        let mut reach = 0.0;
        if !pose.airborne {
            let [vx, vy, vz] = pose.velocity;
            let speed = (vx * vx + vy * vy + vz * vz)
                .sqrt()
                .min(top_speed(settings, pose.crouched));
            reach = settings.step_down.max(self.slope_tan * dt * speed * 1.1);
        }
        let bottom = feet_y - reach;
        let mut hit = rays.ground_with_breakables(x, z, top, bottom, category, breakables);
        let mut supporting_shape = None;
        if settings.gravity_scale > 0.0 {
            let moving = self.layer_ground(world, [x, z], top, bottom, category, breakables)?;
            if let Some((moving, shape)) = moving.filter(|(moving, _)| {
                hit.is_none_or(|hit| {
                    hit.normal[1] <= self.slope_cos
                        || hit.surface & NOT_GROUND != 0
                        || moving.y > hit.y
                })
            }) {
                hit = Some(moving);
                supporting_shape = Some(shape);
            }
        }
        let mut result = ProbeResult {
            ground: None,
            non_ground_under: hit.is_some_and(|hit| hit.surface & NOT_GROUND != 0),
            supporting_shape: None,
            landing_recovery: None,
        };
        if settings.gravity_scale <= 0.0 {
            return Ok(result);
        }
        // A wide probe can see a higher surface while the capsule is still
        // underneath it. Landing can recover at most one step of penetration
        // combining horizontal travel up a walkable slope and downward fall.
        let [vx, vy, vz] = pose.velocity;
        let slope_rise = self.slope_tan * vx.hypot(vz);
        let max_landing_y = feet_y + (slope_rise + (-vy).max(0.0)) * dt + f64::from(SKIN);
        let previous_support = landing
            .as_ref()
            .and_then(|landing| landing.previous_support);
        let approach_support = |hit: GroundHit, limit_rise: bool| {
            let skin = f64::from(SKIN);
            let continuing = previous_support
                .is_some_and(|surface| hit.y <= surface.height_at(x, z) + slope_rise * dt + skin);
            // The solver can stop the capsule while the feet are still below
            // the floor by the pogo lift. Admit a real support contact without
            // moving the feet and loading the spring by that entire distance.
            if hit.y > feet_y + skin
                && (continuing
                    || ((pose.airborne || previous_support.is_some())
                        && hit.y > max_landing_y
                        && landing.as_ref().is_some_and(|landing| {
                            capsule_rests_on(landing.body, [x, hit.y, z], hit.normal)
                        })))
            {
                let mut adjusted = hit;
                adjusted.y = feet_y + skin;
                adjusted.plane_offset -= (hit.y - adjusted.y) * hit.normal[1];
                return (Some(adjusted), Some(hit));
            }
            ((!limit_rise || hit.y <= max_landing_y).then_some(hit), None)
        };
        if let Some(hit) =
            hit.filter(|hit| hit.normal[1] > self.slope_cos && hit.surface & NOT_GROUND == 0)
        {
            let limit_rise = pose.airborne || previous_support.is_some();
            (result.ground, result.landing_recovery) = approach_support(hit, limit_rise);
            if result.ground.is_some() {
                result.supporting_shape = supporting_shape;
            } else if limit_rise && hit.y > max_landing_y && max_landing_y >= bottom {
                // An overhead placement above `max_landing_y` must not mask a
                // walkable floor directly beneath the feet.
                let mut lower_hit =
                    rays.ground_with_breakables(x, z, max_landing_y, bottom, category, breakables);
                let mut lower_shape = None;
                let moving =
                    self.layer_ground(world, [x, z], max_landing_y, bottom, category, breakables)?;
                if let Some((moving, shape)) = moving.filter(|(moving, _)| {
                    lower_hit.is_none_or(|lower| {
                        lower.normal[1] <= self.slope_cos
                            || lower.surface & NOT_GROUND != 0
                            || moving.y > lower.y
                    })
                }) {
                    lower_hit = Some(moving);
                    lower_shape = Some(shape);
                }
                if let Some(lower) = lower_hit.filter(|lower| {
                    lower.normal[1] > self.slope_cos && lower.surface & NOT_GROUND == 0
                }) {
                    (result.ground, result.landing_recovery) = approach_support(lower, limit_rise);
                    if result.ground.is_some() {
                        result.supporting_shape = lower_shape;
                    }
                }
            }
            // A pitched hull can put a lower face under the centre while the
            // disc still reaches the face supporting the feet.
            let check_hull_edge = !pose.airborne
                && result.ground.is_some_and(|ground| ground.y < feet_y)
                && result
                    .supporting_shape
                    .and_then(|id| world.shape(id))
                    .is_some_and(|shape| matches!(shape.geometry(), StaticGeometry::Hull(_)));
            if !check_hull_edge {
                return Ok(result);
            }
        }
        if self.disc.is_empty() {
            return Ok(result);
        }
        let lift = pogo as f32 + pose.spring;
        let body_y = (feet_y + f64::from(lift)) as f32;
        let low_centre = radius + (f64::from(body_y) - feet_y) as f32;
        let start = [x as f32, (feet_y + f64::from(low_centre)) as f32, z as f32];
        let end = [
            x as f32,
            (feet_y - f64::from(reach as f32)) as f32,
            z as f32,
        ];
        let Some(cast) = world.scene_sweep_with_breakables(
            MeshProbe {
                points: &self.disc,
                radius: DISC_RADIUS,
                start,
                end,
                category,
            },
            breakables,
        )?
        else {
            return Ok(result);
        };
        if result.ground.is_some() && result.supporting_shape != Some(cast.shape) {
            return Ok(result);
        }
        let shape = world
            .shape(cast.shape)
            .expect("support shape from this world");
        let (mut point, mut normal, mut surface) =
            (cast.hit.point, cast.hit.normal.map(f64::from), 0);
        match shape.geometry() {
            StaticGeometry::Mesh(_) => {
                let Some((face_point, face_normal, face_surface)) =
                    self.face(shape, point, category)
                else {
                    return Ok(result);
                };
                point = face_point;
                normal = face_normal.map(f64::from);
                surface = face_surface;
            }
            StaticGeometry::Hull(_) if !world.is_layer_shape(cast.shape) => {
                let Some((ray_point, ray_normal, ray_surface)) =
                    self.rays(rays, start, point, cast.hit.normal, category, breakables)
                else {
                    return Ok(result);
                };
                point = ray_point;
                normal = ray_normal;
                surface = ray_surface;
            }
            StaticGeometry::Hull(hull) => {
                let frame = shape.frame().unwrap_or(ContactFrame::IDENTITY);
                if let Some((face_point, face_normal)) =
                    hull_support_face(hull, frame, point, cast.hit.normal, self.slope_cos32)
                {
                    point = face_point;
                    normal = face_normal.map(f64::from);
                }
            }
            StaticGeometry::Round { .. } => {}
        }
        result.non_ground_under |= surface & NOT_GROUND != 0;
        if surface & NOT_GROUND == 0 && normal[1] > f64::from(self.slope_cos32) {
            let mut y = f64::from(plane_height(
                start,
                end,
                point,
                normal.map(|lane| lane as f32),
            ));
            // A downward disc sweep hits the highest reachable point on a mesh
            // triangle. Extrapolating above that point only happens beyond the
            // uphill top crest and would otherwise lift the mover into empty air.
            if matches!(shape.geometry(), StaticGeometry::Mesh(_))
                && y > f64::from(point[1]) + f64::from(FACE_SLACK)
            {
                y = f64::from(point[1]);
                normal = [0.0, 1.0, 0.0];
            }
            if result
                .ground
                .is_some_and(|ground| y > max_landing_y || (y - feet_y).abs() >= feet_y - ground.y)
            {
                return Ok(result);
            }
            let [nx, ny, nz] = normal;
            let candidate = GroundHit {
                y,
                normal,
                plane_offset: (nx * x + ny * y) + nz * z,
                mask: MOVER,
                surface,
            };
            // An off-centre mesh alone cannot seat the mover on a high step.
            let (support, recovery) = approach_support(
                candidate,
                matches!(shape.geometry(), StaticGeometry::Mesh(_)) || previous_support.is_some(),
            );
            if support.is_some() {
                result.ground = support;
                result.landing_recovery = recovery;
                result.supporting_shape = Some(cast.shape);
            }
        }
        Ok(result)
    }

    fn layer_ground(
        &self,
        world: &ContactWorld,
        [x, z]: [f64; 2],
        top: f64,
        bottom: f64,
        category: u16,
        breakables: Option<&BreakableState>,
    ) -> Result<Option<(GroundHit, u32)>, PointSetSize> {
        let Some(cast) = world.scene_layer_sweep(
            MeshProbe {
                points: &[[0.0; 3]],
                radius: 0.0,
                start: [x as f32, top as f32, z as f32],
                end: [x as f32, bottom as f32, z as f32],
                category,
            },
            breakables,
        )?
        else {
            return Ok(None);
        };
        Ok(
            sweep_ground_hit(world, cast, [x, z], [top, bottom], self.slope_cos)
                .map(|hit| (hit, cast.shape)),
        )
    }

    fn face(&self, shape: &StaticShape, point: Vec3, category: u16) -> Option<(Vec3, Vec3, u16)> {
        let StaticGeometry::Mesh(mesh) = shape.geometry() else {
            return None;
        };
        let up = [0.0, 1.0, 0.0];
        let (local, up) = shape.frame().map_or((point, up), |frame| {
            (
                unrotate(frame.rotation, sub(point, frame.translation)),
                unrotate(frame.rotation, up),
            )
        });
        let max_scale = mesh
            .scale()
            .into_iter()
            .map(f32::abs)
            .fold(1.0_f32, f32::max);
        let reach = FACE_REACH.max(max_scale * SKIN + FACE_REACH * 0.5);
        let mut limit = (reach * reach) * 3.0;
        let mut found = None;
        for number in mesh.query(sub(local, [reach; 3]), add(local, [reach; 3]), category) {
            let triangle = mesh.triangle(number).expect("candidate from same mesh");
            if triangle.mask & MOVER == 0 {
                continue;
            }
            let [a, b, c] = *triangle.corners();
            let closest = closest_on_triangle(a, b, c, local);
            let d = sub(closest, local);
            let distance = dot(d, d);
            let slack = if found.is_some() {
                -FACE_SLACK
            } else {
                FACE_SLACK
            };
            if distance > limit + slack {
                continue;
            }
            limit = distance;
            found = None;
            let unscaled_normal = cross(sub(b, a), sub(c, a));
            let normal = triangle.normal();
            if triangle.surface & NOT_GROUND == 0
                && dot(unscaled_normal, unscaled_normal) > TINY
                && dot(normal, up) > self.slope_cos32
            {
                found = Some((closest, normal, triangle.surface));
            }
        }
        // The disc cast point includes skin. Measure support on the selected face.
        found.map(|(point, normal, surface)| {
            let (point, normal) = shape.frame().map_or((point, normal), |frame| {
                (frame.place(point), rotate(frame.rotation, normal))
            });
            (point, normal, surface)
        })
    }

    fn rays(
        &self,
        rays: &TriangleIndex,
        start: Vec3,
        point: Vec3,
        normal: Vec3,
        category: u16,
        breakables: Option<&BreakableState>,
    ) -> Option<(Vec3, [f64; 3], u16)> {
        let [hx, hy, hz] = point;
        let [mut dx, mut dz] = flat_unit(hx - start[0], hz - start[2]).unwrap_or([0.0, 1.0]);
        let [nx, nz] = flat_unit(-normal[0], -normal[2])
            .unwrap_or([dx, dz])
            .map(|lane| lane * RAY_NUDGE);
        let [sine, cosine] = RAY_TURN;
        let bottom = f64::from(hy - RAY_BELOW);
        let mut found = None;
        for _ in 0..5 {
            let x = hx + (dx * RAY_SPREAD + nx);
            let z = hz + (dz * RAY_SPREAD + nz);
            if let Some(hit) = rays.ground_with_breakables(
                f64::from(x),
                f64::from(z),
                f64::from(start[1]),
                bottom,
                category,
                breakables,
            ) {
                let ground =
                    hit.surface & NOT_GROUND == 0 && hit.normal[1] > f64::from(self.slope_cos32);
                if found.is_none() || ground {
                    found = Some(([x, hit.y as f32, z], hit.normal, hit.surface));
                    if ground {
                        break;
                    }
                }
            }
            (dx, dz) = (dz * sine + dx * cosine, dz * cosine - dx * sine);
        }
        found
    }
}

fn hull_support_face(
    hull: &Hull,
    frame: ContactFrame,
    point: Vec3,
    normal: Vec3,
    slope_cos: f32,
) -> Option<(Vec3, Vec3)> {
    // The sweep returns a padded hull witness and may blend normals at an
    // edge. Use the authored face through the witness to measure foot height,
    // preferring a walkable slope over an adjacent steep side face.
    let witness = sub(point, scale(normal, SKIN));
    let witness = unrotate(frame.rotation, sub(witness, frame.translation));
    let direction = unrotate(frame.rotation, normal);
    let up = unrotate(frame.rotation, [0.0, 1.0, 0.0]);
    let ([x, y, z, offset], _, _) = hull
        .planes
        .iter()
        .copied()
        .filter_map(|plane @ [x, y, z, offset]| {
            let face_normal = [x, y, z];
            let alignment = dot(face_normal, direction);
            let walkable = dot(face_normal, up) > slope_cos;
            ((dot(face_normal, witness) - offset).abs() <= FACE_SLACK && alignment > 0.0)
                .then_some((plane, walkable, alignment))
        })
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| a.2.total_cmp(&b.2)))?;
    let normal = [x, y, z];
    let point = add(witness, scale(normal, offset - dot(normal, witness)));
    Some((frame.place(point), rotate(frame.rotation, normal)))
}

// The padded point sweep finds a candidate hull. Clip the vertical ray to
// its authored planes to find where the centre actually enters it.
fn hull_centre_face(
    hull: &Hull,
    frame: ContactFrame,
    [x, z]: [f64; 2],
    [top, bottom]: [f64; 2],
) -> Option<(Vec3, Vec3)> {
    let start = [x as f32, top as f32, z as f32];
    let origin = unrotate(frame.rotation, sub(start, frame.translation));
    let down = unrotate(frame.rotation, [0.0, -1.0, 0.0]);
    let mut entry = 0.0_f32;
    let mut exit = (top - bottom) as f32;
    let mut face = None;
    for &[nx, ny, nz, offset] in &hull.planes {
        let normal = [nx, ny, nz];
        let distance = offset - dot(normal, origin);
        let rate = dot(normal, down);
        if rate.abs() <= f32::EPSILON {
            if distance < -FACE_SLACK {
                return None;
            }
        } else if rate > 0.0 {
            exit = exit.min(distance / rate);
        } else {
            let t = distance / rate;
            if t >= entry {
                entry = t;
                face = Some(normal);
            }
        }
        if entry > exit {
            return None;
        }
    }
    let normal = rotate(frame.rotation, face?);
    Some(([start[0], start[1] - entry, start[2]], normal))
}

fn sweep_ground_hit(
    world: &ContactWorld,
    cast: WorldHit,
    [x, z]: [f64; 2],
    [top, bottom]: [f64; 2],
    slope_cos: f64,
) -> Option<GroundHit> {
    let shape = world
        .shape(cast.shape)
        .expect("support shape from this world");
    let (point, normal, mask, surface) = match shape.geometry() {
        StaticGeometry::Mesh(mesh) => {
            let triangle = mesh
                .triangle(cast.triangle.expect("mesh sweep triangle"))
                .expect("support triangle from this mesh");
            let point = triangle.corners()[0];
            let normal = triangle.normal();
            let (point, normal) = shape.frame().map_or((point, normal), |frame| {
                (frame.place(point), rotate(frame.rotation, normal))
            });
            (point, normal, triangle.mask, triangle.surface)
        }
        StaticGeometry::Hull(hull) if !hull.planes.is_empty() => {
            let frame = shape.frame().unwrap_or(ContactFrame::IDENTITY);
            let (point, normal) = hull_centre_face(hull, frame, [x, z], [top, bottom])?;
            (point, normal, hull.mask, 0)
        }
        geometry => (cast.hit.point, cast.hit.normal, geometry.mask(), 0),
    };
    let [nx, ny, nz] = normal.map(f64::from);
    if ny <= slope_cos || surface & NOT_GROUND != 0 {
        return None;
    }
    let [px, py, pz] = point.map(f64::from);
    let y = py + (nx * (px - x) + nz * (pz - z)) / ny;
    (bottom - f64::from(FACE_SLACK)..=top + f64::from(FACE_SLACK))
        .contains(&y)
        .then_some(GroundHit {
            y,
            normal: [nx, ny, nz],
            plane_offset: (nx * x + ny * y) + nz * z,
            mask,
            surface,
        })
}

fn capsule_rests_on(body: &CharacterBody, point: [f64; 3], normal: [f64; 3]) -> bool {
    let capsule = body.capsule_pose().world_capsule();
    let [nx, ny, nz] = normal;
    let [dx, dy, dz] = std::array::from_fn(|i| f64::from(capsule.a[i]) - point[i]);
    let separation = (nx * dx + ny * dy) + nz * dz - f64::from(capsule.radius);
    let normal = normal.map(|axis| axis as f32);
    separation.abs() <= f64::from(SKIN)
        && body
            .last_move_planes()
            .iter()
            .any(|plane| dot(plane.normal, normal) >= SUPPORT_NORMAL_ALIGNMENT)
}

pub fn pogo(settings: &MoverSettings, crouched: bool) -> f64 {
    if crouched {
        settings.crouch_pogo
    } else {
        settings.stand_pogo
    }
}

pub fn standing_body(
    settings: &MoverSettings,
    world: Arc<ContactWorld>,
    position: [f64; 3],
    category: u16,
) -> CharacterBody {
    CharacterBody::new(world, standing_capsule(settings, position), category)
}

/// The physical standing capsule, including its authored floor lift.
pub fn standing_capsule(settings: &MoverSettings, position: [f64; 3]) -> CapsulePose {
    let (radius, segment) = capsule(settings, false);
    CapsulePose {
        position: standing_origin(position, pogo(settings, false) as f32),
        radius,
        top: segment + radius,
    }
}

pub fn standing_origin([x, y, z]: [f64; 3], lift: f32) -> Vec3 {
    [x as f32, (y + f64::from(lift)) as f32, z as f32]
}

/// Radius and distance between the sphere centres at normal body scale.
pub fn capsule(settings: &MoverSettings, crouched: bool) -> (f32, f32) {
    let (radius, height) = if crouched {
        (settings.crouch_radius as f32, settings.crouch_height as f32)
    } else {
        (settings.stand_radius as f32, settings.stand_height as f32)
    };
    let r = radius.max(0.02);
    let rest = height - (pogo(settings, crouched) as f32 + (radius + radius));
    (r, (r * 0.1).max(rest))
}

/// The stance used to bound spring offsets must fit the minimum capsule.
/// Ported from MoverData._stance_height in the combined 104319 reference.
pub fn stance_height(settings: &MoverSettings, crouched: bool) -> f32 {
    let (radius, height) = if crouched {
        (settings.crouch_radius as f32, settings.crouch_height as f32)
    } else {
        (settings.stand_radius as f32, settings.stand_height as f32)
    };
    let radius = radius.max(0.02);
    let minimum = (pogo(settings, crouched) as f32 + (radius + radius)) + radius * 0.1;
    height.max(minimum)
}

pub fn flat_unit(x: f32, z: f32) -> Option<[f32; 2]> {
    let length = x * x + z * z;
    if length < FLAT_TINY || length.is_nan() {
        return None;
    }
    let r = (1.0 / f64::from(length).sqrt()) as f32;
    let k = (3.0 - (r * r) * length) * (0.5 * r);
    Some([x * k, z * k])
}

fn plane_height(start: Vec3, end: Vec3, point: Vec3, normal: Vec3) -> f32 {
    let direction = sub(end, start);
    let across = -dot(direction, normal);
    if across >= PLANE_STEEP {
        let r = 1.0 / across;
        let inverse = (r + r) - (r * r) * across;
        let t = inverse * (dot(normal, start) - dot(point, normal));
        if (0.0..=1.0).contains(&t) {
            return t * direction[1] + start[1];
        }
    }
    point[1]
}

fn closest_on_triangle(a: Vec3, b: Vec3, c: Vec3, p: Vec3) -> Vec3 {
    let (pa, pb, pc) = (sub(a, p), sub(b, p), sub(c, p));
    let (ab, ac, cb) = (sub(pb, pa), sub(pc, pa), sub(pc, pb));
    let (d1, d2) = (-dot(ab, pa), -dot(ac, pa));
    let (ab_b, ac_c) = (dot(ab, pb), dot(ac, pc));
    let (cb_b, cb_c) = (-dot(cb, pb), dot(cb, pc));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    if ab_b <= 0.0 && cb_b <= 0.0 {
        return b;
    }
    if ac_c <= 0.0 && cb_c <= 0.0 {
        return c;
    }
    let n = cross(ab, ac);
    let (va, vb, vc) = (
        dot(cross(pb, pc), n),
        dot(cross(pc, pa), n),
        dot(cross(pa, pb), n),
    );
    let edge = |a, b, left, right| {
        let inverse = guarded_inverse(left + right);
        add(scale(b, inverse * left), scale(a, inverse * right))
    };
    if ab_b > 0.0 && d1 > 0.0 && vc <= 0.0 {
        return edge(a, b, d1, ab_b);
    }
    if ac_c > 0.0 && d2 > 0.0 && vb <= 0.0 {
        return edge(a, c, d2, ac_c);
    }
    if cb_c > 0.0 && cb_b > 0.0 && va <= 0.0 {
        return edge(b, c, cb_b, cb_c);
    }
    let inverse = guarded_inverse((vb + va) + vc);
    add(
        add(scale(b, inverse * vb), scale(a, inverse * va)),
        scale(c, inverse * vc),
    )
}

fn guarded_inverse(total: f32) -> f32 {
    if total.abs() > TINY {
        let r = 1.0 / total;
        (2.0 - r * total) * r
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, fs::File, path::PathBuf, sync::Arc};

    use sha2::{Digest, Sha256};

    use super::*;
    use crate::{
        collision_cache::{CollisionCache, Mesh, Placement, Shape, Triangle, read_movement_cache},
        collision_index::SceneTriangle,
        collision_scene::CollisionScene,
        contact_mesh::ContactMesh,
    };

    #[test]
    fn room_layer_centre_support_takes_precedence_over_the_street() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../fixtures/behavior/room-layer-support-v1.json"
        ))
        .unwrap();
        let height = fixture["platform_height"].as_f64().unwrap();
        let pitch = fixture["rotation_about_z"].as_f64().unwrap();
        let x = fixture["mover_x"].as_f64().unwrap();
        let error = fixture["maximum_height_error"].as_f64().unwrap();
        let corners = [[-2.0, 0.0, -2.0], [-2.0, 0.0, 5.0], [5.0, 0.0, -2.0]];
        let rays = TriangleIndex::new([SceneTriangle {
            vertices: corners,
            mask: MOVER,
            surface: 0,
        }])
        .unwrap();
        let world = Arc::new(ContactWorld::new(Vec::new()).unwrap());
        let settings = MoverSettings {
            ground_circle_rays: 0,
            ..MoverSettings::default()
        };
        let probe = GroundProbe::new(&settings).unwrap();
        for (mask, surface, expected) in [
            (MOVER, 0, height + x * pitch.tan()),
            (MOVER, 1, 0.0),
            (0x8, 0, 0.0),
        ] {
            let mesh = Arc::new(
                ContactMesh::new(
                    Mesh {
                        vertices: corners.map(|point| point.map(|axis| axis as f32)).to_vec(),
                        triangles: vec![Triangle {
                            corners: [0, 1, 2],
                            wings: [-1; 3],
                            mask,
                            surface,
                        }],
                    },
                    [1.0; 3],
                    mask,
                )
                .unwrap(),
            );
            let shape = StaticShape::new(
                StaticGeometry::Mesh(mesh),
                Some(ContactFrame {
                    translation: [0.0, height as f32, 0.0],
                    rotation: [
                        0.0,
                        0.0,
                        (pitch * 0.5).sin() as f32,
                        (pitch * 0.5).cos() as f32,
                    ],
                }),
            )
            .unwrap();
            let layer = ContactWorld::with_layer(Arc::clone(&world), vec![shape]).unwrap();
            let result = probe
                .probe(
                    &rays,
                    &layer,
                    &settings,
                    ProbePose {
                        feet: [x, height, 0.0],
                        velocity: [0.0; 3],
                        spring: 0.0,
                        crouched: false,
                        airborne: false,
                    },
                    0.016,
                    0x10,
                )
                .unwrap();
            assert_eq!(result.supporting_shape, (expected != 0.0).then_some(0));
            let found = result.ground.unwrap();
            assert!(
                (found.y - expected).abs() < error,
                "{found:?}, expected {expected}"
            );
            if expected != 0.0 {
                assert!((found.normal[0] + pitch.sin()).abs() < error, "{found:?}");
            }
        }

        let edge = &fixture["hull_edge_witness"];
        let hull = Hull {
            mask: MOVER,
            centroid: [0.0; 3],
            vertices: Vec::new(),
            planes: serde_json::from_value(edge["planes"].clone()).unwrap(),
            faces: Vec::new(),
            half_edges: Vec::new(),
        };
        let witness: Vec3 = serde_json::from_value(edge["point"].clone()).unwrap();
        let normals: [Vec3; 2] = serde_json::from_value(edge["cast_normals"].clone()).unwrap();
        let x = edge["probe_x"].as_f64().unwrap() as f32;
        let rotation = [
            0.0,
            0.0,
            (pitch * 0.5).sin() as f32,
            (pitch * 0.5).cos() as f32,
        ];
        let frame = ContactFrame {
            translation: [0.0, height as f32, 0.0],
            rotation,
        };
        let expected = frame.place([x, witness[1], 0.0]);
        let centre = frame.place([-x, witness[1], 0.0]);
        let centre_face = |point: Vec3| {
            hull_centre_face(
                &hull,
                frame,
                [f64::from(point[0]), f64::from(point[2])],
                [f64::from(point[1] + 1.0), f64::from(point[1] - 1.0)],
            )
        };
        assert!(centre_face(expected).is_none());
        let (point, _) = centre_face(centre).unwrap();
        assert!((point[1] - centre[1]).abs() < FACE_SLACK);
        for normal in normals {
            let normal = rotate(frame.rotation, normal);
            let padded = add(frame.place(witness), scale(normal, SKIN));
            let (point, normal) =
                hull_support_face(&hull, frame, padded, normal, probe.slope_cos32).unwrap();
            let actual = plane_height(
                add(expected, [0.0, 1.0, 0.0]),
                sub(expected, [0.0, 1.0, 0.0]),
                point,
                normal,
            );
            assert!((actual - expected[1]).abs() < FACE_SLACK);
        }
    }

    #[test]
    fn swept_platform_carry_preserves_subgrid_motion() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../fixtures/behavior/room-layer-support-v1.json"
        ))
        .unwrap();
        let height = fixture["platform_height"].as_f64().unwrap();
        let error = fixture["maximum_height_error"].as_f64().unwrap();
        let corners = [[-2.0, 0.0, -2.0], [-2.0, 0.0, 5.0], [5.0, 0.0, -2.0]];
        let rays = TriangleIndex::new([SceneTriangle {
            vertices: corners,
            mask: MOVER,
            surface: 0,
        }])
        .unwrap();
        let world = Arc::new(ContactWorld::new(Vec::new()).unwrap());
        let settings = MoverSettings {
            ground_circle_rays: 0,
            ..MoverSettings::default()
        };
        let mesh = Arc::new(
            ContactMesh::new(
                Mesh {
                    vertices: corners.map(|point| point.map(|axis| axis as f32)).to_vec(),
                    triangles: vec![Triangle {
                        corners: [0, 1, 2],
                        wings: [-1; 3],
                        mask: MOVER,
                        surface: 0,
                    }],
                },
                [1.0; 3],
                MOVER,
            )
            .unwrap(),
        );
        let translated_layer = |offset: f64| {
            let shape = StaticShape::new(
                StaticGeometry::Mesh(Arc::clone(&mesh)),
                Some(ContactFrame {
                    translation: [offset as f32, height as f32, 0.0],
                    ..ContactFrame::IDENTITY
                }),
            )
            .unwrap();
            Arc::new(ContactWorld::with_layer(Arc::clone(&world), vec![shape]).unwrap())
        };
        let mut mover =
            crate::mover::Mover::new(settings, translated_layer(0.0), [0.0, height, 0.0], 0, 0x10)
                .unwrap();
        let dx = fixture["carry_per_tick"].as_f64().unwrap();
        let ticks = fixture["carry_ticks"].as_u64().unwrap() as u32;
        for frame in 1..=ticks {
            mover
                .set_room_contacts(
                    translated_layer(f64::from(frame) * dx),
                    Some(([dx, 0.0, 0.0], &world)),
                    0.016,
                )
                .unwrap();
            mover
                .step(
                    &rays,
                    crate::commands::Command {
                        frame,
                        ..Default::default()
                    },
                    0.016,
                    |_, _| {},
                )
                .unwrap();
            assert!(
                (mover.pose().position[1] - height).abs() < error,
                "{}",
                frame
            );
        }
        assert!(
            (mover.pose().position[0] - f64::from(ticks) * dx).abs() < error,
            "{:?}",
            mover.pose()
        );
    }

    #[test]
    fn edge_sweep_supports_walkable_faces_and_rejects_non_ground_surfaces() {
        let vertices = [[0.0, 0.0, 0.0], [0.0, 0.0, 3.0], [3.0, 0.0, 0.0]];
        let settings = MoverSettings::default();
        let probe = GroundProbe::new(&settings).unwrap();
        for (x, surface, height, under) in [
            (1.0, 0, Some(0.0), false),
            (-0.125, 0, Some(0.0), false),
            (-0.5, 0, None, false),
            (1.0, 1, None, true),
        ] {
            let rays = TriangleIndex::new([SceneTriangle {
                vertices,
                mask: MOVER,
                surface,
            }])
            .unwrap();
            let mesh = Mesh {
                vertices: vertices
                    .map(|vertex| vertex.map(|axis| axis as f32))
                    .to_vec(),
                triangles: vec![Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: MOVER,
                    surface,
                }],
            };
            let mesh = Arc::new(ContactMesh::new(mesh, [1.0; 3], MOVER).unwrap());
            let world = ContactWorld::new(vec![
                StaticShape::new(StaticGeometry::Mesh(mesh), None).unwrap(),
            ])
            .unwrap();
            let pose = ProbePose {
                feet: [x, 0.125, 1.0],
                velocity: [0.0; 3],
                spring: 0.0,
                crouched: false,
                airborne: false,
            };
            let result = probe
                .probe(&rays, &world, &settings, pose, 0.016, MOVER)
                .unwrap();
            match height {
                Some(height) => assert!((result.ground.unwrap().y - height).abs() < 1e-6),
                None => assert!(result.ground.is_none()),
            }
            assert_eq!(result.non_ground_under, under);
        }
    }

    #[test]
    fn sloped_mesh_support_uses_the_same_height_at_the_centre_and_edge() {
        use crate::{commands::Command, mover::Mover, mover_posture::IN_AIR};

        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../fixtures/behavior/ground-support-v1.json"
        ))
        .unwrap();
        let edge = &fixture["sloped_edge"];
        let vertices: [[f64; 3]; 3] = serde_json::from_value(edge["vertices"].clone()).unwrap();
        let centre_x = edge["centre_x"].as_f64().unwrap();
        let edge_x = edge["edge_x"].as_f64().unwrap();
        let z = edge["z"].as_f64().unwrap();
        let slope = edge["slope"].as_f64().unwrap();
        let initial_y = edge["initial_feet_y"].as_f64().unwrap();
        let tolerance = edge["maximum_height_error"].as_f64().unwrap();
        let ticks = edge["ticks"].as_u64().unwrap() as u32;
        let mesh = ContactMesh::new(
            Mesh {
                vertices: vertices.map(|point| point.map(|axis| axis as f32)).to_vec(),
                triangles: vec![Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: MOVER,
                    surface: 0,
                }],
            },
            [1.0; 3],
            MOVER,
        )
        .unwrap();
        let shape = StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap();
        let settings = MoverSettings::default();
        let probe = GroundProbe::new(&settings).unwrap();

        let rays = TriangleIndex::new([SceneTriangle {
            vertices,
            mask: MOVER,
            surface: 0,
        }])
        .unwrap();
        let world = Arc::new(ContactWorld::new(vec![shape]).unwrap());
        for x in [centre_x, edge_x] {
            let expected_y = vertices[0][1] + x * slope;
            let feet = [x, initial_y, z];
            let support = probe
                .probe(
                    &rays,
                    &world,
                    &settings,
                    ProbePose {
                        feet,
                        velocity: [0.0; 3],
                        spring: 0.0,
                        crouched: false,
                        airborne: false,
                    },
                    0.016,
                    MOVER,
                )
                .unwrap()
                .ground
                .unwrap();
            assert!((support.y - expected_y).abs() < tolerance, "{support:?}");

            let mut mover =
                Mover::new(settings, Arc::clone(&world), [x, expected_y, z], 0, MOVER).unwrap();
            for frame in 1..=ticks {
                mover
                    .step(
                        &rays,
                        Command {
                            frame,
                            ..Command::default()
                        },
                        0.016,
                        |_, _| {},
                    )
                    .unwrap();
                let pose = mover.pose();
                assert_eq!(pose.flags & IN_AIR, 0, "{frame}: {pose:?}");
                assert!(
                    (pose.position[1] - expected_y).abs() < tolerance,
                    "{frame}: {pose:?}, expected height {expected_y}"
                );
            }

            let gap = edge["raised_panel_gap"].as_f64().unwrap();
            let penetration = edge["landing_penetration"].as_f64().unwrap();
            let descent = edge["landing_velocity"].as_f64().unwrap();
            let airborne_probe = |feet_y, airborne| {
                probe
                    .probe(
                        &rays,
                        &world,
                        &settings,
                        ProbePose {
                            feet: [x, feet_y, z],
                            velocity: [0.0, descent, 0.0],
                            spring: 0.0,
                            crouched: false,
                            airborne,
                        },
                        0.016,
                        MOVER,
                    )
                    .unwrap()
                    .ground
            };
            assert!(airborne_probe(expected_y - gap, true).is_none());
            let landing = airborne_probe(expected_y - penetration, true).unwrap();
            assert!((landing.y - expected_y).abs() < tolerance, "{landing:?}");
            if x == edge_x {
                assert!(airborne_probe(expected_y - gap, false).is_none());
            }
        }
    }

    #[test]
    fn broken_placement_stops_supporting_centre_ray_and_edge_sweep() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../fixtures/behavior/map-breakable-placement-v1.json"
        ))
        .unwrap();
        let support = &fixture["movement_support"];
        let placement = support["placement"].as_u64().unwrap() as usize;
        let intact = support["intact_height"].as_f64().unwrap();
        let broken = support["broken_height"].as_f64().unwrap();
        let floor = Mesh {
            vertices: vec![[0.0, 0.0, 0.0], [0.0, 0.0, 3.0], [3.0, 0.0, 0.0]],
            triangles: vec![Triangle {
                corners: [0, 1, 2],
                wings: [-1; 3],
                mask: MOVER,
                surface: 0,
            }],
        };
        let cache = CollisionCache {
            header: serde_json::from_value(serde_json::json!({
                "meshes": [[3, 1]], "hulls": 0, "models": 1, "placements": 1,
                "identifiers": [], "breakable_model_shapes": { "0": [0] },
                "breakable_placement_ids": { "0": placement },
            }))
            .unwrap(),
            meshes: vec![floor.clone()],
            hulls: vec![],
            models: vec![vec![Shape::Mesh {
                mesh: floor,
                mask: MOVER,
            }]],
            placements: vec![Placement {
                model: 0,
                group: 0,
                translation: [0.0, intact as f32, 0.0],
                scale: [1.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
            }],
        };
        let identifiers = BTreeSet::new();
        let scene = CollisionScene::movement_probe(&cache, &identifiers).unwrap();
        let world = ContactWorld::from_movement_cache(cache, &identifiers).unwrap();
        let settings = MoverSettings::default();
        let probe = GroundProbe::new(&settings).unwrap();
        for x in [1.0, -0.125] {
            let breaks = BreakableState::new();
            let pose = ProbePose {
                feet: [x, intact, 1.0],
                velocity: [0.0; 3],
                spring: 0.0,
                crouched: false,
                airborne: false,
            };
            let height = || {
                probe
                    .probe_with_breakables(
                        scene.triangles(),
                        &world,
                        &settings,
                        pose,
                        0.016,
                        MOVER,
                        Some(&breaks),
                    )
                    .unwrap()
                    .ground
                    .unwrap()
                    .y
            };
            assert!((height() - intact).abs() < 0.02);
            breaks.mark_broken(placement);
            assert!((height() - broken).abs() < 0.02);
        }
    }

    #[test]
    #[ignore = "requires a prepared 104319 Practice Range movement cache"]
    fn practice_range_ground_probes_match_face_projected_reference() {
        let path = PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap())
            .join("collision/0688.col");
        let cache = read_movement_cache(File::open(path).unwrap()).unwrap();
        let identifiers = BTreeSet::new();
        let scene = CollisionScene::movement_probe(&cache, &identifiers).unwrap();
        let world = ContactWorld::from_movement_cache(cache, &identifiers).unwrap();
        let rays = scene.triangles();
        let base = MoverSettings::default();
        let probe = GroundProbe::new(&base).unwrap();
        let mut digest = Sha256::new();
        let (mut hits, mut under_count) = (0, 0);
        for n in 0..1536 {
            let x = 54.0 + f64::from(n * 39 % 161 - 80) / 4.0;
            let z = 42.0 + f64::from(n * 67 % 177 - 88) / 4.0;
            let category = [8, 16, 24][(n % 3) as usize];
            let centre = rays.ground(x, z, 20.0, -8.0, category);
            let reference = rays.ground(
                x + f64::from(n % 3 - 1) * 0.25,
                z + 0.25,
                20.0,
                -8.0,
                category,
            );
            let level = if n % 2 == 0 { centre } else { reference };
            let y = level.map_or(1.0, |hit| (hit.y * 64.0 + 0.5).floor() / 64.0)
                + [-0.25, -0.046875, 0.0, 0.0625, 0.25, 0.375, 0.875][(n % 7) as usize];
            let pose = ProbePose {
                feet: [x, y, z],
                velocity: [
                    f64::from(n % 19 - 9) / 2.0,
                    f64::from(n % 13 - 6) / 2.0,
                    f64::from(n % 23 - 11) / 2.0,
                ],
                spring: [0.0, 0.0625, -0.0625, 0.125][(n % 4) as usize],
                crouched: n % 4 == 1,
                airborne: n % 5 == 1,
            };
            let dt = [0.016, 0.032, 0.064][(n / 3 % 3) as usize];
            let settings = if n % 23 == 1 {
                MoverSettings {
                    gravity_scale: 0.0,
                    ..base
                }
            } else {
                base
            };
            let result = probe
                .probe(rays, &world, &settings, pose, dt, category)
                .unwrap();
            digest.update([
                u8::from(result.ground.is_some()),
                u8::from(result.non_ground_under),
            ]);
            under_count += u32::from(result.non_ground_under);
            if let Some(ground) = result.ground {
                hits += 1;
                digest.update(ground.mask.to_le_bytes());
                digest.update(ground.surface.to_le_bytes());
                for value in std::iter::once(ground.y)
                    .chain(ground.normal)
                    .chain([ground.plane_offset])
                {
                    digest.update(((value * 1048576.0 + 0.5).floor() as i64).to_le_bytes());
                }
            }
        }
        assert_eq!((hits, under_count), (636, 78));
        assert_eq!(
            format!("{:x}", digest.finalize()),
            "b7683e7b35ea6d5be262103b34981a5d07c15f181e2b4fce8be230161b5440a4"
        );
    }

    #[test]
    fn slope_probe_handles_combined_approach_overhangs_scaled_meshes_and_hull_edges() {
        let settings = MoverSettings::default();
        let probe = GroundProbe::new(&settings).unwrap();

        // 1. Airborne horizontal + vertical approach onto a 40-deg slope (slope=0.8)
        let ramp = [[0.0, 0.0, -3.0], [0.0, 0.0, 3.0], [4.0, 3.2, -3.0]];
        let rays = TriangleIndex::new([SceneTriangle {
            vertices: ramp,
            mask: MOVER,
            surface: 0,
        }])
        .unwrap();
        let mesh = ContactMesh::new(
            Mesh {
                vertices: ramp.map(|p| p.map(|v| v as f32)).to_vec(),
                triangles: vec![Triangle {
                    corners: [0, 1, 2],
                    wings: [-1; 3],
                    mask: MOVER,
                    surface: 0,
                }],
            },
            [1.0; 3],
            MOVER,
        )
        .unwrap();
        let world = ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(Arc::new(mesh)), None).unwrap(),
        ])
        .unwrap();
        // At x=1.0, ramp_y = 0.80. Falling vy=-5.5 while moving vx=5.5 closes by ~0.16m in 16ms.
        let hit = probe
            .probe(
                &rays,
                &world,
                &settings,
                ProbePose {
                    feet: [1.0, 0.66, -1.0],
                    velocity: [5.5, -5.5, 0.0],
                    spring: 0.0,
                    crouched: false,
                    airborne: true,
                },
                0.016,
                MOVER,
            )
            .unwrap()
            .ground
            .expect("combined horizontal+vertical slope approach should land");
        assert!((hit.y - 0.80).abs() < 1e-4, "{hit:?}");

        // 2. Overhead raised panel above max_landing_y must not mask a real floor at feet_y.
        let floor = [[-2.0, 0.0, -2.0], [-2.0, 0.0, 2.0], [2.0, 0.0, -2.0]];
        let overhang = [[-2.0, 0.35, -2.0], [-2.0, 0.35, 2.0], [2.0, 0.35, -2.0]];
        let stacked_rays = TriangleIndex::new([
            SceneTriangle {
                vertices: floor,
                mask: MOVER,
                surface: 0,
            },
            SceneTriangle {
                vertices: overhang,
                mask: MOVER,
                surface: 0,
            },
        ])
        .unwrap();
        let empty_world = ContactWorld::new(Vec::new()).unwrap();
        let under = probe
            .probe(
                &stacked_rays,
                &empty_world,
                &settings,
                ProbePose {
                    feet: [-0.5, 0.0, -0.5],
                    velocity: [0.0, -1.0, 0.0],
                    spring: 0.0,
                    crouched: false,
                    airborne: true,
                },
                0.016,
                MOVER,
            )
            .unwrap()
            .ground
            .expect("lower floor under overhead placement should still support landing");
        assert!(under.y.abs() < 1e-6, "{under:?}");

        // 3. Large uniform placement scale (> 5x) must still resolve face() on edge sweeps.
        let scaled_mesh = Arc::new(
            ContactMesh::new(
                Mesh {
                    vertices: vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.4, 0.0]],
                    triangles: vec![Triangle {
                        corners: [0, 1, 2],
                        wings: [-1; 3],
                        mask: MOVER,
                        surface: 0,
                    }],
                },
                [8.0; 3],
                MOVER,
            )
            .unwrap(),
        );
        let scaled_world = ContactWorld::new(vec![
            StaticShape::new(StaticGeometry::Mesh(scaled_mesh), None).unwrap(),
        ])
        .unwrap();
        let empty_rays = TriangleIndex::new([]).unwrap();
        let scaled_hit = probe
            .probe(
                &empty_rays,
                &scaled_world,
                &settings,
                ProbePose {
                    feet: [-0.125, -0.05, 1.0],
                    velocity: [0.0; 3],
                    spring: 0.0,
                    crouched: false,
                    airborne: false,
                },
                0.016,
                MOVER,
            )
            .unwrap()
            .ground
            .expect("scaled sloped placement mesh should resolve face()");
        assert!((scaled_hit.y - (-0.05)).abs() < 2e-3, "{scaled_hit:?}");

        // 4. Pitched hull edge witness prefers the walkable slope face over a steep side face.
        let slope_n = [-0.5_f32, 0.866_025_4, 0.0];
        let steep_n = [0.965_925_8_f32, 0.258_819_04, 0.0];
        let edge_pt = [1.0_f32, 1.0, 0.0];
        let hull = Hull {
            mask: MOVER,
            centroid: [0.0; 3],
            vertices: Vec::new(),
            planes: vec![
                [steep_n[0], steep_n[1], steep_n[2], dot(steep_n, edge_pt)],
                [slope_n[0], slope_n[1], slope_n[2], dot(slope_n, edge_pt)],
            ],
            faces: Vec::new(),
            half_edges: Vec::new(),
        };
        // Blended GJK normal leans slightly more toward the steep side wall than the top slope.
        let blended = orpheus_collision::contact_math::normalize([0.75, 0.66, 0.0]);
        let padded = add(edge_pt, scale(blended, SKIN));
        let (_, chosen_normal) = hull_support_face(
            &hull,
            ContactFrame::IDENTITY,
            padded,
            blended,
            probe.slope_cos32,
        )
        .expect("walkable hull face should be chosen");
        assert!(
            chosen_normal[1] > probe.slope_cos32,
            "expected walkable slope normal, got {chosen_normal:?}"
        );
    }
}
