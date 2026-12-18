//! Rail integration and route events for a sampled room step.

use super::{RailCommands, RailDrive, RailRetreat, SplineMover, SplineStepEvents, SplineTrack};

impl SplineMover {
    pub(crate) fn step_with_rail_commands<E>(
        &mut self,
        now: f64,
        end: f64,
        commands: RailCommands,
        mut waypoint_resume: impl FnMut(&SplineTrack, usize, RailDrive) -> Result<Option<f64>, E>,
    ) -> Result<SplineStepEvents, E> {
        let mut events = SplineStepEvents {
            open_gates: Vec::new(),
            close_gates: Vec::new(),
            gate_impact_at: None,
            reached_checkpoints: Vec::new(),
        };
        let prev_distance = self.distance;
        let elapsed = (now.min(end) - self.last_update.max(self.route_wait_until)).max(0.0);
        let route_driving = prev_distance < self.route_drive_end;
        let auto_end = self.auto_drive_end.max(self.route_drive_end);
        let auto_driving = prev_distance < auto_end;
        let dwelling = now < self.route_wait_until;
        self.last_step_scripted = auto_driving || dwelling || route_driving;
        let player_command = commands.player.filter(|_| now < end);
        let pushing = now < end && (!self.pushers.is_empty() || player_command.is_some());
        if matches!(commands.retreat, RailRetreat::Compatibility)
            && (auto_driving && elapsed > 0.0 || dwelling || pushing)
        {
            self.last_attacker = now;
        }

        let command_time = |start: f64| elapsed.min((now.min(end) - start).max(0.0));
        let push_dist = if auto_driving && elapsed > 0.0 {
            commands.automatic_speed.map_or(0.0, |speed| {
                (elapsed * speed).clamp(0.0, auto_end - prev_distance)
            })
        } else if dwelling {
            0.0
        } else if let Some(command) = player_command {
            command_time(command.start) * command.speed
        } else {
            match commands.retreat {
                RailRetreat::Authored(Some(command)) => {
                    command_time(command.start) * command.speed.min(0.0)
                }
                RailRetreat::Compatibility if !pushing => {
                    let start = self.last_attacker + self.curve.rollback_delay;
                    let dt = elapsed.min((now - start).max(0.0));
                    -dt * self.curve.rollback_speed * self.curve.speed_scale
                }
                _ => 0.0,
            }
        };

        self.last_update = now;
        if push_dist < 0.0 {
            let floor = self.rollback_floor.max(self.route_rollback_floor);
            self.distance = (self.distance + push_dist).max(floor);
        } else if push_dist > 0.0 {
            let drive = if auto_driving {
                RailDrive::Automatic
            } else {
                RailDrive::Player
            };
            let mut dest = (self.distance + push_dist).min(self.track.total_length);
            while self.next_route_event < self.track.nodes.len() {
                let marker = self.track.node_distances[self.next_route_event];
                if dest + 1e-9 < marker {
                    break;
                }
                let node = &self.track.nodes[self.next_route_event];
                let resume_at = if prev_distance + 1e-9 < marker {
                    waypoint_resume(&self.track, self.next_route_event, drive)?
                } else {
                    None
                };
                let resume_at = resume_at.unwrap_or(now + node.wait_seconds);
                self.next_route_event += 1;
                if let Some(tag) = node.open_gate {
                    events.open_gates.push((tag, node.wait_seconds));
                }
                if let Some(tag) = node.close_gate {
                    events.close_gates.push(tag);
                    self.route_rollback_floor = self.route_rollback_floor.max(marker);
                }
                if node.gate_impact {
                    events.gate_impact_at = Some(now);
                }
                if let Some(idx) = node.auto_drive_to {
                    if let Some(&target_d) = self.track.node_distances.get(idx) {
                        self.route_drive_end = target_d;
                    }
                }
                if resume_at > now || node.auto_drive_to.is_some() {
                    self.route_wait_until = resume_at;
                    dest = marker;
                    break;
                }
            }
            for (idx, node) in self.track.nodes.iter().enumerate() {
                if let Some(cp) = node.checkpoint {
                    let marker = self.track.node_distances[idx];
                    if prev_distance + 1e-9 < marker && dest + 1e-9 >= marker {
                        events.reached_checkpoints.push(cp);
                    }
                }
            }
            self.distance = dest;
            if self.active_auto_drive && self.distance >= self.auto_drive_end {
                self.active_auto_drive = false;
                self.rollback_floor = self.rollback_floor.max(self.auto_drive_end);
            }
            if route_driving && self.distance >= self.route_drive_end {
                self.route_rollback_floor = self.route_rollback_floor.max(self.route_drive_end);
            }
        }

        self.speed = if elapsed > 0.0 {
            (self.distance - prev_distance) / elapsed
        } else {
            0.0
        };
        if now < self.route_wait_until || route_driving && self.distance >= self.route_drive_end {
            self.speed = 0.0;
        }
        self.direction = if self.distance > prev_distance + 1e-9 {
            1
        } else if self.distance + 1e-9 < prev_distance {
            -1
        } else {
            0
        };
        Ok(events)
    }
}
