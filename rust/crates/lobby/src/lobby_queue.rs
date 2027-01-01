//! Role-queue wait times, queue entry state, and role-check builders/parsers (104319).

use crate::{
    jam_codec::{
        Fields,
        Value::{Array, Bool, Float32, Struct, Unsigned},
    },
    lobby_ranked::{DAMAGE, SUPPORT, TANK},
    lobby_transport::LobbyMessage,
};

pub const QUEUE_WAITS: u32 = 0xa149_8a6a;
pub const WAIT_TIMES: u32 = 56200;

pub const SET_ROLES: u32 = 44103;
pub const ACCEPT_ROLE_CHECK: u32 = 44104;
pub const DECLINE_ROLE_CHECK: u32 = 44105;
pub const PASS_ROLE: u32 = 44106;
pub const CHANGE_ROLE: u32 = 44107;
pub const MATCH_LOBBY_ANSWER: u32 = 52903;

pub const ROLE_DAMAGE: u8 = 1;
pub const ROLE_TANK: u8 = 2;
pub const ROLE_SUPPORT: u8 = 3;

pub const PICKING: u8 = 1;
pub const STARTING: u8 = 2;
pub const SEARCHING: u8 = 3;

pub const ANY_ROLE_ORDER: [u8; 3] = [ROLE_TANK, ROLE_DAMAGE, ROLE_SUPPORT];

const FLEX_WAIT_SECS: u64 = 45;
const TANK_WAIT_SECS: u64 = 90;
const SUPPORT_WAIT_SECS: u64 = 120;
const DAMAGE_WAIT_SECS: u64 = 420;
const DAMAGE_PASS_WAIT_SECS: u64 = 90;

pub fn role_guid(role: u8) -> Option<u64> {
    match role {
        ROLE_DAMAGE => Some(DAMAGE),
        ROLE_TANK => Some(TANK),
        ROLE_SUPPORT => Some(SUPPORT),
        _ => None,
    }
}

pub fn role_number(guid: u64) -> Option<u8> {
    match guid {
        DAMAGE => Some(ROLE_DAMAGE),
        TANK => Some(ROLE_TANK),
        SUPPORT => Some(ROLE_SUPPORT),
        _ => None,
    }
}

fn role_wait_record(
    role_or_zero: u64,
    open_for_passes: bool,
    wait_s: u64,
    pass_wait_s: u64,
) -> Fields {
    Fields::from([
        (0x00, Unsigned(role_or_zero)),
        (0x08, Unsigned(0)),
        (0x10, Unsigned(0)),
        (0x18, Unsigned(wait_s)),
        (0x20, Unsigned(pass_wait_s)),
        (0x28, Unsigned(0)),
        (0x30, Unsigned(0)),
        (0x38, Bool(false)),
        (0x39, Bool(open_for_passes)),
    ])
}

/// `QUEUE_WAITS` (`0xA1498A6A`) / `56200`: estimated role-card waits.
pub fn wait_times_56200() -> LobbyMessage {
    let roles = Array(vec![
        Struct(role_wait_record(0, false, FLEX_WAIT_SECS, 0)),
        Struct(role_wait_record(TANK, false, TANK_WAIT_SECS, 0)),
        Struct(role_wait_record(SUPPORT, false, SUPPORT_WAIT_SECS, 0)),
        Struct(role_wait_record(
            DAMAGE,
            true,
            DAMAGE_WAIT_SECS,
            DAMAGE_PASS_WAIT_SECS,
        )),
    ]);
    (
        QUEUE_WAITS,
        WAIT_TIMES,
        Fields::from([(
            0x78,
            Struct(Fields::from([(
                0x00,
                Struct(Fields::from([(0x00, roles)])),
            )])),
        )]),
    )
}

/// Party state queue entry (`20700.+0x18`).
pub fn queue_entry(key: Fields, state: u8) -> Fields {
    let roles = Array(
        ANY_ROLE_ORDER
            .iter()
            .filter_map(|&role| {
                let guid = role_guid(role)?;
                Some(Struct(role_wait_record(guid, role == ROLE_DAMAGE, 0, 0)))
            })
            .collect(),
    );
    Fields::from([
        (
            0x00,
            Struct(Fields::from([(
                0x00,
                Struct(Fields::from([(0x00, roles)])),
            )])),
        ),
        (0x18, Struct(key)),
        (0x48, Unsigned(0)),
        (0x50, Float32(0.0)),
        (0x54, Unsigned(u64::from(state))),
    ])
}

/// Party member role choice (`20700.member.+0xC8`).
pub fn role_choice(
    roles: &[u8],
    accepted: bool,
    ready: bool,
    passes: u32,
    pass_role: Option<u8>,
) -> Fields {
    let role_values = roles
        .iter()
        .map(|&r| Unsigned(u64::from(r)))
        .collect::<Vec<_>>();
    let pass_roles = pass_role
        .filter(|&r| r != 0)
        .map(|r| vec![Unsigned(u64::from(r))])
        .unwrap_or_default();
    Fields::from([
        (0x00, Unsigned(u64::from(passes))),
        (0x08, Array(role_values)),
        (0x20, Array(Vec::new())),
        (0x38, Array(pass_roles)),
        (0x50, Array(Vec::new())),
        (0x68, Bool(accepted)),
        (0x69, Bool(ready)),
    ])
}

/// Parse role numbers from `44103` (`SET_ROLES`) or `44106` (`PASS_ROLE`).
pub fn parse_role_list(fields: &Fields) -> Vec<u8> {
    let Some(Array(items)) = fields.get(&0x78) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|value| match value {
            Unsigned(n) => u8::try_from(*n).ok(),
            crate::jam_codec::Value::Signed(n) if *n >= 0 => u8::try_from(*n).ok(),
            _ => None,
        })
        .filter(|r| matches!(*r, ROLE_DAMAGE | ROLE_TANK | ROLE_SUPPORT))
        .collect()
}

/// Parse boolean accept from `52903` (`MATCH_LOBBY_ANSWER`).
pub fn parse_lobby_answer(fields: &Fields) -> bool {
    matches!(fields.get(&0x78), Some(Bool(true)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jam_codec::Value::Signed;

    #[test]
    fn wait_times_and_role_choice_encode_expected_fields() {
        let (crc, id, msg) = wait_times_56200();
        assert_eq!((crc, id), (QUEUE_WAITS, WAIT_TIMES));
        assert!(msg.contains_key(&0x78));

        let entry = queue_entry(Fields::from([(0x00, Unsigned(0x1b3))]), SEARCHING);
        assert_eq!(entry.get(&0x54), Some(&Unsigned(u64::from(SEARCHING))));

        let choice = role_choice(&[ROLE_TANK, ROLE_SUPPORT], true, true, 3, Some(ROLE_DAMAGE));
        assert_eq!(choice.get(&0x00), Some(&Unsigned(3)));
        assert_eq!(choice.get(&0x68), Some(&Bool(true)));
        assert_eq!(choice.get(&0x69), Some(&Bool(true)));
        assert_eq!(choice.get(&0x38), Some(&Array(vec![Unsigned(1)])));
    }

    #[test]
    fn parsers_filter_valid_roles_and_answer() {
        let roles = parse_role_list(&Fields::from([(
            0x78,
            Array(vec![Unsigned(1), Signed(2), Unsigned(99)]),
        )]));
        assert_eq!(roles, vec![ROLE_DAMAGE, ROLE_TANK]);
        assert!(parse_lobby_answer(&Fields::from([(0x78, Bool(true))])));
        assert!(!parse_lobby_answer(&Fields::from([(0x78, Bool(false))])));
    }
}
