//! The clip of the weapon a body holds: rounds left, size, and unlimited ammo.

use super::PlayerBodyRuntime;
use crate::{
    game_replication::OwnerBodyRuntime,
    script_init::{Component, InitFault},
    script_wire::{Value, Variables},
};

/// Variables every weapon script uses for its clip: rounds left, and rounds a reload restores.
const CLIP_AMMO: u32 = 53;
const CLIP_SIZE: u32 = 198;

/// Every weapon script listens for this message and resizes its clip.
const SET_CLIP_SIZE: u64 = 0x0240_0000_0000_13cd;
/// Which clip the message is for (zero is the first one) and its new size.
const CLIP_INDEX_PARAMETER: u32 = 0x932;
const CLIP_SIZE_PARAMETER: u32 = 0xf9;

/// The flag every weapon script reads for ammunition it does not have to pay for: a shot costs
/// nothing and the client shows the infinity sign instead of the count.
const FREE_AMMUNITION: u32 = 0x281a;

/// The running weapon script that owns a clip, with its rounds left and its size.
fn clip_of(component: &Component) -> Option<(u16, [i64; 2])> {
    let snapshot = component.snapshot()?;
    snapshot.instances.keys().find_map(|&instance| {
        let read = |variable| match component.instance_value(instance, variable) {
            Value::Integer(count) => Some(count),
            Value::Float(count) if count.is_finite() => Some(count.round() as i64),
            _ => None,
        };
        let clip = [read(CLIP_AMMO)?, read(CLIP_SIZE)?];
        (clip[1] > 0).then_some((instance, clip))
    })
}

impl PlayerBodyRuntime {
    pub(super) fn clip(&self) -> Option<[i64; 2]> {
        let (_, [left, size]) = clip_of(&self.component)?;
        let free = matches!(
            self.component.entity_value(FREE_AMMUNITION),
            Value::Bool(true)
        );
        Some([left, if free { 0 } else { size }])
    }

    pub(super) fn set_clip_rounds(&mut self, ammo: i64) -> Result<(), InitFault> {
        let Some((instance, _)) = clip_of(&self.component) else {
            return Ok(());
        };
        self.component.set_clip_ammo(
            instance,
            CLIP_AMMO,
            ammo,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut self.ecs, self.subject),
        )
    }

    pub(super) fn set_clip_size(&mut self, size: i64) -> Result<(), InitFault> {
        self.set_entity_variable(FREE_AMMUNITION, Value::Bool(size == 0))?;
        let Some((instance, _)) = clip_of(&self.component).filter(|_| size > 0) else {
            return Ok(());
        };
        let parameters = Variables::from([
            (CLIP_INDEX_PARAMETER, Value::Integer(0)),
            (CLIP_SIZE_PARAMETER, Value::Integer(size)),
        ]);
        self.component
            .queue_message(instance, SET_CLIP_SIZE, parameters)
            .map(|_| ())
    }
}
