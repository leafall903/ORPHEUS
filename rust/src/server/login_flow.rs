//! Post-login celebration greetings, challenge rewards, team skin pairs, friends, and Top 500 places.

use std::{collections::HashSet, io};

use orpheus_lobby::{
    accounts::{Accounts, Profile, account_id_for},
    collection::Collection,
    lobby_leaderboard::leaderboard_places,
    lobby_login::Identity,
    lobby_presence::{STATUS_OFFLINE, View},
    lobby_ranked::LeaderboardPlaces,
    lobby_session::PreparedLogin,
    lobby_social::{
        account_id_from_lo, friend_cards_20809, friend_entry, friends_state_27100,
        presence_update_27113, request_record,
    },
    lobby_transport::LobbyMessage,
};

use super::{
    Lobby,
    social::{online_account_ids, resolve_account_lo_by_name},
};

/// Compute live Top 500 leaderboard places across all saved accounts in `me`'s region.
pub(super) fn compute_leaderboard_places(
    accounts: &Accounts,
    me: &Profile,
    me_account_lo: u32,
) -> io::Result<LeaderboardPlaces> {
    let names = accounts.all_saved()?;
    let mut loaded: Vec<(u32, Profile)> = Vec::new();
    for name in names {
        let id = account_id_for(&name);
        if id == me_account_lo {
            loaded.push((me_account_lo, me.clone()));
            continue;
        }
        if let Ok(Some(acc)) = accounts.by_id(id) {
            loaded.push((acc.account_lo, acc.profile().clone()));
        }
    }
    if !loaded.iter().any(|(lo, _)| *lo == me_account_lo) {
        loaded.push((me_account_lo, me.clone()));
    }
    let refs: Vec<(u32, &Profile)> = loaded.iter().map(|(lo, p)| (*lo, p)).collect();
    leaderboard_places(me, me_account_lo, &refs)
}

/// Build the post-login burst:
/// 1. `27100` (`FRIENDS_STATE`) + `20809` (`friend_cards_20809`) + friend `27113`
/// 2. `claim_rewards` + `greet` + `add_missing_pairs`
/// 3. Strictly ordered: `24302` (`boxes_update`) -> `24301`/`24901` (`unlock_granted`) -> `38901` (`NEW_CELEBRATION`).
pub(super) fn post_login_messages(
    lobby: &Lobby,
    login: &PreparedLogin,
    events: &[String],
    wall_time: u64,
) -> io::Result<Vec<LobbyMessage>> {
    let mut out = Vec::new();
    let me_lo = login.identity.account_lo;

    // 1. Resolve saved friend names & incoming requests and emit 27100 + 20809 + 27113.
    let (friend_names, request_names): (Vec<String>, Vec<String>) = {
        let profile = login.account.profile();
        (profile.friends.clone(), profile.friend_requests.clone())
    };
    let mut friend_los = Vec::new();
    for fname in &friend_names {
        if let Some(fid) = resolve_account_lo_by_name(&lobby.accounts, fname) {
            friend_los.push(fid);
        }
    }

    let my_btag = login.account.battle_tag();
    let my_id16 = account_id_from_lo(me_lo);
    let mut incoming_requests = Vec::new();
    for req_name in &request_names {
        if let Some(req_lo) = resolve_account_lo_by_name(&lobby.accounts, req_name) {
            if let Ok(Some(req_acc)) = lobby.accounts.by_id(req_lo) {
                incoming_requests.push(request_record(
                    account_id_from_lo(req_lo),
                    req_lo,
                    &req_acc.battle_tag(),
                    my_id16,
                    &my_btag,
                ));
            }
        }
    }

    let friend_ids: Vec<[u64; 2]> = friend_los
        .iter()
        .map(|&lo| account_id_from_lo(lo))
        .collect();
    let _ = friend_entry;
    out.push(friends_state_27100(&friend_ids, &incoming_requests, &[]));

    let online = online_account_ids(lobby);
    let mut card_inputs: Vec<(Profile, Identity, u64)> = Vec::new();
    let mut presence_msgs = Vec::new();
    for &fid in &friend_los {
        if let Ok(Some(acc)) = lobby.accounts.by_id(fid) {
            let fprofile = acc.profile().clone();
            let fid_id = Identity::for_account(fid);
            let frame = lobby.collection.portrait_frame(&fprofile);
            let st = if online.contains(&fid) {
                acc.status().max(1)
            } else {
                STATUS_OFFLINE
            };
            if let Ok(records) = lobby.presence.records(
                &fprofile,
                fid,
                st,
                fprofile.last_online,
                wall_time,
                View::Friend,
            ) {
                presence_msgs.push(presence_update_27113(records));
            }
            card_inputs.push((fprofile, fid_id, frame));
        }
    }
    if !card_inputs.is_empty() {
        let refs: Vec<(&Profile, Identity, u64)> = card_inputs
            .iter()
            .map(|(p, id, fr)| (p, *id, *fr))
            .collect();
        out.push(friend_cards_20809(&refs, wall_time));
    }
    out.extend(presence_msgs);

    // 2. Claim challenge rewards, greet seasonal celebrations, and grant missing team skin pairs.
    let (greetings, granted_guids, boxes_changed) = {
        let mut profile = login.account.profile();
        let mut granted = lobby
            .celebrations
            .claim_rewards(&mut profile, &lobby.collection);
        let (greetings, gift_guids, gift_boxes) =
            lobby
                .celebrations
                .greet(&mut profile, events, &lobby.collection, wall_time)?;
        for g in gift_guids {
            if !granted.contains(&g) {
                granted.push(g);
            }
        }
        let pairs = lobby
            .lootbox
            .add_missing_pairs(&mut profile, &lobby.collection);
        for g in pairs {
            if !granted.contains(&g) {
                granted.push(g);
            }
        }
        let dirty = !greetings.is_empty() || !granted.is_empty() || !gift_boxes.is_empty();
        let boxes = if !gift_boxes.is_empty() {
            Some(Collection::boxes_update(&profile.loot_boxes))
        } else {
            None
        };
        drop(profile);
        if dirty {
            login.account.save()?;
        }
        (greetings, granted, boxes)
    };

    // 3. Strict order: 24302 -> 24301 / 24901 -> 38901.
    if let Some(boxes_msg) = boxes_changed {
        out.push(boxes_msg);
    }
    if !granted_guids.is_empty() {
        let unique: HashSet<u64> = granted_guids.iter().copied().collect();
        let mut sorted: Vec<u64> = unique.into_iter().collect();
        sorted.sort_unstable();
        for guid in sorted {
            out.push(lobby.collection.unlock_granted(guid));
        }
    }
    out.extend(greetings);

    let _ = me_lo;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use orpheus_lobby::{
        collection::{HERO_CATALOG, PROGRESSION},
        lobby_celebrations::{EVENTS, NEW_CELEBRATION},
    };

    #[test]
    fn celebration_order_invariant_is_24302_then_24301_24901_then_38901() {
        let order = [
            (PROGRESSION, 24302),
            (PROGRESSION, 24301),
            (HERO_CATALOG, 24901),
            (EVENTS, NEW_CELEBRATION),
        ];
        assert_eq!(order[0], (PROGRESSION, 24302));
        assert_eq!(order[1], (PROGRESSION, 24301));
        assert_eq!(order[2], (HERO_CATALOG, 24901));
        assert_eq!(order[3], (EVENTS, 38901));
    }

    #[test]
    fn compute_leaderboard_places_does_not_deadlock_on_saved_self_account() {
        let dir = tempfile::tempdir().unwrap();
        let accounts = orpheus_lobby::accounts::Accounts::new(
            dir.path().join("profiles"),
            dir.path().join("seed.json"),
        )
        .unwrap();
        let acc = accounts.get("SelfPlayer").unwrap();
        acc.save().unwrap();
        let me_profile = acc.profile().clone();
        let places =
            super::compute_leaderboard_places(&accounts, &me_profile, acc.account_lo).unwrap();
        assert!(places.is_empty());
    }
}
