//! Workshop-driven facing, movement throttle, and button overrides for bots and players.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorkshopFacingControl {
    pub direction: [f64; 3],
    pub turn_rate: f64,
    pub to_player: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorkshopThrottleControl {
    pub direction: [f64; 3],
    pub magnitude: f64,
    pub to_player: bool,
    pub add_to_existing: bool,
}

/// Per-actor Workshop input override state (buttons, view facing, movement throttle).
#[derive(Clone, Debug, PartialEq)]
pub struct WorkshopBotControl {
    pub held_buttons: u32,
    pub pulse_buttons: u32,
    pub pulse_applied_tick: Option<u32>,
    pub disallowed_buttons: u32,
    pub facing: Option<WorkshopFacingControl>,
    pub throttle: Option<WorkshopThrottleControl>,
    pub speed_scale: f64,
    pub gravity_scale: f64,
}

impl Default for WorkshopBotControl {
    fn default() -> Self {
        Self {
            held_buttons: 0,
            pulse_buttons: 0,
            pulse_applied_tick: None,
            disallowed_buttons: 0,
            facing: None,
            throttle: None,
            speed_scale: 1.0,
            gravity_scale: 1.0,
        }
    }
}

impl WorkshopBotControl {
    pub fn is_active(&self) -> bool {
        self.held_buttons != 0
            || self.pulse_buttons != 0
            || self.facing.is_some()
            || self.throttle.is_some()
    }

    pub fn press_button(&mut self, mask: u32) {
        if mask != 0 {
            self.pulse_buttons |= mask;
            self.pulse_applied_tick = None;
        }
    }

    pub fn start_holding_button(&mut self, mask: u32) {
        self.held_buttons |= mask;
    }

    pub fn stop_holding_button(&mut self, mask: u32) {
        self.held_buttons &= !mask;
    }

    pub fn expire_stale_pulse(&mut self, tick: u32) {
        if self
            .pulse_applied_tick
            .is_some_and(|applied| applied < tick)
        {
            self.pulse_buttons = 0;
            self.pulse_applied_tick = None;
        }
    }

    pub fn effective_buttons(&self, tick: u32) -> u32 {
        let pulse = if self
            .pulse_applied_tick
            .is_some_and(|applied| applied < tick)
        {
            0
        } else {
            self.pulse_buttons
        };
        (self.held_buttons | pulse) & !self.disallowed_buttons
    }

    /// Safely apply forced buttons, facing, and throttle onto a human player's `Command`.
    pub fn apply_to_command(
        &mut self,
        current_yaw: i32,
        current_pitch: i32,
        tick: u32,
        command: &mut Command,
    ) {
        self.expire_stale_pulse(tick);
        let forced = self.held_buttons | self.pulse_buttons;
        if self.pulse_buttons != 0 && self.pulse_applied_tick.is_none() {
            self.pulse_applied_tick = Some(tick);
        }
        command.buttons = (command.buttons | forced) & !self.disallowed_buttons;

        let dt = TICK_PERIOD.as_secs_f64();
        if let Some(facing) = self.facing {
            let (next_yaw, next_pitch) =
                step_facing_angles(f64::from(current_yaw), f64::from(current_pitch), facing, dt);
            command.yaw = s16(next_yaw.round_ties_even()) as i32;
            command.pitch = next_pitch.round_ties_even() as i32;
        }

        if let Some(throttle) = self.throttle {
            let [right, forward] = throttle_bytes_for_yaw(f64::from(command.yaw), throttle);
            if throttle.add_to_existing {
                command.right =
                    (i16::from(command.right) + i16::from(right)).clamp(-127, 127) as i8;
                command.forward =
                    (i16::from(command.forward) + i16::from(forward)).clamp(-127, 127) as i8;
            } else {
                command.right = right;
                command.forward = forward;
            }
        }
    }
}

pub(crate) fn step_facing_angles(
    current_yaw: f64,
    current_pitch: f64,
    facing: WorkshopFacingControl,
    dt: f64,
) -> (f64, f64) {
    let dir = facing.direction;
    if !dir.iter().all(|c| c.is_finite()) {
        return (current_yaw, current_pitch);
    }
    let world_dir = if facing.to_player {
        let (sin, cos) = (current_yaw * consts::TAU / YAW_UNITS).sin_cos();
        // Local basis: Left = (cos, 0, -sin), Forward = (sin, 0, cos).
        [
            dir[0] * cos + dir[2] * sin,
            dir[1],
            -dir[0] * sin + dir[2] * cos,
        ]
    } else {
        dir
    };
    let horiz = world_dir[0].hypot(world_dir[2]);
    if horiz <= EPSILON && world_dir[1].abs() <= EPSILON {
        return (current_yaw, current_pitch);
    }
    let target_yaw = if horiz > EPSILON {
        heading([world_dir[0], world_dir[2]])
    } else {
        current_yaw
    };
    let pitch_rad = (-world_dir[1]).atan2(horiz);
    let max_pitch = 89.0 * YAW_UNITS / 360.0;
    let target_pitch = (pitch_rad * YAW_UNITS / consts::TAU).clamp(-max_pitch, max_pitch);

    let max_step = if !facing.turn_rate.is_finite() || facing.turn_rate <= 0.0 {
        YAW_UNITS
    } else {
        (facing.turn_rate * YAW_UNITS / 360.0) * dt
    };
    let dyaw = s16(target_yaw - current_yaw);
    let next_yaw = if dyaw.abs() <= max_step {
        s16(target_yaw)
    } else {
        s16(current_yaw + dyaw.clamp(-max_step, max_step))
    };
    let dpitch = target_pitch - current_pitch;
    let next_pitch = if dpitch.abs() <= max_step {
        target_pitch
    } else {
        (current_pitch + dpitch.clamp(-max_step, max_step)).clamp(-max_pitch, max_pitch)
    };
    (next_yaw, next_pitch)
}

fn throttle_world_dir(yaw: f64, throttle: WorkshopThrottleControl) -> Option<[f64; 2]> {
    let dir = throttle.direction;
    if !dir[0].is_finite() || !dir[2].is_finite() {
        return None;
    }
    let (wx, wz) = if throttle.to_player {
        let (sin, cos) = (yaw * consts::TAU / YAW_UNITS).sin_cos();
        (dir[0] * cos + dir[2] * sin, -dir[0] * sin + dir[2] * cos)
    } else {
        (dir[0], dir[2])
    };
    let len = wx.hypot(wz);
    if len <= EPSILON {
        None
    } else {
        Some([wx / len, wz / len])
    }
}

fn throttle_bytes_for_yaw(yaw: f64, throttle: WorkshopThrottleControl) -> [i8; 2] {
    let mag = if throttle.magnitude.is_finite() {
        throttle.magnitude.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if mag <= EPSILON {
        return [0; 2];
    }
    let Some([ux, uz]) = throttle_world_dir(yaw, throttle) else {
        return [0; 2];
    };
    let (sin, cos) = (yaw * consts::TAU / YAW_UNITS).sin_cos();
    let right = (-ux * cos + uz * sin) * mag;
    let forward = (ux * sin + uz * cos) * mag;
    [
        (right * FORWARD).round_ties_even().clamp(-127.0, 127.0) as i8,
        (forward * FORWARD).round_ties_even().clamp(-127.0, 127.0) as i8,
    ]
}

impl Bot {
    /// One immediate turn; whatever steers the bot next may turn it away again.
    pub(crate) fn turn_at_once(&mut self, direction: [f64; 3], to_player: bool) {
        let facing = WorkshopFacingControl {
            direction,
            turn_rate: 0.0,
            to_player,
        };
        let (yaw, pitch) = step_facing_angles(self.yaw, f64::from(self.pitch), facing, 0.0);
        self.yaw = yaw;
        self.pitch = pitch.round_ties_even() as i32;
    }

    /// Spawn a Workshop dummy bot (with `hero_body` set when matched from `HeroCatalog`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn workshop_dummy(
        entity: u32,
        hero: u64,
        body: u64,
        name: String,
        team: u8,
        health: f64,
        position: [f64; 3],
        yaw: i32,
        hero_body: bool,
        tick: u32,
    ) -> Self {
        let mut bot = Self::new(
            entity,
            Arc::new(BotSpawn {
                hero,
                body,
                name,
                team,
                health,
                position,
                yaw,
                placement_graphs: Vec::new(),
                route: Vec::new(),
                initial_index: 0,
                hero_body,
            }),
            BotWalk::default(),
        );
        bot.records_from = Some(tick.saturating_add(1));
        bot.moved_tick = Some(tick);
        bot
    }

    pub(crate) fn has_workshop_control(&self) -> bool {
        self.workshop_control
            .as_ref()
            .is_some_and(|ctrl| ctrl.is_active())
    }

    pub(crate) fn take_workshop_control(&mut self) -> Option<Box<WorkshopBotControl>> {
        self.workshop_control.take()
    }

    pub(crate) fn workshop_control_mut(&mut self) -> &mut WorkshopBotControl {
        self.workshop_control
            .get_or_insert_with(|| Box::new(WorkshopBotControl::default()))
    }

    pub(crate) fn workshop_effective_buttons(&self, tick: u32) -> u32 {
        self.workshop_control
            .as_ref()
            .map_or(0, |ctrl| ctrl.effective_buttons(tick))
    }

    /// Buttons fed into `StockBotScript::advance` when building the bot's `Command`.
    pub(crate) fn workshop_command_buttons(&self, tick: u32) -> u32 {
        if self.dead {
            return 0;
        }
        self.workshop_effective_buttons(tick)
    }

    /// Buttons `Disallow Button` keeps from this bot, its own script's choices included.
    pub(crate) fn workshop_disallowed_buttons(&self) -> u32 {
        self.workshop_control
            .as_ref()
            .map_or(0, |ctrl| ctrl.disallowed_buttons)
    }

    /// Apply Workshop facing, throttle, crouch, and jump for one tick.
    pub(in crate::game_bots) fn step_workshop_control(
        &mut self,
        tick: u32,
        ground: &mut impl FnMut(f64, f64, f64, f64) -> Option<f64>,
    ) -> bool {
        if self.dead || !self.has_workshop_control() {
            return false;
        }
        let Some(mut ctrl) = self.workshop_control.take() else {
            return false;
        };
        let dt = TICK_PERIOD.as_secs_f64();
        ctrl.expire_stale_pulse(tick);
        let stunned = self.is_stunned(tick);
        let buttons = if stunned {
            0
        } else {
            ctrl.effective_buttons(tick)
        };
        if ctrl.pulse_buttons != 0 && ctrl.pulse_applied_tick.is_none() {
            ctrl.pulse_applied_tick = Some(tick);
        }
        let before = (
            self.position,
            self.yaw.round_ties_even(),
            self.pitch,
            self.movement_flags,
            self.held,
        );

        let crouched = (buttons & crate::commands::CROUCH) != 0;
        if crouched {
            self.movement_flags |= crate::mover_posture::CROUCHED;
        } else {
            self.movement_flags &= !crate::mover_posture::CROUCHED;
        }

        if !stunned {
            if let Some(facing) = ctrl.facing {
                let (next_yaw, next_pitch) =
                    step_facing_angles(self.yaw, f64::from(self.pitch), facing, dt);
                self.yaw = next_yaw;
                self.pitch = next_pitch.round_ties_even() as i32;
            }
        }

        let (vx, vz) = if !stunned {
            if let Some(throttle) = ctrl.throttle {
                let mag = if throttle.magnitude.is_finite() {
                    throttle.magnitude.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                if mag > EPSILON {
                    if let Some([ux, uz]) = throttle_world_dir(self.yaw, throttle) {
                        let crouch_scale = if crouched { 3.0 / 5.5 } else { 1.0 };
                        let speed =
                            self.walk.speed * ctrl.speed_scale.clamp(0.1, 5.0) * crouch_scale * mag;
                        self.held = throttle_bytes_for_yaw(self.yaw, throttle);
                        if self.held != [0; 2] {
                            self.last_held = self.held;
                            self.input_tick = Some(tick);
                        }
                        (ux * speed, uz * speed)
                    } else {
                        self.held = [0; 2];
                        (0.0, 0.0)
                    }
                } else {
                    self.held = [0; 2];
                    (0.0, 0.0)
                }
            } else {
                self.held = [0; 2];
                (0.0, 0.0)
            }
        } else {
            self.held = [0; 2];
            (0.0, 0.0)
        };

        let [x, y, z] = self.position;
        let floor_now = ground(x, z, y + ARRIVED, y - self.walk.step_up);
        let grounded_now = (self.movement_flags & IN_AIR == 0) && floor_now.is_some();
        let mut vy = self.velocity[1];

        if grounded_now && (buttons & crate::commands::JUMP) != 0 {
            vy = self.walk.jump_speed;
            self.movement_flags |= IN_AIR | crate::mover_posture::JUMPED;
        } else if !grounded_now {
            let grav = crate::mover_kinematics::WORLD_GRAVITY
                * GRAVITY_SCALE
                * ctrl.gravity_scale.clamp(0.05, 5.0);
            vy = (vy - grav * dt).max(-30.0);
            self.movement_flags = (self.movement_flags & !crate::mover_posture::JUMPED) | IN_AIR;
        } else {
            vy = 0.0;
            self.movement_flags &= !IN_AIR;
        }

        let nx = x + vx * dt;
        let nz = z + vz * dt;
        let ny = if self.movement_flags & IN_AIR != 0 {
            y + vy * dt
        } else {
            ground(nx, nz, y + self.walk.step_up, y - DROP).unwrap_or(y)
        };
        let intended = [nx, ny, nz];
        let blockers = self.movement_blocker_snapshot(tick);
        let mut after = match self.collision.as_mut() {
            Some(collision) => match collision.try_advance(
                tick,
                self.position,
                intended,
                dt,
                blockers.as_deref().unwrap_or(&[]),
                None,
            ) {
                Ok(position) => position,
                Err(error) => {
                    self.last_contact_error = Some((tick, error));
                    self.position
                }
            },
            None => intended,
        };

        if self.movement_flags & IN_AIR != 0 && vy <= 0.0 {
            if let Some(floor_y) = ground(
                after[0],
                after[2],
                y + self.walk.step_up,
                after[1].min(y) - 0.15,
            ) {
                if after[1] <= floor_y + 0.02 {
                    after[1] = floor_y;
                    vy = 0.0;
                    self.movement_flags &= !IN_AIR;
                }
            }
        } else if self.movement_flags & IN_AIR == 0
            && ground(
                after[0],
                after[2],
                after[1] + ARRIVED,
                after[1] - self.walk.step_up,
            )
            .is_none()
        {
            self.movement_flags |= IN_AIR;
        }

        self.position = after;
        self.velocity = [
            (after[0] - x) / dt,
            if self.movement_flags & IN_AIR != 0 {
                vy
            } else {
                (after[1] - y) / dt
            },
            (after[2] - z) / dt,
        ];
        self.last_tick = Some(tick);
        if (
            self.position,
            self.yaw.round_ties_even(),
            self.pitch,
            self.movement_flags,
            self.held,
        ) != before
        {
            self.moved_tick = Some(tick);
        }
        self.workshop_control = Some(ctrl);
        true
    }
}
