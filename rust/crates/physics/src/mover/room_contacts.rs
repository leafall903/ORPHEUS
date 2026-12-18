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
        actor_capsules: &[CapsulePose],
    ) -> Result<(bool, [f64; 3]), HullContactError> {
        let start = self.body.position();
        let mut staged = self.body.fresh_at(start);
        let movement =
            staged.move_capsule_against(displacement.delta(), dt as f32, actor_capsules)?;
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
                self.apply_swept_displacement(displacement, dt, &[])
                    .map(|(_, remainder)| remainder)
            }
            None => Ok([0.0; 3]),
        };
        self.body.set_contact_layer(world);
        self.room_carry_remainder = carry_result?;
        Ok(())
    }

    /// Lift an actor standing inside a rising solid blocker (e.g. ice pillar)
    /// onto its top surface so the actor rides upward instead of embedding.
    pub(super) fn resolve_rising_blocker_lift(
        &mut self,
        blockers: &[CapsulePose],
        self_radius: f64,
    ) {
        if blockers.is_empty() {
            return;
        }
        let feet_y = self.pose.position[1];
        let mut best_lift: Option<f64> = None;
        for blocker in blockers {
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
        if let Some(lift_y) = best_lift {
            self.pose.position[1] = snap(lift_y);
            if self.pose.velocity[1] < 0.0 {
                self.pose.velocity[1] = 0.0;
            }
            self.body.teleport(self.capsule_origin(self.pose.position));
        }
    }
}
