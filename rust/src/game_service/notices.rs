#[cfg(test)]
use super::Peer;
#[cfg(test)]
use crate::game_instance::{NEW_PLAYERS_PER_TICK, PlayerCardNotice, player_card_message};
#[cfg(test)]
use crate::game_messages::encode;
#[cfg(test)]
use crate::jam_codec::Schemas;

#[cfg(test)]
#[allow(dead_code)]
pub(super) struct CardTarget<'a> {
    pub entity: u32,
    pub account: [u64; 2],
    pub level: u32,
    pub name: &'a str,
    pub notice: PlayerCardNotice,
}

/// Deliver up to `NEW_PLAYERS_PER_TICK` (`3`) unshown `20308` (`ClientInPlayerCard`)
/// messages to `peer` in deterministic order, tracking reliable ordinal ACKs.
#[cfg(test)]
#[allow(dead_code)]
pub(super) fn flush_player_cards(
    peer: &mut Peer,
    schemas: &Schemas,
    targets: &[CardTarget<'_>],
) -> usize {
    peer.refresh_card_acks();
    let mut sent = 0;
    for target in targets {
        if sent >= NEW_PLAYERS_PER_TICK {
            break;
        }
        if peer.shown_cards.contains_key(&target.entity) {
            continue;
        }
        let msg = player_card_message(target.account, target.level, target.name, target.notice);
        if let Ok(bytes) = encode(schemas, msg.id, &msg.fields) {
            peer.queue_reliable_card(target.entity, bytes);
            sent += 1;
        }
    }
    sent
}

/// Send a `20308` departure (`Left`) notice to `peer` and clear `entity` from `shown_cards`.
#[cfg(test)]
#[allow(dead_code)]
pub(super) fn send_player_left_card(
    peer: &mut Peer,
    schemas: &Schemas,
    entity: u32,
    account: [u64; 2],
    level: u32,
    name: &str,
) {
    let msg = player_card_message(account, level, name, PlayerCardNotice::Left);
    if let Ok(bytes) = encode(schemas, msg.id, &msg.fields) {
        if let Err(err) = peer.egress.queue_reliable(bytes) {
            orpheus_core::log_warn!("game_service", "failed to queue player-left card: {err}");
        }
    }
    peer.shown_cards.remove(&entity);
}
