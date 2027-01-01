//! Deferred script operations for generation-checked room bodies.

use super::{
    BotState, CombatError, EliminationStreak, PlayerBodyState, RoomSimulation, RoomSpatialFrame,
    SampledBody, Vec3, health::HealthEffect,
};
use crate::{
    game_combat_messages::CombatNotice,
    game_hitscan::ImpactGeometry,
    game_replication::BodyId,
    script_init::{RoomBodyIdentity, RoomCue, RoomCueSpeaker, RoomMessage},
    vitals::Death,
    world::GAME_MODE_ENTITY,
};
use bevy_ecs::entity::Entity;
use std::{collections::HashSet, sync::Arc, time::Duration};

pub(super) const MAX_BODY_SCRIPT_REQUESTS: usize = 128;

#[derive(Clone, Copy)]
pub(super) struct ActorHealthSnapshot {
    pub(super) total: f64,
    pub(super) max_total: f64,
    pub(super) health: f64,
    pub(super) max_health: f64,
    pub(super) armour: f64,
    pub(super) max_armour: f64,
    pub(super) shields: f64,
    pub(super) max_shields: f64,
}

impl ActorHealthSnapshot {
    pub(super) fn from_vitals(vitals: &crate::vitals::Vitals) -> Self {
        use crate::vitals::PoolKind;
        Self {
            total: vitals.total(),
            max_total: vitals.maximum(),
            health: vitals.amount(Some(PoolKind::Health), false),
            max_health: vitals.amount(Some(PoolKind::Health), true),
            armour: vitals.amount(Some(PoolKind::Armour), false),
            max_armour: vitals.amount(Some(PoolKind::Armour), true),
            shields: vitals.amount(Some(PoolKind::Shields), false),
            max_shields: vitals.amount(Some(PoolKind::Shields), true),
        }
    }

    pub(super) fn amount(self, kind: Option<crate::vitals::PoolKind>, maximum: bool) -> f64 {
        use crate::vitals::PoolKind;
        match (kind, maximum) {
            (None, false) => self.total,
            (None, true) => self.max_total,
            (Some(PoolKind::Health), false) => self.health,
            (Some(PoolKind::Health), true) => self.max_health,
            (Some(PoolKind::Armour), false) => self.armour,
            (Some(PoolKind::Armour), true) => self.max_armour,
            (Some(PoolKind::Shields), false) => self.shields,
            (Some(PoolKind::Shields), true) => self.max_shields,
        }
    }
}

#[derive(Clone)]
pub(super) struct RoomScriptTarget {
    pub(super) entity: Entity,
    pub(super) pet_owner: Option<u32>,
    pub(super) creator_body: Option<u32>,
    pub(super) hero: u64,
    pub(super) controller: Option<u32>,
    pub(super) model: Option<(u64, u64)>,
    pub(super) candidate_index: Option<usize>,
    pub(super) position: Vec3,
    pub(super) angles: [i32; 2],
    pub(super) velocity: Vec3,
    pub(super) eye_position: Option<Vec3>,
    pub(super) filter_flags: Option<u64>,
    pub(super) script_state: crate::script_entity_state::EntityScriptState,
    pub(super) health: bool,
    pub(super) health_snapshot: Option<ActorHealthSnapshot>,
    pub(super) messages: bool,
    pub(super) cue_listener: bool,
    pub(super) voice: Option<(u64, u64)>,
}

pub enum ActorVoiceQuery {
    Criterion(u64),
    OwnerDeath(u64),
    EquippedEffect(u64),
    Stimulus(u64),
}

#[derive(Clone, Copy)]
pub(super) struct DeathVoiceBody {
    pub(super) entity: Entity,
    pub(super) team: Option<u8>,
    pub(super) voice: (u64, u64),
    pub(super) listener: bool,
}

impl RoomSpatialFrame {
    pub fn actor_hero(&self, wire: u32) -> Option<u64> {
        self.script_targets
            .get(&wire)
            .map(|body| body.hero)
            .filter(|&hero| hero != 0)
    }

    /// The body definition a room actor currently presents (the same admission
    /// table the hero query reads), used by hero-definition config expressions.
    pub fn actor_definition(&self, wire: u32) -> Option<u64> {
        self.script_targets
            .get(&wire)
            .and_then(|body| body.model)
            .map(|(definition, _)| definition)
    }

    pub fn actor_voice_available(&self, source: u32) -> bool {
        self.actor_voice.is_some()
            && self
                .script_targets
                .get(&source)
                .is_some_and(|body| body.voice.is_some())
    }

    pub fn actor_voice_has_stimulus(&self, source: u32, stimulus: u64) -> bool {
        let Some(catalog) = self.actor_voice.as_ref() else {
            return false;
        };
        let Some((_, source_body)) = self.actor_sample(source) else {
            return false;
        };
        let Some((hero, skin)) = source_body.voice else {
            return false;
        };
        catalog.stimulus_options(hero, skin, stimulus).is_some()
    }

    pub fn actor_voice_request(
        &self,
        source: u32,
        query: ActorVoiceQuery,
        choose: &mut dyn FnMut(usize) -> usize,
    ) -> Option<(RoomCue, Vec<u32>)> {
        self.actor_voice_request_with_audience(source, query, None, None, choose)
    }

    pub fn actor_voice_request_with_audience(
        &self,
        source: u32,
        query: ActorVoiceQuery,
        subject: Option<u32>,
        explicit_audience: Option<&[u32]>,
        choose: &mut dyn FnMut(usize) -> usize,
    ) -> Option<(RoomCue, Vec<u32>)> {
        let catalog = self.actor_voice.as_ref()?;
        let corpse = matches!(query, ActorVoiceQuery::OwnerDeath(_))
            .then(|| self.dead_voice.get(&source))
            .flatten();
        let (team, (hero, skin)) = if let Some(body) = corpse {
            (body.team, body.voice)
        } else {
            let (actor, body) = self.actor_sample(source)?;
            (actor.team, body.voice?)
        };
        let options = match query {
            ActorVoiceQuery::Criterion(criterion) | ActorVoiceQuery::OwnerDeath(criterion) => {
                catalog.options(hero, skin, criterion)
            }
            ActorVoiceQuery::EquippedEffect(effect) => catalog.equipped_options(hero, skin, effect),
            ActorVoiceQuery::Stimulus(stimulus) => catalog.stimulus_options(hero, skin, stimulus),
        }?;
        let mut listeners: Vec<_> = match explicit_audience {
            Some(audience) => {
                let mut seen = HashSet::with_capacity(audience.len());
                audience
                    .iter()
                    .copied()
                    .filter(|entity| {
                        seen.insert(*entity)
                            && self
                                .script_targets
                                .get(entity)
                                .is_some_and(|body| body.cue_listener)
                    })
                    .collect()
            }
            None => {
                let team_only = matches!(
                    query,
                    ActorVoiceQuery::Criterion(_) | ActorVoiceQuery::OwnerDeath(_)
                );
                self.candidates
                    .iter()
                    .filter(|listener| {
                        (!team_only
                            || listener.entity == source
                            || team.is_some() && team == listener.team)
                            && self
                                .script_targets
                                .get(&listener.entity)
                                .is_some_and(|body| body.cue_listener)
                    })
                    .map(|listener| listener.entity)
                    .collect()
            }
        };
        if corpse.is_some_and(|body| body.listener)
            && explicit_audience.is_none_or(|ids| ids.contains(&source))
        {
            listeners.push(source);
        }
        if listeners.is_empty() || listeners.len() > RoomCue::MAX_TARGETS {
            return None;
        }
        let ally_heroes: Vec<u64> = self
            .candidates
            .iter()
            .filter(|cand| cand.entity != source && team.is_some() && team == cand.team)
            .filter_map(|cand| self.script_targets.get(&cand.entity)?.voice.map(|(h, _)| h))
            .collect();
        let ctx = crate::actor_voice::VoiceContext {
            map: self.map_guid,
            target_hero: subject
                .and_then(|wire| self.script_targets.get(&wire)?.voice.map(|(hero, _)| hero)),
            ally_heroes: &ally_heroes,
            ..Default::default()
        };
        let (stimulus, line) = options.choose_with_context(&ctx, choose)?;
        Some((
            RoomCue {
                stimulus,
                line,
                speaker: RoomCueSpeaker::Actor,
            },
            listeners,
        ))
    }
}

#[derive(Clone)]
pub struct RoomScriptRequest {
    wire: u32,
    entity: Entity,
    instigator: Option<SampledBody>,
    message_sender: Option<SampledBody>,
    effect: ScriptEffect,
    projectile_amplification: Option<Arc<crate::game_hitscan::RayAmplification>>,
}

impl RoomScriptRequest {
    /// Apply the emitter's captured context, not its instigator's live position.
    /// The authored tags decide eligibility independently for every effect.
    pub(super) fn apply_projectile_amplification(&mut self) -> crate::game_hitscan::BoostSources {
        use crate::game_hitscan::{BoostSources, Impact};
        let Some(context) = self.projectile_amplification.take() else {
            return BoostSources::default();
        };
        let (amount, healing, tags, loadout, impulse) = match &self.effect {
            ScriptEffect::Health(HealthEffect::Heal(amount), tags, _) => {
                (*amount, true, *tags, None, None)
            }
            ScriptEffect::Health(HealthEffect::Damage(amount), tags, _) => {
                (*amount, false, *tags, None, None)
            }
            ScriptEffect::Contact {
                damage,
                tags,
                loadout,
                impulse,
                ..
            } => (*damage, false, *tags, *loadout, *impulse),
            _ => return BoostSources::default(),
        };
        let mut impact = Impact {
            entity: self.wire,
            distance: 0.0,
            damage: amount,
            critical: false,
            tags,
            loadout,
            impulse,
            geometry: None,
            boost_sources: BoostSources::default(),
        };
        context.apply(&mut impact, healing);
        match &mut self.effect {
            ScriptEffect::Health(effect, tags, _) => {
                *effect = if healing {
                    HealthEffect::Heal(impact.damage)
                } else {
                    HealthEffect::Damage(impact.damage)
                };
                *tags = impact.tags;
            }
            ScriptEffect::Contact { damage, tags, .. } => {
                *damage = impact.damage;
                *tags = impact.tags;
            }
            _ => {}
        }
        impact.boost_sources
    }

    pub(super) fn retain_authored_sender(&mut self, sender: SampledBody) {
        if matches!(
            &self.effect,
            ScriptEffect::AuthoredMessage(_)
                | ScriptEffect::SpawnPet { .. }
                | ScriptEffect::AttachAuraStatus { .. }
                | ScriptEffect::DetachAuraStatus { .. }
                | ScriptEffect::PublishPersistentMessage(_)
                | ScriptEffect::ClearPersistentMessage(_)
        ) {
            self.message_sender = Some(sender);
        }
    }

    fn for_target(frame: &RoomSpatialFrame, wire: u32, effect: ScriptEffect) -> Option<Self> {
        let target = frame.script_targets.get(&wire)?;
        let supported = match &effect {
            ScriptEffect::Health(..) | ScriptEffect::Contact { .. } | ScriptEffect::Stun { .. } => {
                target.health
            }
            ScriptEffect::Message(_)
            | ScriptEffect::AuthoredMessage(_)
            | ScriptEffect::PublishPersistentMessage(_)
            | ScriptEffect::ClearPersistentMessage(_)
            | ScriptEffect::SetEntityVariable { .. } => target.messages,
            ScriptEffect::Play { .. }
            | ScriptEffect::AttachAuraStatus { .. }
            | ScriptEffect::DetachAuraStatus { .. } => {
                target.messages && target.candidate_index.is_some()
            }
            ScriptEffect::Cue(..) => target.cue_listener,
            ScriptEffect::SpawnPet { .. }
            | ScriptEffect::DespawnPet { .. }
            | ScriptEffect::AssignTeam { .. }
            | ScriptEffect::StartDuplicate { .. }
            | ScriptEffect::HackHealthPack { .. }
            | ScriptEffect::RecordStat { .. } => true,
        };
        supported.then_some(Self {
            wire,
            entity: target.entity,
            instigator: None,
            message_sender: None,
            effect,
            projectile_amplification: None,
        })
    }
}

#[derive(Clone)]
enum ScriptEffect {
    Health(HealthEffect, crate::script_init::HitTags, Option<u32>),
    Contact {
        source_frame: u32,
        instigator: Option<u32>,
        damage: f64,
        loadout: Option<u64>,
        tags: crate::script_init::HitTags,
        impulse: Option<Vec3>,
    },
    Message(RoomMessage),
    AuthoredMessage(RoomMessage),
    PublishPersistentMessage(crate::script_init::PersistentMessageSender),
    ClearPersistentMessage(crate::script_init::PersistentMessageToken),
    Play {
        caller: crate::script_init::Site,
        request: crate::script_init::PlayScript,
        instigator: Entity,
    },
    Cue(RoomCue, Entity, u32, Entity, bool),
    SpawnPet {
        pet_id: u32,
        pet_owner: Option<u32>,
        pending_plays: Vec<(
            crate::script_init::Site,
            crate::script_init::PlayScript,
            Entity,
        )>,
        definition: u64,
        attach: Option<u32>,
        position: Vec3,
        yaw: i32,
        max_health: Option<f64>,
        local_offset: Option<Vec3>,
        native_pose: Option<crate::world::Movement>,
    },
    DespawnPet {
        pet_id: u32,
    },
    AssignTeam {
        entity: u32,
        team: i8,
    },
    Stun {
        ticks: u32,
    },
    StartDuplicate {
        target_wire: u32,
        original_body: u64,
    },
    HackHealthPack {
        position: Vec3,
        forward: Vec3,
        range: f64,
        duration_ticks: u32,
    },
    AttachAuraStatus {
        site: crate::script_init::Site,
        effect: u64,
        parameters: crate::script_wire::Variables,
    },
    DetachAuraStatus {
        site: crate::script_init::Site,
        effect: u64,
    },
    RecordStat {
        stat: u64,
        amount: f64,
    },
    SetEntityVariable {
        variable: u32,
        value: crate::script_wire::Value,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerRoomCue {
    pub owner: u32,
    pub listener: BodyId,
    pub source: RoomBodyIdentity,
    pub notice: CombatNotice,
}

#[derive(Clone, Default)]
pub struct RoomScriptRequests(Vec<RoomScriptRequest>);

impl RoomScriptRequests {
    fn work_len(&self) -> usize {
        self.0
            .iter()
            .map(|request| match &request.effect {
                ScriptEffect::SpawnPet { pending_plays, .. } => 1 + pending_plays.len(),
                _ => 1,
            })
            .sum()
    }
    pub fn queue_start_duplicate(
        &mut self,
        frame: &RoomSpatialFrame,
        owner_wire: u32,
        target_wire: u32,
        original_body: u64,
    ) -> bool {
        self.queue(
            frame,
            owner_wire,
            ScriptEffect::StartDuplicate {
                target_wire,
                original_body,
            },
        )
    }

    pub fn queue_entity_variable_write(
        &mut self,
        frame: &RoomSpatialFrame,
        wire: u32,
        variable: u32,
        value: crate::script_wire::Value,
    ) -> bool {
        self.queue(
            frame,
            wire,
            ScriptEffect::SetEntityVariable { variable, value },
        )
    }

    pub fn queue_health(&mut self, frame: &RoomSpatialFrame, wire: u32, delta: f64) -> bool {
        self.queue_health_with_tags(frame, wire, delta, crate::script_init::HitTags::EMPTY)
    }

    pub fn queue_health_with_tags(
        &mut self,
        frame: &RoomSpatialFrame,
        wire: u32,
        delta: f64,
        tags: crate::script_init::HitTags,
    ) -> bool {
        self.queue_health_effect(frame, wire, delta, tags, None)
    }

    pub(crate) fn queue_health_from(
        &mut self,
        frame: &RoomSpatialFrame,
        wire: u32,
        delta: f64,
        scene_source: Option<u32>,
    ) -> bool {
        self.queue_health_effect(
            frame,
            wire,
            delta,
            crate::script_init::HitTags::EMPTY,
            scene_source,
        )
    }

    fn queue_health_effect(
        &mut self,
        frame: &RoomSpatialFrame,
        wire: u32,
        delta: f64,
        tags: crate::script_init::HitTags,
        scene_source: Option<u32>,
    ) -> bool {
        let Some(effect) = HealthEffect::from_delta(delta) else {
            return false;
        };
        self.queue(
            frame,
            wire,
            ScriptEffect::Health(effect, tags, scene_source),
        )
    }

    pub fn queue_attach_aura_status(
        &mut self,
        frame: &RoomSpatialFrame,
        wire: u32,
        site: crate::script_init::Site,
        effect: u64,
        parameters: crate::script_wire::Variables,
    ) -> bool {
        self.queue(
            frame,
            wire,
            ScriptEffect::AttachAuraStatus {
                site,
                effect,
                parameters,
            },
        )
    }

    pub fn queue_detach_aura_status(
        &mut self,
        frame: &RoomSpatialFrame,
        wire: u32,
        site: crate::script_init::Site,
        effect: u64,
    ) -> bool {
        self.queue(frame, wire, ScriptEffect::DetachAuraStatus { site, effect })
    }

    /// Admit every target into the body outbox, or leave existing work intact.
    pub fn queue_health_changes(
        &mut self,
        frame: &RoomSpatialFrame,
        changes: &[(u32, f64)],
    ) -> bool {
        self.queue_batch(
            frame,
            changes.iter().map(|&(wire, delta)| {
                Some((
                    wire,
                    ScriptEffect::Health(
                        HealthEffect::from_delta(delta)?,
                        crate::script_init::HitTags::EMPTY,
                        None,
                    ),
                ))
            }),
        )
    }

    pub fn queue_contact_damage(
        &mut self,
        frame: &RoomSpatialFrame,
        source_frame: u32,
        damage: f64,
        changes: &[(u32, Option<Vec3>)],
    ) -> bool {
        self.queue_contact_damage_with_meta(
            frame,
            source_frame,
            damage,
            None,
            crate::script_init::HitTags::EMPTY,
            changes,
        )
    }

    pub fn queue_contact_damage_with_meta(
        &mut self,
        frame: &RoomSpatialFrame,
        source_frame: u32,
        damage: f64,
        loadout: Option<u64>,
        tags: crate::script_init::HitTags,
        changes: &[(u32, Option<Vec3>)],
    ) -> bool {
        self.queue_contact_damage_with_instigator(
            frame,
            source_frame,
            None,
            damage,
            loadout,
            tags,
            changes,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn queue_contact_damage_with_instigator(
        &mut self,
        frame: &RoomSpatialFrame,
        source_frame: u32,
        instigator: Option<u32>,
        damage: f64,
        loadout: Option<u64>,
        tags: crate::script_init::HitTags,
        changes: &[(u32, Option<Vec3>)],
    ) -> bool {
        if !damage.is_finite() || damage < 0.0 {
            return false;
        }
        self.queue_batch(
            frame,
            changes.iter().map(|&(wire, impulse)| {
                let valid = impulse
                    .is_some_and(|delta| crate::mover::VelocityChange::Impulse(delta).valid());
                (if impulse.is_some() {
                    valid
                } else {
                    damage > 0.0
                })
                .then_some((
                    wire,
                    ScriptEffect::Contact {
                        source_frame,
                        instigator,
                        damage,
                        loadout,
                        tags,
                        impulse,
                    },
                ))
            }),
        )
    }

    fn queue_batch(
        &mut self,
        frame: &RoomSpatialFrame,
        changes: impl ExactSizeIterator<Item = Option<(u32, ScriptEffect)>>,
    ) -> bool {
        if changes.len() > MAX_BODY_SCRIPT_REQUESTS.saturating_sub(self.work_len()) {
            return false;
        }
        let mut targets = HashSet::with_capacity(changes.len());
        let mut staged = Vec::with_capacity(changes.len());
        for change in changes {
            let Some((wire, effect)) = change else {
                return false;
            };
            if !targets.insert(wire) {
                return false;
            }
            let Some(request) = RoomScriptRequest::for_target(frame, wire, effect) else {
                return false;
            };
            staged.push(request);
        }
        self.0.extend(staged);
        true
    }

    pub fn queue_play_script(
        &mut self,
        frame: &RoomSpatialFrame,
        caller: crate::script_init::Site,
        target: u32,
        request: crate::script_init::PlayScript,
    ) -> bool {
        #[cfg(feature = "inspector")]
        if crate::owner_trace::playtest_enabled() {
            crate::owner_trace::playtest(format_args!(
                "entity-play event=request caller={:08x} source={:08x} target={target:08x} graph={:04x} caller_graph={:04x} instance={} node={:?} target_in_frame={}",
                caller.entity,
                request.source,
                request.graph,
                caller.graph,
                caller.instance,
                caller.node,
                frame.script_targets.contains_key(&target)
            ));
        }
        let Some(source) = frame.script_targets.get(&request.source) else {
            #[cfg(feature = "inspector")]
            crate::owner_trace::playtest(format_args!(
                "entity-play event=rejected reason=source-missing target={target:08x}"
            ));
            return false;
        };
        if !frame.script_targets.contains_key(&target) {
            let count = self.work_len();
            if let Some(RoomScriptRequest {
                effect: ScriptEffect::SpawnPet { pending_plays, .. },
                ..
            }) = self
                .0
                .iter_mut()
                .rev()
                .take_while(|item| {
                    item.wire == caller.entity
                        && matches!(
                            &item.effect,
                            ScriptEffect::SpawnPet { pet_id, .. } if *pet_id == target
                        )
                        || matches!(
                            &item.effect,
                            ScriptEffect::AssignTeam { entity, .. } if *entity == target
                        )
                })
                .find(|item| {
                    item.wire == caller.entity
                        && matches!(&item.effect, ScriptEffect::SpawnPet { pet_id, .. } if *pet_id == target)
                })
            {
                if count >= MAX_BODY_SCRIPT_REQUESTS {
                    #[cfg(feature = "inspector")]
                    crate::owner_trace::playtest(format_args!("entity-play event=rejected reason=capacity target={target:08x}"));
                    return false;
                }
                pending_plays.push((caller, request, source.entity));
                #[cfg(feature = "inspector")]
                crate::owner_trace::playtest(format_args!("entity-play event=queued-pending target={target:08x}"));
                return true;
            }
        }
        let queued = self.queue(
            frame,
            target,
            ScriptEffect::Play {
                caller,
                request,
                instigator: source.entity,
            },
        );
        #[cfg(feature = "inspector")]
        crate::owner_trace::playtest(format_args!(
            "entity-play event=queue-result target={target:08x} queued={queued}"
        ));
        queued
    }

    pub fn queue_message(
        &mut self,
        frame: &RoomSpatialFrame,
        wire: u32,
        message: RoomMessage,
    ) -> bool {
        if message.id == 0 {
            return false;
        }
        self.queue(frame, wire, ScriptEffect::Message(message))
    }

    pub fn queue_authored_message(
        &mut self,
        frame: &RoomSpatialFrame,
        wire: u32,
        message: RoomMessage,
    ) -> bool {
        message.id != 0 && self.queue(frame, wire, ScriptEffect::AuthoredMessage(message))
    }

    pub fn publish_persistent_message(
        &mut self,
        frame: &RoomSpatialFrame,
        sender: crate::script_init::PersistentMessageSender,
    ) -> bool {
        let site = sender.token.site;
        if frame.is_retired(site.entity)
            || frame.body_generation(site.entity) != Some(sender.token.generation)
        {
            return false;
        }
        self.queue(
            frame,
            site.entity,
            ScriptEffect::PublishPersistentMessage(sender),
        )
    }

    pub fn clear_persistent_message(
        &mut self,
        frame: &RoomSpatialFrame,
        token: crate::script_init::PersistentMessageToken,
    ) -> bool {
        if frame.is_retired(token.site.entity)
            || frame.body_generation(token.site.entity) != Some(token.generation)
        {
            return false;
        }
        self.queue(
            frame,
            token.site.entity,
            ScriptEffect::ClearPersistentMessage(token),
        )
    }

    pub(crate) fn queue_placement_message(
        &mut self,
        frame: &RoomSpatialFrame,
        wire: u32,
        message: RoomMessage,
    ) -> bool {
        if message.id == 0 {
            return false;
        }
        // A selected entity can lack a server message receiver. Continue the
        // authored send so subsequent targets can still receive the message.
        let Some(request) =
            RoomScriptRequest::for_target(frame, wire, ScriptEffect::Message(message))
        else {
            return true;
        };
        if self.0.len() >= MAX_BODY_SCRIPT_REQUESTS {
            return false;
        }
        self.0.push(request);
        true
    }

    pub fn queue_broadcast_others(
        &mut self,
        frame: &RoomSpatialFrame,
        exclude_wire: u32,
        message: RoomMessage,
    ) -> bool {
        if message.id == 0 {
            return false;
        }
        // One extra recipient is sufficient for queue_batch to reject an oversized broadcast.
        let mut recipients: Vec<_> = frame
            .script_targets
            .iter()
            .filter_map(|(&wire, target)| (wire != exclude_wire && target.messages).then_some(wire))
            .take(MAX_BODY_SCRIPT_REQUESTS + 1)
            .collect();
        recipients.sort_unstable();
        self.queue_batch(
            frame,
            recipients
                .into_iter()
                .map(|wire| Some((wire, ScriptEffect::Message(message.clone())))),
        )
    }

    pub fn queue_record_stat(
        &mut self,
        frame: &RoomSpatialFrame,
        wire: u32,
        stat: u64,
        amount: f64,
    ) -> bool {
        if stat == 0 || !amount.is_finite() || amount <= 0.0 {
            return false;
        }
        self.queue(frame, wire, ScriptEffect::RecordStat { stat, amount })
    }

    pub fn queue_cue(
        &mut self,
        frame: &RoomSpatialFrame,
        source: u32,
        targets: &[u32],
        cue: RoomCue,
    ) -> bool {
        self.queue_speaker_cue(frame, source, source, targets, cue)
    }

    pub fn queue_speaker_cue(
        &mut self,
        frame: &RoomSpatialFrame,
        source: u32,
        speaker: u32,
        targets: &[u32],
        cue: RoomCue,
    ) -> bool {
        self.queue_voice_delivery(frame, source, speaker, targets, cue, false)
    }

    fn queue_voice_delivery(
        &mut self,
        frame: &RoomSpatialFrame,
        source: u32,
        speaker: u32,
        targets: &[u32],
        cue: RoomCue,
        death: bool,
    ) -> bool {
        let corpse = death.then(|| frame.dead_voice.get(&source)).flatten();
        let Some(speaker_entity) = frame
            .script_targets
            .get(&speaker)
            .map(|body| body.entity)
            .or_else(|| corpse.map(|body| body.entity))
        else {
            return false;
        };
        if cue.stimulus == 0 || cue.line == 0 || targets.len() > RoomCue::MAX_TARGETS {
            return false;
        }
        let Some(source) = frame
            .script_targets
            .get(&source)
            .map(|target| target.entity)
            .or_else(|| corpse.map(|body| body.entity))
        else {
            return false;
        };
        let mut seen = HashSet::with_capacity(targets.len());
        let staged: Vec<_> = targets
            .iter()
            .copied()
            .filter(|wire| seen.insert(*wire))
            .filter_map(|wire| {
                let effect = ScriptEffect::Cue(
                    cue,
                    source,
                    speaker,
                    speaker_entity,
                    death && wire == speaker,
                );
                if let Some(body) = corpse.filter(|b| b.listener && wire == speaker) {
                    Some(RoomScriptRequest {
                        wire,
                        entity: body.entity,
                        instigator: None,
                        message_sender: None,
                        effect,
                        projectile_amplification: None,
                    })
                } else {
                    RoomScriptRequest::for_target(frame, wire, effect)
                }
            })
            .collect();
        if staged.len() > MAX_BODY_SCRIPT_REQUESTS.saturating_sub(self.work_len()) {
            return false;
        }
        self.0.extend(staged);
        true
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub fn queue_spawn_pet(
        &mut self,
        frame: &RoomSpatialFrame,
        owner: u32,
        pet_id: u32,
        pet_owner: Option<u32>,
        definition: u64,
        attach: Option<u32>,
        position: Vec3,
        yaw: i32,
        max_health: Option<f64>,
        local_offset: Option<Vec3>,
        native_pose: Option<crate::world::Movement>,
    ) -> bool {
        self.queue_spawn_pet_for_owner(
            Some(frame),
            owner,
            pet_id,
            pet_owner,
            definition,
            attach,
            position,
            yaw,
            max_health,
            local_offset,
            native_pose,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn queue_spawn_pet_for_owner(
        &mut self,
        frame: Option<&RoomSpatialFrame>,
        owner: u32,
        pet_id: u32,
        pet_owner: Option<u32>,
        definition: u64,
        attach: Option<u32>,
        position: Vec3,
        yaw: i32,
        max_health: Option<f64>,
        local_offset: Option<Vec3>,
        native_pose: Option<crate::world::Movement>,
    ) -> bool {
        if definition == 0
            || !position.iter().all(|c| c.is_finite())
            || self.work_len() >= MAX_BODY_SCRIPT_REQUESTS
        {
            return false;
        }
        let effect = ScriptEffect::SpawnPet {
            pet_id,
            pet_owner,
            pending_plays: Vec::new(),
            definition,
            attach,
            position,
            yaw,
            max_health,
            local_offset,
            native_pose,
        };
        if let Some(frame) = frame {
            if frame.script_targets.contains_key(&owner) {
                return self.queue(frame, owner, effect);
            }
        }
        self.0.push(RoomScriptRequest {
            wire: owner,
            entity: Entity::PLACEHOLDER,
            instigator: None,
            message_sender: None,
            effect,
            projectile_amplification: None,
        });
        true
    }

    pub fn queue_pending_pet_play(
        &mut self,
        caller: crate::script_init::Site,
        target: u32,
        request: crate::script_init::PlayScript,
    ) -> bool {
        if self.work_len() >= MAX_BODY_SCRIPT_REQUESTS || request.source != caller.entity {
            return false;
        }
        if let Some(RoomScriptRequest {
            effect: ScriptEffect::SpawnPet { pending_plays, .. },
            ..
        }) = self
            .0
            .iter_mut()
            .rev()
            .take_while(|item| {
                item.wire == caller.entity
                    && matches!(
                        &item.effect,
                        ScriptEffect::SpawnPet { pet_id, .. } if *pet_id == target
                    )
                    || matches!(
                        &item.effect,
                        ScriptEffect::AssignTeam { entity, .. } if *entity == target
                    )
            })
            .find(|item| {
                item.wire == caller.entity
                    && matches!(&item.effect, ScriptEffect::SpawnPet { pet_id, .. } if *pet_id == target)
            })
        {
            pending_plays.push((caller, request, Entity::PLACEHOLDER));
            return true;
        }
        false
    }

    pub fn queue_despawn_pet(&mut self, frame: &RoomSpatialFrame, owner: u32, pet_id: u32) -> bool {
        self.queue(frame, owner, ScriptEffect::DespawnPet { pet_id })
    }

    pub fn queue_assign_team(
        &mut self,
        frame: &RoomSpatialFrame,
        owner: u32,
        entity: u32,
        team: i8,
    ) -> bool {
        self.queue(frame, owner, ScriptEffect::AssignTeam { entity, team })
    }

    pub fn queue_stun(&mut self, frame: &RoomSpatialFrame, target: u32, ticks: u32) -> bool {
        if ticks == 0 {
            return false;
        }
        self.queue(frame, target, ScriptEffect::Stun { ticks })
    }

    pub fn queue_hack_health_pack(
        &mut self,
        frame: &RoomSpatialFrame,
        owner_wire: u32,
        position: Vec3,
        forward: Vec3,
        range: f64,
        duration_ticks: u32,
    ) -> bool {
        self.queue(
            frame,
            owner_wire,
            ScriptEffect::HackHealthPack {
                position,
                forward,
                range,
                duration_ticks,
            },
        )
    }

    fn queue(&mut self, frame: &RoomSpatialFrame, wire: u32, effect: ScriptEffect) -> bool {
        if self.work_len() >= MAX_BODY_SCRIPT_REQUESTS {
            return false;
        }
        let Some(request) = RoomScriptRequest::for_target(frame, wire, effect) else {
            return false;
        };
        self.0.push(request);
        true
    }

    pub(crate) fn capture_last_projectile_context_for_owner(
        &mut self,
        frame: &RoomSpatialFrame,
        context: Option<Arc<crate::game_hitscan::RayAmplification>>,
        combat_owner: Option<u32>,
    ) {
        let instigator = combat_owner.and_then(|owner| {
            frame.script_targets.get(&owner).map(|t| SampledBody {
                wire: owner,
                entity: t.entity,
            })
        });
        self.capture_last_projectile_context(context, instigator);
    }

    pub(in crate::game_combat) fn capture_last_projectile_context(
        &mut self,
        context: Option<Arc<crate::game_hitscan::RayAmplification>>,
        instigator: Option<SampledBody>,
    ) {
        if let Some(request) = self.0.last_mut() {
            if let Some(instigator) = instigator {
                request.instigator = Some(instigator);
            }
            request.projectile_amplification = context;
        }
    }

    pub(in crate::game_combat) fn len(&self) -> usize {
        self.0.len()
    }

    pub(in crate::game_combat) fn drop_cues_since(&mut self, index: usize) {
        let mut cursor = 0;
        self.0.retain(|req| {
            let keep = cursor < index || !matches!(req.effect, ScriptEffect::Cue(..));
            cursor += 1;
            keep
        });
    }

    pub fn take(&mut self) -> Vec<RoomScriptRequest> {
        std::mem::take(&mut self.0)
    }
}

impl super::RoomSimulation {
    pub(super) fn apply_assign_team(&mut self, wire: u32, team: i8) {
        let ecs = self
            .actors_index()
            .pet_entities
            .get(&wire)
            .or_else(|| self.actors_index().deployable_entities.get(&wire))
            .copied();
        let Some(ecs) = ecs else { return };
        let comp26 = if team >= 0 {
            crate::match_scene::team_filter_component(team as u8, 0).ok()
        } else {
            Some(crate::world::Component {
                index: 26,
                fields: vec![Some(crate::world::ComponentValue::Id(0))],
            })
        };
        let eff_team = if team >= 0 { team as u8 } else { u8::MAX };
        if let Some(mut pet) = self.world.get_mut::<super::deployables::RoomPet>(ecs) {
            pet.team = eff_team;
        }
        if let Some(mut dep) = self
            .world
            .get_mut::<super::deployables::RoomDeployable>(ecs)
        {
            dep.team = eff_team;
        }
        if let Some(mut sub) =
            self.world
                .get_mut::<crate::room_script_world::components::ScriptSubjectComponent>(ecs)
        {
            sub.team = (team >= 0).then_some(team as u8);
        }
        if let Some(comp) = comp26 {
            let mut patched_create = false;
            for update in &mut self.events_mut().created {
                if update.entity == wire {
                    if let Some(crate::world::Operation::Create(create)) = &mut update.operation {
                        if let Some(existing) = create.components.iter_mut().find(|c| c.index == 26)
                        {
                            *existing = comp.clone();
                        } else {
                            create.components.push(comp.clone());
                        }
                        patched_create = true;
                        break;
                    }
                }
            }
            if !patched_create {
                self.events_mut()
                    .scripted_health
                    .push(crate::world::EntityUpdate {
                        entity: wire,
                        operation: Some(crate::world::Operation::Update(vec![comp])),
                        ..Default::default()
                    });
            }
        }
    }

    pub(in super::super) fn record_boundary_fall_scream(
        &mut self,
        speaker_wire: u32,
        frame: u32,
    ) -> bool {
        let Some(catalog) = self
            .spatial()
            .spatial_queries
            .as_ref()
            .and_then(|q| q.actor_voice.as_ref())
        else {
            return false;
        };
        let Some(player_ent) = self
            .actors_index()
            .players_by_wire
            .get(&speaker_wire)
            .copied()
        else {
            return false;
        };
        let Some((hero, skin)) = self
            .world
            .get::<PlayerBodyState>(player_ent)
            .map(|p| (p.hero, p.selected_model.map_or(0, |(_, s)| s)))
        else {
            return false;
        };
        let mut seed = frame as usize;
        let Some((stimulus, line)) = catalog
            .stimulus_options(hero, skin, crate::actor_voice::STIMULUS_FALL_SCREAM)
            .and_then(|opts| {
                opts.choose(&mut |count| {
                    seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    (seed >> 16) % count
                })
            })
        else {
            return false;
        };
        let listeners: Vec<(u32, Entity)> = self
            .actors_index()
            .players_by_wire
            .iter()
            .map(|(&w, &e)| (w, e))
            .collect();
        let mut emitted = false;
        for (listener_wire, player_entity) in listeners {
            let Some((owner, listener)) = self
                .world
                .get::<PlayerBodyState>(player_entity)
                .filter(|p| {
                    p.id.entity == listener_wire && (p.alive() || listener_wire == speaker_wire)
                })
                .map(|p| (p.owner, p.id))
            else {
                continue;
            };
            self.events_mut().player_cues.push(super::PlayerRoomCue {
                owner,
                listener,
                source: RoomBodyIdentity {
                    wire: listener_wire,
                    generation: player_entity.to_bits(),
                },
                notice: CombatNotice::Voice {
                    anchor: speaker_wire,
                    speaker: speaker_wire,
                    listener: listener_wire,
                    stimulus,
                    line,
                },
            });
            emitted = true;
        }
        emitted
    }

    pub(super) fn route_entity_variable_write(
        &mut self,
        _wire: u32,
        entity: Entity,
        variable: u32,
        value: crate::script_wire::Value,
    ) {
        let mut diag = None;
        if let Some(mut state) = self.world.get_mut::<PlayerBodyState>(entity) {
            if state.alive() {
                if let Some(runtime) = &mut state.runtime {
                    if let Err(err) = runtime.set_entity_variable(variable, value) {
                        diag = Some(format!("player var {variable}: {err}"));
                    }
                }
            }
        } else if let Some(mut state) = self.world.get_mut::<BotState>(entity) {
            if !state.bot.dead && state.vitals.death().is_none() {
                if let Some(enemy) = state
                    .enemy
                    .as_mut()
                    .filter(|enemy| enemy.fault.is_none() && !enemy.scripts.retirement_requested)
                {
                    if let Err(err) = enemy.scripts.set_entity_variable(variable, value) {
                        diag = Some(format!("enemy var {variable}: {err}"));
                    }
                } else if let Some(script) = &mut state.stock_script {
                    if let Err(err) = script.set_entity_variable(variable, value) {
                        diag = Some(format!("stock var {variable}: {err}"));
                    }
                }
            }
        } else if let Some(mut component) = self
            .world
            .get_mut::<super::deployables::RoomPet>(entity)
            .and_then(|mut pet| pet.component.take())
        {
            let mut host = crate::room_script_world::RoomScriptWorld::new(&mut self.world, entity);
            if let Err(err) = component.set_entity_variable(variable, value, &mut host) {
                diag = Some(format!("pet var {variable}: {err}"));
            } else if let Err(err) = component.run_now(&mut host) {
                diag = Some(format!("pet run_now: {err}"));
            }
            if let Some(mut pet) = self.world.get_mut::<super::deployables::RoomPet>(entity) {
                pet.component = Some(component);
            }
        } else if let Some(mut component) = self
            .world
            .get_mut::<super::deployables::RoomDeployable>(entity)
            .and_then(|mut dep| dep.component.take())
        {
            let mut host = crate::room_script_world::RoomScriptWorld::new(&mut self.world, entity);
            if let Err(err) = component.set_entity_variable(variable, value, &mut host) {
                diag = Some(format!("dep var {variable}: {err}"));
            } else if let Err(err) = component.run_now(&mut host) {
                diag = Some(format!("dep run_now: {err}"));
            }
            if let Some(mut dep) = self
                .world
                .get_mut::<super::deployables::RoomDeployable>(entity)
            {
                dep.component = Some(component);
            }
        }
        if let Some(msg) = diag {
            self.record_diagnostic(msg);
        }
    }
}

mod apply;
#[cfg(test)]
pub(super) mod tests;
