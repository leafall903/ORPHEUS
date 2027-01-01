//! Volley-shot hit routing for deployable actors, moved out of `mod.rs`
//! without behavior change.

use serde_json::Value as Json;

use crate::script_init::{Component, ReportedShot, Site};
use crate::script_wire::Value;

pub(super) fn queue_deployable_volley_hits(
    component: &Component,
    host: &mut crate::room_script_world::RoomScriptWorld<'_>,
    shots: &[ReportedShot],
    tick: u32,
) {
    let Some(frame) = host
        .world
        .get_resource::<crate::room_script_world::components::ScriptEnvResource>()
        .and_then(|env| env.spatial_frame.clone())
    else {
        return;
    };
    let Some((wire_entity, owner, team)) = host
        .world
        .get::<crate::room_script_world::components::ScriptSubjectComponent>(host.subject)
        .map(|s| (s.entity, s.owner, s.team))
    else {
        return;
    };
    let Some(position) = host
        .world
        .get::<crate::room_script_world::components::ScriptPoseComponent>(host.subject)
        .map(|p| p.position)
    else {
        return;
    };
    let default_origin = frame.actor_target_pose(wire_entity, position).center();
    for report in shots {
        let shot = report.event;
        let Some(node) = component.shot_node(&shot) else {
            continue;
        };
        let hp_guid = node.field("m_hardPoint").and_then(|v| {
            crate::script_graph::asset_guid(v).or_else(|| {
                component
                    .evaluate_shot_config(&shot, v, host)
                    .ok()
                    .and_then(|val| match val {
                        Value::Asset(id) => Some(id),
                        _ => None,
                    })
            })
        });
        let origin = hp_guid
            .and_then(|hp| {
                <crate::room_script_world::RoomScriptWorld<'_> as crate::script_init::WorldSpatial>::body_bone_point(
                    host,
                    wire_entity,
                    hp,
                    [0.0; 3],
                )
            })
            .unwrap_or(default_origin);
        let amount = node
            .field(crate::schema::fields::VOLLEY_DIRECT_HIT)
            .and_then(|v| v.get("m_modifyHealth"))
            .and_then(|v| v.get("m_amount"))
            .or_else(|| node.field("m_modifyHealth").and_then(|v| v.get("m_amount")))
            .and_then(|expr| component.evaluate_shot_config(&shot, expr, host).ok())
            .and_then(|v| match v {
                Value::Float(n) if n.is_finite() => Some(n),
                Value::Integer(n) => Some(n as f64),
                _ => None,
            })
            .unwrap_or(0.0);
        if amount == 0.0 {
            continue;
        }
        let Some(max_range) = node
            .field("m_range")
            .or_else(|| node.field(crate::schema::fields::VOLLEY_HIT_FILTER))
            .and_then(|expr| component.evaluate_shot_config(&shot, expr, host).ok())
            .and_then(|v| match v {
                Value::Float(n) if n.is_finite() && n > 0.0 => Some(n),
                Value::Integer(n) if n > 0 => Some(n as f64),
                _ => None,
            })
        else {
            continue;
        };
        let filter = node.field("m_filter");
        let team_mode = filter
            .and_then(|f| f.get(crate::schema::fields::ENTITY_FILTER_RELATION))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let hostile_flag = filter
            .and_then(|f| f.get(crate::schema::fields::ENTITY_FILTER_CATEGORY))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        let site = Site {
            entity: wire_entity,
            instance: shot.instance,
            graph: shot.graph,
            node: Some(shot.raw_state),
        };
        let mut best: Option<(f64, u32)> = None;
        for candidate in frame.candidates() {
            if candidate.entity == wire_entity || candidate.entity == owner {
                continue;
            }
            let team_ok = match (team_mode, hostile_flag) {
                (1, _) => candidate.team == team,
                (2, _) => candidate.team != team,
                (_, f) if (f & 1) != 0 && (f & 2) == 0 => candidate.team != team,
                (_, f) if (f & 2) != 0 && (f & 1) == 0 => candidate.team == team,
                _ if amount > 0.0 => candidate.team == team,
                _ => candidate.team != team,
            };
            if !team_ok {
                continue;
            }
            let target_pose = frame.actor_target_pose(candidate.entity, candidate.position);
            let target_pos = target_pose.center();
            let dx = target_pos[0] - origin[0];
            let dy = target_pos[1] - origin[1];
            let dz = target_pos[2] - origin[2];
            let dist = dx.hypot(dy).hypot(dz);
            if dist <= 1e-4 || dist > max_range {
                continue;
            }
            if best.is_some_and(|(prev, _)| dist >= prev) {
                continue;
            }
            let dir = [dx / dist, dy / dist, dz / dist];
            if let Some(Some(hit)) = frame.ray_cast(site, tick, origin, dir, dist) {
                if hit.distance + target_pose.radius < dist {
                    continue;
                }
            }
            best = Some((dist, candidate.entity));
        }
        if let Some((_, target)) = best {
            if let Some(mut outbox) =
                host.world
                    .get_mut::<crate::room_script_world::components::ScriptRequestsOutboxComponent>(
                        host.subject,
                    )
            {
                if amount < 0.0 {
                    let _ = outbox.script_requests.queue_contact_damage(
                        &frame,
                        tick,
                        -amount,
                        &[(target, None)],
                    );
                } else {
                    let _ = outbox.script_requests.queue_health(&frame, target, amount);
                }
            }
        }
    }
}
