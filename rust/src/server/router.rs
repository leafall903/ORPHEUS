//! Table-driven `(protocol_crc, message_id)` router for post-login lobby messages.
//!
//! Replaces the legacy serial `if` waterfall in `server.rs` with an O(1)/static-table
//! typed route enum so every lobby protocol entry point is declared in one place.

use orpheus_lobby::lobby_transport::LobbyMessage;
use orpheus_macro::OpcodeEnum;
#[cfg(debug_assertions)]
use orpheus_wire::jam_codec::{Fields, Value};
#[cfg(debug_assertions)]
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(OpcodeEnum)]
#[repr(u32)]
pub enum Crcode {
    ChatOut = 0x28a2_a1cd,
    SocialOut = 0x75d3_2ae2,
    RankedOut = 0x17cc_bfb2,
    GalleryOut = 0xb688_70b8,
    ProgressionOut = 0x7f4f_46cb,
    NameQuery = 0x46dc_9706,
    Owl = 0xeb45_ad29,
    CustomGameBrowser = 0x783e_e77a,
    Game = 0xa6e5_3896,
    MatchLobbyOut = 0x8887_16d3,
    MatchMake = 0x1c6e_c712,
    OutConnect = 0x3c7e_3468,
    FriendsOut = 0xa287_df29,
    PartyOut = 0xb2ff_5a5e,
    GroupFinder = 0x9529_f0ed,
    LeaderboardOut = 0x1f8a_43dd,
    StoreQuery = 0x5217_e4cd,
    WorkshopCodes = 0x1ca9_b786,
}

#[cfg(debug_assertions)]
const fn extra_crcode_name(crc: u32) -> Option<&'static str> {
    match crc {
        0xd555_0262 => Some("Profiles"),
        0x2372_a2e8 => Some("Ranked"),
        0x2128_6b49 => Some("CustomGames"),
        0x1cfb_43cd => Some("MatchLobby"),
        0xb4f8_bc62 => Some("Queue"),
        _ => None,
    }
}
#[repr(u64)]
#[derive(OpcodeEnum, Eq, Hash, PartialEq, Copy, Clone)]
pub enum Opcode {
    Unknown = 0,
    ReqChatPost = make_opcode(Crcode::ChatOut, 21700),
    ReqChatGetMember = make_opcode(Crcode::ChatOut, 21701),

    ReqSettingsBlock78 = make_opcode(Crcode::SocialOut, 22200),
    ReqSettingsBlock108 = make_opcode(Crcode::SocialOut, 22201),
    ReqSettingsBlock10D = make_opcode(Crcode::SocialOut, 22202),
    ReqSettingsBlock120 = make_opcode(Crcode::SocialOut, 22203),
    ReqSettingsValues = make_opcode(Crcode::SocialOut, 22204),
    ReqUxState = make_opcode(Crcode::SocialOut, 22207),

    ReqCareerProfile = make_opcode(Crcode::SocialOut, 22206),
    ReqNameQuery = make_opcode(Crcode::NameQuery, 58202),
    ReqOwlLive = make_opcode(Crcode::Owl, 42600),

    ReqSeasonSeen = make_opcode(Crcode::RankedOut, 36200),

    ReqEquip = make_opcode(Crcode::GalleryOut, 24500),
    ReqItemSeen = make_opcode(Crcode::GalleryOut, 24501),

    ReqOpenBox = make_opcode(Crcode::ProgressionOut, 24201),
    ReqPurchase = make_opcode(Crcode::ProgressionOut, 24203),

    ReqCustomGameBrowserAll = make_opcode(Crcode::CustomGameBrowser, 40700),
    ReqCustomGameBrowser1 = make_opcode(Crcode::CustomGameBrowser, 40701),
    ReqCustomGameBrowser2 = make_opcode(Crcode::CustomGameBrowser, 40702),
    ReqCustomGameBrowserFilter = make_opcode(Crcode::CustomGameBrowser, 40703),

    ReqCustomGameJoinLobby = make_opcode(Crcode::MatchLobbyOut, 52900),
    ReqCustomGameLeaveLobby = make_opcode(Crcode::MatchLobbyOut, 52902),
    ReqCustomGameCreate = make_opcode(Crcode::Game, 24000),
    ReqCustomGameJoin = make_opcode(Crcode::Game, 24001),
    ReqCustomGameSaveSettings = make_opcode(Crcode::Game, 24008),
    ReqCustomGameMapSettings = make_opcode(Crcode::Game, 24009),
    ReqCustomGameModeSettings = make_opcode(Crcode::Game, 24010),
    ReqCustomGameSettingsPart3 = make_opcode(Crcode::Game, 24011),
    ReqCustomGameSettingsPart4 = make_opcode(Crcode::Game, 24012),
    ReqCustomGameLastSettingsPart = make_opcode(Crcode::Game, 24013),
    ReqCustomGameMovePlayer = make_opcode(Crcode::Game, 24017),
    ReqCustomGameRoomAction = make_opcode(Crcode::Game, 24018),
    ReqCustomGameRename = make_opcode(Crcode::Game, 24019),
    ReqCustomGameImportCode = make_opcode(Crcode::WorkshopCodes, 40809),

    ReqArcade = make_opcode(Crcode::MatchMake, 44100),
    ReqQueueCancel = make_opcode(Crcode::MatchMake, 44101),
    ReqQueueCancelAlt = make_opcode(Crcode::MatchMake, 44102),
    ReqSetRoles = make_opcode(Crcode::MatchMake, 44103),
    ReqAcceptRoleCheck = make_opcode(Crcode::MatchMake, 44104),
    ReqDeclineRoleCheck = make_opcode(Crcode::MatchMake, 44105),
    ReqPassRole = make_opcode(Crcode::MatchMake, 44106),
    ReqChangeRole = make_opcode(Crcode::MatchMake, 44107),
    ReqRoleQueueJoin = make_opcode(Crcode::MatchMake, 44110),
    ReqRoleQueueJoinPass = make_opcode(Crcode::MatchMake, 44111),

    ReqMatchLobbyAnswer = make_opcode(Crcode::MatchLobbyOut, 52903),
    ReqLeavingGame = make_opcode(Crcode::OutConnect, 21801),
    ReqLeaderboard = make_opcode(Crcode::LeaderboardOut, 39100),
    ReqStore = make_opcode(Crcode::StoreQuery, 26500),

    ReqFriendSend = make_opcode(Crcode::FriendsOut, 27000),
    ReqFriendAnswer = make_opcode(Crcode::FriendsOut, 27001),
    ReqFriendRemove = make_opcode(Crcode::FriendsOut, 27002),
    ReqWhisper = make_opcode(Crcode::FriendsOut, 27004),
    ReqPresenceStatus = make_opcode(Crcode::FriendsOut, 27011),

    ReqPartyInvite = make_opcode(Crcode::PartyOut, 22102),
    ReqPartyJoinGroup = make_opcode(Crcode::PartyOut, 22103),
    ReqPartyInviteGroup = make_opcode(Crcode::PartyOut, 22104),
    ReqPartyKick = make_opcode(Crcode::PartyOut, 22105),
    ReqPartyPromote = make_opcode(Crcode::PartyOut, 22106),
    ReqPartyLeave = make_opcode(Crcode::PartyOut, 22107),
    ReqPartyAccept = make_opcode(Crcode::PartyOut, 22108),
    ReqPartyDecline = make_opcode(Crcode::PartyOut, 22109),
    ReqPartyAcceptMerge = make_opcode(Crcode::PartyOut, 22110),
    ReqPartyDeclineMerge = make_opcode(Crcode::PartyOut, 22111),

    ReqGroupSearch = make_opcode(Crcode::GroupFinder, 52200),
    ReqGroupList = make_opcode(Crcode::GroupFinder, 52201),
    ReqGroupStop = make_opcode(Crcode::GroupFinder, 52202),
    ReqGroupSlots = make_opcode(Crcode::GroupFinder, 52203),
    ReqGroupWatch = make_opcode(Crcode::GroupFinder, 52204),
    ReqGroupUnwatch = make_opcode(Crcode::GroupFinder, 52205),
}
const fn make_opcode(crc: Crcode, id: u32) -> u64 {
    ((crc as u64) << 32) | (id as u64)
}

//DEBUG OUTPUT
#[cfg(debug_assertions)]
fn hex_bytes(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}
const MAX_DUMP_LINES: usize = 10;
const MAX_DUMP_BLOB_BYTES: usize = 16;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DumpOptions {
    pub max_lines: Option<usize>,
    pub max_blob_bytes: Option<usize>,
}

impl DumpOptions {
    pub const DEFAULT: Self = Self {
        max_lines: Some(MAX_DUMP_LINES),
        max_blob_bytes: Some(MAX_DUMP_BLOB_BYTES),
    };
}

#[cfg(debug_assertions)]
struct DumpOutput {
    lines: Vec<String>,
    options: DumpOptions,
    truncated: bool,
}

#[cfg(debug_assertions)]
impl DumpOutput {
    fn new(options: DumpOptions) -> Self {
        Self {
            lines: Vec::new(),
            options,
            truncated: false,
        }
    }

    fn push(&mut self, line: String) -> bool {
        if self
            .options
            .max_lines
            .is_some_and(|limit| self.lines.len() >= limit)
        {
            self.truncated = true;
            return false;
        }
        self.lines.push(line);
        true
    }
}

#[cfg(debug_assertions)]
fn format_blob(bytes: &[u8], max_bytes: Option<usize>) -> String {
    match max_bytes {
        Some(0) if !bytes.is_empty() => format!("Blob [{}B]: ...", bytes.len()),
        Some(limit) if bytes.len() > limit => {
            format!(
                "Blob [{}B]: {} ...",
                bytes.len(),
                hex_bytes(&bytes[..limit])
            )
        }
        _ => format!("Blob [{}B]: {}", bytes.len(), hex_bytes(bytes)),
    }
}

#[cfg(debug_assertions)]
fn dump_value_into(val: &Value, indent: usize, prefix: &str, out: &mut DumpOutput) -> bool {
    let pad = "  ".repeat(indent);
    match val {
        Value::Bool(v) => out.push(format!("{pad}{prefix}Bool: {}", *v as u8)),
        Value::Unsigned(v) => out.push(format!("{pad}{prefix}Unsigned: {v:#018x} ({v})")),
        Value::Signed(v) => out.push(format!("{pad}{prefix}Signed:   {v:#018x} ({v})")),
        Value::Float32(v) => {
            let bits = v.to_bits();
            out.push(format!("{pad}{prefix}Float32:  {bits:#010x} ({v})"))
        }
        Value::Float64(v) => {
            let bits = v.to_bits();
            out.push(format!("{pad}{prefix}Float64:  {bits:#018x} ({v})"))
        }
        Value::String(s) => out.push(format!(
            "{pad}{prefix}String \"{s}\" -> [{}]",
            hex_bytes(s.as_bytes())
        )),
        Value::Blob(b) => out.push(format!(
            "{pad}{prefix}{}",
            format_blob(b, out.options.max_blob_bytes)
        )),
        Value::Struct(sub) => {
            if !out.push(format!("{pad}{prefix}Struct {{")) {
                return false;
            }
            if !dump_fields_into(sub, indent + 1, out) {
                return false;
            }
            out.push(format!("{pad}}}"))
        }
        Value::Array(arr) => {
            if !out.push(format!("{pad}{prefix}Array [{}]:", arr.len())) {
                return false;
            }
            for (idx, item) in arr.iter().enumerate() {
                let item_prefix = format!("[{idx}]: ");
                if !dump_value_into(item, indent + 1, &item_prefix, out) {
                    return false;
                }
            }
            true
        }
    }
}

#[cfg(debug_assertions)]
fn dump_fields_into(fields: &Fields, indent: usize, out: &mut DumpOutput) -> bool {
    for (k, v) in fields {
        let field_prefix = format!("<{k:#04x}>: ");
        if !dump_value_into(v, indent, &field_prefix, out) {
            return false;
        }
    }
    true
}

#[cfg(debug_assertions)]
static DUMP_SEQ: AtomicU64 = AtomicU64::new(1);

#[cfg(debug_assertions)]
fn next_dump_seq() -> u64 {
    DUMP_SEQ.fetch_add(1, Ordering::Relaxed)
}
pub fn dump_lobby_message(msg: &LobbyMessage) {
    dump_lobby_message_with(msg, DumpOptions::DEFAULT);
}

pub fn dump_lobby_message_with((crc, id, fields): &LobbyMessage, options: DumpOptions) {
    #[cfg(not(debug_assertions))]
    let _ = (crc, id, fields, options);

    #[cfg(debug_assertions)]
    {
        let seq = next_dump_seq();
        let rawopcode = ((*crc as u64) << 32) | (*id as u64);
        if let Some(opc) = Opcode::from_value(rawopcode) {
            let name = Opcode::get_name(opc.value()).unwrap_or("Unknown");
            println!("=== [#{seq}] | {name:^25} | Fields={} ===", fields.len());
        } else {
            match Crcode::get_name(*crc).or_else(|| extra_crcode_name(*crc)) {
                Some(name) => println!(
                    "=== [#{seq}] | CRC={name} | ID={id} | Fields={} ===",
                    fields.len()
                ),
                None => println!(
                    "=== [#{seq}] | CRC={:#010x} | ID={id} | Fields={} ===",
                    *crc,
                    fields.len()
                ),
            }
        }
        let mut out = DumpOutput::new(options);
        dump_fields_into(fields, 1, &mut out);
        for line in out.lines {
            println!("{line}");
        }
        if out.truncated {
            println!("  ...");
        }
        println!("=== [#{seq}] end ===");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn stage25_lobby_routes_use_expected_groups_and_handlers() {
        assert_eq!(
            Opcode::ReqCareerProfile as u64,
            make_opcode(Crcode::SocialOut, 22206)
        );
        assert_eq!(
            Opcode::ReqSettingsValues as u64,
            make_opcode(Crcode::SocialOut, 22204)
        );
        assert_eq!(
            Opcode::ReqItemSeen as u64,
            make_opcode(Crcode::GalleryOut, 24501)
        );

        let registered: HashSet<u64> = inventory::iter::<crate::server::RouteEntry>
            .into_iter()
            .map(|entry| entry.opcode as u64)
            .collect();
        for expected in [
            Opcode::ReqCareerProfile,
            Opcode::ReqSettingsValues,
            Opcode::ReqItemSeen,
        ] {
            assert!(
                registered.contains(&(expected as u64)),
                "missing handler for {:?}",
                expected.name()
            );
        }
    }
}
