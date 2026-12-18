//! Non-custom match leave/connect/disconnect lobby protocol (`53000`, `53003`, `52902`, `21801`, `53002`).

use crate::{
    jam_codec::{
        Fields,
        Value::{self, Array, Bool, Signed, Struct, Unsigned},
        id16,
    },
    lobby_transport::LobbyMessage,
    match_handoff::MATCH_LOBBY,
};

pub const OUT_CONNECT: u32 = 0x3c7e_3468;
pub const REQ_LEAVING_GAME: u32 = 21801;
pub const MATCH_LOBBY_OUT: u32 = 0x8887_16d3;
pub const REQ_LEAVE_MATCH_LOBBY: u32 = 52902;

const CONNECTED: u32 = 53000;
const ROSTER: u32 = 53002;
const DISCONNECTED: u32 = 53003;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LeaveMatchLobbyRequest {
    pub match_lobby_id: [u64; 2],
    pub as_group: bool,
    pub cancel_wait: bool,
}

fn read_id16(value: &Value) -> Option<[u64; 2]> {
    let Value::Struct(fields) = value else {
        return None;
    };
    match (fields.get(&0), fields.get(&8)) {
        (Some(Unsigned(a)), Some(Unsigned(b))) => Some([*a, *b]),
        _ => None,
    }
}

pub fn parse_leave_match_lobby(m: &LobbyMessage) -> Option<LeaveMatchLobbyRequest> {
    if m.0 != MATCH_LOBBY_OUT || m.1 != REQ_LEAVE_MATCH_LOBBY {
        return None;
    }
    let match_lobby_id = m.2.get(&0x78).and_then(read_id16).unwrap_or([0, 0]);
    let as_group = matches!(m.2.get(&0x88), Some(Bool(true)));
    let cancel_wait = matches!(m.2.get(&0x89), Some(Bool(true)));
    Some(LeaveMatchLobbyRequest {
        match_lobby_id,
        as_group,
        cancel_wait,
    })
}

/// Non-custom match connect notification (`53000` with `LOBBY_TYPE = 0` and no queue key
/// so the client clears the lobby on its own `52902`).
pub fn match_connected(match_lobby_id: [u64; 2]) -> LobbyMessage {
    (
        MATCH_LOBBY,
        CONNECTED,
        Fields::from([
            (
                0x78,
                Struct(Fields::from([
                    (0x30, Struct(id16(match_lobby_id[0], match_lobby_id[1]))),
                    (0x60, Unsigned(0)),
                ])),
            ),
            (0xe0, Bool(false)),
            (0xe8, Unsigned(0)),
        ]),
    )
}

/// Non-custom match disconnect notification (`53003` with reason `0`).
pub fn match_disconnected(match_lobby_id: [u64; 2]) -> LobbyMessage {
    (
        MATCH_LOBBY,
        DISCONNECTED,
        Fields::from([
            (0x78, Struct(id16(match_lobby_id[0], match_lobby_id[1]))),
            (0x88, Unsigned(0)),
            (0x90, Struct(id16(0, 0))),
            (0xa0, Signed(0)),
        ]),
    )
}

/// Empty roster sent on ranked leave so the client clears any cached competitive lineup.
pub fn ranked_empty_roster() -> LobbyMessage {
    (
        MATCH_LOBBY,
        ROSTER,
        Fields::from([(0x78, Array(Vec::new()))]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_custom_leave_builders_and_parser_match_retail_fields() {
        let conn = match_connected([10, 20]);
        assert_eq!((conn.0, conn.1), (MATCH_LOBBY, 53000));
        let Value::Struct(inner) = conn.2.get(&0x78).unwrap() else {
            panic!("expected struct");
        };
        assert_eq!(inner.get(&0x60), Some(&Unsigned(0)));
        assert!(!inner.contains_key(&0x0));

        let disc = match_disconnected([10, 20]);
        assert_eq!((disc.0, disc.1), (MATCH_LOBBY, 53003));
        assert_eq!(disc.2.get(&0x88), Some(&Unsigned(0)));

        let empty = ranked_empty_roster();
        assert_eq!((empty.0, empty.1), (MATCH_LOBBY, 53002));
        assert_eq!(empty.2.get(&0x78), Some(&Array(Vec::new())));

        let req = (
            MATCH_LOBBY_OUT,
            52902,
            Fields::from([
                (0x78, Struct(id16(10, 20))),
                (0x88, Bool(true)),
                (0x89, Bool(false)),
            ]),
        );
        let parsed = parse_leave_match_lobby(&req).unwrap();
        assert_eq!(
            parsed,
            LeaveMatchLobbyRequest {
                match_lobby_id: [10, 20],
                as_group: true,
                cancel_wait: false,
            }
        );
    }
}
