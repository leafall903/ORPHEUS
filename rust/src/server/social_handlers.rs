//! Lobby handlers for non-custom leaving (`21801`, `52902`), friends (`27000..27011`),
//! parties (`22102..22111`), LFG (`52200..52205`), Top 500 leaderboard (`39100`), and store (`26500`).

use std::{
    collections::HashSet,
    io,
    time::{SystemTime, UNIX_EPOCH},
};

use orpheus_lobby::{
    accounts::{Profile, account_id_for},
    lobby_leaderboard::leaderboard_page,
    lobby_leaving::{match_disconnected, parse_leave_match_lobby, ranked_empty_roster},
    lobby_login::Identity,
    lobby_presence::View,
    lobby_social::{
        GROUPS, GROUPS_REMOVED, GROUPS_SEARCH_RESULTS, GROUPS_UPDATED, LOBBY, LOBBY_PARTY_ERROR,
        PARTY_ERROR_CANNOT_SUGGEST, TEXT_FRIEND_ALREADY, TEXT_FRIEND_BAD_NAME, TEXT_FRIEND_SENT,
        account_id_from_lo, friend_added_27105, friend_answer_reply_27111, friend_cards_20809,
        friend_remove_reply_27112, friend_removed_27106, friend_request_clear_27108,
        friend_request_incoming_27107, friend_request_reply_27110, party_invite_20704,
        party_invite_cancelled_20705, party_merge_request_20703, party_suggest_20701,
        presence_update_27113, read_id16, request_record, whisper_ack_27116,
        whisper_received_27117,
    },
    lobby_transport::LobbyMessage,
    match_handoff::{general_channel, join_chat_channel, leave_chat_channel, party_channel},
};
use orpheus_macro::recv;
use orpheus_wire::jam_codec::{
    Fields,
    Value::{self, Array, Signed, Struct, Unsigned},
    id16,
};

use super::{
    LobbyCtx,
    router::Opcode,
    social::{
        broadcast_party_state, build_party_state_fields, build_player_record,
        notify_friends_of_account, online_account_ids, push_to_peer,
        resolve_account_by_tag_or_name,
    },
};

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn read_u64_field(fields: &Fields, key: u32) -> u64 {
    match fields.get(&key) {
        Some(Unsigned(v)) => *v,
        Some(Signed(v)) if *v >= 0 => *v as u64,
        _ => 0,
    }
}

fn read_str_field(fields: &Fields, key: u32) -> Option<String> {
    match fields.get(&key) {
        Some(Value::String(s)) => Some(s.clone()),
        _ => None,
    }
}

#[recv(ReqLeavingGame)]
fn handle_leaving_game(ctx: &mut LobbyCtx<'_, '_>, _m: &LobbyMessage) -> Result<(), io::Error> {
    if let Some(seat) = ctx.lease.seat.take() {
        if let Err(err) = ctx.lobby.game.release_seat(&seat.handoff) {
            orpheus_core::log_warn!("lobby", "failed to release seat: {err}");
        }
        let old = ctx.lease.channel();
        ctx.lease.set_seat(None);
        ctx.session.send(&leave_chat_channel(old))?;
        ctx.session.send(&join_chat_channel(general_channel()))?;
    }
    Ok(())
}

/// Handle `52902` (`REQ_LEAVE_MATCH_LOBBY`) when the player has an active non-custom match lobby.
/// Returns `Ok(true)` if handled as non-custom, `Ok(false)` if custom-room handler should process it.
pub(super) fn handle_non_custom_leave_lobby(
    ctx: &mut LobbyCtx<'_, '_>,
    m: &LobbyMessage,
) -> Result<bool, io::Error> {
    let Some(req) = parse_leave_match_lobby(m) else {
        return Ok(false);
    };
    let me_lo = ctx.login.identity.account_lo;
    let targets: Vec<u32> = if req.as_group {
        let social = ctx.lobby.social.lock().unwrap_or_else(|e| e.into_inner());
        social
            .state
            .party_for(me_lo)
            .map(|p| p.members.clone())
            .unwrap_or_else(|| vec![me_lo])
    } else {
        vec![me_lo]
    };

    let mut cleared = Vec::new();
    {
        let mut social = ctx.lobby.social.lock().unwrap_or_else(|e| e.into_inner());
        for lo in targets {
            if let Some(info) = social.clear_non_custom_for_account(lo) {
                cleared.push((lo, info));
            }
        }
    }
    if cleared.is_empty() {
        return Ok(false);
    }

    if let Some(seat) = ctx.lease.seat.take() {
        if let Err(err) = ctx.lobby.game.release_seat(&seat.handoff) {
            orpheus_core::log_warn!("lobby", "failed to release seat: {err}");
        }
        ctx.lease.set_seat(None);
    }

    for (lo, info) in cleared {
        let id = if lo == me_lo && req.match_lobby_id != [0, 0] {
            req.match_lobby_id
        } else {
            info.match_lobby_id
        };
        let _ = push_to_peer(ctx.lobby, lo, match_disconnected(id));
        if info.ranked {
            let _ = push_to_peer(ctx.lobby, lo, ranked_empty_roster());
        }
    }
    Ok(true)
}

#[recv(ReqLeaderboard)]
fn handle_leaderboard(ctx: &mut LobbyCtx<'_, '_>, m: &LobbyMessage) -> Result<(), io::Error> {
    let me_lo = ctx.login.identity.account_lo;
    let me_profile = { ctx.login.account.profile().clone() };
    let names = ctx.lobby.accounts.all_saved()?;
    let mut loaded: Vec<(String, Profile, Identity)> = Vec::new();
    for name in names {
        let id = account_id_for(&name);
        if id == me_lo {
            loaded.push((
                ctx.login.account.name.clone(),
                me_profile.clone(),
                ctx.login.identity,
            ));
            continue;
        }
        if let Ok(Some(acc)) = ctx.lobby.accounts.by_id(id) {
            let p = acc.profile().clone();
            loaded.push((acc.name.clone(), p, Identity::for_account(acc.account_lo)));
        }
    }
    let players: Vec<(&str, &Profile, Identity)> = loaded
        .iter()
        .map(|(n, p, id)| (n.as_str(), p, *id))
        .collect();
    let friends_lower: HashSet<String> = me_profile
        .friends
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    let page = leaderboard_page(
        &m.2,
        &ctx.lobby.ranked,
        &ctx.lobby.collection,
        &ctx.login.account.name,
        &me_profile,
        &players,
        &friends_lower,
        now_secs(),
    )?;
    ctx.session.send(&page)?;
    Ok(())
}

#[recv(ReqStore)]
fn handle_store(ctx: &mut LobbyCtx<'_, '_>, _m: &LobbyMessage) -> Result<(), io::Error> {
    let region = { ctx.login.account.profile().region.clone() };
    for msg in ctx.lobby.templates.store_messages(&region) {
        ctx.session.send(&msg)?;
    }
    Ok(())
}

#[recv(ReqFriendSend)]
fn handle_friend_send(ctx: &mut LobbyCtx<'_, '_>, m: &LobbyMessage) -> Result<(), io::Error> {
    let token = read_u64_field(&m.2, 0x78);
    let target_query = read_str_field(&m.2, 0x88)
        .or_else(|| read_str_field(&m.2, 0x80))
        .unwrap_or_default();
    let Some(target_acc) = resolve_account_by_tag_or_name(&ctx.lobby.accounts, &target_query)
    else {
        ctx.session
            .send(&friend_request_reply_27110(token, TEXT_FRIEND_BAD_NAME, 1))?;
        return Ok(());
    };
    let me_lo = ctx.login.identity.account_lo;
    let target_lo = target_acc.account_lo;
    if target_lo == me_lo {
        ctx.session
            .send(&friend_request_reply_27110(token, TEXT_FRIEND_BAD_NAME, 1))?;
        return Ok(());
    }

    let (already_friends, mutual_pending) = {
        let p = ctx.login.account.profile();
        let already = p
            .friends
            .iter()
            .any(|f| f.eq_ignore_ascii_case(&target_acc.name));
        let mutual = p
            .friend_requests
            .iter()
            .any(|r| r.eq_ignore_ascii_case(&target_acc.name));
        (already, mutual)
    };
    if already_friends {
        ctx.session
            .send(&friend_request_reply_27110(token, TEXT_FRIEND_ALREADY, 1))?;
        return Ok(());
    }

    ctx.session
        .send(&friend_request_reply_27110(token, TEXT_FRIEND_SENT, 0))?;

    if mutual_pending {
        let now = now_secs();
        {
            let mut my_p = ctx.login.account.profile();
            my_p.friend_requests
                .retain(|r| !r.eq_ignore_ascii_case(&target_acc.name));
            if !my_p
                .friends
                .iter()
                .any(|f| f.eq_ignore_ascii_case(&target_acc.name))
            {
                my_p.friends.push(target_acc.name.clone());
            }
        }
        ctx.login.account.save()?;
        {
            let mut their_p = target_acc.profile();
            their_p
                .friend_requests
                .retain(|r| !r.eq_ignore_ascii_case(&ctx.login.account.name));
            if !their_p
                .friends
                .iter()
                .any(|f| f.eq_ignore_ascii_case(&ctx.login.account.name))
            {
                their_p.friends.push(ctx.login.account.name.clone());
            }
        }
        target_acc.save()?;
        ctx.session
            .send(&friend_request_clear_27108(account_id_from_lo(target_lo)))?;
        deliver_mutual_friendship(ctx, &target_acc, now)?;
        return Ok(());
    }

    {
        let mut target_p = target_acc.profile();
        if !target_p
            .friend_requests
            .iter()
            .any(|r| r.eq_ignore_ascii_case(&ctx.login.account.name))
        {
            target_p
                .friend_requests
                .push(ctx.login.account.name.clone());
        }
    }
    target_acc.save()?;

    let me_btag = ctx.login.account.battle_tag();
    let target_btag = target_acc.battle_tag();
    let rec = request_record(
        account_id_from_lo(me_lo),
        me_lo,
        &me_btag,
        account_id_from_lo(target_lo),
        &target_btag,
    );
    let _ = push_to_peer(ctx.lobby, target_lo, friend_request_incoming_27107(rec));
    Ok(())
}

#[recv(ReqFriendAnswer)]
fn handle_friend_answer(ctx: &mut LobbyCtx<'_, '_>, m: &LobbyMessage) -> Result<(), io::Error> {
    let token = read_u64_field(&m.2, 0x78);
    let inviter_lo =
        m.2.get(&0x80)
            .and_then(read_id16)
            .map(|id| id[0] as u32)
            .unwrap_or(0);
    // In retail 104319, +0x90 == 0 means Accept; non-zero means Decline.
    let accept = read_u64_field(&m.2, 0x90) == 0;
    let now = now_secs();

    let Ok(Some(inviter_acc)) = ctx.lobby.accounts.by_id(inviter_lo) else {
        ctx.session.send(&friend_answer_reply_27111(token, 1))?;
        return Ok(());
    };
    let has_request = {
        let my_p = ctx.login.account.profile();
        my_p.friend_requests
            .iter()
            .any(|r| r.eq_ignore_ascii_case(&inviter_acc.name))
    };
    if !has_request {
        ctx.session.send(&friend_answer_reply_27111(token, 1))?;
        return Ok(());
    }

    {
        let mut my_profile = ctx.login.account.profile();
        my_profile
            .friend_requests
            .retain(|r| !r.eq_ignore_ascii_case(&inviter_acc.name));
        if accept
            && !my_profile
                .friends
                .iter()
                .any(|f| f.eq_ignore_ascii_case(&inviter_acc.name))
        {
            my_profile.friends.push(inviter_acc.name.clone());
        }
    }
    ctx.login.account.save()?;

    ctx.session.send(&friend_answer_reply_27111(token, 0))?;
    ctx.session
        .send(&friend_request_clear_27108(account_id_from_lo(inviter_lo)))?;

    if accept {
        {
            let mut their_profile = inviter_acc.profile();
            if !their_profile
                .friends
                .iter()
                .any(|f| f.eq_ignore_ascii_case(&ctx.login.account.name))
            {
                their_profile.friends.push(ctx.login.account.name.clone());
            }
        }
        inviter_acc.save()?;
        deliver_mutual_friendship(ctx, &inviter_acc, now)?;
    }
    Ok(())
}

fn deliver_mutual_friendship(
    ctx: &mut LobbyCtx<'_, '_>,
    other_acc: &std::sync::Arc<orpheus_lobby::accounts::Account>,
    now: u64,
) -> Result<(), io::Error> {
    let me_lo = ctx.login.identity.account_lo;
    let other_lo = other_acc.account_lo;
    let other_id = Identity::for_account(other_lo);
    let my_id = Identity::for_account(me_lo);
    let online = online_account_ids(ctx.lobby);
    let other_status = if online.contains(&other_lo) {
        other_acc.status().max(1)
    } else {
        orpheus_lobby::lobby_presence::STATUS_OFFLINE
    };
    let my_status = ctx.login.account.status().max(1);

    let (other_card, other_presence) = {
        let other_p = other_acc.profile();
        let card = friend_cards_20809(
            &[(
                &other_p,
                other_id,
                ctx.lobby.collection.portrait_frame(&other_p),
            )],
            now,
        );
        let records = ctx.lobby.presence.records(
            &other_p,
            other_lo,
            other_status,
            other_p.last_online,
            now,
            View::Friend,
        )?;
        (card, presence_update_27113(records))
    };
    let (my_card, my_presence) = {
        let my_p = ctx.login.account.profile();
        let card = friend_cards_20809(
            &[(&my_p, my_id, ctx.lobby.collection.portrait_frame(&my_p))],
            now,
        );
        let records = ctx.lobby.presence.records(
            &my_p,
            me_lo,
            my_status,
            my_p.last_online,
            now,
            View::Friend,
        )?;
        (card, presence_update_27113(records))
    };

    ctx.session
        .send(&friend_added_27105(other_id.account_id()))?;
    ctx.session.send(&other_presence)?;
    ctx.session.send(&other_card)?;

    let _ = push_to_peer(ctx.lobby, other_lo, friend_added_27105(my_id.account_id()));
    let _ = push_to_peer(ctx.lobby, other_lo, my_presence);
    let _ = push_to_peer(ctx.lobby, other_lo, my_card);
    Ok(())
}

#[recv(ReqFriendRemove)]
fn handle_friend_remove(ctx: &mut LobbyCtx<'_, '_>, m: &LobbyMessage) -> Result<(), io::Error> {
    let token = read_u64_field(&m.2, 0x78);
    let target_lo =
        m.2.get(&0x80)
            .and_then(read_id16)
            .map(|id| id[0] as u32)
            .unwrap_or(0);
    let me_lo = ctx.login.identity.account_lo;
    let Ok(Some(target_acc)) = ctx.lobby.accounts.by_id(target_lo) else {
        ctx.session.send(&friend_remove_reply_27112(token, 1))?;
        return Ok(());
    };
    let is_friend = {
        let my_p = ctx.login.account.profile();
        my_p.friends
            .iter()
            .any(|f| f.eq_ignore_ascii_case(&target_acc.name))
    };
    if !is_friend {
        ctx.session.send(&friend_remove_reply_27112(token, 1))?;
        return Ok(());
    }

    ctx.session.send(&friend_remove_reply_27112(token, 0))?;
    {
        let mut my_p = ctx.login.account.profile();
        my_p.friends
            .retain(|f| !f.eq_ignore_ascii_case(&target_acc.name));
    }
    ctx.login.account.save()?;
    {
        let mut their_p = target_acc.profile();
        their_p
            .friends
            .retain(|f| !f.eq_ignore_ascii_case(&ctx.login.account.name));
    }
    target_acc.save()?;
    ctx.session
        .send(&friend_removed_27106(account_id_from_lo(target_lo)))?;
    let _ = push_to_peer(
        ctx.lobby,
        target_lo,
        friend_removed_27106(account_id_from_lo(me_lo)),
    );
    Ok(())
}

#[recv(ReqWhisper)]
fn handle_whisper(ctx: &mut LobbyCtx<'_, '_>, m: &LobbyMessage) -> Result<(), io::Error> {
    let token = read_u64_field(&m.2, 0x78);
    let target_lo =
        m.2.get(&0x80)
            .and_then(read_id16)
            .map(|id| id[0] as u32)
            .unwrap_or(0);
    let text = read_str_field(&m.2, 0xa0)
        .or_else(|| read_str_field(&m.2, 0x90))
        .unwrap_or_default();
    ctx.session.send(&whisper_ack_27116(token))?;
    if target_lo != 0 {
        let sender = account_id_from_lo(ctx.login.identity.account_lo);
        let _ = push_to_peer(ctx.lobby, target_lo, whisper_received_27117(sender, &text));
    }
    Ok(())
}

#[recv(ReqPresenceStatus)]
fn handle_presence_status(ctx: &mut LobbyCtx<'_, '_>, m: &LobbyMessage) -> Result<(), io::Error> {
    let status = read_u64_field(&m.2, 0x78) as u8;
    ctx.login.account.set_status(status);
    let now = now_secs();
    let me_lo = ctx.login.identity.account_lo;
    {
        let my_p = ctx.login.account.profile();
        let own_msg = ctx.lobby.presence.own(&my_p, ctx.login.identity, now)?;
        ctx.session.send(&own_msg)?;
    }
    notify_friends_of_account(ctx.lobby, me_lo, true, now);
    let pid = {
        let social = ctx.lobby.social.lock().unwrap_or_else(|e| e.into_inner());
        social.state.party_for(me_lo).map(|p| p.party_id)
    };
    if let Some(pid) = pid {
        broadcast_party_state(ctx.lobby, pid, now);
    }
    Ok(())
}

#[recv(
    ReqPartyInvite,
    ReqPartyJoinGroup,
    ReqPartyInviteGroup,
    ReqPartyKick,
    ReqPartyPromote,
    ReqPartyLeave,
    ReqPartyAccept,
    ReqPartyDecline,
    ReqPartyAcceptMerge,
    ReqPartyDeclineMerge
)]
fn handle_party(ctx: &mut LobbyCtx<'_, '_>, m: &LobbyMessage) -> Result<(), io::Error> {
    let me_lo = ctx.login.identity.account_lo;
    let now = now_secs();
    let target_lo =
        m.2.get(&0x78)
            .and_then(read_id16)
            .map(|id| id[0] as u32)
            .unwrap_or(0);
    let may_invite = {
        ctx.login
            .account
            .profile()
            .settings
            .get("+0x10D")
            .and_then(|s| s.get("+0x0"))
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true)
    };

    match m.1 {
        22102 => handle_party_invite(ctx, me_lo, target_lo, may_invite, now),
        22103 => handle_party_join_group(ctx, me_lo, target_lo, may_invite, now),
        22104 => handle_party_merge_invite(ctx, me_lo, target_lo, may_invite, now),
        22105 => handle_party_kick(ctx, me_lo, target_lo, may_invite, now),
        22106 => {
            let pid = {
                let mut social = ctx.lobby.social.lock().unwrap_or_else(|e| e.into_inner());
                social.state.ensure_solo_party(me_lo, may_invite);
                social.state.promote_leader(me_lo, target_lo)
            };
            if let Some(pid) = pid {
                broadcast_party_state(ctx.lobby, pid, now);
            }
            Ok(())
        }
        22107 => handle_party_leave(ctx, me_lo, may_invite, now),
        22108 => handle_party_accept(ctx, me_lo, target_lo, may_invite, now),
        22109 => {
            let pid = {
                let mut social = ctx.lobby.social.lock().unwrap_or_else(|e| e.into_inner());
                social.state.ensure_solo_party(me_lo, may_invite);
                social.state.decline_invite(me_lo, target_lo)
            };
            if target_lo != 0 {
                let _ = push_to_peer(
                    ctx.lobby,
                    me_lo,
                    party_invite_cancelled_20705(account_id_from_lo(target_lo)),
                );
            }
            if let Some(pid) = pid {
                broadcast_party_state(ctx.lobby, pid, now);
            }
            Ok(())
        }
        22110 => handle_party_accept_merge(ctx, me_lo, &m.2, may_invite, now),
        22111 => Ok(()),
        _ => Ok(()),
    }
}

fn handle_party_invite(
    ctx: &LobbyCtx<'_, '_>,
    me_lo: u32,
    target_lo: u32,
    may_invite: bool,
    now: u64,
) -> Result<(), io::Error> {
    if target_lo == 0 || target_lo == me_lo {
        return Ok(());
    }
    enum InviteOutcome {
        Invited([u64; 2]),
        SuggestToLeader(u32),
        Denied,
    }
    let outcome = {
        let mut social = ctx.lobby.social.lock().unwrap_or_else(|e| e.into_inner());
        let pid = social.state.ensure_solo_party(me_lo, may_invite);
        let (is_leader, leader_lo, allow_members, is_full) = social
            .state
            .parties
            .get(&pid)
            .map(|p| {
                (
                    p.leader() == Some(me_lo),
                    p.leader().unwrap_or(me_lo),
                    p.members_may_invite,
                    p.members.len() >= orpheus_lobby::lobby_social::MAX_PARTY_SIZE,
                )
            })
            .unwrap_or((true, me_lo, may_invite, false));
        if is_full {
            InviteOutcome::Denied
        } else if !is_leader && !allow_members {
            InviteOutcome::SuggestToLeader(leader_lo)
        } else if social.state.invite_player(me_lo, target_lo, now).is_some() {
            InviteOutcome::Invited(pid)
        } else {
            InviteOutcome::Denied
        }
    };
    match outcome {
        InviteOutcome::Invited(pid) => {
            if let Some(rec) = build_player_record(ctx.lobby, me_lo, now) {
                let id_fields = id16(account_id_from_lo(me_lo)[0], account_id_from_lo(me_lo)[1]);
                let _ = push_to_peer(ctx.lobby, target_lo, party_invite_20704(id_fields, rec));
            }
            broadcast_party_state(ctx.lobby, pid, now);
        }
        InviteOutcome::SuggestToLeader(leader_lo) => {
            if let (Some(m_rec), Some(t_rec)) = (
                build_player_record(ctx.lobby, me_lo, now),
                build_player_record(ctx.lobby, target_lo, now),
            ) {
                let _ = push_to_peer(ctx.lobby, leader_lo, party_suggest_20701(m_rec, t_rec));
            }
        }
        InviteOutcome::Denied => {
            let err = (
                LOBBY,
                LOBBY_PARTY_ERROR,
                Fields::from([(0x78, Unsigned(PARTY_ERROR_CANNOT_SUGGEST))]),
            );
            let _ = push_to_peer(ctx.lobby, me_lo, err);
        }
    }
    Ok(())
}

fn handle_party_accept(
    ctx: &LobbyCtx<'_, '_>,
    me_lo: u32,
    inviter_lo: u32,
    may_invite: bool,
    now: u64,
) -> Result<(), io::Error> {
    let (joined_pid, members) = {
        let mut social = ctx.lobby.social.lock().unwrap_or_else(|e| e.into_inner());
        social.state.ensure_solo_party(me_lo, may_invite);
        let Some(pid) = social.state.accept_invite(me_lo, inviter_lo, now) else {
            return Ok(());
        };
        let members = social
            .state
            .parties
            .get(&pid)
            .map(|p| p.members.clone())
            .unwrap_or_default();
        (pid, members)
    };
    broadcast_party_state(ctx.lobby, joined_pid, now);
    let join_chat = join_chat_channel(party_channel(joined_pid));
    for m_lo in members {
        let _ = push_to_peer(ctx.lobby, m_lo, join_chat.clone());
    }
    Ok(())
}

fn handle_party_kick(
    ctx: &LobbyCtx<'_, '_>,
    me_lo: u32,
    target_lo: u32,
    may_invite: bool,
    now: u64,
) -> Result<(), io::Error> {
    let result = {
        let mut social = ctx.lobby.social.lock().unwrap_or_else(|e| e.into_inner());
        social.state.ensure_solo_party(me_lo, may_invite);
        let res = social.state.kick_or_cancel(me_lo, target_lo);
        if let Some((_, true)) = res {
            let solo_pid = social.state.ensure_solo_party(target_lo, true);
            (res, Some(solo_pid))
        } else {
            (res, None)
        }
    };
    if let (Some((pid, was_member)), solo_pid) = result {
        if was_member {
            let _ = push_to_peer(ctx.lobby, target_lo, leave_chat_channel(party_channel(pid)));
            if let Some(spid) = solo_pid {
                broadcast_party_state(ctx.lobby, spid, now);
            }
        } else {
            let _ = push_to_peer(
                ctx.lobby,
                target_lo,
                party_invite_cancelled_20705(account_id_from_lo(me_lo)),
            );
        }
        broadcast_party_state(ctx.lobby, pid, now);
    }
    Ok(())
}

fn handle_party_leave(
    ctx: &LobbyCtx<'_, '_>,
    me_lo: u32,
    may_invite: bool,
    now: u64,
) -> Result<(), io::Error> {
    let (old_pid, new_solo_pid) = {
        let mut social = ctx.lobby.social.lock().unwrap_or_else(|e| e.into_inner());
        social.state.ensure_solo_party(me_lo, may_invite);
        let old = social.state.leave_party(me_lo);
        let solo = social.state.ensure_solo_party(me_lo, may_invite);
        (old, solo)
    };
    if let Some(old) = old_pid {
        let _ = push_to_peer(ctx.lobby, me_lo, leave_chat_channel(party_channel(old)));
        broadcast_party_state(ctx.lobby, old, now);
    }
    broadcast_party_state(ctx.lobby, new_solo_pid, now);
    Ok(())
}

fn handle_party_join_group(
    ctx: &LobbyCtx<'_, '_>,
    me_lo: u32,
    target_lo: u32,
    may_invite: bool,
    now: u64,
) -> Result<(), io::Error> {
    let joined = {
        let mut social = ctx.lobby.social.lock().unwrap_or_else(|e| e.into_inner());
        social.state.ensure_solo_party(me_lo, may_invite);
        if let Some(pid) = social.state.party_for(target_lo).map(|p| p.party_id) {
            let _ = social.state.invite_player(target_lo, me_lo, now);
            social
                .state
                .accept_invite(me_lo, target_lo, now)
                .map(|p| (p, pid))
        } else {
            None
        }
    };
    if let Some((pid, _)) = joined {
        broadcast_party_state(ctx.lobby, pid, now);
        let _ = push_to_peer(ctx.lobby, me_lo, join_chat_channel(party_channel(pid)));
    }
    Ok(())
}

fn handle_party_merge_invite(
    ctx: &LobbyCtx<'_, '_>,
    me_lo: u32,
    target_lo: u32,
    may_invite: bool,
    now: u64,
) -> Result<(), io::Error> {
    let (my_pid, target_leader) = {
        let mut social = ctx.lobby.social.lock().unwrap_or_else(|e| e.into_inner());
        let my_pid = social.state.ensure_solo_party(me_lo, may_invite);
        let t_leader = social.state.party_for(target_lo).and_then(|p| p.leader());
        if let Some(t_pid) = social.state.party_for(target_lo).map(|p| p.party_id) {
            if let Some(t_party) = social.state.parties.get_mut(&t_pid) {
                t_party.merge_invites.insert(my_pid);
            }
        }
        (my_pid, t_leader)
    };
    if let (Some(leader_lo), Some(rec), Some(group)) = (
        target_leader,
        build_player_record(ctx.lobby, me_lo, now),
        build_party_state_fields(ctx.lobby, my_pid, now),
    ) {
        let _ = push_to_peer(ctx.lobby, leader_lo, party_merge_request_20703(rec, group));
    }
    Ok(())
}

fn handle_party_accept_merge(
    ctx: &LobbyCtx<'_, '_>,
    me_lo: u32,
    fields: &Fields,
    may_invite: bool,
    now: u64,
) -> Result<(), io::Error> {
    let Some(asking_pid) = fields.get(&0x78).and_then(read_id16) else {
        return Ok(());
    };
    let merged_members = {
        let mut social = ctx.lobby.social.lock().unwrap_or_else(|e| e.into_inner());
        let my_pid = social.state.ensure_solo_party(me_lo, may_invite);
        let can_merge = social.state.parties.get(&my_pid).is_some_and(|p| {
            p.merge_invites.contains(&asking_pid)
                && social.state.parties.get(&asking_pid).is_some_and(|ask| {
                    p.members.len() + ask.members.len()
                        <= orpheus_lobby::lobby_social::MAX_PARTY_SIZE
                })
        });
        if !can_merge {
            return Ok(());
        }
        let moved = social
            .state
            .parties
            .remove(&asking_pid)
            .map(|p| p.members)
            .unwrap_or_default();
        if let Some(target) = social.state.parties.get_mut(&my_pid) {
            target.merge_invites.remove(&asking_pid);
            for m in &moved {
                target.members.push(*m);
            }
            let members_snapshot = target.members.clone();
            for m in &moved {
                social.state.member_party.insert(*m, my_pid);
            }
            Some((my_pid, members_snapshot))
        } else {
            None
        }
    };
    if let Some((pid, members)) = merged_members {
        broadcast_party_state(ctx.lobby, pid, now);
        let join_chat = join_chat_channel(party_channel(pid));
        for m in members {
            let _ = push_to_peer(ctx.lobby, m, join_chat.clone());
        }
    }
    Ok(())
}

#[recv(
    ReqGroupSearch,
    ReqGroupList,
    ReqGroupStop,
    ReqGroupSlots,
    ReqGroupWatch,
    ReqGroupUnwatch
)]
fn handle_group_finder(ctx: &mut LobbyCtx<'_, '_>, m: &LobbyMessage) -> Result<(), io::Error> {
    let me_lo = ctx.login.identity.account_lo;
    let now = now_secs();
    match m.1 {
        52200 => {
            let pids = {
                let social = ctx.lobby.social.lock().unwrap_or_else(|e| e.into_inner());
                social.state.search_listed_parties()
            };
            let groups: Vec<Value> = pids
                .into_iter()
                .filter_map(|pid| build_party_state_fields(ctx.lobby, pid, now).map(Struct))
                .collect();
            ctx.session.send(&(
                GROUPS,
                GROUPS_SEARCH_RESULTS,
                Fields::from([(0x78, Array(groups)), (0x90, Array(Vec::new()))]),
            ))?;
        }
        52201 => {
            let listing = match m.2.get(&0x78) {
                Some(Struct(f)) => f.clone(),
                _ => m.2.clone(),
            };
            let pid = {
                let mut social = ctx.lobby.social.lock().unwrap_or_else(|e| e.into_inner());
                let pid = social.state.ensure_solo_party(me_lo, true);
                if let Some(party) = social.state.parties.get_mut(&pid) {
                    party.listing = Some(listing);
                    party.searching = true;
                }
                pid
            };
            broadcast_party_state(ctx.lobby, pid, now);
        }
        52202 => {
            let (pid, watchers) = {
                let mut social = ctx.lobby.social.lock().unwrap_or_else(|e| e.into_inner());
                let pid = social.state.ensure_solo_party(me_lo, true);
                if let Some(party) = social.state.parties.get_mut(&pid) {
                    party.listing = None;
                    party.searching = false;
                }
                let watchers = social.state.watchers_for(pid);
                (pid, watchers)
            };
            broadcast_party_state(ctx.lobby, pid, now);
            let removed = (
                GROUPS,
                GROUPS_REMOVED,
                Fields::from([(0x78, Array(vec![Struct(id16(pid[0], pid[1]))]))]),
            );
            for w in watchers {
                let _ = push_to_peer(ctx.lobby, w, removed.clone());
            }
        }
        52203 => {
            let slots: Vec<u8> = match m.2.get(&0x78) {
                Some(Array(arr)) => arr
                    .iter()
                    .filter_map(|v| match v {
                        Unsigned(n) => u8::try_from(*n).ok(),
                        _ => None,
                    })
                    .collect(),
                _ => vec![1],
            };
            let (pid, watchers) = {
                let mut social = ctx.lobby.social.lock().unwrap_or_else(|e| e.into_inner());
                let pid = social.state.ensure_solo_party(me_lo, true);
                if let Some(party) = social.state.parties.get_mut(&pid) {
                    party.lfg_slots.insert(me_lo, slots);
                }
                let watchers = social.state.watchers_for(pid);
                (pid, watchers)
            };
            broadcast_party_state(ctx.lobby, pid, now);
            if !watchers.is_empty() {
                if let Some(fields) = build_party_state_fields(ctx.lobby, pid, now) {
                    let upd = (
                        GROUPS,
                        GROUPS_UPDATED,
                        Fields::from([(0x78, Array(vec![Struct(fields)]))]),
                    );
                    for w in watchers {
                        let _ = push_to_peer(ctx.lobby, w, upd.clone());
                    }
                }
            }
        }
        52204 | 52205 => {
            let pids: Vec<[u64; 2]> = match m.2.get(&0x78) {
                Some(Array(arr)) => arr.iter().filter_map(read_id16).collect(),
                _ => Vec::new(),
            };
            let mut social = ctx.lobby.social.lock().unwrap_or_else(|e| e.into_inner());
            social.state.set_watch(me_lo, &pids, m.1 == 52204);
        }
        _ => {}
    }
    Ok(())
}
