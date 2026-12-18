use std::{io, time::Duration};

use super::{CartProgress, RoomRailDrive, RoomScriptWorld, RoomSimulation, WaypointArrival};
use crate::{
    room_primitives::{RailDrive, SplineTrack},
    script_init::RailArrival,
};

impl RoomSimulation {
    pub(crate) fn resolve_cart_arrival(
        &mut self,
        now: Duration,
        track: &SplineTrack,
        index: usize,
        branch: RailDrive,
    ) -> io::Result<Option<WaypointArrival>> {
        if !self.world.contains_resource::<CartProgress>() {
            return Ok(None);
        }
        let mut section_notice = None;
        let time_ms = u64::try_from(now.as_millis()).map_err(io::Error::other)?;
        let arrival = self.world.resource_scope(
            |ecs, mut cart: bevy_ecs::change_detection::Mut<'_, CartProgress>| {
                let cart = &mut *cart;
                let Some(waypoint) = cart.waypoints.placements.get_mut(&index) else {
                    return Ok(None);
                };
                let dwell = cart.dwell.as_ref().ok_or_else(|| {
                    io::Error::other("authored waypoint has no cart dwell branch")
                })?;
                let source = ecs
                    .get::<RoomRailDrive>(cart.subject)
                    .map(|drive| match branch {
                        RailDrive::Player => &drive.player,
                        RailDrive::Automatic => &drive.automatic,
                    })
                    .filter(|drive| drive.command.is_some())
                    .ok_or_else(|| io::Error::other("rail arrival has no active command"))?
                    .source;
                let mut dispatches = Vec::new();
                let mut host = RoomScriptWorld::new(ecs, cart.subject)
                    .with_placement_dispatches(&mut dispatches);
                let arrival = RailArrival {
                    target: waypoint.wire,
                    progress: track.node_distances[index] / track.total_length,
                    finished: index + 1 == track.nodes.len(),
                };
                let accepted = cart
                    .vm
                    .report_rail_arrival(source, arrival, &mut host)
                    .map_err(io::Error::other)?;
                if !accepted {
                    return Err(io::Error::other(
                        "rail command rejected its physical arrival",
                    ));
                }
                cart.vm.run_now(&mut host).map_err(io::Error::other)?;
                let mut section = None;
                if let Some(dispatch) = dispatches.pop() {
                    if !dispatches.is_empty() {
                        return Err(io::Error::other(
                            "rail arrival produced multiple dispatches",
                        ));
                    }
                    let response = waypoint.receive_arrival(ecs, dispatch, time_ms)?;
                    for message in response.cart_messages {
                        cart.vm
                            .queue_entity_message_from(
                                waypoint.wire,
                                message.id,
                                message.parameters,
                            )
                            .and_then(|_| {
                                cart.vm
                                    .run_now(&mut RoomScriptWorld::new(ecs, cart.subject))
                            })
                            .map_err(io::Error::other)?;
                    }
                    section = Some(response.section);
                    section_notice = response.section_notice;
                }
                Ok::<_, io::Error>(Some(WaypointArrival {
                    section,
                    resume_at: dwell.resume_at(&cart.vm).unwrap_or(now).as_secs_f64(),
                    overtime_held_open: super::automatic_hold::held_open(&cart.vm),
                }))
            },
        )?;
        if let Some(notice) = section_notice {
            self.dispatch_room_sign_message(time_ms, notice.source.entity, notice.message.clone())?;
            self.queue_route_section_notice(notice.source.entity, notice.message);
        }
        Ok(arrival)
    }
}
