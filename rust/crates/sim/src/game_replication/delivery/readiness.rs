use super::*;

impl WorldDelivery {
    pub(in crate::game_replication) fn remove_stale(&mut self) {
        self.pet_script_entities
            .retain(|entity| self.bots.get(entity) == Some(&BotLifetime::Live));
        let mut queued = std::mem::take(&mut self.queued);
        queued.retain(|record| self.current(record));
        self.queued = queued;
    }

    pub fn ready(&self) -> Vec<Ready<'_>> {
        let body = self.body.map(|body| body.id);
        let mut created = body.is_none_or(|id| self.created.contains(&id.entity));
        let mut bound = body == self.bound;
        let mut destroyed = HashSet::new();
        self.queued
            .iter()
            .enumerate()
            .filter_map(|(index, record)| {
                if matches!(record.update.operation, Some(Operation::Destroy))
                    && self
                        .entity_notice_ordinals
                        .contains_key(&record.update.entity)
                {
                    return None;
                }
                match record.delivery {
                    Delivery::MineActor {
                        view,
                        destroy: true,
                    } if self
                        .mine_retiring
                        .get(&view.wire)
                        .is_some_and(|retiring| retiring.records_in_flight != 0) =>
                    {
                        return None;
                    }
                    Delivery::MineNotice {
                        destroy: true,
                        wire,
                        ..
                    } if self
                        .mine_notices
                        .iter()
                        .any(|notice| notice.wire == wire && notice.records_in_flight != 0) =>
                    {
                        return None;
                    }
                    Delivery::ParticipantDestroy
                        if !self.created.contains(&record.update.entity) =>
                    {
                        return None;
                    }
                    Delivery::SceneScript { last }
                    | Delivery::MineScene { last, .. }
                    | Delivery::MineNotice {
                        last,
                        destroy: false,
                        ..
                    } if last != 0
                        && !self
                            .scene_views
                            .get(&record.update.entity)
                            .is_some_and(|stream| stream.ready_to_send(last)) =>
                    {
                        return None;
                    }
                    Delivery::BotDestroy => {
                        if self.bots.get(&record.update.entity) == Some(&BotLifetime::RetiringEnemy)
                            && !self.identity_ready(record.update.entity)
                        {
                            return None;
                        }
                        destroyed.insert(record.update.entity);
                    }
                    Delivery::RemotePlayerDestroy(id) => {
                        if self.remote_players.get(&id.entity)
                            == Some(&(id, BotLifetime::RetiringEnemy))
                            && !self.identity_ready(id.entity)
                        {
                            return None;
                        }
                        destroyed.insert(id.entity);
                    }
                    Delivery::BotCreate { after: Some(old) }
                        if self.bots.contains_key(&old) && !destroyed.contains(&old) =>
                    {
                        return None;
                    }
                    Delivery::BotPossession { body, .. }
                        if !self.identity_ready(record.update.entity)
                            || !self.identity_ready(body) =>
                    {
                        return None;
                    }
                    Delivery::Health { revision }
                        if record.update.entity != self.owner
                            && record.update.entity != GAME_MODE_ENTITY
                            && (!self.identity_ready(record.update.entity)
                                || self.body_script.as_ref().is_some_and(|script| {
                                    script.id.entity == record.update.entity
                                        && script.stream.awaiting_owner_startup()
                                        && script.projected_health_revision != Some(revision)
                                })) =>
                    {
                        return None;
                    }
                    Delivery::ScenePlacementPose if !self.identity_ready(record.update.entity) => {
                        return None;
                    }
                    Delivery::PlayerSeat { .. }
                        if !self.identity_ready(record.update.entity)
                            || self
                                .team_updates
                                .get(&record.update.entity)
                                .is_some_and(|pending| pending.roster.is_some()) =>
                    {
                        return None;
                    }
                    Delivery::DestroyBody(_) if self.team_updates.contains_key(&self.owner) => {
                        return None;
                    }
                    Delivery::CreateBody(id) if Some(id) == body => created = true,
                    Delivery::Possession(_) if !created => return None,
                    Delivery::Possession(_) => bound = true,
                    Delivery::DestroyBody(_) | Delivery::Script { close: true, .. } if !bound => {
                        return None;
                    }
                    Delivery::TemporaryPossession { target, .. }
                        if !self.created.contains(&target) =>
                    {
                        return None;
                    }
                    Delivery::TemporaryControlScript {
                        source,
                        target,
                        last,
                    } if !self.temporary_control.as_ref().is_some_and(|control| {
                        control.active
                            && control.possession_acked
                            && control.source == source
                            && control.lease.target == target
                            && control.stream.ready_to_send(last)
                    }) =>
                    {
                        return None;
                    }
                    Delivery::BodyScript {
                        id, last, delta, ..
                    } if (delta && !bound)
                        || !self.body_script.as_ref().is_some_and(|script| {
                            script.id == id && script.stream.ready_to_send(last)
                        }) =>
                    {
                        return None;
                    }
                    Delivery::ProjectileDestroy { .. }
                        if self
                            .attached_children
                            .values()
                            .any(|&parent| parent == record.update.entity) =>
                    {
                        return None;
                    }
                    Delivery::ProjectileConfirm { id, .. } if !self.owner_body_ready(id) => {
                        // Even a fallback confirmation needs an acknowledged owner lease.
                        return None;
                    }
                    _ => {}
                }
                Some(Ready { index, record })
            })
            .collect()
    }
}

pub(in crate::game_replication) fn command_prefix(
    anchor: Option<u32>,
    tick: u32,
    commands: &[Command],
) -> (Vec<Command>, Option<u32>) {
    // Classify the lease boundary independently of the resource window so a
    // fresh unencodable frame still closes its old link.
    let (mut fresh, boundary) = CommandQueue::new().before_limit(commands, MAX_LEASE_FRAME, anchor);
    let limit = tick.saturating_add(MAX_INPUT_LEAD);
    fresh.truncate(fresh.partition_point(|command| command.frame <= limit));
    (fresh, boundary)
}

pub(in crate::game_replication) fn ensure_script_chunk_fits(
    update: &EntityUpdate,
    error: &str,
) -> io::Result<()> {
    let packet = frame(u32::MAX, u32::MAX, &[], &[], &[update]).map_err(invalid)?;
    if packet.len() > MAX_PAYLOAD {
        return Err(invalid(error));
    }
    Ok(())
}

pub(in crate::game_replication) fn invalid(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}
