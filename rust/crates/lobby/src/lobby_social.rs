//! Friends, presence, whispers, multi-player parties, and LFG (`GROUP_FINDER` / `GROUPS`).

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    accounts::Profile,
    jam_codec::{
        Fields,
        Value::{self, Array, Signed, Struct, Unsigned},
        id16,
    },
    lobby_login::Identity,
    lobby_party::{PARTY, PartyExtras},
    lobby_player_messages::friend_card,
    lobby_presence::{FRIENDS, Presence, STATUS_OFFLINE, UPDATE as PRESENCE_UPDATE, View},
    lobby_transport::LobbyMessage,
};

pub const FRIENDS_OUT: u32 = 0xa287_df29;
pub const REQ_FRIEND_SEND: u32 = 27000;
pub const REQ_FRIEND_ANSWER: u32 = 27001;
pub const REQ_FRIEND_REMOVE: u32 = 27002;
pub const REQ_WHISPER: u32 = 27004;
pub const REQ_PRESENCE_STATUS: u32 = 27011;

pub const FRIENDS_STATE: u32 = 27100;
pub const FRIEND_ADDED: u32 = 27105;
pub const FRIEND_REMOVED: u32 = 27106;
pub const FRIEND_REQUEST_INCOMING: u32 = 27107;
pub const FRIEND_REQUEST_CLEAR: u32 = 27108;
pub const FRIEND_REQUEST_REPLY: u32 = 27110;
pub const FRIEND_ANSWER_REPLY: u32 = 27111;
pub const FRIEND_REMOVE_REPLY: u32 = 27112;
pub const WHISPER_ACK: u32 = 27116;
pub const WHISPER_RECEIVED: u32 = 27117;

pub const LOBBY: u32 = 0x1a98_79a4;
pub const LOBBY_PARTY_ERROR: u32 = 20803;
pub const LOBBY_FRIEND_CARDS: u32 = 20809;
pub const PARTY_ERROR_CANNOT_SUGGEST: u64 = 14;

pub const PARTY_OUT: u32 = 0xb2ff_5a5e;
pub const REQ_PARTY_INVITE: u32 = 22102;
pub const REQ_PARTY_JOIN_GROUP: u32 = 22103;
pub const REQ_PARTY_INVITE_GROUP: u32 = 22104;
pub const REQ_PARTY_KICK: u32 = 22105;
pub const REQ_PARTY_PROMOTE: u32 = 22106;
pub const REQ_PARTY_LEAVE: u32 = 22107;
pub const REQ_PARTY_ACCEPT: u32 = 22108;
pub const REQ_PARTY_DECLINE: u32 = 22109;
pub const REQ_PARTY_ACCEPT_MERGE: u32 = 22110;
pub const REQ_PARTY_DECLINE_MERGE: u32 = 22111;

pub const PARTY_SUGGEST: u32 = 20701;
pub const PARTY_MERGE_REQ: u32 = 20703;
pub const PARTY_INVITE: u32 = 20704;
pub const PARTY_CANCEL_INVITE: u32 = 20705;

pub const GROUP_FINDER: u32 = 0x9529_f0ed;
pub const REQ_GROUP_SEARCH: u32 = 52200;
pub const REQ_GROUP_LIST: u32 = 52201;
pub const REQ_GROUP_STOP: u32 = 52202;
pub const REQ_GROUP_SLOTS: u32 = 52203;
pub const REQ_GROUP_WATCH: u32 = 52204;
pub const REQ_GROUP_UNWATCH: u32 = 52205;

pub const GROUPS: u32 = 0xbddb_f58a;
pub const GROUPS_SEARCH_RESULTS: u32 = 52300;
pub const GROUPS_UPDATED: u32 = 52301;
pub const GROUPS_REMOVED: u32 = 52302;

pub const TEXT_FRIEND_SENT: u64 = 0x0de0_0000_0000_0365;
pub const TEXT_FRIEND_ALREADY: u64 = 0x0de0_0000_0000_17b6;
pub const TEXT_FRIEND_BAD_NAME: u64 = 0x0de0_0000_0000_0360;

pub const MAX_PARTY_SIZE: usize = 6;
pub const INVITE_TTL_SECS: u64 = 25;
pub const OFFLINE_REFRESH_SECONDS: u64 = 60;

pub fn effective_status(raw: u8, online: bool) -> u8 {
    if !online || raw == 0 {
        STATUS_OFFLINE
    } else {
        raw
    }
}

pub fn account_id_from_lo(lo: u32) -> [u64; 2] {
    Identity::for_account(lo).account_id()
}

pub fn read_id16(value: &Value) -> Option<[u64; 2]> {
    let Value::Struct(fields) = value else {
        return None;
    };
    match (fields.get(&0), fields.get(&8)) {
        (Some(Unsigned(a)), Some(Unsigned(b))) => Some([*a, *b]),
        _ => None,
    }
}

pub fn friend_entry(account: [u64; 2]) -> Value {
    Struct(Fields::from([
        (0x00, Struct(id16(account[0], account[1]))),
        (0x10, Unsigned(0)),
        (0x18, Unsigned(0)),
    ]))
}

pub fn request_record(
    inviter: [u64; 2],
    inviter_lo: u32,
    inviter_btag: &str,
    me: [u64; 2],
    me_btag: &str,
) -> Value {
    Struct(Fields::from([
        (0x00, Struct(id16(inviter[0], inviter[1]))),
        (0x10, Struct(id16(me[0], me[1]))),
        (0x20, Unsigned(u64::from(inviter_lo))),
        (0x28, Unsigned(0)),
        (0x30, Value::String(inviter_btag.to_owned())),
        (0x58, Value::String(me_btag.to_owned())),
    ]))
}

pub fn friends_state_27100(
    friend_ids: &[[u64; 2]],
    requests: &[Value],
    presences: &[Value],
) -> LobbyMessage {
    (
        FRIENDS,
        FRIENDS_STATE,
        Fields::from([
            (
                0x78,
                Array(friend_ids.iter().copied().map(friend_entry).collect()),
            ),
            (0x90, Array(requests.to_vec())),
            (0xa8, Array(presences.to_vec())),
            (0xc0, Array(Vec::new())),
        ]),
    )
}

pub fn friend_cards_20809(entries: &[(&Profile, Identity, u64)], now: u64) -> LobbyMessage {
    let cards = entries
        .iter()
        .map(|(profile, identity, frame)| Struct(friend_card(profile, *identity, *frame, now)))
        .collect();
    (
        LOBBY,
        LOBBY_FRIEND_CARDS,
        Fields::from([(0x78, Array(cards))]),
    )
}

pub fn presence_update_27113(records: Vec<Value>) -> LobbyMessage {
    (
        FRIENDS,
        PRESENCE_UPDATE,
        Fields::from([(0x78, Array(records))]),
    )
}

pub fn friend_request_reply_27110(token: u64, text_guid: u64, code: i64) -> LobbyMessage {
    (
        FRIENDS,
        FRIEND_REQUEST_REPLY,
        Fields::from([
            (0x78, Unsigned(token)),
            (0x80, Unsigned(text_guid)),
            (0x88, Signed(code)),
        ]),
    )
}

pub fn friend_answer_reply_27111(token: u64, code: u64) -> LobbyMessage {
    (
        FRIENDS,
        FRIEND_ANSWER_REPLY,
        Fields::from([(0x78, Unsigned(token)), (0x80, Unsigned(code))]),
    )
}

pub fn friend_remove_reply_27112(token: u64, code: u64) -> LobbyMessage {
    (
        FRIENDS,
        FRIEND_REMOVE_REPLY,
        Fields::from([(0x78, Unsigned(token)), (0x80, Unsigned(code))]),
    )
}

pub fn friend_added_27105(account: [u64; 2]) -> LobbyMessage {
    (
        FRIENDS,
        FRIEND_ADDED,
        Fields::from([(0x78, friend_entry(account))]),
    )
}

pub fn friend_removed_27106(account: [u64; 2]) -> LobbyMessage {
    (
        FRIENDS,
        FRIEND_REMOVED,
        Fields::from([(0x78, Struct(id16(account[0], account[1])))]),
    )
}

pub fn friend_request_incoming_27107(record: Value) -> LobbyMessage {
    (
        FRIENDS,
        FRIEND_REQUEST_INCOMING,
        Fields::from([(0x78, record)]),
    )
}

pub fn friend_request_clear_27108(inviter: [u64; 2]) -> LobbyMessage {
    (
        FRIENDS,
        FRIEND_REQUEST_CLEAR,
        Fields::from([(0x78, Struct(id16(inviter[0], inviter[1])))]),
    )
}

pub fn party_invite_20704(inviter_account: Fields, inviter_record: Fields) -> LobbyMessage {
    (
        PARTY,
        PARTY_INVITE,
        Fields::from([
            (0x78, Struct(inviter_account)),
            (0x88, Struct(inviter_record)),
        ]),
    )
}

pub fn party_invite_cancelled_20705(inviter: [u64; 2]) -> LobbyMessage {
    (
        PARTY,
        PARTY_CANCEL_INVITE,
        Fields::from([(0x78, Struct(id16(inviter[0], inviter[1])))]),
    )
}

pub fn party_suggest_20701(member_record: Fields, target_record: Fields) -> LobbyMessage {
    (
        PARTY,
        PARTY_SUGGEST,
        Fields::from([(0x78, Struct(member_record)), (0xe0, Struct(target_record))]),
    )
}

pub fn party_merge_request_20703(leader_record: Fields, group_state: Fields) -> LobbyMessage {
    (
        PARTY,
        PARTY_MERGE_REQ,
        Fields::from([(0x78, Struct(leader_record)), (0xe0, Struct(group_state))]),
    )
}

pub fn whisper_ack_27116(token: u64) -> LobbyMessage {
    (
        FRIENDS,
        WHISPER_ACK,
        Fields::from([(0x78, Unsigned(token)), (0x80, Unsigned(0))]),
    )
}

pub fn whisper_received_27117(sender: [u64; 2], text: &str) -> LobbyMessage {
    (
        FRIENDS,
        WHISPER_RECEIVED,
        Fields::from([
            (0x78, Struct(id16(sender[0], sender[1]))),
            (0x88, Value::String(text.to_owned())),
        ]),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn build_presence_records(
    presence: &Presence,
    profile: &Profile,
    account_lo: u32,
    raw_status: u8,
    online: bool,
    created: i64,
    now: u64,
    view: View,
) -> Vec<Value> {
    let status = effective_status(raw_status, online);
    presence
        .records(profile, account_lo, status, created, now, view)
        .unwrap_or_default()
}

#[derive(Clone, Debug)]
pub struct PartyInvite {
    pub inviter_lo: u32,
    pub target_lo: u32,
    pub expires_at: u64,
}

#[derive(Clone, Debug, Default)]
pub struct PartyRoleState {
    pub picked_roles: Vec<u8>,
    pub accepted: bool,
    pub ready: bool,
    pub pass_role: Option<u8>,
}

#[derive(Clone, Debug)]
pub struct Party {
    pub party_id: [u64; 2],
    pub entity: [u64; 2],
    pub members: Vec<u32>,
    pub invites: Vec<PartyInvite>,
    pub members_may_invite: bool,
    pub listing: Option<Fields>,
    pub searching: bool,
    pub lfg_slots: BTreeMap<u32, Vec<u8>>,
    pub queue_key: Option<Fields>,
    pub queue_state: u64,
    pub role_states: BTreeMap<u32, PartyRoleState>,
    pub merge_invites: BTreeSet<[u64; 2]>,
}

impl Party {
    pub fn leader(&self) -> Option<u32> {
        self.members.first().copied()
    }

    pub fn extras(&self) -> PartyExtras {
        PartyExtras {
            queue_entry: None,
            listing: self.listing.clone(),
            searching: self.searching,
        }
    }
}

#[derive(Default)]
pub struct SocialState {
    next_id: u64,
    pub parties: BTreeMap<[u64; 2], Party>,
    pub member_party: BTreeMap<u32, [u64; 2]>,
    pub watched_groups: BTreeMap<u32, BTreeSet<[u64; 2]>>,
}

impl SocialState {
    fn alloc_id(&mut self) -> [u64; 2] {
        self.next_id = self.next_id.saturating_add(1);
        [0x0003_0000_0000_0000 | self.next_id, 0x0001]
    }

    pub fn ensure_solo_party(&mut self, account_lo: u32, may_invite: bool) -> [u64; 2] {
        if let Some(&pid) = self.member_party.get(&account_lo) {
            return pid;
        }
        let pid = self.alloc_id();
        let entity = self.alloc_id();
        self.parties.insert(
            pid,
            Party {
                party_id: pid,
                entity,
                members: vec![account_lo],
                invites: Vec::new(),
                members_may_invite: may_invite,
                listing: None,
                searching: false,
                lfg_slots: BTreeMap::new(),
                queue_key: None,
                queue_state: 0,
                role_states: BTreeMap::new(),
                merge_invites: BTreeSet::new(),
            },
        );
        self.member_party.insert(account_lo, pid);
        pid
    }

    pub fn party_for(&self, account_lo: u32) -> Option<&Party> {
        let pid = self.member_party.get(&account_lo)?;
        self.parties.get(pid)
    }

    pub fn party_for_mut(&mut self, account_lo: u32) -> Option<&mut Party> {
        let pid = *self.member_party.get(&account_lo)?;
        self.parties.get_mut(&pid)
    }

    pub fn invite_player(
        &mut self,
        inviter_lo: u32,
        target_lo: u32,
        now: u64,
    ) -> Option<PartyInvite> {
        let pid = *self.member_party.get(&inviter_lo)?;
        let party = self.parties.get_mut(&pid)?;
        if party.members.len() + party.invites.len() >= MAX_PARTY_SIZE
            || party.members.contains(&target_lo)
            || party.invites.iter().any(|i| i.target_lo == target_lo)
        {
            return None;
        }
        if party.leader() != Some(inviter_lo) && !party.members_may_invite {
            return None;
        }
        let inv = PartyInvite {
            inviter_lo,
            target_lo,
            expires_at: now.saturating_add(INVITE_TTL_SECS),
        };
        party.invites.push(inv.clone());
        Some(inv)
    }

    pub fn accept_invite(&mut self, target_lo: u32, inviter_lo: u32, now: u64) -> Option<[u64; 2]> {
        let target_pid = *self.member_party.get(&inviter_lo)?;
        {
            let party = self.parties.get_mut(&target_pid)?;
            let idx = party
                .invites
                .iter()
                .position(|i| i.target_lo == target_lo && i.expires_at > now)?;
            if party.members.len() >= MAX_PARTY_SIZE {
                return None;
            }
            party.invites.remove(idx);
        }
        self.leave_party(target_lo);
        if let Some(party) = self.parties.get_mut(&target_pid) {
            party.members.push(target_lo);
            self.member_party.insert(target_lo, target_pid);
        }
        Some(target_pid)
    }

    pub fn decline_invite(&mut self, target_lo: u32, inviter_lo: u32) -> Option<[u64; 2]> {
        let pid = *self.member_party.get(&inviter_lo)?;
        let party = self.parties.get_mut(&pid)?;
        let before = party.invites.len();
        party.invites.retain(|i| i.target_lo != target_lo);
        (party.invites.len() != before).then_some(pid)
    }

    pub fn expire_invites(&mut self, now: u64) -> Vec<[u64; 2]> {
        let mut changed = Vec::new();
        for (pid, party) in &mut self.parties {
            let before = party.invites.len();
            party.invites.retain(|i| i.expires_at > now);
            if party.invites.len() != before {
                changed.push(*pid);
            }
        }
        changed
    }

    pub fn kick_or_cancel(&mut self, actor_lo: u32, target_lo: u32) -> Option<([u64; 2], bool)> {
        let pid = *self.member_party.get(&actor_lo)?;
        let is_leader = self.parties.get(&pid)?.leader() == Some(actor_lo);
        if !is_leader || actor_lo == target_lo {
            return None;
        }
        let party = self.parties.get_mut(&pid)?;
        let inv_before = party.invites.len();
        party.invites.retain(|i| i.target_lo != target_lo);
        if party.invites.len() != inv_before {
            return Some((pid, false));
        }
        if let Some(pos) = party.members.iter().position(|&m| m == target_lo) {
            party.members.remove(pos);
            party.lfg_slots.remove(&target_lo);
            party.role_states.remove(&target_lo);
            self.member_party.remove(&target_lo);
            return Some((pid, true));
        }
        None
    }

    pub fn promote_leader(&mut self, actor_lo: u32, target_lo: u32) -> Option<[u64; 2]> {
        let pid = *self.member_party.get(&actor_lo)?;
        let party = self.parties.get_mut(&pid)?;
        if party.leader() != Some(actor_lo) {
            return None;
        }
        let pos = party.members.iter().position(|&m| m == target_lo)?;
        if pos > 0 {
            party.members.remove(pos);
            party.members.insert(0, target_lo);
        }
        Some(pid)
    }

    pub fn leave_party(&mut self, account_lo: u32) -> Option<[u64; 2]> {
        let old_pid = self.member_party.remove(&account_lo)?;
        let mut drop_party = false;
        if let Some(party) = self.parties.get_mut(&old_pid) {
            party.members.retain(|&m| m != account_lo);
            party.lfg_slots.remove(&account_lo);
            party.role_states.remove(&account_lo);
            if party.members.is_empty() {
                drop_party = true;
            }
        }
        if drop_party {
            self.parties.remove(&old_pid);
        }
        Some(old_pid)
    }

    pub fn search_listed_parties(&self) -> Vec<[u64; 2]> {
        self.parties
            .iter()
            .filter(|(_, p)| p.searching && p.listing.is_some())
            .map(|(&pid, _)| pid)
            .collect()
    }

    pub fn set_watch(&mut self, viewer_lo: u32, pids: &[[u64; 2]], watch: bool) {
        let set = self.watched_groups.entry(viewer_lo).or_default();
        for &pid in pids {
            if watch {
                set.insert(pid);
            } else {
                set.remove(&pid);
            }
        }
    }

    pub fn watchers_for(&self, pid: [u64; 2]) -> Vec<u32> {
        self.watched_groups
            .iter()
            .filter_map(|(&viewer, set)| set.contains(&pid).then_some(viewer))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lobby_presence::STATUS_ONLINE;

    #[test]
    fn party_invite_accept_expire_promote_and_leave() {
        let mut social = SocialState::default();
        let pid = social.ensure_solo_party(1, true);
        let _ = social.ensure_solo_party(2, true);

        let inv = social.invite_player(1, 2, 100).unwrap();
        assert_eq!(inv.expires_at, 125);
        assert_eq!(social.accept_invite(2, 1, 110), Some(pid));
        assert_eq!(social.party_for(1).unwrap().members, vec![1, 2]);

        // Promote member 2 to leader.
        assert_eq!(social.promote_leader(1, 2), Some(pid));
        assert_eq!(social.party_for(2).unwrap().leader(), Some(2));

        // 25s invite TTL expiration.
        let _ = social.ensure_solo_party(3, true);
        assert!(social.invite_player(2, 3, 200).is_some());
        assert_eq!(social.expire_invites(225), vec![pid]);
        assert!(social.accept_invite(3, 2, 226).is_none());
    }

    #[test]
    fn offline_status_maps_zero_and_disconnected_to_status_offline_4() {
        assert_eq!(effective_status(0, true), STATUS_OFFLINE);
        assert_eq!(effective_status(STATUS_ONLINE, false), STATUS_OFFLINE);
        assert_eq!(effective_status(STATUS_ONLINE, true), STATUS_ONLINE);
    }
}
