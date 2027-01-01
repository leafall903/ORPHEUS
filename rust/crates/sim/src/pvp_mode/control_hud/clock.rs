//! Keep elapsed room time separate from the mode's scaled script clock.

use super::{
    Component, ControlHud, Duration, MODE_ROOT_INSTANCE, ROUND_END_SCALE, RoomScriptWorld, io,
};
use crate::script_init::StateKind;

#[derive(Default)]
pub(super) struct ModeClock {
    // Anchor each constant-rate segment once. Repeated short room ticks must
    // retain the fractional milliseconds that are not visible to the VM yet.
    wall: Duration,
    script_ms: u64,
    ended: Option<Duration>,
    release: Option<(Duration, u64, f64)>,
}

impl ModeClock {
    fn advance(
        &mut self,
        mode: &mut Component,
        now: Duration,
        world: &mut RoomScriptWorld<'_>,
    ) -> io::Result<()> {
        let mut rate = 1.0;
        if let Some((at, due, scale)) = self.release {
            if now >= at {
                // Run the Wait finish (and its child's end) before consuming
                // any wall time at normal speed, even when skipping the summary.
                mode.advance_clock(due, world).map_err(io::Error::other)?;
                self.wall = at;
                self.script_ms = due;
                self.release = None;
                if now == at {
                    return Ok(());
                }
            } else {
                rate = scale;
            }
        }
        let elapsed = now.saturating_sub(self.wall);
        let ticks = if rate == 1.0 {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        } else {
            (elapsed.as_secs_f64() * 1000.0 * rate).floor() as u64
        };
        let target = self.script_ms.saturating_add(ticks);
        mode.advance_clock(target.max(mode.now_ms()), world)
            .map_err(io::Error::other)
    }
}

fn wait_due(mode: &Component, raw: u16) -> io::Result<u64> {
    let invalid = || io::Error::other("missing or ambiguous Control intermission timer");
    let snapshot = mode.snapshot().ok_or_else(invalid)?;
    let root = snapshot
        .instances
        .get(&MODE_ROOT_INSTANCE)
        .ok_or_else(invalid)?;
    if !root
        .states
        .get(&raw)
        .is_some_and(|row| row.active && matches!(row.kind, StateKind::Wait))
    {
        return Err(invalid());
    }
    let mut timers = snapshot
        .pending_timers
        .get(&MODE_ROOT_INSTANCE)
        .into_iter()
        .flatten()
        .filter(|timer| {
            timer.raw_state == raw
                && !timer.finish
                && timer.parameter == 1
                && timer.due_ms > mode.now_ms()
        });
    timers
        .next()
        .filter(|_| timers.next().is_none())
        .map(|timer| timer.due_ms)
        .ok_or_else(invalid)
}

impl ControlHud {
    pub(super) fn advance_mode_clock(
        &mut self,
        now: Duration,
        ended: Option<Duration>,
        world: &mut RoomScriptWorld<'_>,
    ) -> io::Result<Option<(f64, f64)>> {
        let mut deadlines = None;
        if let Some(at) = ended.filter(|&at| Some(at) != self.clock.ended) {
            self.clock.advance(&mut self.mode, at, world)?;
            // The compatibility round supplies only the continuing result edge.
            // Each scoped Wait owns its subgraph, including the number writer.
            for raw in [self.round_number.setup_wait, self.phase.slow_wait] {
                self.mode
                    .set_host_state_active(MODE_ROOT_INSTANCE, raw, true, world)
                    .map_err(io::Error::other)?;
            }
            self.mode.run_now(world).map_err(io::Error::other)?;
            let slow = wait_due(&self.mode, self.phase.slow_wait)?;
            let number = wait_due(&self.mode, self.round_number.wait)?;
            let setup = wait_due(&self.mode, self.round_number.setup_wait)?;
            let invalid = || io::Error::other("invalid Control intermission clock");
            let rate = self
                .mode
                .resolved_variable(MODE_ROOT_INSTANCE, ROUND_END_SCALE)
                .as_ref()
                .map(crate::script_expr::to_float)
                .filter(|rate| rate.is_finite() && *rate > 0.0)
                .ok_or_else(invalid)?;
            if slow >= number || number >= setup || !self.slow_active() {
                return Err(invalid());
            }
            let start = self.mode.now_ms();
            let duration = Duration::try_from_secs_f64((slow - start) as f64 / 1000.0 / rate)
                .map_err(|_| invalid())?;
            let release = at.checked_add(duration).ok_or_else(invalid)?;
            let next = release
                .checked_add(Duration::from_millis(setup - slow))
                .ok_or_else(invalid)?;
            deadlines = Some((release.as_secs_f64(), next.as_secs_f64()));
            self.clock = ModeClock {
                wall: at,
                script_ms: start,
                ended: Some(at),
                release: Some((release, slow, rate)),
            };
        }
        self.clock.advance(&mut self.mode, now, world)?;
        if self.slow_active() != self.clock.release.is_some() {
            return Err(io::Error::other("Control wait and time scale diverged"));
        }
        Ok(deadlines)
    }

    pub(super) fn slow_active(&self) -> bool {
        self.mode
            .snapshot()
            .and_then(|snapshot| snapshot.instances.get(&MODE_ROOT_INSTANCE))
            .and_then(|root| root.states.get(&self.phase.slow_state))
            .is_some_and(|row| {
                row.active && matches!(row.kind, StateKind::CinematicTimeScale { .. })
            })
    }
}
