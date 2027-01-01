//! Rule validation and unknown action/value detection for `orpheus-workshop`.

use std::collections::BTreeMap;

use crate::ast::{WorkshopAction, WorkshopExpr, WorkshopRule};

/// Returns true when a bare unquoted identifier (without `()`) is a known Workshop value.
pub(crate) fn is_known_bare_value(lower: &str) -> bool {
    matches!(
        lower,
        "up" | "down"
            | "forward"
            | "backward"
            | "left"
            | "right"
            | "team 1"
            | "team1"
            | "team 2"
            | "team2"
            | "all teams"
            | "is game in progress"
            | "total time elapsed"
            | "server load"
            | "local player"
            | "host player"
            | "current map"
            | "last created entity"
            | "server load average"
            | "server load peak"
            | "event was critical hit"
            | "update every frame"
            | "objective index"
            | "barriers do not block los"
            | "enemy barriers block los"
            | "all barriers block los"
    )
}

/// Returns true when a function-call value name is supported by `WorkshopVm`.
pub(crate) fn is_known_value_call(lower: &str) -> bool {
    matches!(
        lower,
        "add"
            | "subtract"
            | "multiply"
            | "divide"
            | "random real"
            | "random integer"
            | "random value in array"
            | "randomized array"
            | "evaluate once"
            | "position of"
            | "eye position"
            | "facing direction of"
            | "direction towards"
            | "velocity of"
            | "speed of"
            | "vertical speed of"
            | "altitude of"
            | "health"
            | "max health"
            | "normalized health"
            | "slot of"
            | "is dummy bot"
            | "is using ultimate"
            | "is using ability 1"
            | "is using ability 2"
            | "is in alternate form"
            | "ultimate charge percent"
            | "is alive"
            | "is dead"
            | "has spawned"
            | "is on ground"
            | "is crouching"
            | "ammo"
            | "max ammo"
            | "is button held"
            | "has status"
            | "all players"
            | "all living players"
            | "all dead players"
            | "number of players"
            | "number of living players"
            | "players in slot"
            | "players within radius"
            | "closest player to"
            | "farthest player from"
            | "player closest to reticle"
            | "distance between"
            | "dot product"
            | "cross product"
            | "normalize"
            | "square root"
            | "sine from degrees"
            | "cosine from degrees"
            | "sine from radians"
            | "cosine from radians"
            | "absolute value"
            | "round to integer"
            | "x component of"
            | "y component of"
            | "z component of"
            | "local vector of"
            | "world vector of"
            | "up"
            | "down"
            | "forward"
            | "backward"
            | "left"
            | "right"
            | "is game in progress"
            | "total time elapsed"
            | "server load"
            | "team"
            | "team of"
            | "opposite team of"
            | "empty array"
            | "array"
            | "append to array"
            | "remove from array"
            | "filtered array"
            | "mapped array"
            | "sorted array"
            | "index of array value"
            | "is true for any"
            | "is true for all"
            | "count of"
            | "value in array"
            | "first of"
            | "last of"
            | "array contains"
            | "custom string"
            | "string"
            | "if-then-else"
            | "workshop setting toggle"
            | "workshop setting integer"
            | "workshop setting real"
            | "workshop setting combo"
            | "color"
            | "custom color"
            | "map"
            | "raise to power"
            | "throttle of"
            | "hero of"
            | "number of heroes"
            | "player hero stat"
            | "input binding string"
            | "hero icon string"
            | "is in spawn room"
            | "server load average"
            | "server load peak"
            | "string split"
            | "max"
            | "min"
            | "nearest walkable position"
            | "is in line of sight"
            | "event was critical hit"
            | "update every frame"
    )
}

/// Returns true when `arg_idx` of a known value call accepts an unquoted enum/label identifier.
fn is_label_arg(call_lower: &str, arg_idx: usize) -> bool {
    matches!(
        (call_lower, arg_idx),
        ("has status", 1)
            | ("is button held", 1)
            | ("team", 0)
            | ("string", 0)
            | ("players within radius", 3)
            | ("round to integer", 1)
            | ("local vector of", 2)
            | ("world vector of", 2)
            | ("color", 0)
            | ("map", 0)
            | ("hero icon string", 0)
            | ("number of heroes", 0)
            | ("player hero stat", 2)
            | ("workshop setting toggle", 0)
            | ("workshop setting toggle", 1)
            | ("workshop setting integer", 0)
            | ("workshop setting integer", 1)
            | ("workshop setting real", 0)
            | ("workshop setting real", 1)
            | ("workshop setting combo", 0)
            | ("workshop setting combo", 1)
    )
}

/// Validate a rule's conditions and actions, disabling only rules that reference unknown names.
pub(crate) fn validate_rule(
    rule: &mut WorkshopRule,
    unknown_event: Option<String>,
    program_unknowns: &mut BTreeMap<String, usize>,
) {
    let mut found = Vec::new();
    if let Some(ev) = unknown_event {
        found.push(ev);
    }
    for cond in &rule.conditions {
        validate_expr(cond, &mut found);
    }
    for action in &rule.actions {
        validate_action(action, &mut found);
    }
    if found.is_empty() {
        return;
    }
    rule.disabled = true;
    for name in found {
        *program_unknowns.entry(name.clone()).or_insert(0) += 1;
        if !rule.disabled_reasons.contains(&name) {
            rule.disabled_reasons.push(name);
        }
    }
}

fn validate_action(action: &WorkshopAction, unknowns: &mut Vec<String>) {
    match action {
        WorkshopAction::Unknown { name, args } => {
            unknowns.push(name.clone());
            // Scan nested call values without flagging bare enum labels of the unknown action.
            for arg in args {
                scan_unknown_calls_only(arg, unknowns);
            }
        }
        WorkshopAction::StoreAtIndex {
            target,
            index,
            value,
            ..
        } => {
            if let Some(target) = target {
                validate_expr(target, unknowns);
            }
            validate_expr(index, unknowns);
            validate_expr(value, unknowns);
        }
        WorkshopAction::CallSubroutine { .. } | WorkshopAction::StartRule { .. } => {}
        WorkshopAction::SetGlobalVariable { value, .. }
        | WorkshopAction::ModifyGlobalVariable { value, .. } => validate_expr(value, unknowns),
        WorkshopAction::SetPlayerVariable { target, value, .. }
        | WorkshopAction::ModifyPlayerVariable { target, value, .. } => {
            validate_expr(target, unknowns);
            validate_expr(value, unknowns);
        }
        WorkshopAction::Teleport { target, position } => {
            validate_expr(target, unknowns);
            validate_expr(position, unknowns);
        }
        WorkshopAction::ApplyImpulse {
            target,
            direction,
            speed,
        } => {
            validate_expr(target, unknowns);
            validate_expr(direction, unknowns);
            validate_expr(speed, unknowns);
        }
        WorkshopAction::SetGravity { target, percent }
        | WorkshopAction::SetMoveSpeed { target, percent }
        | WorkshopAction::SetUltimateCharge { target, percent } => {
            validate_expr(target, unknowns);
            validate_expr(percent, unknowns);
        }
        WorkshopAction::Damage {
            target,
            damager,
            amount,
        } => {
            validate_expr(target, unknowns);
            if let Some(d) = damager {
                validate_expr(d, unknowns);
            }
            validate_expr(amount, unknowns);
        }
        WorkshopAction::Heal {
            target,
            healer,
            amount,
        } => {
            validate_expr(target, unknowns);
            if let Some(h) = healer {
                validate_expr(h, unknowns);
            }
            validate_expr(amount, unknowns);
        }
        WorkshopAction::Kill { target, killer } => {
            validate_expr(target, unknowns);
            if let Some(k) = killer {
                validate_expr(k, unknowns);
            }
        }
        WorkshopAction::Respawn { target }
        | WorkshopAction::ClearStatus { target, .. }
        | WorkshopAction::StopChasingPlayerVariable { target, .. } => {
            validate_expr(target, unknowns);
        }
        WorkshopAction::SetStatus {
            target, duration, ..
        } => {
            validate_expr(target, unknowns);
            validate_expr(duration, unknowns);
        }
        WorkshopAction::SmallMessage { audience, text }
        | WorkshopAction::BigMessage { audience, text } => {
            validate_expr(audience, unknowns);
            validate_expr(text, unknowns);
        }
        WorkshopAction::Loop
        | WorkshopAction::LoopIfConditionIsTrue
        | WorkshopAction::LoopIfConditionIsFalse
        | WorkshopAction::Abort
        | WorkshopAction::AbortIfConditionIsTrue
        | WorkshopAction::AbortIfConditionIsFalse
        | WorkshopAction::Else
        | WorkshopAction::End
        | WorkshopAction::DestroyAllDummyBots
        | WorkshopAction::DestroyAllHudText
        | WorkshopAction::StopChasingGlobalVariable { .. } => {}
        WorkshopAction::LoopIf { condition }
        | WorkshopAction::AbortIf { condition }
        | WorkshopAction::If { condition }
        | WorkshopAction::ElseIf { condition }
        | WorkshopAction::While { condition } => validate_expr(condition, unknowns),
        WorkshopAction::Skip { count } => validate_expr(count, unknowns),
        WorkshopAction::SkipIf { condition, count } => {
            validate_expr(condition, unknowns);
            validate_expr(count, unknowns);
        }
        WorkshopAction::ForGlobalVariable {
            range_start,
            range_stop,
            step,
            ..
        } => {
            validate_expr(range_start, unknowns);
            validate_expr(range_stop, unknowns);
            validate_expr(step, unknowns);
        }
        WorkshopAction::ForPlayerVariable {
            target,
            range_start,
            range_stop,
            step,
            ..
        } => {
            validate_expr(target, unknowns);
            validate_expr(range_start, unknowns);
            validate_expr(range_stop, unknowns);
            validate_expr(step, unknowns);
        }
        WorkshopAction::CreateDummyBot {
            hero,
            team,
            slot,
            position,
            facing,
        } => {
            validate_expr(hero, unknowns);
            validate_expr(team, unknowns);
            validate_expr(slot, unknowns);
            validate_expr(position, unknowns);
            validate_expr(facing, unknowns);
        }
        WorkshopAction::DestroyDummyBot { team, slot } => {
            validate_expr(team, unknowns);
            validate_expr(slot, unknowns);
        }
        WorkshopAction::Wait { seconds, .. } => validate_expr(seconds, unknowns),
        WorkshopAction::CreateHudText {
            visible_to,
            header,
            subheader,
            text,
            sort_order,
            ..
        } => {
            validate_expr(visible_to, unknowns);
            validate_expr(header, unknowns);
            validate_expr(subheader, unknowns);
            validate_expr(text, unknowns);
            validate_expr(sort_order, unknowns);
        }
        WorkshopAction::DestroyHudText { id } => validate_expr(id, unknowns),
        WorkshopAction::ChaseGlobalVariable {
            destination,
            rate_or_duration,
            ..
        } => {
            validate_expr(destination, unknowns);
            validate_expr(rate_or_duration, unknowns);
        }
        WorkshopAction::ChasePlayerVariable {
            target,
            destination,
            rate_or_duration,
            ..
        } => {
            validate_expr(target, unknowns);
            validate_expr(destination, unknowns);
            validate_expr(rate_or_duration, unknowns);
        }
        WorkshopAction::PressButton { target, button }
        | WorkshopAction::StartHoldingButton { target, button }
        | WorkshopAction::StopHoldingButton { target, button } => {
            validate_expr(target, unknowns);
            if !matches!(button, WorkshopExpr::Ident(_)) {
                validate_expr(button, unknowns);
            }
        }
        WorkshopAction::StartFacing {
            target,
            direction,
            turn_rate,
            ..
        } => {
            validate_expr(target, unknowns);
            validate_expr(direction, unknowns);
            validate_expr(turn_rate, unknowns);
        }
        WorkshopAction::SetFacing {
            target, direction, ..
        } => {
            validate_expr(target, unknowns);
            validate_expr(direction, unknowns);
        }
        WorkshopAction::StopFacing { target }
        | WorkshopAction::StopThrottleInDirection { target } => {
            validate_expr(target, unknowns);
        }
        WorkshopAction::StartThrottleInDirection {
            target,
            direction,
            magnitude,
            ..
        } => {
            validate_expr(target, unknowns);
            validate_expr(direction, unknowns);
            validate_expr(magnitude, unknowns);
        }
        WorkshopAction::SetRespawnMaxTime { target, seconds } => {
            validate_expr(target, unknowns);
            validate_expr(seconds, unknowns);
        }
        WorkshopAction::SetAllowedHeroes { target, heroes } => {
            validate_expr(target, unknowns);
            if let Some(heroes) = heroes {
                validate_expr(heroes, unknowns);
            }
        }
        WorkshopAction::SetPlayerHealth { target, amount } => {
            validate_expr(target, unknowns);
            validate_expr(amount, unknowns);
        }
        WorkshopAction::SetDamageDealt { target, percent }
        | WorkshopAction::SetDamageReceived { target, percent } => {
            validate_expr(target, unknowns);
            validate_expr(percent, unknowns);
        }
        WorkshopAction::SetAmmo { target, clip, ammo }
        | WorkshopAction::SetMaxAmmo { target, clip, ammo } => {
            validate_expr(target, unknowns);
            validate_expr(clip, unknowns);
            validate_expr(ammo, unknowns);
        }
        WorkshopAction::SetAbilityCooldown {
            target,
            button,
            cooldown,
        } => {
            validate_expr(target, unknowns);
            if !matches!(button, WorkshopExpr::Ident(_)) {
                validate_expr(button, unknowns);
            }
            validate_expr(cooldown, unknowns);
        }
        WorkshopAction::WaitUntil { condition, timeout } => {
            validate_expr(condition, unknowns);
            validate_expr(timeout, unknowns);
        }
        WorkshopAction::AllowButton { target, button }
        | WorkshopAction::DisallowButton { target, button } => {
            validate_expr(target, unknowns);
            if !matches!(button, WorkshopExpr::Ident(_)) {
                validate_expr(button, unknowns);
            }
        }
        WorkshopAction::PresentationNoop { .. } => {}
        WorkshopAction::WorkshopEntity { args, .. } => {
            for arg in args {
                if !matches!(arg, WorkshopExpr::Ident(_)) {
                    validate_expr(arg, unknowns);
                }
            }
        }
        WorkshopAction::RoomAction { args, .. } => {
            for arg in args {
                validate_expr(arg, unknowns);
            }
        }
    }
}

fn validate_expr(expr: &WorkshopExpr, unknowns: &mut Vec<String>) {
    match expr {
        WorkshopExpr::Const(_) => {}
        WorkshopExpr::Number(_)
        | WorkshopExpr::Bool(_)
        | WorkshopExpr::String(_)
        | WorkshopExpr::Null
        | WorkshopExpr::EventPlayer
        | WorkshopExpr::Attacker
        | WorkshopExpr::Victim
        | WorkshopExpr::Healer
        | WorkshopExpr::EventDamage
        | WorkshopExpr::EmptyArray
        | WorkshopExpr::CurrentArrayElement
        | WorkshopExpr::CurrentArrayIndex
        | WorkshopExpr::LastTextId
        | WorkshopExpr::GlobalVar(_)
        | WorkshopExpr::Button(_)
        | WorkshopExpr::Hero(_) => {}
        WorkshopExpr::Ident(name) => {
            let lower = name.trim().to_ascii_lowercase();
            if !is_known_bare_value(&lower) {
                unknowns.push(lower);
            }
        }
        WorkshopExpr::PlayerVar { target, .. } => validate_expr(target, unknowns),
        WorkshopExpr::Vector { x, y, z } => {
            validate_expr(x, unknowns);
            validate_expr(y, unknowns);
            validate_expr(z, unknowns);
        }
        WorkshopExpr::Unary { expr, .. } => validate_expr(expr, unknowns),
        WorkshopExpr::Binary { left, right, .. } => {
            validate_expr(left, unknowns);
            validate_expr(right, unknowns);
        }
        WorkshopExpr::Call { name, args } => {
            if !is_known_value_call(name) {
                unknowns.push(name.clone());
                for arg in args {
                    scan_unknown_calls_only(arg, unknowns);
                }
                return;
            }
            for (idx, arg) in args.iter().enumerate() {
                if is_label_arg(name, idx) {
                    if !matches!(arg, WorkshopExpr::Ident(_)) {
                        validate_expr(arg, unknowns);
                    }
                } else {
                    validate_expr(arg, unknowns);
                }
            }
        }
    }
}

fn scan_unknown_calls_only(expr: &WorkshopExpr, unknowns: &mut Vec<String>) {
    match expr {
        WorkshopExpr::PlayerVar { target, .. } => scan_unknown_calls_only(target, unknowns),
        WorkshopExpr::Vector { x, y, z } => {
            scan_unknown_calls_only(x, unknowns);
            scan_unknown_calls_only(y, unknowns);
            scan_unknown_calls_only(z, unknowns);
        }
        WorkshopExpr::Unary { expr, .. } => scan_unknown_calls_only(expr, unknowns),
        WorkshopExpr::Binary { left, right, .. } => {
            scan_unknown_calls_only(left, unknowns);
            scan_unknown_calls_only(right, unknowns);
        }
        WorkshopExpr::Call { name, args } => {
            if !is_known_value_call(name) {
                unknowns.push(name.clone());
                for arg in args {
                    scan_unknown_calls_only(arg, unknowns);
                }
            } else {
                for (idx, arg) in args.iter().enumerate() {
                    if is_label_arg(name, idx) {
                        if !matches!(arg, WorkshopExpr::Ident(_)) {
                            validate_expr(arg, unknowns);
                        }
                    } else {
                        validate_expr(arg, unknowns);
                    }
                }
            }
        }
        _ => {}
    }
}
