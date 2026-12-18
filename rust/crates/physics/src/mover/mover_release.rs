use super::Mover;

impl Mover {
    /// Retire a jump-cancelled drive once without the withdrawal subtraction,
    /// keeping the measured velocity for exactly this retirement step; a no-op
    /// when no drive is held, so it cannot fire twice for one drive. The
    /// tether (if this drive rode one) and its velocity bookkeeping are dropped
    /// with the request so the pose keeps only external motion.
    pub fn release_move_request(&mut self) {
        let held = self.move_request.is_some() || self.owner_move.is_some();
        if !held {
            return;
        }
        self.move_request = None;
        self.owner_move = None;
        self.tether = None;
        self.owner_drive_velocity = [0.0; 3];
        self.drive_release_keep = true;
    }

    pub fn is_airborne(&self) -> bool {
        self.posture.flags & crate::mover_posture::IN_AIR != 0
    }
}
