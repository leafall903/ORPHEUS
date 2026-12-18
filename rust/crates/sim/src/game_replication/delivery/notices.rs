use std::{collections::BTreeMap, io, time::Duration};

use super::*;
use crate::game_controller::ControllerFrame;
use crate::script_wire::Value;

const NOTICE_GAP: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct HeroSwapNotice {
    pub switcher: u32,
    pub old_hero: u64,
    pub new_hero: u64,
}

impl WorldDelivery {
    /// Queue a hero-swap notice (`0C90` `4513/4514/4515`) for a teammate or self,
    /// skipping FFA and initial hero picks (`old_hero == 0`).
    pub fn queue_hero_swap_notice(
        &mut self,
        switcher: u32,
        old_hero: u64,
        new_hero: u64,
        free_for_all: bool,
    ) {
        if free_for_all || old_hero == 0 || new_hero == 0 || old_hero == new_hero {
            return;
        }
        self.pending_swap_notices.push_back(HeroSwapNotice {
            switcher,
            old_hero,
            new_hero,
        });
    }

    /// Pulse one controller frame with `ControllerFrame.presence` (`4513/4514/4515`)
    /// once previous controller data is ACKed and `NOTICE_GAP` has elapsed, then clear
    /// on the next frame so `STU_7106C356` Watch resets cleanly.
    pub fn advance_hero_swap_notices(
        &mut self,
        scene: &PreparedScene,
        tick: u32,
        now: Duration,
    ) -> io::Result<()> {
        if self.controller.delivered() < self.controller.latest_data()
            || self.controller.latest_data() == 0
        {
            return Ok(());
        }
        let command_frame = self.command_ack(tick);
        if self.swap_notice_active {
            if self
                .last_swap_notice_at
                .is_some_and(|t| now.saturating_sub(t) < NOTICE_GAP)
            {
                return Ok(());
            }
            let frame = ControllerFrame {
                select_open: self.select_open,
                skins: self.controller_skins,
                disallow_select: !self.controller_allow_select,
                select_locked: self.controller_select_locked,
                presence: None,
                ..Default::default()
            };
            if let Some(record) = Self::controller_chunk(
                &mut self.controller,
                scene,
                command_frame,
                frame,
                self.controller_skins,
            )? {
                self.push(record);
            }
            self.swap_notice_active = false;
            return Ok(());
        }
        let Some(notice) = self.pending_swap_notices.pop_front() else {
            return Ok(());
        };
        let Some((old_slot, new_slot, who_slot)) = scene.controller().switch_notice_slots() else {
            return Ok(());
        };
        let presence = BTreeMap::from([
            (old_slot, Value::Asset(notice.old_hero)),
            (new_slot, Value::Asset(notice.new_hero)),
            (who_slot, Value::Entity(notice.switcher)),
        ]);
        let frame = ControllerFrame {
            select_open: self.select_open,
            skins: self.controller_skins,
            disallow_select: !self.controller_allow_select,
            select_locked: self.controller_select_locked,
            presence: Some(&presence),
            ..Default::default()
        };
        if let Some(record) = Self::controller_chunk(
            &mut self.controller,
            scene,
            command_frame,
            frame,
            self.controller_skins,
        )? {
            self.push(record);
            self.swap_notice_active = true;
            self.last_swap_notice_at = Some(now);
        }
        Ok(())
    }
}
