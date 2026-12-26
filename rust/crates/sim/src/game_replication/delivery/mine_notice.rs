//! Owner-only, presentation-only notice host.
//!
//! When the loaded catalog declares exactly one model-free, root-free
//! scriptable pet (see [`crate::script_graph::GraphStore::notice_host_definition`]),
//! the owner's acknowledged terminal releases the actor's `Destroy`
//! immediately ? the passive-state display hold is replaced, not weakened:
//! the no-acknowledgement bound still applies to unacknowledged terminals
//! ? and a separate helper entity is created at the deployed position
//! carrying only the frozen passive terminal state as a full projection
//! with the controller link: no action replay, no damage, no simulation
//! actor, and nothing for viewers other than the owner. The helper is
//! cleaned up within a bounded window; a replacement never spawns one
//! (it has no terminal to acknowledge). Without unique catalog evidence
//! the lifecycle stays as before: the terminal projection holds its
//! display window and no helper is presented.
//!
//! Concurrent notices are bounded: each live notice owns its wire until
//! its own acknowledged or capped cleanup, a new notice never overwrites
//! or orphans a live host, and when every slot is taken the retirement
//! falls back to the held display window instead of dropping a notice.

use super::*;
use crate::game_replication::MineNotice;
use crate::script_snapshot_wire::{ProjectedSnapshot, SnapshotEncoder};
use crate::world::{Component as WorldComponent, Create, EntityUpdate, Movement, Operation};

/// Bounded helper lifetime after publication (the retired actor's old
/// display window, now spent on the passive helper).
const MINE_NOTICE_RELEASE_MS: u64 = 1500;
/// Final cleanup cap for an acknowledged-expiry whose `Destroy` was never
/// acknowledged; mirrors the terminal no-acknowledgement bound. Each notice
/// ages against its own window, so a lost `Destroy` or a stale retry clears
/// one helper without stalling or clearing the others.
const MINE_NOTICE_DESTROY_CAP_MS: u64 = 3000;
/// Upper bound on simultaneously presented helpers. Retirements beyond the
/// bound keep the previous held presentation (the display window) rather
/// than overwriting a live host.
pub(in crate::game_replication) const MINE_NOTICE_MAX_CONCURRENT: usize = 4;

impl WorldDelivery {
    /// Whether another notice may be presented right now: a free concurrent
    /// slot exists. The capacity is checked at release-decision time so a
    /// refused notice keeps its held presentation.
    pub(in crate::game_replication) fn notice_slot_available(&self) -> bool {
        self.mine_notices.len() < MINE_NOTICE_MAX_CONCURRENT
    }

    /// Allocate a helper wire from the unclaimed `0xD1?` class block (the
    /// actor, pet, deployable, biotic-view and game-mode classes all live
    /// elsewhere: `0xC?` actors, `0xA008?` fields, `0xD000_00xx` mode
    /// entities), skipping every entity this connection already names
    /// (live actors, retiring actors, open scene streams, live helpers).
    /// `None` on exhaustion ? the caller falls back, nothing panics and
    /// nothing is half-enqueued. The returned wire is reserved by the
    /// published notice until its individual cleanup.
    fn reserve_notice_wire(&mut self) -> Option<u32> {
        const NOTICE_BLOCK_FIRST: u32 = 0xd100_0000;
        const NOTICE_BLOCK_SPAN: u32 = 0x0010_0000;
        for _ in 0..NOTICE_BLOCK_SPAN {
            self.next_notice = self.next_notice.wrapping_add(1);
            let wire = NOTICE_BLOCK_FIRST + self.next_notice % NOTICE_BLOCK_SPAN;
            if self.mine_seen.values().any(|view| view.actor == wire)
                || self.mine_retiring.contains_key(&wire)
                || self.scene_views.contains_key(&wire)
                || self.created.contains(&wire)
                || self.mine_notices.iter().any(|notice| notice.wire == wire)
            {
                continue;
            }
            return Some(wire);
        }
        None
    }

    /// Create the owner-only helper: pet create with the controller link
    /// (comp 72) and team tag, then the frozen passive terminal state as
    /// one full projection (references re-keyed to the helper wire, no
    /// authored actions attached). Every record is built and validated
    /// before any of them is enqueued, so a failure (missing encoder,
    /// exhausted identity block, oversized payload) leaves the delivery
    /// completely untouched; on success bounded cleanup is armed at once
    /// and the call reports the publication.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::game_replication) fn publish_mine_notice(
        &mut self,
        definition: u64,
        position: [f64; 3],
        team: u64,
        snapshot: &ProjectedSnapshot,
        encoder: Option<&SnapshotEncoder<'_>>,
        clock_ms: u64,
    ) -> io::Result<bool> {
        let (Some(encoder), true) = (encoder, self.notice_slot_available()) else {
            return Ok(false);
        };
        let Some(wire) = self.reserve_notice_wire() else {
            return Ok(false);
        };
        let mut create = Create::new(
            definition,
            vec![WorldComponent {
                index: 72,
                fields: vec![Some(crate::world::ComponentValue::Entity(self.owner))],
            }],
        );
        create.position = position.map(|axis| axis as f32);
        create.movement = Some(Movement {
            position,
            ..Movement::default()
        });
        create.frame_lead = Some(0);
        let snapshot = snapshot.for_scene_entity(wire);
        let payload = encoder.full(&snapshot).map_err(invalid)?;
        let mut stream = crate::script_stream::BodyStream::new(wire);
        stream.create_arrived();
        let chunk = stream.full(&payload, snapshot).map_err(invalid)?;
        ensure_script_chunk_fits(
            &chunk.update,
            "mine notice projection exceeds the datagram budget",
        )?;
        self.push(Record {
            update: EntityUpdate {
                entity: wire,
                operation: Some(Operation::Create(Box::new(create))),
                ..EntityUpdate::default()
            },
            delivery: Delivery::MineNotice {
                wire,
                last: 0,
                destroy: false,
            },
        });
        self.push(Record {
            update: EntityUpdate {
                entity: wire,
                operation: Some(Operation::Update(vec![WorldComponent {
                    index: 26,
                    fields: vec![Some(crate::world::ComponentValue::Id(team))],
                }])),
                ..EntityUpdate::default()
            },
            delivery: Delivery::MineNotice {
                wire,
                last: 0,
                destroy: false,
            },
        });
        self.push(Record {
            update: chunk.update,
            delivery: Delivery::MineNotice {
                wire,
                last: chunk.last,
                destroy: false,
            },
        });
        self.scene_views.insert(wire, stream);
        self.mine_notices.push(MineNotice {
            wire,
            create_sent: false,
            records_in_flight: 0,
            release_at: clock_ms.saturating_add(MINE_NOTICE_RELEASE_MS),
            destroy_pushed: false,
            destroy_sent: false,
        });
        Ok(true)
    }

    /// Bounded reliable cleanup, per notice: once its release window expires
    /// the helper's `Destroy` goes out (bare, no chunk, no actions); that
    /// notice clears when its `Destroy` was acknowledged, or at its own hard
    /// cap so a lost `Destroy` or a stale retry can never strand a reserved
    /// wire ? and never touches the other live notices.
    pub(in crate::game_replication) fn expire_mine_notices(&mut self, clock_ms: u64) {
        if self.mine_notices.is_empty() {
            return;
        }
        let mut retired = Vec::new();
        let mut destroys = Vec::new();
        for notice in &mut self.mine_notices {
            if clock_ms < notice.release_at {
                continue;
            }
            if !notice.destroy_pushed {
                notice.destroy_pushed = true;
                destroys.push(notice.wire);
                continue;
            }
            let acked = notice.records_in_flight == 0 && notice.destroy_sent;
            let capped = clock_ms.saturating_sub(notice.release_at) >= MINE_NOTICE_DESTROY_CAP_MS;
            if acked || capped {
                retired.push(notice.wire);
            }
        }
        for wire in destroys {
            self.push(Record {
                update: EntityUpdate {
                    entity: wire,
                    operation: Some(Operation::Destroy),
                    ..EntityUpdate::default()
                },
                delivery: Delivery::MineNotice {
                    wire,
                    last: 0,
                    destroy: true,
                },
            });
        }
        if retired.is_empty() {
            return;
        }
        for wire in &retired {
            self.scene_views.remove(wire);
            self.created.remove(wire);
        }
        self.mine_notices
            .retain(|notice| !retired.contains(&notice.wire));
        self.remove_stale();
    }

    /// The acknowledged cleanup of one helper's `Destroy`: release exactly
    /// that helper's view and reserved wire; a stale `ack` for an already
    /// cleared helper matches nothing and changes nothing.
    pub(in crate::game_replication) fn clear_mine_notice(&mut self, wire: u32) {
        if !self.mine_notices.iter().any(|notice| notice.wire == wire) {
            return;
        }
        self.scene_views.remove(&wire);
        self.created.remove(&wire);
        self.mine_notices.retain(|notice| notice.wire != wire);
    }

    /// Whether a queued `MineNotice` record still matches a live helper:
    /// the record stays current while the helper view that owns its wire
    /// exists; its chunk obeys the stream watermark, the create/update
    /// records (serial 0) ride the first pass and only the acknowledged
    /// create counts.
    pub(in crate::game_replication) fn notice_is_current(&self, record: &Record) -> bool {
        let Delivery::MineNotice {
            wire,
            last,
            destroy,
        } = record.delivery
        else {
            return false;
        };
        self.mine_notices.iter().any(|notice| notice.wire == wire)
            && (destroy
                || last == 0
                || self
                    .scene_views
                    .get(&wire)
                    .is_some_and(|stream| stream.pending().any(|(pending, _, _)| pending == last)))
    }

    /// Transport report for one notice record: helper create/team records
    /// retry while the view is alive; an acknowledged chunk follows the
    /// stream watermark; an acknowledged `Destroy` clears exactly its own
    /// helper, a lost one retries until that notice's own cap expires.
    pub(in crate::game_replication) fn notice_record_ack(
        &mut self,
        record: std::sync::Arc<Record>,
        arrived: bool,
        retry: &mut Vec<std::sync::Arc<Record>>,
    ) {
        let Delivery::MineNotice {
            wire,
            last,
            destroy,
        } = record.delivery
        else {
            retry.push(record);
            return;
        };
        if arrived {
            self.retiring_nameplate_chunks
                .remove(&(record.update.entity, last));
        }
        if destroy {
            if arrived {
                self.clear_mine_notice(wire);
            } else {
                retry.push(record);
            }
            return;
        }
        if last == 0 {
            if arrived {
                if matches!(record.update.operation, Some(Operation::Create(_))) {
                    self.created.insert(record.update.entity);
                }
            } else {
                retry.push(record);
            }
            return;
        }
        let stream = self
            .scene_views
            .get_mut(&record.update.entity)
            .expect("current scene stream");
        let delivery = if arrived {
            stream.arrived(last)
        } else {
            stream.lost(last)
        };
        if delivery.advanced {
            let _presented = self
                .pending_respawn_presentation
                .remove(&record.update.entity);
        }
        if delivery.retry {
            retry.push(record);
        }
    }
}
