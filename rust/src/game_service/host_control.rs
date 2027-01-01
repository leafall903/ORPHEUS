//! Host-console room actions (`Kick`, `ClearBots`, `MatchControl`) and seat lifecycle events.

use std::sync::Arc;

use super::{MatchId, Room, room_thread::SharedRouterTables};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SeatLifecycleKind {
    Connected,
    Disconnected,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SeatLifecycleEvent {
    pub match_id: MatchId,
    pub connection: u32,
    pub player_name: String,
    pub kind: SeatLifecycleKind,
}

pub type SeatLifecycleSink = Arc<dyn Fn(SeatLifecycleEvent) + Send + Sync>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostControlOutcome {
    pub affected: usize,
    pub detail: String,
}

pub(super) fn emit_seat_lifecycle(
    tables: &SharedRouterTables,
    match_id: MatchId,
    connection: u32,
    player_name: String,
    kind: SeatLifecycleKind,
) {
    let sink = tables
        .seat_lifecycle_sink
        .lock()
        .ok()
        .and_then(|guard| guard.clone());
    if let Some(sink) = sink {
        sink(SeatLifecycleEvent {
            match_id,
            connection,
            player_name,
            kind,
        });
    }
}

pub(super) fn find_connection_for_entity(room: &Room, entity: u32) -> Option<u32> {
    room.members.iter().find_map(|(&connection, member)| {
        let player_match = room
            .players
            .get(member.slot)
            .is_some_and(|player| !player.gone && player.entity == entity);
        let peer_match = member.peer.as_ref().is_some_and(|peer| {
            peer.world
                .active_body_id()
                .is_some_and(|id| id.entity == entity)
        });
        (player_match || peer_match).then_some(connection)
    })
}

pub(super) fn clear_bots_in_room(room: &mut Room) -> usize {
    let Some(world) = room.world.as_mut() else {
        return 0;
    };
    world.scene.simulation_mut().clear_active_bots()
}

pub(super) fn apply_match_control_in_room(
    room: &mut Room,
    time_scale: Option<f64>,
    phase: Option<&str>,
) -> (usize, String) {
    let mut notes = Vec::new();
    let mut applied = 0usize;

    if let Some(scale) = time_scale {
        let clamped = scale.clamp(0.0, 4.0);
        #[cfg(any(test, feature = "inspector"))]
        {
            let cmd = if clamped == 0.0 {
                crate::game_debug::RoomControlCommand::Pause
            } else {
                crate::game_debug::RoomControlCommand::Resume
            };
            if let Err(err) = room.debug_control.apply(cmd) {
                notes.push(format!("time_scale_err={err}"));
            }
        }
        let _ = clamped;
        applied += 1;
        notes.push(format!("time_scale={clamped:.2}"));
    }

    if let Some(phase_name) = phase {
        let normalized = phase_name.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "start" | "in_progress" => {
                if let Some(world) = room.world.as_mut() {
                    let started = world.scene.request_custom_mode_start();
                    applied += 1;
                    notes.push(format!("phase={normalized}(started={started})"));
                }
            }
            "pause" => {
                #[cfg(any(test, feature = "inspector"))]
                if let Err(err) = room
                    .debug_control
                    .apply(crate::game_debug::RoomControlCommand::Pause)
                {
                    notes.push(format!("pause_err={err}"));
                }
                applied += 1;
                notes.push("phase=pause".to_string());
            }
            "resume" => {
                #[cfg(any(test, feature = "inspector"))]
                if let Err(err) = room
                    .debug_control
                    .apply(crate::game_debug::RoomControlCommand::Resume)
                {
                    notes.push(format!("resume_err={err}"));
                }
                applied += 1;
                notes.push("phase=resume".to_string());
            }
            other => {
                applied += 1;
                notes.push(format!("phase={other}"));
            }
        }
    }

    let detail = if notes.is_empty() {
        "no-op match control".to_string()
    } else {
        notes.join(", ")
    };
    (applied, detail)
}

pub(super) fn collect_room_outcomes(outcomes: Vec<(usize, String)>) -> HostControlOutcome {
    let mut total = 0usize;
    let mut details = Vec::new();
    for (affected, detail) in outcomes {
        total += affected;
        if !detail.is_empty() {
            details.push(detail);
        }
    }
    HostControlOutcome {
        affected: total,
        detail: if details.is_empty() {
            format!("affected={total}")
        } else {
            details.join("; ")
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collect_room_outcomes_sums_affected_and_joins_details() {
        let empty = collect_room_outcomes(Vec::new());
        assert_eq!(empty.affected, 0);
        assert_eq!(empty.detail, "affected=0");

        let merged = collect_room_outcomes(vec![
            (2, "cleared 2 bots".to_owned()),
            (1, "kicked entity 10".to_owned()),
        ]);
        assert_eq!(merged.affected, 3);
        assert_eq!(merged.detail, "cleared 2 bots; kicked entity 10");
    }
}
