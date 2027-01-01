//! Competitive Top 500 leaderboard (`39100` -> `39000`) and live rank places.

use std::{collections::HashSet, io};

use crate::{
    accounts::Profile,
    catalog::game_region_number,
    collection::Collection,
    jam_codec::{
        Fields,
        Value::{Array, Float64, Struct, Unsigned},
    },
    lobby_login::Identity,
    lobby_mode_rules::PROFILES,
    lobby_player_messages,
    lobby_queue::{ROLE_DAMAGE, ROLE_SUPPORT, ROLE_TANK},
    lobby_ranked::{
        CARD_BASE, COMPETITIVE_CTF, DAMAGE, LUCIO_CUP, LeaderboardPlaces, Queue, Ranked, SUPPORT,
        TANK, rating_of, tier, wins_of,
    },
    lobby_transport::LobbyMessage,
};

pub const LEADERBOARD_OUT: u32 = 0x1f8a_43dd;
pub const REQ_LEADERBOARD: u32 = 39100;
pub const LEADERBOARD_PAGE: u32 = 39000;

pub const TOP_LIMIT: usize = 500;
pub const RATING_NEEDED: u16 = 3000;
pub const WINS_NEEDED: u16 = 25;
const CARD_BOARD: u64 = 2;

const ALL_QUEUES: [Queue; 6] = [
    Queue::Tank,
    Queue::Damage,
    Queue::Support,
    Queue::Open,
    Queue::Ctf,
    Queue::Lucio,
];

/// Whether `profile` qualifies for Top 500 in `queue`.
pub fn on_board(profile: &Profile, queue: Queue) -> io::Result<bool> {
    Ok(profile.sms_protect
        && rating_of(profile, queue)?.is_some_and(|r| r >= RATING_NEEDED)
        && wins_of(profile, queue)? >= WINS_NEEDED)
}

/// Compute `me`'s Top 500 place (1..=500) per queue in `me.game_region`.
pub fn leaderboard_places(
    me: &Profile,
    me_account_lo: u32,
    players: &[(u32, &Profile)],
) -> io::Result<LeaderboardPlaces> {
    let my_region = game_region_number(&me.game_region);
    let mut places = LeaderboardPlaces::new();
    for queue in ALL_QUEUES {
        let mut board: Vec<(u16, u32)> = Vec::new();
        for &(account_lo, profile) in players {
            if game_region_number(&profile.game_region) != my_region {
                continue;
            }
            if on_board(profile, queue)? {
                if let Some(rating) = rating_of(profile, queue)? {
                    board.push((rating, account_lo));
                }
            }
        }
        board.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        if let Some((idx, _)) = board
            .into_iter()
            .take(TOP_LIMIT)
            .enumerate()
            .find(|(_, (_, acc))| *acc == me_account_lo)
        {
            places.insert(queue, (idx + 1) as u16);
        }
    }
    Ok(places)
}

#[derive(Clone, Copy, Debug)]
struct Filters {
    card: Option<u64>,
    season: u64,
    role: u8,
    region: u64,
    friends_only: bool,
}

impl Filters {
    fn from_key(key: u64) -> Self {
        if ((key >> 40) & 0xff) == CARD_BOARD {
            return Self {
                card: Some(CARD_BASE | (key & 0xffff_ffff)),
                season: 0,
                role: 0,
                region: (key >> 48) & 0xff,
                friends_only: false,
            };
        }
        let friends_only = ((key >> 32) & 0xffff) != 0;
        let region = if friends_only {
            0
        } else {
            (key >> 48) & 0xffff
        };
        Self {
            card: None,
            season: key & 0xffff,
            role: ((key >> 24) & 0xff) as u8,
            region,
            friends_only,
        }
    }
}

fn role_guid_for_filter(role: u8) -> Option<u64> {
    match role {
        ROLE_DAMAGE => Some(DAMAGE),
        ROLE_TANK => Some(TANK),
        ROLE_SUPPORT => Some(SUPPORT),
        _ => None,
    }
}

fn boards_for(filters: Filters, ranked: &Ranked, me: &Profile) -> Vec<(u64, u64)> {
    let season = ranked.season(me);
    if let Some(card) = filters.card {
        if season.open_card == Some(card) || card == COMPETITIVE_CTF || card == LUCIO_CUP {
            return vec![(card, 0)];
        }
        return Vec::new();
    }
    if filters.season != season.number {
        return Vec::new();
    }
    if !season.has_roles() {
        return vec![(season.card, 0)];
    }
    if let Some(guid) = role_guid_for_filter(filters.role) {
        return vec![(season.card, guid)];
    }
    vec![
        (season.card, DAMAGE),
        (season.card, TANK),
        (season.card, SUPPORT),
    ]
}

fn read_u64(fields: &Fields, offset: u32) -> u64 {
    match fields.get(&offset) {
        Some(Unsigned(v)) => *v,
        Some(crate::jam_codec::Value::Signed(v)) if *v >= 0 => *v as u64,
        _ => 0,
    }
}

/// Build `PROFILES (0xD5550262) / 39000` in response to `LEADERBOARD_OUT / 39100`.
#[allow(clippy::too_many_arguments)]
pub fn leaderboard_page(
    request: &Fields,
    ranked: &Ranked,
    collection: &Collection,
    me_name: &str,
    me_profile: &Profile,
    players: &[(&str, &Profile, Identity)],
    friends_lower: &HashSet<String>,
    wall_time: u64,
) -> io::Result<LobbyMessage> {
    let inner = match request.get(&0x78) {
        Some(Struct(map)) => map,
        _ => request,
    };
    let key = read_u64(inner, 0x00);
    let page = read_u64(inner, 0x08);
    let filters = Filters::from_key(key);
    let season = ranked.season(me_profile);

    let mut best: Vec<(&str, u16, u64, u64, &Profile, Identity)> = Vec::new();
    for (card, role_guid) in boards_for(filters, ranked, me_profile) {
        let Some(queue) = season.queue(card, role_guid) else {
            continue;
        };
        for &(name, profile, identity) in players {
            if filters.friends_only
                && !name.eq_ignore_ascii_case(me_name)
                && !friends_lower.contains(&name.to_ascii_lowercase())
            {
                continue;
            }
            if filters.region != 0
                && u64::from(game_region_number(&profile.game_region)) != filters.region
            {
                continue;
            }
            if !on_board(profile, queue)? {
                continue;
            }
            let Some(rating) = rating_of(profile, queue)? else {
                continue;
            };
            if let Some(existing) = best.iter_mut().find(|row| row.0.eq_ignore_ascii_case(name)) {
                if rating > existing.1 {
                    *existing = (name, rating, card, role_guid, profile, identity);
                }
            } else {
                best.push((name, rating, card, role_guid, profile, identity));
            }
        }
    }

    best.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));

    let entries = best
        .into_iter()
        .take(TOP_LIMIT)
        .enumerate()
        .map(
            |(idx, (_name, rating, card, role_guid, profile, identity))| {
                let place = (idx + 1) as u64;
                let frame = collection.portrait_frame(profile);
                let mut summary =
                    lobby_player_messages::summary(profile, identity, frame, wall_time);
                let mut entry = match summary.remove(&0x88) {
                    Some(Struct(fields)) => fields,
                    _ => Fields::new(),
                };
                entry.insert(
                    0x68,
                    Struct(Fields::from([
                        (0x00, Unsigned(card)),
                        (0x08, Unsigned(role_guid)),
                        (0x10, Unsigned(u64::from(rating))),
                        (0x12, Unsigned(place)),
                        (0x14, Unsigned(u64::from(tier(rating)))),
                        (0x15, Unsigned(0)),
                        (0x16, crate::jam_codec::Value::Bool(true)),
                    ])),
                );
                entry.insert(0xb8, Float64(f64::from(rating)));
                Struct(entry)
            },
        )
        .collect();

    Ok((
        PROFILES,
        LEADERBOARD_PAGE,
        Fields::from([(
            0x78,
            Struct(Fields::from([
                (0x00, Array(entries)),
                (
                    0x18,
                    Struct(Fields::from([
                        (0x00, Unsigned(key)),
                        (0x08, Unsigned(page)),
                    ])),
                ),
            ])),
        )]),
    ))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn qualifies_and_ranks_top_500_places() {
        let mut p1 = Profile {
            sms_protect: true,
            game_region: "europe".into(),
            ..Profile::default()
        };
        p1.ratings.insert("tank".into(), json!(3500));
        p1.wins.insert("tank".into(), json!(30));
        p1.matches.insert("tank".into(), json!(40));

        let mut p2 = p1.clone();
        p2.ratings.insert("tank".into(), json!(3900));

        assert!(on_board(&p1, Queue::Tank).unwrap());
        let places = leaderboard_places(&p1, 1, &[(1, &p1), (2, &p2)]).unwrap();
        assert_eq!(places.get(&Queue::Tank), Some(&2));
    }
}
