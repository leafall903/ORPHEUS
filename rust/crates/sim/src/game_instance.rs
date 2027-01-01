//! Match entry and roster messages shared by team modes and free-for-all.

use crate::game_messages::encode;
use crate::jam_codec::{
    Fields, Schemas,
    Value::{Array, Bool, String, Struct, Unsigned},
};
use crate::world::{MAX_PAYLOAD, frame};
use crate::{game_content::GameMap, game_messages::Message, room_primitives::SPECTATOR_TEAM};

pub const RETAIL_QUANTA: u32 = 16_000;
pub const TOURNAMENT_QUANTA: u32 = 7_000;
pub const PARTICIPANTS: usize = 24;
pub const FREE_FOR_ALL_TEAM: u8 = 4;
pub const PLAYER_CARD_MESSAGE: u32 = 20308;
pub const NEW_PLAYERS_PER_TICK: usize = 3;

/// Membership of the admitted player roster, independent of spawned bodies.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TeamMemberCounts([u32; FREE_FOR_ALL_TEAM as usize + 1]);

impl TeamMemberCounts {
    pub fn from_teams(free_for_all: bool, teams: impl IntoIterator<Item = u8>) -> Self {
        let mut counts = [0_u32; FREE_FOR_ALL_TEAM as usize + 1];
        for team in teams {
            let slot = if free_for_all {
                FREE_FOR_ALL_TEAM
            } else {
                team
            };
            if let Some(count) = counts.get_mut(usize::from(slot)) {
                *count = count.saturating_add(1);
            }
        }
        Self(counts)
    }

    pub fn count(self, team: u8) -> Option<u32> {
        self.0.get(usize::from(team)).copied()
    }
}

pub struct Member<'a> {
    pub entity: u32,
    pub name: &'a str,
    pub team: u8,
    pub gone: bool,
    pub ranked: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SeatedBot<'a> {
    pub slot: u8,
    pub controller: u32,
    pub name: &'a str,
    pub team: u8,
}

pub struct Instance<'a> {
    pub map: &'a GameMap,
    pub members: &'a [Member<'a>],
    pub bots: &'a [SeatedBot<'a>],
}

impl Instance<'_> {
    fn roster(&self, viewer: u32) -> Fields {
        let playing = || self.members.iter().filter(|member| !member.gone);
        let mut records: Vec<_> = playing()
            .map(|member| Struct(Fields::from([(0x50, String(member.name.into()))])))
            .collect();
        let player_count = records.len();
        let mut seated: Vec<_> = if self.map.free_for_all {
            Vec::new()
        } else {
            self.bots
                .iter()
                .copied()
                .filter(|bot| usize::from(bot.slot) >= player_count)
                .collect()
        };
        seated.sort_by_key(|bot| bot.slot);
        for bot in &seated {
            let seat = usize::from(bot.slot);
            if seat >= records.len() {
                records.resize_with(seat, || Struct(Fields::new()));
                records.push(Struct(Fields::from([(0x50, String(bot.name.into()))])));
            }
        }
        let team = |number, size| {
            // Only active match-roster players occupy team Tab scoreboard slots.
            // Ambient map-spawner bots keep their seat display names in `records`
            // above (for killfeed and overhead nameplates) without inflating Tab.
            let slots: Vec<_> = playing()
                .filter(|member| {
                    member.team != SPECTATOR_TEAM
                        && (self.map.free_for_all || member.team == number)
                })
                .map(|member| entity(member.entity))
                .collect();
            Struct(Fields::from([
                (0x18, Array(slots)),
                (0x60, Unsigned(u64::from(number))),
                (0x61, Unsigned(u64::from(size))),
            ]))
        };
        let capacity = |team| self.map.team_sizes.get(team).copied().unwrap_or(0);
        let teams = if self.map.free_for_all {
            vec![team(FREE_FOR_ALL_TEAM, capacity(0))]
        } else {
            vec![team(0, capacity(0)), team(1, capacity(1))]
        };
        let mut roster = Fields::from([
            (0, Struct(Fields::from([(0, Array(records))]))),
            (0xb0, Unsigned(self.map.mode_guid)),
            (0xc0, Array(teams)),
            (0xd8, Array(vec![entity(viewer)])),
        ]);
        if self.map.preset_guid != 0 {
            roster.insert(0xa8, Unsigned(self.map.preset_guid));
        }
        Fields::from([(
            0,
            Struct(Fields::from([
                (0, Struct(roster)),
                (0x274, Unsigned(PARTICIPANTS as u64)),
            ])),
        )])
    }

    pub fn load(&self, viewer: u32, quanta: u32) -> Message {
        // A competitive roster keeps its instance type after a ranked player leaves.
        let ranked = self.members.iter().any(|member| member.ranked);
        Message {
            id: 20300,
            fields: Fields::from([
                (0x78, Unsigned(if ranked { 9 } else { 1 })),
                (0x80, Struct(self.roster(viewer))),
                (0x4a8, Unsigned(self.map.map_guid)),
                (0x500, Unsigned(u64::from(quanta))),
                (
                    0x508,
                    Struct(Fields::from([(0, Unsigned(1)), (8, Unsigned(1))])),
                ),
            ]),
        }
    }

    pub fn update(&self, viewer: u32) -> Message {
        Message {
            id: 20301,
            fields: Fields::from([(0x78, Struct(self.roster(viewer)))]),
        }
    }
}

/// Framed single-reliable payload length of a roster message, in bytes.
/// A message that cannot be encoded or framed reports [`usize::MAX`] so the
/// caller treats it as over budget and surfaces its existing hard failure.
fn framed_len(schemas: &Schemas, message: &Message) -> usize {
    match encode(schemas, message.id, &message.fields) {
        Ok(bytes) => {
            frame(u32::MAX, u32::MAX, &[(0, bytes)], &[], &[]).map_or(usize::MAX, |p| p.len())
        }
        Err(err) => {
            orpheus_core::log_warn!(
                "game_instance",
                "failed to encode roster message {}: {err}",
                message.id
            );
            usize::MAX
        }
    }
}

/// Borrowed prefix of `name` of at most `ceiling` bytes, never splitting a
/// UTF-8 char (no allocation for the binary-search probes).
fn truncate_to(name: &str, ceiling: usize) -> &str {
    if name.len() <= ceiling {
        return name;
    }
    let mut end = ceiling;
    while end > 0 && !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

/// Return the shared bot roster message as-is when it fits the game datagram
/// budget, otherwise with the largest common display-name byte ceiling that
/// makes it fit.
///
/// The full framed payload (all bot names intact) is measured with the real
/// `schemas` and `frame`. When it already fits, that byte-identical message is
/// returned. Otherwise `bots` whose names exceed a binary-searched ceiling are
/// truncated to a UTF-8 boundary; every slot, team, controller, human name, and
/// any bot name already at or below the ceiling is left untouched. The search
/// yields the maximum fitting ceiling so a roster that can be shown stays as
/// full as possible. If no ceiling fits (bot names already emptied and still
/// over budget), the untruncated message is returned unchanged so the caller
/// raises its existing irreducible over-budget failure. The caller must use the
/// returned message for validation, the initial send, and every retry so all
/// three agree on the same bounded result.
pub fn roster_fitting_budget(
    schemas: &Schemas,
    bots: &[SeatedBot<'_>],
    build: impl Fn(&[SeatedBot<'_>]) -> Message,
) -> Message {
    let full = build(bots);
    if framed_len(schemas, &full) <= MAX_PAYLOAD {
        return full;
    }
    let highest = bots.iter().map(|bot| bot.name.len()).max().unwrap_or(0);
    let mut best: Option<Message> = None;
    let mut low = 0usize;
    let mut high = highest;
    while low <= high {
        let ceiling = low + (high - low) / 2;
        let truncated: Vec<SeatedBot<'_>> = bots
            .iter()
            .map(|bot| SeatedBot {
                slot: bot.slot,
                controller: bot.controller,
                name: truncate_to(bot.name, ceiling),
                team: bot.team,
            })
            .collect();
        let message = build(&truncated);
        if framed_len(schemas, &message) <= MAX_PAYLOAD {
            best = Some(message);
            if ceiling == high {
                break;
            }
            low = ceiling + 1;
        } else if ceiling == 0 {
            break;
        } else {
            high = ceiling - 1;
        }
    }
    best.unwrap_or(full)
}

pub fn ownership(viewer: u32) -> Message {
    Message {
        id: 20302,
        fields: Fields::from([
            (0x78, entity(viewer)),
            (0x7c, Bool(false)),
            (0x80, Unsigned(0)),
        ]),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlayerCardNotice {
    CardOnly,
    Joined,
    Spectating,
    Left,
}

/// Build an in-game `20308` (`ClientInPlayerCard`) reliable message for TAB cards,
/// hidden Practice Range bot identities, and join/spectate/leave chat notices.
pub fn player_card_message(
    account: [u64; 2],
    level: u32,
    name: &str,
    notice: PlayerCardNotice,
) -> Message {
    let id_pair = Array(vec![Unsigned(account[0]), Unsigned(account[1])]);
    let card = Struct(Fields::from([
        (0x0, id_pair.clone()),
        (0x10, id_pair),
        (0x38, Unsigned(u64::from(level))),
        (0x40, String(name.into())),
    ]));
    let fields = match notice {
        PlayerCardNotice::CardOnly => Fields::from([(0x78, Bool(false)), (0x80, card)]),
        PlayerCardNotice::Joined => Fields::from([
            (0x78, Bool(true)),
            (0x79, Bool(true)),
            (0x7a, Bool(true)),
            (0x7b, Bool(true)),
            (0x80, card),
        ]),
        PlayerCardNotice::Spectating => Fields::from([
            (0x78, Bool(true)),
            (0x79, Bool(true)),
            (0x7a, Bool(false)),
            (0x7b, Bool(true)),
            (0x80, card),
        ]),
        PlayerCardNotice::Left => Fields::from([
            (0x78, Bool(true)),
            (0x79, Bool(false)),
            (0x7a, Bool(false)),
            (0x7b, Bool(true)),
            (0x80, card),
        ]),
    };
    Message {
        id: PLAYER_CARD_MESSAGE,
        fields,
    }
}

fn entity(id: u32) -> crate::jam_codec::Value {
    Struct(Fields::from([(0, Unsigned(u64::from(id)))]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn members() -> [Member<'static>; 3] {
        [
            Member {
                entity: 0x1000,
                name: "Blue",
                team: 0,
                gone: false,
                ranked: false,
            },
            Member {
                entity: 0x2000,
                name: "Retired",
                team: 1,
                gone: true,
                ranked: true,
            },
            Member {
                entity: 0x3000,
                name: "Red",
                team: 1,
                gone: false,
                ranked: false,
            },
        ]
    }

    #[test]
    fn instance_preserves_ranked_type_after_a_member_leaves() {
        let members = members();
        let map = GameMap::practice_range();
        let instance = Instance {
            map: &map,
            members: &members,
            bots: &[],
        };
        let initial = instance.load(members[0].entity, TOURNAMENT_QUANTA);
        assert_eq!(initial.fields[&0x78], Unsigned(9));
        assert_eq!(initial.fields[&0x500], Unsigned(7000));
        assert_eq!(
            instance.update(members[0].entity).fields[&0x78],
            initial.fields[&0x80]
        );
        let active_only = Instance {
            members: &members[..1],
            ..instance
        };
        assert_eq!(
            active_only.load(members[0].entity, RETAIL_QUANTA).fields[&0x78],
            Unsigned(1)
        );
    }

    #[test]
    fn instance_roster_seats_bots_in_team_slots_without_changing_team_sizes() {
        let members = members();
        let map = GameMap::practice_range();
        let bots = [
            SeatedBot {
                slot: 2,
                controller: 0xa000_8200,
                name: "Training Bot",
                team: 1,
            },
            SeatedBot {
                slot: 4,
                controller: 0xa000_8400,
                name: "Ally Bot",
                team: 0,
            },
        ];
        let instance = Instance {
            map: &map,
            members: &members[..1],
            bots: &bots,
        };
        let load = instance.load(members[0].entity, RETAIL_QUANTA);
        let Struct(outer) = &load.fields[&0x80] else {
            panic!("missing outer roster struct");
        };
        let Struct(inner) = &outer[&0] else {
            panic!("missing inner roster struct");
        };
        let Struct(roster) = &inner[&0] else {
            panic!("missing roster");
        };
        let Struct(record_box) = &roster[&0] else {
            panic!("missing records");
        };
        let Array(records) = &record_box[&0] else {
            panic!("missing record array");
        };
        assert_eq!(records.len(), 5);
        assert_eq!(
            records[0],
            Struct(Fields::from([(0x50, String("Blue".into()))]))
        );
        assert_eq!(records[1], Struct(Fields::new()));
        assert_eq!(
            records[2],
            Struct(Fields::from([(0x50, String("Training Bot".into()))]))
        );
        assert_eq!(records[3], Struct(Fields::new()));
        assert_eq!(
            records[4],
            Struct(Fields::from([(0x50, String("Ally Bot".into()))]))
        );

        let Array(teams) = &roster[&0xc0] else {
            panic!("missing teams");
        };
        let Struct(team0) = &teams[0] else {
            panic!("missing team 0");
        };
        let Struct(team1) = &teams[1] else {
            panic!("missing team 1");
        };
        assert_eq!(team0[&0x18], Array(vec![entity(members[0].entity)]));
        assert_eq!(team0[&0x61], Unsigned(1));
        assert_eq!(team1[&0x18], Array(Vec::new()));
        assert_eq!(team1[&0x61], Unsigned(0));

        let ffa_map = GameMap {
            free_for_all: true,
            team_sizes: vec![8],
            ..GameMap::practice_range()
        };
        let ffa = Instance {
            map: &ffa_map,
            members: &members[..1],
            bots: &bots,
        };
        let ffa_load = ffa.load(members[0].entity, RETAIL_QUANTA);
        let Struct(ffa_outer) = &ffa_load.fields[&0x80] else {
            panic!();
        };
        let Struct(ffa_inner) = &ffa_outer[&0] else {
            panic!();
        };
        let Struct(ffa_roster) = &ffa_inner[&0] else {
            panic!();
        };
        let Struct(ffa_record_box) = &ffa_roster[&0] else {
            panic!();
        };
        assert_eq!(
            ffa_record_box[&0],
            Array(vec![Struct(Fields::from([(0x50, String("Blue".into()))]))])
        );
    }

    #[test]
    #[ignore = "tier:t3a-runtime: requires the separately prepared 104319 game schemas"]
    fn map_load_and_roster_updates_match_python_for_teams_and_free_for_all() {
        use crate::{game_messages::encode, jam_codec::Schemas};
        use sha2::{Digest, Sha256};

        let root = crate::test_support::runtime::shared_runtime_104319()
            .root_dir()
            .to_path_buf();
        let schemas = Schemas::load(root.join("data/game_schemas_174.json")).unwrap();
        let members = members();
        let practice_range = GameMap::practice_range();
        let free_for_all = GameMap {
            map_guid: 12,
            mode_guid: 34,
            team_sizes: vec![8],
            free_for_all: true,
            ..GameMap::practice_range()
        };
        let cases = [
            (
                Instance {
                    map: &practice_range,
                    members: &members,
                    bots: &[],
                },
                [
                    (
                        513,
                        &[
                            "96c8620fdd4430e82bdf363c9f1d07dd405581ad7ffd68bda00e13926a9374c3",
                            "0c0ce0a50ff4842f5a7d24169180a873cc15d5e3270f704debb6e1780a3356f0",
                        ][..],
                    ),
                    (
                        438,
                        &[
                            "8b2d19c3c9379c478ce04590af1633e8882ddde0fe26ced16112d1a5dcb62ee9",
                            "731e5b4277f2ffc89732e53cd7436ac6dd0f2ca90c2eb8db61ac17ca9b52649a",
                        ][..],
                    ),
                ],
            ),
            (
                Instance {
                    map: &free_for_all,
                    members: &members,
                    bots: &[],
                },
                [
                    (
                        494,
                        &[
                            "4dbcdc55773344208c6cb95ea98d4d8efda57add102a373e4314b4547babe923",
                            "3ac52b123a7c0f77bb31ad8810b3d15bf014019485525b2aea7b6d1445dce68a",
                        ][..],
                    ),
                    (
                        419,
                        &[
                            "59330c72bf73f50b987fe7fe59cb4607e486f4582add1704cec5f035df24c0bf",
                            "24988e635130ddf16ed68312d21f79ccab39d514e43e04d39f75ea256a1f2102",
                        ][..],
                    ),
                ],
            ),
        ];
        for (instance, expected) in cases {
            let messages = [
                instance.load(members[0].entity, RETAIL_QUANTA),
                instance.update(members[2].entity),
            ];
            for (message, (length, digests)) in messages.into_iter().zip(expected) {
                let encoded = encode(&schemas, message.id, &message.fields).unwrap();
                assert_eq!(encoded.as_bytes().len(), length);
                let actual = format!("{:x}", Sha256::digest(encoded.as_bytes()));
                assert!(
                    digests.contains(&actual.as_str()),
                    "unexpected instance digest for len {length}: {actual}"
                );
            }
        }
    }

    #[test]
    fn player_card_message_encodes_all_20308_notice_variants() {
        let card_only = player_card_message([1, 2], 25, "Bot#0001", PlayerCardNotice::CardOnly);
        assert_eq!(card_only.id, 20308);
        assert_eq!(card_only.fields.get(&0x78), Some(&Bool(false)));
        assert!(!card_only.fields.contains_key(&0x79));

        let joined = player_card_message([1, 2], 25, "Alice#1", PlayerCardNotice::Joined);
        assert_eq!(joined.fields.get(&0x78), Some(&Bool(true)));
        assert_eq!(joined.fields.get(&0x79), Some(&Bool(true)));
        assert_eq!(joined.fields.get(&0x7a), Some(&Bool(true)));

        let spec = player_card_message([1, 2], 25, "Bob#2", PlayerCardNotice::Spectating);
        assert_eq!(spec.fields.get(&0x79), Some(&Bool(true)));
        assert_eq!(spec.fields.get(&0x7a), Some(&Bool(false)));

        let left = player_card_message([1, 2], 25, "Bob#2", PlayerCardNotice::Left);
        assert_eq!(left.fields.get(&0x79), Some(&Bool(false)));
    }
}
