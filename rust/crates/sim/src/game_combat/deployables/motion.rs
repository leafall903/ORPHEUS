//! Physical travel requested by authored states on persistent projectile actors.
use super::*;
use crate::script_init::{MoveOutcome, MoveToKey};

#[derive(Default)]
pub(in crate::game_combat) struct ScriptMotion {
    pub(super) radius: f32,
    pub(super) controlled: bool,
    pub(super) velocity: Vec3,
    completed: Option<MoveToKey>,
}

impl RoomDeployable {
    #[cfg(test)]
    #[allow(dead_code)]
    pub(super) fn set_script_motion_radius(&mut self, radius: f32) {
        if radius.is_finite() && radius >= 0.0 {
            self.script_motion.radius = radius;
        }
    }

    pub(super) fn advance_script_motion(
        &mut self,
        spatial_frame: Option<&RoomSpatialFrame>,
        graphs: Option<&GraphStore>,
        subject_entity: Option<u32>,
        tick: u32,
        dt: f64,
    ) {
        if self.vitals.as_ref().is_some_and(|v| v.death().is_some()) || self.retirement_requested {
            self.script_motion.velocity = [0.0; 3];
            return;
        }
        if self.native_projectile_token.is_some() && !self.projectile_controller_stopped {
            return;
        }
        let Some(component) = self.component.as_mut() else {
            self.script_motion.velocity = [0.0; 3];
            return;
        };
        let Some(snapshot) = component.snapshot() else {
            return;
        };
        let mut requests = snapshot.instances.iter().flat_map(|(&instance, branch)| {
            branch.states.iter().filter_map(move |(&raw, state)| {
                let (destination, speed) = state.move_request()?;
                Some((
                    MoveToKey {
                        instance,
                        raw,
                        activation: state.activation,
                        start_ms: state.start_ms,
                    },
                    branch.graph,
                    destination,
                    speed,
                ))
            })
        });
        let request = requests.next();
        let ambiguous = requests.next().is_some();
        drop(requests);
        self.script_motion.velocity = [0.0; 3];
        let Some((key, graph, destination, speed)) = request.filter(|_| !ambiguous) else {
            return;
        };
        if self.script_motion.completed == Some(key) || !dt.is_finite() || dt <= 0.0 {
            return;
        }
        self.script_motion.controlled = true;
        let delta = std::array::from_fn::<_, 3, _>(|i| destination[i] - self.position[i]);
        let distance = crate::static_ray::norm(delta);
        if !distance.is_finite() || !speed.is_finite() || speed < 0.0 {
            return;
        }
        let (point, outcome) = if distance <= 1e-6 {
            (destination, Some(MoveOutcome::Arrived))
        } else {
            let travel = (speed * dt).min(distance);
            if travel <= 0.0 {
                return;
            }
            let direction = delta.map(|axis| axis / distance);
            let Some(frame) = spatial_frame else {
                return;
            };
            let site = Site {
                entity: subject_entity.unwrap_or(self.owner),
                instance: key.instance,
                graph,
                node: graphs
                    .and_then(|g| g.graph(graph))
                    .and_then(|g| g.state(usize::from(key.raw)))
                    .map(|n| n.pos),
            };
            let hit = if self.script_motion.radius > 0.0 {
                let Some(body) = frame
                    .placement_bodies
                    .get(&self.owner)
                    .or_else(|| frame.placement_bodies.values().next())
                else {
                    return;
                };
                let end = crate::static_ray::along(self.position, direction, travel);
                let Ok(hit) = body.world().projectile_sweep_with_breakables(
                    crate::contact_gjk::sweep::MeshProbe {
                        points: &[[0.0; 3]],
                        radius: self.script_motion.radius,
                        start: self.position.map(|axis| axis as f32),
                        end: end.map(|axis| axis as f32),
                        category: frame.terrain_category(),
                    },
                    frame.breakables.as_deref(),
                ) else {
                    return;
                };
                hit.map(|hit| {
                    (
                        travel * f64::from(hit.hit.fraction),
                        hit.hit.normal.map(f64::from),
                    )
                })
            } else {
                let Some(hit) = frame.ray_cast(site, tick, self.position, direction, travel) else {
                    return;
                };
                hit.map(|hit| (hit.distance, hit.normal))
            };
            if let Some((at, _)) = hit {
                let at = (at - 1e-4).clamp(0.0, travel);
                (
                    crate::static_ray::along(self.position, direction, at),
                    Some(MoveOutcome::Blocked),
                )
            } else {
                (
                    crate::static_ray::along(self.position, direction, travel),
                    (travel >= distance).then_some(MoveOutcome::Arrived),
                )
            }
        };
        self.script_motion.velocity = if outcome.is_some() {
            [0.0; 3]
        } else {
            std::array::from_fn(|i| (point[i] - self.position[i]) / dt)
        };
        self.position = point;
        self.projectile_velocity = self.script_motion.velocity;
        if let Some(outcome) = outcome {
            if component
                .queue_move_result(tick.saturating_add(1), key, outcome)
                .is_ok()
            {
                self.script_motion.completed = Some(key);
            }
        }
    }
}
