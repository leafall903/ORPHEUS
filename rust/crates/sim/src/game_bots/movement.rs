use super::*;
use crate::contact_hull::HullContactError;

impl BotCatalog {
    /// Fallible variant of `make` so callers propagate missing mover errors instead of panicking.
    pub fn try_make<E>(
        &self,
        map_guid: u64,
        mover: impl Fn(u64) -> Result<BotWalk, E>,
    ) -> Result<Vec<Bot>, E> {
        let mut bots = Vec::new();
        for (index, spawn) in self.maps.get(&map_guid).into_iter().flatten().enumerate() {
            let walk = mover(spawn.body)?;
            bots.push(Bot::new(BOT_ENTITY + index as u32, Arc::clone(spawn), walk));
        }
        Ok(bots)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BotWalk {
    pub speed: f64,
    pub acceleration: f64,
    pub brake: f64,
    pub jump_speed: f64,
    pub step_up: f64,
}

impl BotWalk {
    pub fn from_mover(run_forward: f64, accel_ground: f64, decel_ground_base: f64) -> Self {
        let defaults = MoverSettings::default();
        Self::from_mover_with_jump(
            run_forward,
            accel_ground,
            decel_ground_base,
            defaults.jump_speed,
            defaults.step_up,
        )
    }

    pub fn from_mover_with_jump(
        run_forward: f64,
        accel_ground: f64,
        decel_ground_base: f64,
        jump_speed: f64,
        step_up: f64,
    ) -> Self {
        Self {
            speed: run_forward,
            acceleration: accel_ground * run_forward,
            brake: decel_ground_base * run_forward,
            jump_speed,
            step_up,
        }
    }

    pub fn from_settings(settings: &MoverSettings) -> Self {
        Self::from_mover_with_jump(
            settings.run_forward,
            settings.accel_ground,
            settings.decel_ground_base,
            settings.jump_speed,
            settings.step_up,
        )
    }
}

impl Default for BotWalk {
    fn default() -> Self {
        Self::from_settings(&MoverSettings::default())
    }
}

impl Bot {
    /// Collision capsule radius for this bot (falls back to `MoverSettings::default().stand_radius` if unbound).
    pub(crate) fn collision_radius(&self) -> f64 {
        self.collision
            .as_ref()
            .map_or(MoverSettings::default().stand_radius, |c| {
                f64::from(c.body.radius())
            })
    }

    /// Update the bot's bound `ContactWorld` layer (e.g. when dynamic solid walls change).
    pub(crate) fn set_contact_layer(&mut self, world: Arc<ContactWorld>) {
        if let Some(collision) = &mut self.collision {
            collision.body.set_contact_layer(world);
        }
    }

    /// Swap the bot's `ContactWorld` layer, optionally sweeping the bot upward
    /// against `carry.1` (so ceilings stop the lift naturally) before switching.
    pub(crate) fn carry_on_contact_layer(
        &mut self,
        world: Arc<ContactWorld>,
        carry: Option<([f64; 3], &Arc<ContactWorld>)>,
        dt: f64,
    ) -> Result<(), crate::contact_hull::HullContactError> {
        let Some(collision) = &mut self.collision else {
            return Ok(());
        };
        if let Some((delta, rider_world)) = carry {
            if let Some(displacement) = crate::script_init::SweptDisplacement::new(delta) {
                collision.body.set_contact_layer(Arc::clone(rider_world));
                let start = collision.body.position();
                let mut staged = collision.body.fresh_at(start);
                let moved = staged.move_capsule_against(displacement.delta(), dt as f32, &[])?;
                let end = moved.position;
                let feet: [f64; 3] = std::array::from_fn(|axis| {
                    snap(self.position[axis] + f64::from(end[axis]) - f64::from(start[axis]))
                });
                staged.teleport(standing_origin(feet, collision.lift));
                collision.body = staged;
                self.position = feet;
            }
        }
        collision.body.set_contact_layer(world);
        Ok(())
    }

    /// Match the player mover's next-frame activation and retirement semantics.
    pub(crate) fn knockback_scale_at(&self, tick: u32) -> f64 {
        self.script_modifiers.at(tick).knockback_scale()
    }

    pub(crate) fn track_movement_modifiers(
        &mut self,
        frame: u32,
        active: &std::collections::BTreeMap<
            crate::mover_modifiers::ModifierKey,
            crate::mover_modifiers::Modifier,
        >,
    ) {
        self.script_modifiers.track(frame, active);
    }

    pub(crate) fn queue_status_velocity_changes(
        &mut self,
        changes: Vec<(u32, crate::mover::VelocityChange)>,
    ) {
        for (frame, change) in changes {
            crate::mover::Mover::push_status_velocity_change(
                &mut self.velocity_changes,
                frame,
                change,
            );
        }
    }

    /// Cancel pending movement edits when this body dies.
    pub(crate) fn clear_velocity_changes(&mut self) {
        self.velocity_changes.clear();
        self.combat_motion_tick = None;
    }

    pub(crate) fn clear_script_velocity_changes(&mut self) {
        self.velocity_changes.retain(|(_, change)| {
            matches!(
                change,
                VelocityChange::Impulse(_) | VelocityChange::SetVelocity(_)
            )
        });
    }

    pub(crate) fn has_combat_motion(&self) -> bool {
        self.combat_motion_tick.is_some()
            || self.velocity_changes.iter().any(|(_, change)| {
                matches!(
                    change,
                    VelocityChange::Impulse(_) | VelocityChange::SetVelocity(_)
                )
            })
    }

    pub(crate) fn has_collision(&self) -> bool {
        self.collision.is_some()
    }

    /// Consume combat impulses before AI steering, including for stationary actors.
    /// Catches up across skipped server ticks (`CATCH_UP` bounded) so airborne
    /// knocked-back actors always integrate gravity smoothly to the ground instead
    /// of stalling mid-air during scheduling hiccups.
    pub(crate) fn step_combat_motion(
        &mut self,
        tick: u32,
        settings: &MoverSettings,
        ground: &mut impl FnMut(f64, f64, f64, f64) -> Option<f64>,
    ) -> Result<bool, crate::contact_hull::HullContactError> {
        if self.dead || !self.has_combat_motion() {
            return Ok(false);
        }
        if self.combat_motion_tick == Some(tick) {
            return Ok(true);
        }
        let earliest_due = self
            .velocity_changes
            .iter()
            .map(|&(due, _)| due)
            .filter(|&due| due <= tick)
            .min();
        let start_prev = match (self.combat_motion_tick, earliest_due) {
            (Some(prev), _) => prev,
            (None, Some(due)) => due.saturating_sub(1),
            (None, None) => return Ok(false),
        };
        let ticks = tick.saturating_sub(start_prev).clamp(1, CATCH_UP);
        let start = tick.saturating_sub(ticks - 1);
        let mut stepped_any = false;
        for at in start..=tick {
            if !self.step_combat_motion_tick(at, settings, ground)? {
                if self.velocity_changes.iter().any(|&(due, _)| due <= tick) {
                    continue;
                }
                if stepped_any && at < tick {
                    // Landed and settled mid-catch-up; hand remaining ticks to AI steering.
                    return Ok(false);
                }
                return Ok(stepped_any);
            }
            stepped_any = true;
        }
        Ok(stepped_any)
    }

    fn step_combat_motion_tick(
        &mut self,
        tick: u32,
        settings: &MoverSettings,
        ground: &mut impl FnMut(f64, f64, f64, f64) -> Option<f64>,
    ) -> Result<bool, crate::contact_hull::HullContactError> {
        if self.dead || !self.has_combat_motion() {
            return Ok(false);
        }
        if self.combat_motion_tick == Some(tick) {
            return Ok(true);
        }
        let base_settings = settings;
        let active = self.script_modifiers.at(tick);
        let settings = active.settings(base_settings);
        let settings = &settings;
        let mut velocity = self.velocity;
        let continuing = self.combat_motion_tick.is_some()
            && (velocity != [0.0; 3] || (self.movement_flags & IN_AIR) != 0);
        let mut applied_impulse = false;
        self.velocity_changes.retain(|&(due, change)| {
            if due <= tick {
                let before = velocity;
                change.apply_with_jump(&mut velocity, settings.jump_speed);
                applied_impulse |= matches!(
                    change,
                    VelocityChange::Impulse(_) | VelocityChange::SetVelocity(_)
                ) && before != velocity;
                false
            } else {
                true
            }
        });
        self.combat_motion_tick = None;
        if !continuing && !applied_impulse {
            return Ok(false);
        }
        let blockers = self.movement_blocker_snapshot(tick);
        let Some(collision) = self.collision.as_mut() else {
            return Ok(false);
        };
        let dt = TICK_PERIOD.as_secs_f64();
        let from = self.position;
        let [x, y, z] = from;
        let grounded = velocity[1] <= 0.0 && ground(x, z, y + ARRIVED, y - ARRIVED).is_some();
        if grounded
            && self.movement_flags & IN_AIR == 0
            && !applied_impulse
            && velocity.map(snap) == [0.0; 3]
        {
            // A sub-grid residue from contact or friction has no visible
            // motion and must release steering back to the AI.
            self.velocity = [0.0; 3];
            return Ok(false);
        }
        let previous_flags = self.movement_flags;
        if grounded {
            if velocity[1] < 0.0 {
                velocity[1] = 0.0;
            }
            if velocity[1] == 0.0 {
                self.movement_flags &= !IN_AIR;
            } else {
                self.movement_flags |= IN_AIR;
            }
        } else {
            self.movement_flags |= IN_AIR;
        }
        let speed = velocity[0].hypot(velocity[1]).hypot(velocity[2]);
        if !speed.is_finite() {
            return Err(HullContactError::NonFiniteSweep);
        }
        let starting_velocity = velocity;
        let velocity = VelocityStep {
            base: settings,
            settings,
            input: MotionInput::from(&Command::default()),
            ground: if grounded {
                Ground::Standing
            } else {
                Ground::Airborne
            },
            crouched: false,
            dt,
        }
        .advance(velocity);
        if !velocity.into_iter().all(|axis| (axis as f32).is_finite()) {
            return Err(HullContactError::NonFiniteSweep);
        }
        let mut travel_velocity = velocity;
        let horizontal_impulse =
            starting_velocity[0] != self.velocity[0] || starting_velocity[2] != self.velocity[2];
        if horizontal_impulse && grounded {
            // The impulse changes the starting velocity immediately. Ground
            // friction can stop it by the end of the tick, after some travel.
            for axis in [0, 2] {
                travel_velocity[axis] = (starting_velocity[axis] + velocity[axis]) * 0.5;
            }
        }
        let mut velocity = velocity;
        let step_delta = std::array::from_fn::<f64, 3, _>(|axis| travel_velocity[axis] * dt);
        let total_dist = step_delta[0].hypot(step_delta[1]).hypot(step_delta[2]);
        let max_step = (settings.stand_radius * 0.5).max(0.05);
        let substeps = (total_dist / max_step).ceil().max(1.0) as usize;
        let sub_dt = dt / substeps as f64;
        let blocker_slice = blockers.as_deref().unwrap_or(&[]);
        let mut cur = from;
        for step_index in 0..substeps {
            let sub_vel = if step_index == 0 {
                travel_velocity
            } else {
                velocity
            };
            let mut sub_to = std::array::from_fn(|axis| cur[axis] + sub_vel[axis] * sub_dt);
            if grounded && sub_to[1] < cur[1] {
                sub_to[1] = cur[1];
            }
            cur = collision.try_advance(
                tick,
                cur,
                sub_to,
                sub_dt,
                blocker_slice,
                Some(&mut velocity),
            )?;
        }
        let mut after = cur;
        let floor_probe = ground(
            after[0],
            after[2],
            from[1] + ARRIVED,
            after[1].min(from[1]) - ARRIVED,
        );
        if let Some(floor_y) = floor_probe {
            if after[1] <= floor_y + ARRIVED && velocity[1] <= 0.0 {
                after[1] = floor_y;
                velocity[1] = 0.0;
                self.movement_flags &= !IN_AIR;
            }
        } else {
            self.movement_flags |= IN_AIR;
        }
        if !after.into_iter().all(f64::is_finite) {
            return Err(HullContactError::NonFiniteSweep);
        }
        self.position = after;
        if after != from {
            self.walk_route = None;
            if self.patrol_active() {
                // Keep the authored leg in progress. During a wait, return to
                // the position the bot was holding before the impulse.
                let destination = self.target.map_or(from, |_| self.spawn.route[self.index]);
                self.patrol_rejoin.get_or_insert(destination);
            } else if !self.dead
                && self.spawn.placement_graphs.is_empty()
                && planar_distance(after, self.spawn.position) > ARRIVED
            {
                self.anchor_return = Some(self.spawn.position);
            }
        }
        // The solver may move an overlapping capsule sideways to separate it.
        // That position correction must not create momentum for the next tick.
        if !velocity.into_iter().all(f64::is_finite) {
            return Err(HullContactError::NonFiniteSweep);
        }
        self.velocity = velocity;
        self.held = [0; 2];
        self.combat_motion_tick = Some(tick);
        self.last_tick = Some(tick);
        if after != from || self.movement_flags != previous_flags {
            self.moved_tick = Some(tick);
        }
        Ok(true)
    }

    pub(in crate::game_bots) fn step_anchor_return(
        &mut self,
        tick: u32,
        ticks: u32,
        ground: &mut impl FnMut(f64, f64, f64, f64) -> Option<f64>,
    ) {
        let blockers = self.movement_blocker_snapshot(tick);
        let blockers = blockers.as_deref().unwrap_or(&[]);
        let dt = TICK_PERIOD.as_secs_f64();
        for at in tick - (ticks - 1)..=tick {
            let before = (self.position, self.yaw.round_ties_even());
            self.held = [0; 2];
            if self.target.is_some() {
                let mut offset = self.to_target();
                let mut distance = offset[0].hypot(offset[1]);
                if distance <= ARRIVED {
                    if let Some(goal) = self.waypoints.pop_front() {
                        self.target = Some(goal);
                        self.start = self.position;
                        offset = self.to_target();
                        distance = offset[0].hypot(offset[1]);
                    }
                }
                if distance <= ARRIVED {
                    self.stand();
                    self.keys = false;
                } else {
                    self.direction = offset.map(|axis| axis / distance);
                    let desired_yaw = heading(self.direction);
                    let yaw_error = s16(desired_yaw - self.yaw);
                    let return_turn = (TURN_RATE * 3.0) * dt;
                    if yaw_error.abs() <= return_turn + EPSILON {
                        self.yaw = s16(desired_yaw);
                    } else {
                        self.yaw = s16(self.yaw + yaw_error.clamp(-return_turn, return_turn));
                    }
                    // Turn toward the return path before walking so knocked-back bots
                    // do not backpedal facing away from their destination.
                    if s16(desired_yaw - self.yaw).abs() > 8192.0 {
                        self.pace = 0.0;
                        self.velocity = [0.0; 3];
                        self.held = [0; 2];
                    } else {
                        let pace = self.walk.speed.min(self.pace + self.walk.acceleration * dt);
                        let stride = (pace * dt).min(distance);
                        self.pace = pace;
                        self.held = throttles(self.yaw, self.direction);
                        self.last_held = self.held;
                        self.input_tick = Some(at);
                        let moved = self.advance(at, stride, distance, ground, blockers);
                        if moved <= EPSILON {
                            self.stand();
                            self.keys = false;
                            self.held = [0; 2];
                        }
                    }
                }
            } else {
                let target_yaw = f64::from(self.spawn.yaw);
                let left = s16(target_yaw - self.yaw);
                let units = TURN_RATE * dt;
                if left.abs() <= units + EPSILON {
                    self.yaw = s16(target_yaw);
                    self.anchor_return = None;
                } else {
                    self.yaw = s16(self.yaw + left.clamp(-units, units));
                }
            }
            if (self.position, self.yaw.round_ties_even()) != before {
                self.moved_tick = Some(at);
            }
            if self.anchor_return.is_none() {
                break;
            }
        }
    }

    pub(crate) fn rejoin_patrol(
        &mut self,
        tick: u32,
        plan: impl FnOnce([f64; 3], [f64; 3]) -> PathQuery,
    ) -> bool {
        if self.has_combat_motion() || self.is_stunned(tick) {
            return false;
        }
        if !self.patrol_active() {
            if !self.dead && self.spawn.placement_graphs.is_empty() && self.target.is_none() {
                let Some(destination) = self.anchor_return else {
                    return false;
                };
                if planar_distance(self.position, destination) > ARRIVED {
                    if tick < self.rejoin_retry_tick {
                        return false;
                    }
                    if self.collision.is_some() && (destination[1] - self.position[1]).abs() > 0.6 {
                        self.rejoin_failures = self.rejoin_failures.saturating_add(1).min(5);
                        self.rejoin_retry_tick = tick.saturating_add(30u32 << self.rejoin_failures);
                        return false;
                    }
                    if let PathQuery::Found(path) = plan(self.position, destination) {
                        self.rejoin_failures = 0;
                        self.rejoin_retry_tick = tick.saturating_add(16);
                        self.waypoints = path.into_iter().skip(1).collect();
                        self.target = Some(self.waypoints.pop_front().unwrap_or(destination));
                        self.start = self.position;
                        self.keys = true;
                        self.turning = 0.0;
                    } else {
                        self.rejoin_failures = self.rejoin_failures.saturating_add(1).min(5);
                        self.rejoin_retry_tick = tick.saturating_add(30u32 << self.rejoin_failures);
                        if self.collision.is_none() {
                            self.waypoints.clear();
                            self.target = Some(destination);
                            self.start = self.position;
                            self.keys = true;
                            self.turning = 0.0;
                        }
                    }
                    return true;
                }
            }
            return false;
        }
        let Some(destination) = self.patrol_rejoin.take() else {
            return false;
        };
        if tick < self.rejoin_retry_tick {
            self.patrol_rejoin = Some(destination);
            return false;
        }
        if let PathQuery::Found(path) = plan(self.position, destination) {
            self.rejoin_failures = 0;
            self.rejoin_retry_tick = tick.saturating_add(16);
            self.waypoints = path.into_iter().skip(1).collect();
            self.target = Some(self.waypoints.pop_front().unwrap_or(destination));
            self.start = self.position;
            self.keys = true;
            self.turning = 0.0;
        } else {
            self.patrol_rejoin = Some(destination);
            self.rejoin_failures = self.rejoin_failures.saturating_add(1).min(5);
            self.rejoin_retry_tick = tick.saturating_add(30u32 << self.rejoin_failures);
        }
        true
    }

    /// Freeze the room's actor-contact admission for this update tick.
    pub(crate) fn set_movement_blockers(&mut self, tick: u32, blockers: Vec<CapsulePose>) {
        self.movement_blockers = Some((tick, blockers.into()));
    }

    pub(crate) fn has_movement_blockers(&self, tick: u32) -> bool {
        self.movement_blockers
            .as_ref()
            .is_some_and(|(at, _)| *at == tick)
    }

    pub(crate) fn movement_blockers(&self, tick: u32) -> &[CapsulePose] {
        self.movement_blockers
            .as_ref()
            .filter(|(at, _)| *at == tick)
            .map_or(&[], |(_, blockers)| blockers.as_ref())
    }

    pub(in crate::game_bots) fn movement_blocker_snapshot(
        &self,
        tick: u32,
    ) -> Option<Arc<[CapsulePose]>> {
        self.movement_blockers
            .as_ref()
            .filter(|(at, _)| *at == tick)
            .map(|(_, blockers)| Arc::clone(blockers))
    }

    /// Use the bound physical capsule, or the same standing geometry before binding.
    pub(crate) fn contact_capsule(&self, settings: &MoverSettings) -> CapsulePose {
        self.collision.as_ref().map_or_else(
            || standing_capsule(settings, self.position),
            |collision| CapsulePose {
                position: standing_origin(self.position, collision.lift),
                ..collision.body.capsule_pose()
            },
        )
    }

    /// Attempt one scheduled capsule move without changing steering or velocity.
    pub(crate) fn apply_scripted_motion(
        &mut self,
        tick: u32,
        motion: ScriptedMotion,
    ) -> Result<bool, crate::contact_hull::HullContactError> {
        if self.dead {
            return Ok(false);
        }
        let blockers = self.movement_blocker_snapshot(tick);
        let Some(collision) = self.collision.as_mut() else {
            return Ok(false);
        };
        let from = self.position;
        let blockers = blockers.as_deref().unwrap_or(&[]);
        let after = match motion {
            ScriptedMotion::Sweep(displacement) => {
                let delta = displacement.delta();
                let to = std::array::from_fn(|axis| from[axis] + f64::from(delta[axis]));
                if !from
                    .into_iter()
                    .chain(to)
                    .all(|axis| (axis as f32).is_finite())
                {
                    return Err(crate::contact_hull::HullContactError::NonFiniteSweep);
                }
                collision.try_advance(tick, from, to, TICK_PERIOD.as_secs_f64(), blockers, None)?
            }
            ScriptedMotion::Relocate(relocation) => {
                let Some(to) = relocation.destination_from(from) else {
                    return Ok(false);
                };
                if !collision
                    .body
                    .relocate_if_clear(standing_origin(to, collision.lift), blockers)?
                {
                    return Ok(false);
                }
                if let Some(trace) = &mut collision.trace {
                    trace.last_clip = None;
                    #[cfg(any(test, feature = "inspector", feature = "test-support"))]
                    trace.last_normals.clear();
                }
                to
            }
            ScriptedMotion::Teleport(relocation) => {
                let Some(to) = relocation.teleport_destination() else {
                    return Err(crate::contact_hull::HullContactError::NonFiniteSweep);
                };
                let origin = standing_origin(to, collision.lift);
                if !collision.body.relocate_if_clear(origin, blockers)? {
                    return Ok(false);
                }
                if let Some(trace) = &mut collision.trace {
                    trace.last_clip = None;
                    #[cfg(any(test, feature = "inspector", feature = "test-support"))]
                    trace.last_normals.clear();
                }
                to
            }
        };
        if !after.into_iter().all(f64::is_finite) {
            return Err(crate::contact_hull::HullContactError::NonFiniteSweep);
        }
        self.position = after;
        if after != from {
            self.walk_route = None;
            self.moved_tick = Some(tick);
        }
        Ok(true)
    }

    pub(crate) fn walk_speed(&self) -> f64 {
        self.walk.speed
    }

    pub(crate) fn move_to_objective(&mut self, tick: u32, target: [f64; 3], speed: f64) {
        self.walk_to(tick, target, speed, true, false);
    }

    /// Sweep an authored body drive directly; pathfinding and walking inputs
    /// must not redirect a forced pull around obstacles or reject it as stunned.
    pub(crate) fn follow_script_move(
        &mut self,
        tick: u32,
        destination: [f64; 3],
        speed: f64,
    ) -> Option<crate::script_init::MoveOutcome> {
        use crate::script_init::MoveOutcome;
        self.script_move_active = true;
        if self.dead || self.collision.is_none() {
            return Some(MoveOutcome::Blocked);
        }
        if self.combat_motion_tick == Some(tick) {
            return None;
        }
        self.walk_route = None;
        let distance = |point: [f64; 3]| {
            (destination[0] - point[0])
                .hypot(destination[1] - point[1])
                .hypot(destination[2] - point[2])
        };
        let before = distance(self.position);
        self.walk_to(tick, destination, speed, false, false);
        let remaining = distance(self.position);
        // Use the owner mover's 1/1024 m completion precision and measured
        // solver progress, so a blocked capsule cannot keep the state alive.
        if remaining <= 1.0 / 1024.0 {
            Some(MoveOutcome::Arrived)
        } else if before - remaining < 1.0 / 2048.0 {
            Some(MoveOutcome::Blocked)
        } else {
            None
        }
    }

    pub(crate) fn end_script_move(&mut self, tick: u32) {
        if std::mem::take(&mut self.script_move_active) {
            self.stop_objective(tick);
        }
    }

    pub(crate) fn follow_walk_request(
        &mut self,
        tick: u32,
        destination: [f64; 3],
        speed: f64,
        plan: impl FnOnce([f64; 3]) -> PathQuery,
    ) {
        if self.combat_motion_tick == Some(tick) {
            return;
        }
        if self
            .walk_route
            .as_ref()
            .is_some_and(|route| route.destination != destination)
        {
            self.walk_route = None;
        }
        let route = self.walk_route.get_or_insert_with(|| {
            let waypoints = match plan(self.position) {
                PathQuery::Found(path) => path.into_iter().skip(1).collect(),
                _ => VecDeque::new(),
            };
            WalkRoute {
                destination,
                waypoints,
            }
        });
        while route
            .waypoints
            .front()
            .is_some_and(|&next| planar_distance(self.position, next) <= ARRIVED)
        {
            route.waypoints.pop_front();
        }
        // The graph's destination remains the last target of the mover.
        let next = route.waypoints.front().copied().unwrap_or(destination);
        self.walk_to(tick, next, speed, true, true);
    }

    pub(crate) fn end_walk_request(&mut self, tick: u32) {
        self.walk_route = None;
        let home_yaw = f64::from(self.spawn.yaw);
        if (self.yaw - home_yaw).abs() > EPSILON {
            self.yaw = home_yaw;
            self.moved_tick = Some(tick);
        }
        self.stop_objective(tick);
    }

    pub(in crate::game_bots) fn walk_to(
        &mut self,
        tick: u32,
        target: [f64; 3],
        speed: f64,
        face_target: bool,
        smooth_turn: bool,
    ) {
        if self.combat_motion_tick == Some(tick) {
            return;
        }
        let start = self.position;
        let [x, y, z] = std::array::from_fn(|axis| target[axis] - start[axis]);
        let distance = x.hypot(y).hypot(z);
        if distance == 0.0 {
            self.stop_objective(tick);
            return;
        }
        let dt = TICK_PERIOD.as_secs_f64();
        let fraction = (speed * dt / distance).min(1.0);
        let requested = [x * fraction, y * fraction, z * fraction];
        let planned_yaw = if face_target && (x != 0.0 || z != 0.0) {
            if smooth_turn {
                s16(self.yaw
                    + s16(heading([x, z]) - self.yaw).clamp(-TURN_RATE * dt, TURN_RATE * dt))
            } else {
                heading([x, z])
            }
        } else {
            self.yaw
        };
        let (planar, modified) =
            self.controlled_walk_displacement(tick, planned_yaw, [requested[0], requested[2]]);
        let horizontal_req = requested[0].hypot(requested[2]);
        let vertical_scale = if modified && horizontal_req > EPSILON {
            planar[0].hypot(planar[1]) / horizontal_req
        } else {
            1.0
        };
        let mut intended = if modified {
            [
                start[0] + planar[0],
                start[1] + requested[1] * vertical_scale,
                start[2] + planar[1],
            ]
        } else {
            [
                start[0] + requested[0],
                start[1] + requested[1],
                start[2] + requested[2],
            ]
        };
        if self
            .velocity_changes
            .iter()
            .any(|&(frame, _)| frame == tick)
        {
            let mut velocity = [x * fraction / dt, y * fraction / dt, z * fraction / dt];
            let jump_speed = self.walk.jump_speed;
            for &(_, change) in self
                .velocity_changes
                .iter()
                .filter(|&&(frame, _)| frame == tick)
            {
                change.apply_with_jump(&mut velocity, jump_speed);
            }
            intended = std::array::from_fn(|axis| start[axis] + velocity[axis] * dt);
        }
        self.velocity_changes.retain(|&(frame, _)| frame > tick);
        let blockers = self.movement_blocker_snapshot(tick);
        let collision = self.collision.as_mut().expect("bound objective capsule");
        self.position = match collision.try_advance(
            tick,
            start,
            intended,
            dt,
            blockers.as_deref().unwrap_or(&[]),
            None,
        ) {
            Ok(pos) => pos,
            Err(err) => {
                self.last_contact_error = Some((tick, err));
                start
            }
        };
        if self.position == start {
            self.stop_objective(tick);
            return;
        }
        let delta: [f64; 3] = std::array::from_fn(|axis| self.position[axis] - start[axis]);
        self.velocity = delta.map(|axis| axis / dt);
        let [dx, _, dz] = delta;
        let horizontal = dx.hypot(dz);
        if face_target && (x != 0.0 || z != 0.0) {
            if smooth_turn {
                let planar = x.hypot(z);
                if planar > EPSILON {
                    self.direction = [x / planar, z / planar];
                    self.turn(dt);
                }
            } else {
                self.yaw = heading([x, z]);
            }
        }
        self.held = if (snap(dx), snap(dz)) == (0.0, 0.0) {
            [0; 2]
        } else {
            throttles(self.yaw, [dx / horizontal, dz / horizontal])
        };
        if self.held != [0; 2] {
            self.last_held = self.held;
            self.input_tick = Some(tick);
        }
        self.moved_tick = Some(tick);
    }

    pub(crate) fn stop_objective(&mut self, tick: u32) {
        if self.combat_motion_tick == Some(tick) {
            return;
        }
        self.velocity_changes.retain(|&(frame, _)| frame > tick);
        if self.held != [0; 2] || self.velocity != [0.0; 3] {
            self.held = [0; 2];
            self.velocity = [0.0; 3];
            self.moved_tick = Some(tick);
        }
    }

    pub(crate) fn apply_encounter_aim(&mut self, [yaw, pitch]: [i32; 2], tick: u32) {
        if !self.dead && (self.yaw != f64::from(yaw) || self.pitch != pitch) {
            self.yaw = f64::from(yaw);
            self.pitch = pitch;
            self.moved_tick = Some(tick);
        }
    }

    pub(crate) fn apply_objective_pose(&mut self, pose: Movement, tick: u32) {
        self.position = pose.position;
        self.yaw = f64::from(pose.yaw);
        self.pitch = pose.pitch;
        self.velocity = pose.velocity;
        self.movement_flags = pose.flags;
        self.held = pose.throttles;
        if self.held != [0; 2] {
            self.last_held = self.held;
            self.input_tick = Some(tick);
        }
        self.moved_tick = Some(tick);
    }

    pub(crate) fn apply_objective_aim(&mut self, [x, y, z]: [f64; 3], tick: u32) {
        let yaw = heading([x, z]) as i32;
        let pitch = (-y.atan2(x.hypot(z)) * YAW_UNITS / consts::TAU).round_ties_even() as i32;
        self.apply_encounter_aim([yaw, pitch], tick);
    }

    pub fn movement(&self, tick: u32) -> Movement {
        let input_frame = if self.held != [0; 2] {
            None
        } else {
            match self.input_tick {
                None => Some(NO_INPUT),
                Some(frame) if frame < tick => Some(frame),
                Some(_) => None,
            }
        };
        Movement {
            position: self.position,
            yaw: s16(self.yaw.round_ties_even()) as i32,
            pitch: self.pitch,
            velocity: self.velocity,
            flags: if self.dead {
                DEAD_MOVEMENT_FLAG
            } else {
                self.movement_flags
            },
            throttles: self.held,
            input_frame,
            input_throttles: self.last_held,
            gravity: crate::mover_modifiers::narrow(
                GRAVITY_SCALE * self.script_modifiers.at(tick).intent(11, 1.0),
            ),
            ..Movement::default()
        }
    }
}

impl super::Bot {
    #[cfg(feature = "lua-mods")]
    pub(crate) fn pitch(&self) -> i32 {
        self.pitch
    }

    #[cfg(feature = "lua-mods")]
    pub(crate) fn set_mod_facing(&mut self, yaw_degrees: f64, pitch_degrees: f64, tick: u32) {
        if yaw_degrees.is_finite() {
            self.yaw = s16((yaw_degrees * YAW_UNITS / 360.0).round_ties_even());
        }
        if pitch_degrees.is_finite() {
            self.pitch = (pitch_degrees.clamp(-89.0, 89.0) * YAW_UNITS / 360.0).round() as i32;
        }
        self.moved_tick = Some(tick);
    }

    #[cfg(feature = "lua-mods")]
    pub(crate) fn set_mod_velocity(&mut self, velocity: [f64; 3], tick: u32) {
        if velocity.iter().all(|v| v.is_finite()) {
            self.velocity = velocity;
            self.moved_tick = Some(tick);
        }
    }

    /// Perform a rhythmic dance spin + celebratory bob visible to all players.
    #[cfg(feature = "lua-mods")]
    pub(crate) fn step_mod_dance(&mut self, tick: u32, base_y: f64) {
        if self.dead {
            return;
        }
        self.stop_objective(tick);
        self.yaw = s16(self.yaw + (YAW_UNITS / 120.0));
        let phase = (f64::from(tick % 30) / 30.0) * consts::TAU;
        self.position[1] = base_y + phase.sin().abs() * 0.35;
        self.pitch = (phase.cos() * 1400.0) as i32;
        self.velocity = [0.0, 0.0, 0.0];
        self.moved_tick = Some(tick);
    }

    /// Move a Lua-mod bot smoothly toward a target world position (`follow` mode).
    #[cfg(feature = "lua-mods")]
    pub(crate) fn step_mod_follow(&mut self, tick: u32, target: [f64; 3], speed_scale: f64) {
        if self.dead {
            return;
        }
        let dx = target[0] - self.position[0];
        let dz = target[2] - self.position[2];
        let dist = dx.hypot(dz);
        if dist <= 2.5 {
            self.yaw = heading([dx, dz]);
            self.velocity = [0.0; 3];
            self.moved_tick = Some(tick);
            return;
        }
        let dt = TICK_PERIOD.as_secs_f64();
        let speed = self.walk.speed * speed_scale.clamp(0.1, 10.0);
        let step = (speed * dt).min(dist - 2.0).max(0.0);
        let nx = dx / dist;
        let nz = dz / dist;
        self.position[0] += nx * step;
        self.position[2] += nz * step;
        self.yaw = heading([nx, nz]);
        self.velocity = [nx * speed, 0.0, nz * speed];
        self.moved_tick = Some(tick);
    }
}
