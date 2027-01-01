//! Live Host Console (`Broadcast`, `Kick`, `ClearBots`, `MatchControl`, `ReloadMods`)
//! backed by `Lobby` and `GameService`.

use std::{
    io,
    path::PathBuf,
    sync::{Arc, OnceLock},
};

use orpheus_lobby::{lobby_chat, match_handoff::general_channel};
use orpheus_wire::jam_codec::Fields;
use orpheus_workshop::ScriptNames;

use super::{Lobby, workshop_scripts::read_script};
use crate::debug_http::{HostConsoleAction, HostConsoleHandler, HostConsoleReply};

pub(super) fn build_handler(
    lobby_cell: Arc<OnceLock<Arc<Lobby>>>,
    console_game: Arc<crate::game_service::GameService>,
    console_workshop: Option<(PathBuf, Arc<ScriptNames>)>,
    #[cfg(feature = "lua-mods")] console_mods: Option<
        Arc<std::sync::Mutex<crate::mod_script::ModHost>>,
    >,
) -> HostConsoleHandler {
    Box::new(move |action| {
        if let HostConsoleAction::ReloadMods = action {
            return reload_mods(
                &console_game,
                console_workshop.as_ref(),
                #[cfg(feature = "lua-mods")]
                console_mods.as_ref(),
            );
        }
        let Some(lobby) = lobby_cell.get() else {
            return Ok(HostConsoleReply {
                ok: false,
                action: action_name(&action),
                detail: "lobby not initialized yet".to_owned(),
            });
        };
        execute_action(lobby, action)
    })
}

fn reload_mods(
    console_game: &crate::game_service::GameService,
    console_workshop: Option<&(PathBuf, Arc<ScriptNames>)>,
    #[cfg(feature = "lua-mods")] console_mods: Option<
        &Arc<std::sync::Mutex<crate::mod_script::ModHost>>,
    >,
) -> io::Result<HostConsoleReply> {
    let mut parts = Vec::new();
    if let Some((path, names)) = console_workshop {
        let program = read_script(path, names)?;
        if let Some(summary) = program.unknown_summary_line() {
            orpheus_core::log_warn!("workshop", "{summary}");
        }
        let count = program.rules.len();
        console_game.set_workshop_program(Arc::new(program))?;
        parts.push(format!("workshop reloaded ({count} rules)"));
    }
    #[cfg(feature = "lua-mods")]
    if let Some(host) = console_mods {
        let mut guard = host
            .lock()
            .map_err(|_| io::Error::other("mod host mutex poisoned"))?;
        let status = guard.reload_file()?;
        parts.push(format!("lua-mod {} gen {}", status.name, status.generation));
    }
    let detail = if parts.is_empty() {
        "no workshop or lua-mod files configured".into()
    } else {
        parts.join("; ")
    };
    Ok(HostConsoleReply {
        ok: true,
        action: "reload-mods",
        detail,
    })
}

fn action_name(action: &HostConsoleAction) -> &'static str {
    match action {
        HostConsoleAction::Broadcast { .. } => "broadcast",
        HostConsoleAction::Kick { .. } => "kick",
        HostConsoleAction::ClearBots => "clear_bots",
        HostConsoleAction::MatchControl { .. } => "match_control",
        HostConsoleAction::ReloadMods => "reload_mods",
    }
}

pub(super) fn execute_action(
    lobby: &Lobby,
    action: HostConsoleAction,
) -> io::Result<HostConsoleReply> {
    match action {
        HostConsoleAction::Broadcast { message } => {
            let delivered = broadcast_general(lobby, &message);
            Ok(HostConsoleReply {
                ok: true,
                action: "broadcast",
                detail: format!("broadcast delivered to {delivered} peer(s)"),
            })
        }
        HostConsoleAction::Kick { entity } => {
            let outcome = lobby.game.host_kick_entity(entity)?;
            Ok(HostConsoleReply {
                ok: outcome.affected > 0,
                action: "kick",
                detail: if outcome.affected > 0 {
                    outcome.detail
                } else {
                    format!("entity {entity} not found in active rooms")
                },
            })
        }
        HostConsoleAction::ClearBots => {
            let outcome = lobby.game.host_clear_bots()?;
            Ok(HostConsoleReply {
                ok: true,
                action: "clear_bots",
                detail: outcome.detail,
            })
        }
        HostConsoleAction::MatchControl { time_scale, phase } => {
            let outcome = lobby
                .game
                .host_match_control(time_scale, phase.as_deref())?;
            Ok(HostConsoleReply {
                ok: outcome.affected > 0,
                action: "match_control",
                detail: outcome.detail,
            })
        }
        HostConsoleAction::ReloadMods => Ok(HostConsoleReply {
            ok: false,
            action: "reload-mods",
            detail: "reload_mods must be invoked via build_handler".to_owned(),
        }),
    }
}

pub(super) fn broadcast_general(lobby: &Lobby, text: &str) -> usize {
    let channel = general_channel();
    let system_member = lobby_chat::member(Fields::new());
    let msg = lobby_chat::post(channel, system_member, text, 0);
    let active = lobby.active.lock().unwrap_or_else(|e| e.into_inner());
    let mut delivered = 0usize;
    for peer in active.values() {
        if peer.social_outgoing.try_send(msg.clone()).is_ok() {
            delivered += 1;
        }
    }
    delivered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_console_action_names_and_uninitialized_guard() {
        let cell: Arc<OnceLock<Arc<Lobby>>> = Arc::new(OnceLock::new());
        assert_eq!(
            action_name(&HostConsoleAction::Broadcast {
                message: "hi".into()
            }),
            "broadcast"
        );
        assert_eq!(action_name(&HostConsoleAction::Kick { entity: 7 }), "kick");
        assert_eq!(action_name(&HostConsoleAction::ClearBots), "clear_bots");
        assert_eq!(
            action_name(&HostConsoleAction::MatchControl {
                time_scale: Some(1.5),
                phase: Some("start".into()),
            }),
            "match_control"
        );
        assert_eq!(action_name(&HostConsoleAction::ReloadMods), "reload_mods");
        assert!(cell.get().is_none());
    }
}
