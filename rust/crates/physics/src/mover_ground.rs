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
        self.probe_inner(
            rays, world, settings, pose, dt, category, breakables, None, None,
        )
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
        standing_on: Option<GroundHit>,
    ) -> Result<ProbeResult, PointSetSize> {
        let probe = |ceiling| {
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
                ceiling,
            )
        };
        let result = probe(None)?;
        let Some(support) = standing_on
            .filter(|_| result.ground.is_none() && !pose.airborne && settings.gravity_scale > 0.0)
        else {
            return Ok(result);
        };
        // On a narrow top the sweep from the capsule can stop on the edge of a
        // higher ledge beside the support. Dropping the support there would
        // fall and land again forever, so look for it once more from just
        // above its own surface.
        let [nx, ny, nz] = support.normal;
        let slope = nx.hypot(nz) / ny.max(self.slope_cos);
        let clearance = f64::from(self.disc_reach()) * slope + f64::from(DISC_RADIUS + SKIN);
        let [x, _, z] = pose.feet;
        let retry = probe(Some(support.height_at(x, z) + clearance))?;
        Ok(if retry.ground.is_some() {
            retry
        } else {
            result
        })
    }

    fn disc_reach(&self) -> f32 {
        self.disc
            .iter()
            .map(|point| point[0].hypot(point[2]))
            .fold(0.0, f32::max)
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
        ceiling: Option<f64>,
    ) -> Result<ProbeResult, PointSetSize> {
        let [x, feet_y, z] = pose.feet;
        let (radius, _) = capsule(settings, pose.crouched);
        let pogo = pogo(settings, pose.crouched);
        let mut top = feet_y + pogo + f64::from(pose.spring) + f64::from(radius);
        if let Some(ceiling) = ceiling {
            top = top.min(ceiling);
        }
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
            // A standing mover's wide probe (`feet_y + pogo + spring + radius`) can reach
            // through an overhead floor/slab above a ramp or staircase. Cap standing rise
            // to `step_up` (or one tick of walkable slope rise) and re-probe beneath it
            // so the mover never snaps upward through solid geometry.
            let max_rise_y = if limit_rise {
                max_landing_y
            } else {
                feet_y + settings.step_up.max(slope_rise * dt) + f64::from(SKIN)
            };
            let hit_above_cap = !limit_rise && hit.y > max_rise_y;
            if !hit_above_cap {
                (result.ground, result.landing_recovery) = approach_support(hit, limit_rise);
            }
            if result.ground.is_some() {
                result.supporting_shape = supporting_shape;
            } else if (limit_rise && hit.y > max_landing_y || hit_above_cap) && max_rise_y >= bottom
            {
                // An overhead placement above `max_rise_y` must not mask a
                // walkable floor directly beneath the feet.
                let mut lower_hit =
                    rays.ground_with_breakables(x, z, max_rise_y, bottom, category, breakables);
                let mut lower_shape = None;
                let moving =
                    self.layer_ground(world, [x, z], max_rise_y, bottom, category, breakables)?;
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
        let start_y = feet_y + f64::from(low_centre);
        let start_y = ceiling.map_or(start_y, |ceiling| start_y.min(ceiling));
        let start = [x as f32, start_y as f32, z as f32];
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
mod tests;
