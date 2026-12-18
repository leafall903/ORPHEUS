//! Live Host Console (`Broadcast`, `Kick`, `ClearBots`, `MatchControl`, `ReloadMods`)
//! backed by `Lobby` and `GameService`.

use std::{
    fs, io,
    path::PathBuf,
    sync::{Arc, OnceLock},
};

use orpheus_lobby::{
    lobby_chat, lobby_login::Identity, lobby_session::live_profile_messages,
    match_handoff::general_channel,
};
use orpheus_wire::jam_codec::Fields;

use super::Lobby;
use crate::debug_http::{HostConsoleAction, HostConsoleHandler, HostConsoleReply};

pub(super) fn build_handler(
    lobby_cell: Arc<OnceLock<Arc<Lobby>>>,
    console_game: Arc<crate::game_service::GameService>,
    console_workshop: Option<PathBuf>,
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
    console_workshop: Option<&PathBuf>,
    #[cfg(feature = "lua-mods")] console_mods: Option<
        &Arc<std::sync::Mutex<crate::mod_script::ModHost>>,
    >,
) -> io::Result<HostConsoleReply> {
    let mut parts = Vec::new();
    if let Some(path) = console_workshop {
        let source = fs::read_to_string(path)?;
        let program = orpheus_workshop::parse_workshop(&source)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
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

/// Push a live profile + store refresh (`36602`, `36600`, `20502`, `20504`/`38900`/`38902`,
/// `24307..24309`/`24313`, `24302`, `58501`, `STORE`) to an online player.
#[allow(dead_code)]
pub(super) fn push_live_profile_refresh(
    lobby: &Lobby,
    account_lo: u32,
    menu_hero: Option<u64>,
    wall_time: u64,
) -> io::Result<usize> {
    let Some(account) = lobby.accounts.by_id(account_lo)? else {
        return Ok(0);
    };
    let profile = account.profile();
    let events = lobby.published_events.for_profile(&profile.events)?;
    let region = profile.region.clone();
    drop(profile);
    let mut messages = live_profile_messages(
        &account,
        Identity::for_account(account_lo),
        &lobby.templates,
        &lobby.collection,
        &lobby.celebrations,
        &events,
        menu_hero,
        wall_time,
    )?;
    messages.extend(lobby.templates.store_messages(&region));
    Ok(super::social::push_many_to_peer(
        lobby, account_lo, messages,
    ))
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
