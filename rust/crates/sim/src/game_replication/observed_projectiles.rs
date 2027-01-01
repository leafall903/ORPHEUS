//! Reliable entity and launch records for remote projectiles.

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    io,
    sync::Arc,
};

use crate::{
    game_combat::{ObservedProjectileEvent, ObservedShot},
    game_projectiles::DELIVERY_GRACE,
    projectile_wire::{self, ShotRecord},
    script_snapshot_wire::ProjectedSnapshot,
    world::{EntityUpdate, Operation},
};

use super::{Delivery, Record, WorldDelivery};

// This wire namespace is separate from player leases and persistent field views.
const FIRST_ENTITY: u32 = 0xa00c_0000;
const END_ENTITY: u32 = 0xa010_0000;
const MAX_ENTITIES: usize = 256;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ProjectileDelivery {
    Create(u32),
    Launch,
    Position(u32, u32),
    Destroy(u32),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    AwaitingSource,
    Creating,
    Launching { sent_at: Option<u32> },
    Visible { sent_at: u32 },
    Retiring,
}

#[derive(Clone, Copy)]
enum Flight {
    Active,
    Finished {
        frame: u32,
        impact: bool,
        point: Option<[f32; 3]>,
    },
    Retiring,
}

struct ProjectileView {
    shot: Arc<ObservedShot>,
    entities: Vec<u32>,
    script_actors: Vec<Option<u32>>,
    pending: HashSet<u32>,
    phase: Phase,
    flights: Vec<Flight>,
    positions: BTreeMap<u32, (u32, [f32; 3], [f32; 3], bool)>,
    last_position_frame: BTreeMap<u32, u32>,
    cancelled: bool,
}

impl ProjectileView {
    fn source(&self) -> u32 {
        self.shot.volley.event.entity
    }

    fn track_record(&self, step: ProjectileDelivery) -> bool {
        match (self.phase, step) {
            (Phase::Creating, ProjectileDelivery::Create(entity))
            | (Phase::Visible { .. } | Phase::Retiring, ProjectileDelivery::Destroy(entity)) => {
                self.pending.contains(&entity)
            }
            (Phase::Launching { .. }, ProjectileDelivery::Launch) => true,
            (Phase::Visible { .. }, ProjectileDelivery::Position(entity, frame)) => self
                .positions
                .get(&entity)
                .is_some_and(|(sample, _, _, _)| *sample == frame),
            _ => false,
        }
    }

    fn launch(&self) -> io::Result<EntityUpdate> {
        let shot = self.shot.volley.event;
        let payload = projectile_wire::shot_events(&[ShotRecord {
            frame: shot.frame,
            instance: shot.instance,
            state: shot.raw_state,
            activation: shot.activation,
            ordinal: shot.ordinal,
            volleys: self.shot.volley.count,
            origin: self.shot.origin,
            direction: self.shot.direction,
            entities: &self.entities,
        }])?;
        Ok(EntityUpdate {
            entity: shot.entity,
            ch2: Some(payload),
            ..EntityUpdate::default()
        })
    }

    fn completed_at(&self) -> Option<u32> {
        if self.flights.is_empty() {
            return None;
        }
        self.flights
            .iter()
            .try_fold(0, |last, flight| match *flight {
                Flight::Finished { frame, .. } => Some(last.max(frame)),
                _ => None,
            })
    }

    fn retire(
        &mut self,
        through: u32,
        real_through: u32,
        all: bool,
        mut queue: impl FnMut(EntityUpdate, ProjectileDelivery),
    ) {
        for (&entity, flight) in self.entities.iter().zip(&mut self.flights) {
            let (due, impact_info) = match *flight {
                Flight::Retiring => (false, None),
                Flight::Active => (all, None),
                Flight::Finished {
                    frame,
                    impact,
                    point,
                } => {
                    let horizon = if impact && point.is_some() {
                        through.max(real_through)
                    } else {
                        through
                    };
                    let boundary_pad = if real_through % super::SEND_EVERY == 0 {
                        if impact && point.is_some() {
                            super::SEND_EVERY.saturating_sub(1)
                        } else {
                            u32::from(point.is_none())
                        }
                    } else {
                        0
                    };
                    (
                        all || frame <= horizon.saturating_add(boundary_pad),
                        impact.then_some((frame, point)),
                    )
                }
            };
            if due {
                *flight = Flight::Retiring;
                self.pending.insert(entity);
                queue(
                    EntityUpdate {
                        entity,
                        operation: Some(Operation::Destroy),
                        ch2: impact_info.and_then(|(frame, point)| {
                            let release = projectile_wire::release_frame(
                                real_through.max(frame),
                                projectile_wire::BUILD_104319_RELEASE_FRAME_WINDOW,
                            );
                            let pos = point.unwrap_or(self.shot.origin);
                            projectile_wire::release_at(release, pos, 1).ok()
                        }),
                        ..Default::default()
                    },
                    ProjectileDelivery::Destroy(entity),
                );
            }
        }
        if self
            .flights
            .iter()
            .all(|flight| matches!(flight, Flight::Retiring))
        {
            self.phase = Phase::Retiring;
        }
    }
}

pub(super) struct ObservedProjectiles {
    views: BTreeMap<u64, ProjectileView>,
    reserved: HashSet<u32>,
    next: u32,
}

impl Default for ObservedProjectiles {
    fn default() -> Self {
        Self {
            views: BTreeMap::new(),
            reserved: HashSet::new(),
            next: FIRST_ENTITY,
        }
    }
}

impl ObservedProjectiles {
    pub(super) fn contains(&self, id: u64) -> bool {
        self.views.contains_key(&id)
    }

    pub(super) fn current(&self, id: u64, step: ProjectileDelivery) -> bool {
        self.views
            .get(&id)
            .is_some_and(|view| view.track_record(step))
    }

    pub(super) fn arrived(&mut self, id: u64, step: ProjectileDelivery) {
        let Some(view) = self.views.get_mut(&id) else {
            return;
        };
        match step {
            ProjectileDelivery::Create(entity) | ProjectileDelivery::Destroy(entity) => {
                view.pending.remove(&entity);
            }
            ProjectileDelivery::Launch => {
                if let Phase::Launching {
                    sent_at: Some(sent_at),
                } = view.phase
                {
                    view.phase = if view.entities.is_empty() {
                        // A hitscan has no entity lifetime after its shot is acknowledged.
                        Phase::Retiring
                    } else {
                        Phase::Visible { sent_at }
                    };
                }
            }
            ProjectileDelivery::Position(entity, frame) => {
                if view
                    .positions
                    .get(&entity)
                    .is_some_and(|(sample, _, _, _)| *sample == frame)
                {
                    view.positions.remove(&entity);
                }
            }
        }
    }

    pub(super) fn launch_sent(&mut self, id: u64, tick: u32) {
        if let Some(view) = self.views.get_mut(&id) {
            if let Phase::Launching { sent_at } = &mut view.phase {
                *sent_at = Some(tick);
            }
        }
    }

    pub(super) fn script_entities(&self, actor: u32) -> impl Iterator<Item = u32> + '_ {
        self.views
            .values()
            .filter(|view| matches!(view.phase, Phase::Visible { .. }))
            .flat_map(move |view| {
                view.entities
                    .iter()
                    .copied()
                    .zip(view.script_actors.iter().copied())
                    .zip(view.flights.iter())
                    .filter_map(move |((entity, bound), flight)| {
                        (bound == Some(actor) && matches!(flight, Flight::Active)).then_some(entity)
                    })
            })
    }

    pub(super) fn script_entity_ready(&self, entity: u32) -> bool {
        self.views.values().any(|view| {
            matches!(view.phase, Phase::Visible { .. })
                && view
                    .entities
                    .iter()
                    .copied()
                    .zip(view.script_actors.iter().copied())
                    .zip(view.flights.iter())
                    .any(|((ent, bound), flight)| {
                        ent == entity && bound.is_some() && matches!(flight, Flight::Active)
                    })
        })
    }

    fn apply(&mut self, event: &ObservedProjectileEvent) {
        match event {
            ObservedProjectileEvent::Handoff { .. } => {}
            ObservedProjectileEvent::Position {
                id,
                ordinal,
                frame,
                point,
                velocity,
            } => {
                if let Some(view) = self.views.get_mut(id) {
                    if matches!(view.flights.get(*ordinal), Some(Flight::Active)) {
                        let entity = view.entities[*ordinal];
                        let stale = view
                            .last_position_frame
                            .get(&entity)
                            .is_some_and(|existing| *existing > *frame);
                        if !stale {
                            view.last_position_frame.insert(entity, *frame);
                            view.positions
                                .insert(entity, (*frame, *point, *velocity, false));
                        }
                    }
                }
            }
            ObservedProjectileEvent::Launched {
                id,
                presentation,
                count,
                script_actors,
            } => {
                if usize::from(*count) > MAX_ENTITIES.saturating_sub(self.reserved.len())
                    || self.views.contains_key(id)
                {
                    return;
                }
                let mut entities = Vec::with_capacity(usize::from(*count));
                while entities.len() < usize::from(*count) {
                    let candidate = self.next;
                    self.next = if candidate + 1 == END_ENTITY {
                        FIRST_ENTITY
                    } else {
                        candidate + 1
                    };
                    if self.reserved.insert(candidate) {
                        entities.push(candidate);
                    }
                }
                let resolved_actors = if script_actors.len() == usize::from(*count) {
                    script_actors.clone()
                } else {
                    vec![presentation.script_actor; usize::from(*count)]
                };
                self.views.insert(
                    *id,
                    ProjectileView {
                        shot: Arc::clone(presentation),
                        entities,
                        script_actors: resolved_actors,
                        pending: HashSet::new(),
                        phase: Phase::AwaitingSource,
                        flights: vec![Flight::Active; usize::from(*count)],
                        positions: BTreeMap::new(),
                        last_position_frame: BTreeMap::new(),
                        cancelled: false,
                    },
                );
            }
            ObservedProjectileEvent::Completed {
                id,
                ordinal,
                frame,
                impact,
                point,
            } => {
                if let Some(view) = self.views.get_mut(id) {
                    if let Some(flight @ Flight::Active) = view.flights.get_mut(*ordinal) {
                        *flight = Flight::Finished {
                            frame: *frame,
                            impact: *impact,
                            point: *point,
                        };
                        view.positions.remove(&view.entities[*ordinal]);
                    }
                }
            }
        }
    }

    pub(super) fn has_active_volleys_for(&self, source: u32) -> bool {
        self.views.values().any(|view| {
            view.source() == source
                && !view.cancelled
                && matches!(
                    view.phase,
                    Phase::AwaitingSource | Phase::Creating | Phase::Launching { .. }
                )
        })
    }

    pub(super) fn retain_volleys(&self, snapshot: &mut ProjectedSnapshot) {
        let source = snapshot.entity();
        let mut retained = BTreeSet::new();
        let mut presentation = BTreeSet::new();
        for view in self.views.values().filter(|view| {
            view.source() == source
                && !view.cancelled
                && matches!(
                    view.phase,
                    Phase::AwaitingSource | Phase::Creating | Phase::Launching { .. }
                )
        }) {
            let volley = &view.shot.volley;
            if retained.insert((volley.event.instance, volley.event.raw_state))
                && volley
                    .presentation_keys()
                    .all(|key| !presentation.contains(&key))
                && snapshot.retain_volley(volley)
            {
                // Later activations wait for the first shot using the same inputs.
                presentation.extend(volley.presentation_keys());
            }
        }
    }
}

impl WorldDelivery {
    pub fn observe_projectiles(&mut self, events: &[ObservedProjectileEvent]) {
        if self.world_started() {
            let local_body = self.body.map(|b| b.id.entity);
            for event in events {
                if let ObservedProjectileEvent::Handoff { id, actor } = *event {
                    if let Some(view) = self.observed_projectiles.views.get(&id) {
                        if let [wire] = view.entities.as_slice() {
                            self.mine_observer_handoffs.insert(actor, (id, *wire));
                        }
                    }
                }
                if let ObservedProjectileEvent::Launched {
                    presentation,
                    script_actors,
                    ..
                } = event
                {
                    // A very short flight can retire before the next scene
                    // projection. Remember every bound actor even when this owner predicts it.
                    let mut remembered = false;
                    for actor in script_actors
                        .iter()
                        .flatten()
                        .copied()
                        .chain(presentation.script_actor)
                    {
                        remembered |= self.projectile_references.remember(actor);
                    }
                    if remembered {
                        for stream in self.scene_views.values_mut() {
                            stream.invalidate_observer_clean();
                        }
                    }
                    if presentation.skip_owner
                        && local_body == Some(presentation.volley.event.entity)
                    {
                        continue;
                    }
                }
                self.observed_projectiles.apply(event);
            }
        }
    }

    pub fn is_server_projectile_copy(entity: u32) -> bool {
        (FIRST_ENTITY..END_ENTITY).contains(&entity)
    }

    pub(super) fn advance_observed_projectiles(&mut self, tick: u32) -> io::Result<()> {
        if self.observed_projectiles.views.is_empty() {
            return Ok(());
        }
        let mut records = Vec::new();
        let mut clear = Vec::new();
        let owner_ready_body = self
            .body_script
            .as_ref()
            .filter(|script| self.owner_body_ready(script.id))
            .map(|script| script.id.entity);
        let owner_base = self.body_script.as_ref().and_then(|script| {
            script
                .stream
                .base()
                .map(|(_, base)| (script.id.entity, base))
        });
        let references = self.projectile_references.clone();
        let tracker = &mut self.observed_projectiles;
        for (&id, view) in &mut tracker.views {
            let mut queue = |update, step| {
                records.push(Record {
                    update,
                    delivery: Delivery::ObservedProjectile { id, step },
                });
            };
            let source = view.source();
            let live = self.bots.get(&source) == Some(&super::BotLifetime::Live)
                || self
                    .remote_players
                    .get(&source)
                    .is_some_and(|&(_, life)| life == super::BotLifetime::Live)
                || owner_ready_body == Some(source);
            let base = self
                .scene_views
                .get(&source)
                .and_then(|stream| stream.base())
                .map(|(_, base)| base)
                .or_else(|| owner_base.and_then(|(ent, base)| (ent == source).then_some(base)));
            let completed = view.completed_at();
            let deadline = completed
                .unwrap_or_else(|| view.shot.launched.saturating_add(view.shot.lifetime_ticks))
                .saturating_add(DELIVERY_GRACE);
            let expired = tick >= deadline;
            let retire = match view.phase {
                Phase::AwaitingSource => {
                    if !live || expired {
                        clear.push(id);
                    } else if base.is_some() {
                        view.phase = Phase::Creating;
                        view.pending.extend(view.entities.iter().copied());
                        for &entity in &view.entities {
                            queue(
                                projectile_wire::confirmation_with_team_at(
                                    entity,
                                    view.shot.definition,
                                    view.shot.team,
                                    view.shot.pet_owner,
                                    view.shot.origin,
                                ),
                                ProjectileDelivery::Create(entity),
                            );
                        }
                    }
                    false
                }
                Phase::Creating => {
                    view.cancelled |= !live || expired;
                    if !view.pending.is_empty() {
                        false
                    } else if view.cancelled {
                        true
                    } else {
                        let mut expected = view.shot.volley.clone();
                        expected.map_entity_references(|actor| references.resolve(actor));
                        // For the source's own connection the volley lives in
                        // this stream's projected deltas, not in the base
                        // snapshot the state was later removed from: the shot
                        // event itself came from the authoritative body VM,
                        // so its presentation is live by construction.
                        let presented = owner_ready_body == Some(source)
                            || base.is_some_and(|base| base.has_volley(&expected));
                        if presented {
                            let update = view.launch()?;
                            super::delivery::ensure_script_chunk_fits(
                                &update,
                                "remote projectile launch exceeds the datagram budget",
                            )?;
                            queue(update, ProjectileDelivery::Launch);
                            view.phase = Phase::Launching { sent_at: None };
                        }
                        false
                    }
                }
                Phase::Launching { sent_at } => {
                    // A short flight can finish before transport reports a lost
                    // launch. Keep the shot and its entities retryable until the
                    // delivery deadline while its source can still receive it.
                    expired
                        || (!live
                            && (sent_at.is_none()
                                || sent_at.zip(completed).is_some_and(|(sent_at, end)| {
                                    tick >= sent_at
                                        .saturating_add(end.saturating_sub(view.shot.launched))
                                })))
                }
                Phase::Visible { sent_at } => {
                    for (&entity, (frame, point, velocity, queued)) in &mut view.positions {
                        if !*queued {
                            queue(
                                EntityUpdate {
                                    entity,
                                    ch2: Some(
                                        projectile_wire::flight_motion(*frame, *point, *velocity)
                                            .map_err(io::Error::other)?,
                                    ),
                                    ..Default::default()
                                },
                                ProjectileDelivery::Position(entity, *frame),
                            );
                            *queued = true;
                        }
                    }
                    // The client can start tracing the projectile on receipt,
                    // before this room processes the packet acknowledgement.
                    // Align retirement to SEND_EVERY boundaries so a projectile
                    // that impacts before the next flush stops instead of
                    // visually passing through an ally target.
                    if tick > sent_at {
                        let through = view
                            .shot
                            .launched
                            .saturating_add(tick.saturating_sub(sent_at));
                        view.retire(through, tick, false, &mut queue);
                    }
                    false
                }
                Phase::Retiring => {
                    if view.pending.is_empty() {
                        clear.push(id);
                    }
                    false
                }
            };
            if retire {
                view.retire(tick, tick, true, &mut queue);
            }
        }
        for id in clear {
            if let Some(view) = tracker.views.remove(&id) {
                for entity in view.entities {
                    tracker.reserved.remove(&entity);
                    self.scene_views.remove(&entity);
                    self.projectile_position_frames.remove(&entity);
                }
            }
        }
        if !records.is_empty() {
            for record in records {
                self.push(record);
            }
            self.remove_stale();
        }
        Ok(())
    }
}

#[cfg(test)]
#[cfg(test)]
#[path = "observed_projectiles_tests.rs"]
mod tests;
