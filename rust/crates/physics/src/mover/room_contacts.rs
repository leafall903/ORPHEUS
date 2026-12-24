//! Ground support and swept movement for room collision layers.

use super::*;

impl Mover {
    pub fn set_yaw_lock(&mut self, yaw: Option<i32>) {
        self.yaw_lock = yaw;
    }

    /// Resolve the shape supporting the current pose in the supplied room layer.
    pub fn supporting_shape(
        &self,
        rays: &TriangleIndex,
        world: &ContactWorld,
        dt: f64,
    ) -> Result<Option<u32>, PointSetSize> {
        let settings = MoverSettings {
            gravity_scale: self.pose.gravity,
            ..*self.effective_base()
        };
        let support = self.probe.probe_with_breakables(
            rays,
            world,
            &settings,
            ProbePose {
                feet: self.pose.position,
                velocity: self.pose.velocity,
                spring: self.posture.spring_offset(),
                crouched: self.posture.crouched(),
                airborne: self.posture.ground() != Ground::Standing,
            },
            dt,
            self.category,
            self.body.breakables(),
        )?;
        Ok(support.supporting_shape)
    }

    pub(super) fn apply_swept_displacement(
        &mut self,
        displacement: SweptDisplacement,
        dt: f64,
        blockers: MovementBlockers<'_>,
    ) -> Result<(bool, [f64; 3]), HullContactError> {
        let start = self.body.position();
        let mut staged = self.body.fresh_at(start);
        let movement = staged.move_capsule_with_blockers(
            displacement.delta(),
            dt as f32,
            blockers.solid_walls,
            blockers.soft_actors,
        )?;
        let actor_contact = movement.actor_contact;
        let end = movement.position;
        let unsnapped = std::array::from_fn(|axis| {
            self.pose.position[axis] + f64::from(end[axis]) - f64::from(start[axis])
        });
        let feet = unsnapped.map(snap);
        staged.teleport(self.capsule_origin(feet));
        self.body = staged;
        self.pose.position = feet;
        Ok((
            actor_contact,
            std::array::from_fn(|axis| unsnapped[axis] - feet[axis]),
        ))
    }

    pub fn set_room_contacts(
        &mut self,
        world: Arc<ContactWorld>,
        carry: Option<([f64; 3], &Arc<ContactWorld>)>,
        dt: f64,
    ) -> Result<(), HullContactError> {
        let displacement = carry.and_then(|(delta, rider_world)| {
            let displacement = SweptDisplacement::new(std::array::from_fn(|axis| {
                delta[axis] + self.room_carry_remainder[axis]
            }))?;
            Some((displacement, rider_world))
        });
        let carry_result = match displacement {
            Some((displacement, rider_world)) => {
                // The rider and support undergo the same transform. Sweep the
                // displacement against the world around the support.
                self.body.set_contact_layer(Arc::clone(rider_world));
                self.apply_swept_displacement(displacement, dt, MovementBlockers::default())
                    .map(|(_, remainder)| remainder)
            }
            None => Ok([0.0; 3]),
        };
        self.body.set_contact_layer(world);
        self.room_carry_remainder = carry_result?;
        Ok(())
    }

    /// Lift an actor standing inside a rising solid blocker (e.g. ice pillar)
    /// onto its top surface so the actor rides upward instead of embedding,
    /// without ever pushing them through a ceiling or onto non-wall actors.
    pub(super) fn resolve_rising_blocker_lift(
        &mut self,
        rays: &TriangleIndex,
        solid_walls: &[CapsulePose],
        self_radius: f64,
        self_height: f64,
    ) {
        if solid_walls.is_empty() {
            return;
        }
        let feet_y = self.pose.position[1];
        let mut best_lift: Option<f64> = None;
        for blocker in solid_walls {
            let b_top = f64::from(blocker.position[1] + blocker.top + blocker.radius);
            let b_bottom = f64::from(blocker.position[1]);
            let dx = self.pose.position[0] - f64::from(blocker.position[0]);
            let dz = self.pose.position[2] - f64::from(blocker.position[2]);
            let min_dist = self_radius + f64::from(blocker.radius);
            if dx.hypot(dz) < min_dist
                && feet_y >= b_bottom - 0.1
                && feet_y < b_top
                && (b_top - feet_y) <= 3.5
                && best_lift.is_none_or(|prev| b_top > prev)
            {
                best_lift = Some(b_top);
            }
        }
        if let Some(mut lift_y) = best_lift {
            let ray_origin_y = feet_y + self_radius;
            let sweep_len = (lift_y + self_height - ray_origin_y).max(0.0);
            if sweep_len > 0.0 {
                if let Ok(Some(hit)) = rays.cast_ray(
                    [self.pose.position[0], ray_origin_y, self.pose.position[2]],
                    [0.0, 1.0, 0.0],
                    sweep_len,
                    self.category,
                ) {
                    let ceiling_y = ray_origin_y + hit.distance;
                    let max_feet_y =
                        ceiling_y - self_height - f64::from(crate::contact_triangle::TOUCH);
                    if max_feet_y <= feet_y {
                        return;
                    }
                    lift_y = lift_y.min(max_feet_y);
                }
            }
            let snapped_y = snap(lift_y);
            let target = [self.pose.position[0], snapped_y, self.pose.position[2]];
            if self
                .body
                .relocate_if_clear(self.capsule_origin(target), &[])
                .unwrap_or(false)
            {
                self.pose.position[1] = snapped_y;
                if self.pose.velocity[1] < 0.0 {
                    self.pose.velocity[1] = 0.0;
                }
                self.body.teleport(self.capsule_origin(self.pose.position));
            }
        }
    }

    pub fn apply_ally_separation(&mut self, delta: [f64; 2], blockers: &[CapsulePose], dt: f64) {
        if delta == [0.0; 2]
            || !delta[0].is_finite()
            || !delta[1].is_finite()
            || dt <= 0.0
            || !dt.is_finite()
            || !self
                .pose
                .frame
                .is_some_and(|frame| self.character_collision_at(frame))
        {
            return;
        }
        let start = self.body.position();
        let mut staged = self.body.fresh_at(start);
        let Ok(moved) = staged.move_capsule_against(
            [delta[0] as f32, 0.0, delta[1] as f32],
            dt as f32,
            blockers,
        ) else {
            return;
        };
        let feet = std::array::from_fn(|axis| {
            self.pose.position[axis] + f64::from(moved.position[axis]) - f64::from(start[axis])
        })
        .map(snap);
        if feet == self.pose.position {
            return;
        }
        staged.teleport(self.capsule_origin(feet));
        self.body = staged;
        self.pose.position = feet;
        self.actor_contact = true;
    }

    pub(super) fn apply_relocation(
        &mut self,
        relocation: Relocation,
        blockers: &[CapsulePose],
    ) -> Result<(), HullContactError> {
        let Some(feet) = relocation
            .destination_from(self.pose.position)
            .map(|feet| feet.map(snap))
        else {
            return Ok(());
        };
        let delta = std::array::from_fn(|axis| feet[axis] - self.pose.position[axis]);
        if SweptDisplacement::new(delta).is_none() {
            return Ok(());
        }
        let origin = self.capsule_origin(feet);
        if self.body.relocate_if_clear(origin, blockers)? {
            self.pose.position = feet;
        }
        Ok(())
    }

    pub fn reset_motion_for_teleport(&mut self) {
        self.owner_move = None;
        self.move_request = None;
        self.tether = None;
        self.owner_drive_velocity = [0.0; 3];
        self.drive_release_keep = false;
        self.pose.velocity = [0.0; 3];
    }

    pub(super) fn apply_teleport(
        &mut self,
        relocation: Relocation,
        blockers: &[CapsulePose],
    ) -> Result<(), HullContactError> {
        let Some(feet) = relocation.teleport_destination().map(|feet| feet.map(snap)) else {
            return Ok(());
        };
        let origin = self.capsule_origin(feet);
        if self.body.relocate_if_clear(origin, blockers)? {
            self.pose.position = feet;
            return Ok(());
        }
        let lifted = [feet[0], feet[1] + 0.35, feet[2]];
        let lifted_origin = self.capsule_origin(lifted);
        if self.body.relocate_if_clear(lifted_origin, blockers)? {
            self.pose.position = lifted;
        }
        Ok(())
    }

    pub(super) fn step_surface_target(
        &mut self,
        rays: &TriangleIndex,
        velocity: [f64; 3],
        dt: f64,
        mode: orpheus_statescript::script_init::SurfaceTargetMode,
    ) {
        self.drive_pose_moved = false;
        let [mut cx, mut cy, mut cz] = self.pose.position;
        let start = [cx, cy, cz];
        let total_dx = velocity[0] * dt;
        let total_dz = velocity[2] * dt;
        let total_dist = total_dx.hypot(total_dz);
        let substeps = ((total_dist / 0.45).ceil() as usize).clamp(1, 8);
        let step_dx = total_dx / substeps as f64;
        let step_dz = total_dz / substeps as f64;

        let try_step = |ox: f64, oy: f64, oz: f64, nx: f64, nz: f64| -> Option<f64> {
            let mut ceiling_y = oy + mode.max_climb_height;
            if mode.stay_under_roof {
                if let Ok(Some(roof)) = rays.cast_ray_with_breakables(
                    [ox, oy + 0.5, oz],
                    [0.0, 1.0, 0.0],
                    mode.max_climb_height + 2.0,
                    self.category,
                    self.body.breakables(),
                ) {
                    ceiling_y = ceiling_y.min((oy + 0.5 + roof.distance - 0.35).max(oy + 1.0));
                }
            }
            let min_y = mode.min_y.max(oy - 30.0);
            let floor_hit = rays.ground_with_breakables(
                nx,
                nz,
                ceiling_y,
                min_y,
                self.category,
                self.body.breakables(),
            )?;
            let ddx = nx - ox;
            let ddz = nz - oz;
            let dist = ddx.hypot(ddz);
            if dist > 1e-4 {
                let probe_y = oy.max(floor_hit.y) + 0.8;
                let dir = [ddx / dist, 0.0, ddz / dist];
                if let Ok(Some(wall)) = rays.cast_ray_with_breakables(
                    [ox, probe_y, oz],
                    dir,
                    dist + 0.25,
                    self.category,
                    self.body.breakables(),
                ) {
                    if wall.normal[1].abs() < 0.5 && wall.distance < dist + 0.05 {
                        return None;
                    }
                }
            }
            Some(snap(floor_hit.y))
        };

        for _ in 0..substeps {
            if let Some(ny) = try_step(cx, cy, cz, cx + step_dx, cz + step_dz) {
                cx += step_dx;
                cy = ny;
                cz += step_dz;
            } else if let Some(ny) = (step_dx.abs() > 1e-6)
                .then(|| try_step(cx, cy, cz, cx + step_dx, cz))
                .flatten()
            {
                cx += step_dx;
                cy = ny;
            } else if let Some(ny) = (step_dz.abs() > 1e-6)
                .then(|| try_step(cx, cy, cz, cx, cz + step_dz))
                .flatten()
            {
                cz += step_dz;
                cy = ny;
            } else {
                if let Some(ny) = try_step(cx, cy, cz, cx, cz) {
                    cy = ny;
                }
                break;
            }
        }
        let next_pos = [snap(cx), snap(cy), snap(cz)];
        self.pose.position = next_pos;
        self.body = self.body.fresh_at(self.capsule_origin(next_pos));
        if dt > 1e-6 {
            self.pose.velocity = [
                f64::from(((next_pos[0] - start[0]) / dt) as f32),
                0.0,
                f64::from(((next_pos[2] - start[2]) / dt) as f32),
            ];
        } else {
            self.pose.velocity = [velocity[0], 0.0, velocity[2]];
        }
    }
}
