//! Action statement parsing for `orpheus-workshop`.

use crate::{
    ast::{WorkshopAction, WorkshopExpr, WorkshopModifyOp, WorkshopWaitBehavior},
    parser::{Parser, WorkshopParseError, expr_as_label, next_arg, syntax_err},
};

pub(crate) fn parse_action_stmt(
    src: &str,
    start: usize,
    end: usize,
) -> Result<WorkshopAction, WorkshopParseError> {
    if let Some(action) = try_parse_assignment(src, start, end)? {
        return Ok(action);
    }

    let mut parser = Parser::new_slice(src, start, end);
    parser.skip_ws();
    let name_pos = parser.pos();
    let name = parser.parse_workshop_name()?;
    let args = if parser.try_consume_str("(") {
        let parsed = parser.parse_arg_list()?;
        parser.skip_ws();
        if !parser.eof() {
            return Err(syntax_err(
                src,
                parser.pos(),
                "unexpected trailing tokens in action",
            ));
        }
        parsed
    } else {
        parser.skip_ws();
        if !parser.eof() {
            return Err(syntax_err(
                src,
                parser.pos(),
                "expected '(' after action name",
            ));
        }
        Vec::new()
    };
    let lower = name.to_ascii_lowercase();

    match lower.as_str() {
        "start forcing dummy bot name"
        | "stop forcing dummy bot name"
        | "resurrect"
        | "start forcing player to be hero"
        | "stop forcing player to be hero"
        | "set match time"
        | "pause match time"
        | "unpause match time" => Ok(WorkshopAction::RoomAction { name: lower, args }),
        "create effect"
        | "create beam effect"
        | "create in-world text"
        | "destroy effect"
        | "destroy all effects"
        | "destroy in-world text"
        | "destroy all in-world text" => Ok(WorkshopAction::WorkshopEntity { name: lower, args }),
        "disable game mode hud"
        | "enable game mode hud"
        | "disable hero hud"
        | "enable hero hud"
        | "disable inspector recording"
        | "enable inspector recording" => Ok(WorkshopAction::PresentationNoop { name: lower }),
        "set global variable at index"
        | "set player variable at index"
        | "modify global variable at index"
        | "modify player variable at index" => {
            let player = lower.contains("player");
            let modify = lower.starts_with("modify");
            if args.len() != 3 + usize::from(player) + usize::from(modify) {
                return Err(syntax_err(
                    src,
                    name_pos,
                    format!("{name} has the wrong number of arguments"),
                ));
            }
            let mut it = args.into_iter();
            let target = if player {
                Some(next_arg(&mut it, src, name_pos)?)
            } else {
                None
            };
            let var_name = expr_as_label(&next_arg(&mut it, src, name_pos)?);
            let index = next_arg(&mut it, src, name_pos)?;
            let op = if modify {
                Some(parse_modify_op(
                    &expr_as_label(&next_arg(&mut it, src, name_pos)?),
                    src,
                    name_pos,
                )?)
            } else {
                None
            };
            Ok(WorkshopAction::StoreAtIndex {
                target,
                name: var_name,
                index,
                op,
                value: next_arg(&mut it, src, name_pos)?,
            })
        }
        "call subroutine" | "start rule" => {
            let mut it = args.into_iter();
            let name = expr_as_label(&next_arg(&mut it, src, name_pos)?).to_ascii_lowercase();
            Ok(if lower == "start rule" {
                let mode = it.next().map(|mode| expr_as_label(&mode));
                WorkshopAction::StartRule {
                    name,
                    restart: mode.is_some_and(|mode| mode.eq_ignore_ascii_case("restart rule")),
                }
            } else {
                WorkshopAction::CallSubroutine { name }
            })
        }
        "set global variable" => {
            if args.len() != 2 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Set Global Variable expects 2 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::SetGlobalVariable {
                name: expr_as_label(&next_arg(&mut it, src, name_pos)?),
                value: next_arg(&mut it, src, name_pos)?,
            })
        }
        "modify global variable" => {
            if args.len() != 3 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Modify Global Variable expects 3 arguments",
                ));
            }
            let mut it = args.into_iter();
            let var_name = expr_as_label(&next_arg(&mut it, src, name_pos)?);
            let op = parse_modify_op(
                &expr_as_label(&next_arg(&mut it, src, name_pos)?),
                src,
                name_pos,
            )?;
            let value = next_arg(&mut it, src, name_pos)?;
            Ok(WorkshopAction::ModifyGlobalVariable {
                name: var_name,
                op,
                value,
            })
        }
        "set player variable" => {
            if args.len() != 3 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Set Player Variable expects 3 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::SetPlayerVariable {
                target: next_arg(&mut it, src, name_pos)?,
                name: expr_as_label(&next_arg(&mut it, src, name_pos)?),
                value: next_arg(&mut it, src, name_pos)?,
            })
        }
        "modify player variable" => {
            if args.len() != 4 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Modify Player Variable expects 4 arguments",
                ));
            }
            let mut it = args.into_iter();
            let target = next_arg(&mut it, src, name_pos)?;
            let var_name = expr_as_label(&next_arg(&mut it, src, name_pos)?);
            let op = parse_modify_op(
                &expr_as_label(&next_arg(&mut it, src, name_pos)?),
                src,
                name_pos,
            )?;
            let value = next_arg(&mut it, src, name_pos)?;
            Ok(WorkshopAction::ModifyPlayerVariable {
                target,
                name: var_name,
                op,
                value,
            })
        }
        "teleport" => {
            if args.len() != 2 {
                return Err(syntax_err(src, name_pos, "Teleport expects 2 arguments"));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::Teleport {
                target: next_arg(&mut it, src, name_pos)?,
                position: next_arg(&mut it, src, name_pos)?,
            })
        }
        "apply impulse" => {
            if args.len() < 3 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Apply Impulse expects at least 3 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::ApplyImpulse {
                target: next_arg(&mut it, src, name_pos)?,
                direction: next_arg(&mut it, src, name_pos)?,
                speed: next_arg(&mut it, src, name_pos)?,
            })
        }
        "set gravity" => {
            if args.len() != 2 {
                return Err(syntax_err(src, name_pos, "Set Gravity expects 2 arguments"));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::SetGravity {
                target: next_arg(&mut it, src, name_pos)?,
                percent: next_arg(&mut it, src, name_pos)?,
            })
        }
        "set move speed" => {
            if args.len() != 2 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Set Move Speed expects 2 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::SetMoveSpeed {
                target: next_arg(&mut it, src, name_pos)?,
                percent: next_arg(&mut it, src, name_pos)?,
            })
        }
        "damage" => {
            if args.len() != 3 {
                return Err(syntax_err(src, name_pos, "Damage expects 3 arguments"));
            }
            let mut it = args.into_iter();
            let target = next_arg(&mut it, src, name_pos)?;
            let damager = next_arg(&mut it, src, name_pos)?;
            let amount = next_arg(&mut it, src, name_pos)?;
            Ok(WorkshopAction::Damage {
                target,
                damager: (!matches!(damager, WorkshopExpr::Null)).then_some(damager),
                amount,
            })
        }
        "heal" => {
            if args.len() != 3 {
                return Err(syntax_err(src, name_pos, "Heal expects 3 arguments"));
            }
            let mut it = args.into_iter();
            let target = next_arg(&mut it, src, name_pos)?;
            let healer = next_arg(&mut it, src, name_pos)?;
            let amount = next_arg(&mut it, src, name_pos)?;
            Ok(WorkshopAction::Heal {
                target,
                healer: (!matches!(healer, WorkshopExpr::Null)).then_some(healer),
                amount,
            })
        }
        "kill" => {
            if args.is_empty() {
                return Err(syntax_err(src, name_pos, "Kill expects 1 or 2 arguments"));
            }
            let mut it = args.into_iter();
            let target = next_arg(&mut it, src, name_pos)?;
            let killer = it.next().filter(|expr| !matches!(expr, WorkshopExpr::Null));
            Ok(WorkshopAction::Kill { target, killer })
        }
        "respawn" => {
            let target = args
                .into_iter()
                .next()
                .ok_or_else(|| syntax_err(src, name_pos, "Respawn expects 1 argument"))?;
            Ok(WorkshopAction::Respawn { target })
        }
        "set status" => {
            if args.len() < 4 {
                return Err(syntax_err(src, name_pos, "Set Status expects 4 arguments"));
            }
            let mut it = args.into_iter();
            let target = next_arg(&mut it, src, name_pos)?;
            let _assister = next_arg(&mut it, src, name_pos)?;
            let status = expr_as_label(&next_arg(&mut it, src, name_pos)?);
            let duration = next_arg(&mut it, src, name_pos)?;
            Ok(WorkshopAction::SetStatus {
                target,
                status,
                duration,
            })
        }
        "clear status" => {
            if args.len() != 2 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Clear Status expects 2 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::ClearStatus {
                target: next_arg(&mut it, src, name_pos)?,
                status: expr_as_label(&next_arg(&mut it, src, name_pos)?),
            })
        }
        "set ultimate charge" => {
            if args.len() != 2 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Set Ultimate Charge expects 2 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::SetUltimateCharge {
                target: next_arg(&mut it, src, name_pos)?,
                percent: next_arg(&mut it, src, name_pos)?,
            })
        }
        "small message" => {
            if args.len() != 2 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Small Message expects 2 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::SmallMessage {
                audience: next_arg(&mut it, src, name_pos)?,
                text: next_arg(&mut it, src, name_pos)?,
            })
        }
        "big message" => {
            if args.len() != 2 {
                return Err(syntax_err(src, name_pos, "Big Message expects 2 arguments"));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::BigMessage {
                audience: next_arg(&mut it, src, name_pos)?,
                text: next_arg(&mut it, src, name_pos)?,
            })
        }
        "loop" => {
            expect_no_args(&args, "Loop", src, name_pos)?;
            Ok(WorkshopAction::Loop)
        }
        "loop if" => {
            if args.len() != 1 {
                return Err(syntax_err(src, name_pos, "Loop If expects 1 argument"));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::LoopIf {
                condition: next_arg(&mut it, src, name_pos)?,
            })
        }
        "loop if condition is true" => {
            expect_no_args(&args, "Loop If Condition Is True", src, name_pos)?;
            Ok(WorkshopAction::LoopIfConditionIsTrue)
        }
        "loop if condition is false" => {
            expect_no_args(&args, "Loop If Condition Is False", src, name_pos)?;
            Ok(WorkshopAction::LoopIfConditionIsFalse)
        }
        "abort" => {
            expect_no_args(&args, "Abort", src, name_pos)?;
            Ok(WorkshopAction::Abort)
        }
        "abort if" => {
            if args.len() != 1 {
                return Err(syntax_err(src, name_pos, "Abort If expects 1 argument"));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::AbortIf {
                condition: next_arg(&mut it, src, name_pos)?,
            })
        }
        "abort if condition is true" => {
            expect_no_args(&args, "Abort If Condition Is True", src, name_pos)?;
            Ok(WorkshopAction::AbortIfConditionIsTrue)
        }
        "abort if condition is false" => {
            expect_no_args(&args, "Abort If Condition Is False", src, name_pos)?;
            Ok(WorkshopAction::AbortIfConditionIsFalse)
        }
        "skip" => {
            if args.len() != 1 {
                return Err(syntax_err(src, name_pos, "Skip expects 1 argument"));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::Skip {
                count: next_arg(&mut it, src, name_pos)?,
            })
        }
        "skip if" => {
            if args.len() != 2 {
                return Err(syntax_err(src, name_pos, "Skip If expects 2 arguments"));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::SkipIf {
                condition: next_arg(&mut it, src, name_pos)?,
                count: next_arg(&mut it, src, name_pos)?,
            })
        }
        "if" => {
            if args.len() != 1 {
                return Err(syntax_err(src, name_pos, "If expects 1 argument"));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::If {
                condition: next_arg(&mut it, src, name_pos)?,
            })
        }
        "else if" => {
            if args.len() != 1 {
                return Err(syntax_err(src, name_pos, "Else If expects 1 argument"));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::ElseIf {
                condition: next_arg(&mut it, src, name_pos)?,
            })
        }
        "else" => {
            expect_no_args(&args, "Else", src, name_pos)?;
            Ok(WorkshopAction::Else)
        }
        "end" => {
            expect_no_args(&args, "End", src, name_pos)?;
            Ok(WorkshopAction::End)
        }
        "while" => {
            if args.len() != 1 {
                return Err(syntax_err(src, name_pos, "While expects 1 argument"));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::While {
                condition: next_arg(&mut it, src, name_pos)?,
            })
        }
        "for global variable" => {
            if args.len() != 4 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "For Global Variable expects 4 arguments",
                ));
            }
            let mut it = args.into_iter();
            let name = expr_as_label(&next_arg(&mut it, src, name_pos)?);
            let range_start = next_arg(&mut it, src, name_pos)?;
            let range_stop = next_arg(&mut it, src, name_pos)?;
            let step = next_arg(&mut it, src, name_pos)?;
            Ok(WorkshopAction::ForGlobalVariable {
                name,
                range_start,
                range_stop,
                step,
            })
        }
        "for player variable" => {
            if args.len() != 5 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "For Player Variable expects 5 arguments",
                ));
            }
            let mut it = args.into_iter();
            let target = next_arg(&mut it, src, name_pos)?;
            let name = expr_as_label(&next_arg(&mut it, src, name_pos)?);
            let range_start = next_arg(&mut it, src, name_pos)?;
            let range_stop = next_arg(&mut it, src, name_pos)?;
            let step = next_arg(&mut it, src, name_pos)?;
            Ok(WorkshopAction::ForPlayerVariable {
                target,
                name,
                range_start,
                range_stop,
                step,
            })
        }
        "create dummy bot" => {
            if args.len() != 5 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Create Dummy Bot expects 5 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::CreateDummyBot {
                hero: next_arg(&mut it, src, name_pos)?,
                team: next_arg(&mut it, src, name_pos)?,
                slot: next_arg(&mut it, src, name_pos)?,
                position: next_arg(&mut it, src, name_pos)?,
                facing: next_arg(&mut it, src, name_pos)?,
            })
        }
        "destroy dummy bot" => {
            if args.len() != 2 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Destroy Dummy Bot expects 2 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::DestroyDummyBot {
                team: next_arg(&mut it, src, name_pos)?,
                slot: next_arg(&mut it, src, name_pos)?,
            })
        }
        "destroy all dummy bots" => {
            expect_no_args(&args, "Destroy All Dummy Bots", src, name_pos)?;
            Ok(WorkshopAction::DestroyAllDummyBots)
        }
        "wait" => {
            if args.is_empty() {
                return Err(syntax_err(src, name_pos, "Wait expects 1 or 2 arguments"));
            }
            let mut it = args.into_iter();
            let seconds = next_arg(&mut it, src, name_pos)?;
            let behavior = match it
                .next()
                .map(|e| expr_as_label(&e).to_ascii_lowercase())
                .as_deref()
            {
                Some("abort when false") => WorkshopWaitBehavior::AbortWhenFalse,
                Some("restart when true") => WorkshopWaitBehavior::RestartWhenTrue,
                _ => WorkshopWaitBehavior::IgnoreCondition,
            };
            Ok(WorkshopAction::Wait { seconds, behavior })
        }
        "create hud text" => {
            if args.len() < 4 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Create HUD Text expects at least 4 arguments",
                ));
            }
            let mut it = args.into_iter();
            let visible_to = next_arg(&mut it, src, name_pos)?;
            let header = next_arg(&mut it, src, name_pos)?;
            let subheader = next_arg(&mut it, src, name_pos)?;
            let text = next_arg(&mut it, src, name_pos)?;
            let location = it
                .next()
                .map(|e| expr_as_label(&e))
                .unwrap_or_else(|| "Left".into());
            let sort_order = it.next().unwrap_or(WorkshopExpr::Number(0.0));
            let colors = std::array::from_fn(|_| it.next().unwrap_or(WorkshopExpr::Null));
            let reevaluation = it
                .next()
                .map_or_else(|| "Visible To and String".into(), |e| expr_as_label(&e));
            Ok(WorkshopAction::CreateHudText {
                visible_to,
                header,
                subheader,
                text,
                location,
                sort_order,
                colors,
                reevaluation,
            })
        }
        "destroy hud text" => {
            let id = args
                .into_iter()
                .next()
                .ok_or_else(|| syntax_err(src, name_pos, "Destroy HUD Text expects 1 argument"))?;
            Ok(WorkshopAction::DestroyHudText { id })
        }
        "destroy all hud text" => {
            expect_no_args(&args, "Destroy All HUD Text", src, name_pos)?;
            Ok(WorkshopAction::DestroyAllHudText)
        }
        "chase global variable over time" | "chase global variable at rate" => {
            if args.len() < 3 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Chase Global Variable expects at least 3 arguments",
                ));
            }
            let mut it = args.into_iter();
            let name = expr_as_label(&next_arg(&mut it, src, name_pos)?);
            let destination = next_arg(&mut it, src, name_pos)?;
            let rate_or_duration = next_arg(&mut it, src, name_pos)?;
            Ok(WorkshopAction::ChaseGlobalVariable {
                name,
                destination,
                rate_or_duration,
                over_time: lower.ends_with("over time"),
            })
        }
        "stop chasing global variable" => {
            let name = args.into_iter().next().ok_or_else(|| {
                syntax_err(
                    src,
                    name_pos,
                    "Stop Chasing Global Variable expects 1 argument",
                )
            })?;
            Ok(WorkshopAction::StopChasingGlobalVariable {
                name: expr_as_label(&name),
            })
        }
        "chase player variable over time" | "chase player variable at rate" => {
            if args.len() < 4 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Chase Player Variable expects at least 4 arguments",
                ));
            }
            let mut it = args.into_iter();
            let target = next_arg(&mut it, src, name_pos)?;
            let name = expr_as_label(&next_arg(&mut it, src, name_pos)?);
            let destination = next_arg(&mut it, src, name_pos)?;
            let rate_or_duration = next_arg(&mut it, src, name_pos)?;
            Ok(WorkshopAction::ChasePlayerVariable {
                target,
                name,
                destination,
                rate_or_duration,
                over_time: lower.ends_with("over time"),
            })
        }
        "stop chasing player variable" => {
            if args.len() != 2 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Stop Chasing Player Variable expects 2 arguments",
                ));
            }
            let mut it = args.into_iter();
            let target = next_arg(&mut it, src, name_pos)?;
            let name = expr_as_label(&next_arg(&mut it, src, name_pos)?);
            Ok(WorkshopAction::StopChasingPlayerVariable { target, name })
        }
        "press button" => {
            if args.len() != 2 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Press Button expects 2 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::PressButton {
                target: next_arg(&mut it, src, name_pos)?,
                button: next_arg(&mut it, src, name_pos)?,
            })
        }
        "start holding button" => {
            if args.len() != 2 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Start Holding Button expects 2 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::StartHoldingButton {
                target: next_arg(&mut it, src, name_pos)?,
                button: next_arg(&mut it, src, name_pos)?,
            })
        }
        "stop holding button" => {
            if args.len() != 2 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Stop Holding Button expects 2 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::StopHoldingButton {
                target: next_arg(&mut it, src, name_pos)?,
                button: next_arg(&mut it, src, name_pos)?,
            })
        }
        "start facing" => {
            if args.len() < 3 || args.len() > 5 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Start Facing expects 3 to 5 arguments",
                ));
            }
            let mut it = args.into_iter();
            let target = next_arg(&mut it, src, name_pos)?;
            let direction = next_arg(&mut it, src, name_pos)?;
            let turn_rate = next_arg(&mut it, src, name_pos)?;
            let to_player = it
                .next()
                .is_some_and(|e| expr_as_label(&e).eq_ignore_ascii_case("to player"));
            let reevaluate = it.next().is_none_or(|e| !is_none_label(&e));
            Ok(WorkshopAction::StartFacing {
                target,
                direction,
                turn_rate,
                to_player,
                reevaluate,
            })
        }
        "set facing" => {
            if args.len() != 3 {
                return Err(syntax_err(src, name_pos, "Set Facing expects 3 arguments"));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::SetFacing {
                target: next_arg(&mut it, src, name_pos)?,
                direction: next_arg(&mut it, src, name_pos)?,
                to_player: expr_as_label(&next_arg(&mut it, src, name_pos)?)
                    .eq_ignore_ascii_case("to player"),
            })
        }
        "stop facing" => {
            if args.len() != 1 {
                return Err(syntax_err(src, name_pos, "Stop Facing expects 1 argument"));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::StopFacing {
                target: next_arg(&mut it, src, name_pos)?,
            })
        }
        "start throttle in direction" => {
            if args.len() < 3 || args.len() > 6 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Start Throttle In Direction expects 3 to 6 arguments",
                ));
            }
            let mut it = args.into_iter();
            let target = next_arg(&mut it, src, name_pos)?;
            let direction = next_arg(&mut it, src, name_pos)?;
            let magnitude = next_arg(&mut it, src, name_pos)?;
            let to_player = it
                .next()
                .is_some_and(|e| expr_as_label(&e).eq_ignore_ascii_case("to player"));
            let add_to_existing = it
                .next()
                .is_some_and(|e| expr_as_label(&e).to_ascii_lowercase().contains("add"));
            let reevaluate = it.next().is_none_or(|e| !is_none_label(&e));
            Ok(WorkshopAction::StartThrottleInDirection {
                target,
                direction,
                magnitude,
                to_player,
                add_to_existing,
                reevaluate,
            })
        }
        "stop throttle in direction" => {
            if args.len() != 1 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Stop Throttle In Direction expects 1 argument",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::StopThrottleInDirection {
                target: next_arg(&mut it, src, name_pos)?,
            })
        }
        "set player health" => {
            if args.len() != 2 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Set Player Health expects 2 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::SetPlayerHealth {
                target: next_arg(&mut it, src, name_pos)?,
                amount: next_arg(&mut it, src, name_pos)?,
            })
        }
        "set respawn max time" => {
            if args.len() != 2 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Set Respawn Max Time expects 2 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::SetRespawnMaxTime {
                target: next_arg(&mut it, src, name_pos)?,
                seconds: next_arg(&mut it, src, name_pos)?,
            })
        }
        "set player allowed heroes" => {
            if args.len() != 2 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Set Player Allowed Heroes expects 2 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::SetAllowedHeroes {
                target: next_arg(&mut it, src, name_pos)?,
                heroes: Some(next_arg(&mut it, src, name_pos)?),
            })
        }
        "reset player hero availability" => {
            if args.len() != 1 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Reset Player Hero Availability expects 1 argument",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::SetAllowedHeroes {
                target: next_arg(&mut it, src, name_pos)?,
                heroes: None,
            })
        }
        "set damage dealt" => {
            if args.len() != 2 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Set Damage Dealt expects 2 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::SetDamageDealt {
                target: next_arg(&mut it, src, name_pos)?,
                percent: next_arg(&mut it, src, name_pos)?,
            })
        }
        "set damage received" => {
            if args.len() != 2 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Set Damage Received expects 2 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::SetDamageReceived {
                target: next_arg(&mut it, src, name_pos)?,
                percent: next_arg(&mut it, src, name_pos)?,
            })
        }
        "set ammo" => {
            if args.len() != 3 {
                return Err(syntax_err(src, name_pos, "Set Ammo expects 3 arguments"));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::SetAmmo {
                target: next_arg(&mut it, src, name_pos)?,
                clip: next_arg(&mut it, src, name_pos)?,
                ammo: next_arg(&mut it, src, name_pos)?,
            })
        }
        "set max ammo" => {
            if args.len() != 3 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Set Max Ammo expects 3 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::SetMaxAmmo {
                target: next_arg(&mut it, src, name_pos)?,
                clip: next_arg(&mut it, src, name_pos)?,
                ammo: next_arg(&mut it, src, name_pos)?,
            })
        }
        "set ability cooldown" => {
            if args.len() != 3 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Set Ability Cooldown expects 3 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::SetAbilityCooldown {
                target: next_arg(&mut it, src, name_pos)?,
                button: next_arg(&mut it, src, name_pos)?,
                cooldown: next_arg(&mut it, src, name_pos)?,
            })
        }
        "wait until" => {
            if args.len() != 2 {
                return Err(syntax_err(src, name_pos, "Wait Until expects 2 arguments"));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::WaitUntil {
                condition: next_arg(&mut it, src, name_pos)?,
                timeout: next_arg(&mut it, src, name_pos)?,
            })
        }
        "allow button" => {
            if args.len() != 2 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Allow Button expects 2 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::AllowButton {
                target: next_arg(&mut it, src, name_pos)?,
                button: next_arg(&mut it, src, name_pos)?,
            })
        }
        "disallow button" => {
            if args.len() != 2 {
                return Err(syntax_err(
                    src,
                    name_pos,
                    "Disallow Button expects 2 arguments",
                ));
            }
            let mut it = args.into_iter();
            Ok(WorkshopAction::DisallowButton {
                target: next_arg(&mut it, src, name_pos)?,
                button: next_arg(&mut it, src, name_pos)?,
            })
        }
        _ => Ok(WorkshopAction::Unknown { name: lower, args }),
    }
}

fn expect_no_args(
    args: &[WorkshopExpr],
    name: &str,
    src: &str,
    pos: usize,
) -> Result<(), WorkshopParseError> {
    if args.is_empty() {
        Ok(())
    } else {
        Err(syntax_err(src, pos, format!("{name} expects 0 arguments")))
    }
}

/// `Global.A[1] = value`: the element form of an assignment.
fn store_element(
    target: WorkshopExpr,
    op: Option<WorkshopModifyOp>,
    value: WorkshopExpr,
) -> Option<WorkshopAction> {
    let WorkshopExpr::Call { name, args } = target else {
        return None;
    };
    if name != "value in array" {
        return None;
    }
    let mut args = args.into_iter();
    let (array, index) = (args.next()?, args.next()?);
    let (target, name) = match array {
        WorkshopExpr::GlobalVar(name) => (None, name),
        WorkshopExpr::PlayerVar { target, name } => (Some(*target), name),
        _ => return None,
    };
    Some(WorkshopAction::StoreAtIndex {
        target,
        name,
        index,
        op,
        value,
    })
}

fn try_parse_assignment(
    src: &str,
    start: usize,
    end: usize,
) -> Result<Option<WorkshopAction>, WorkshopParseError> {
    let stmt = &src[start..end];
    let bytes = stmt.as_bytes();
    let mut in_string = false;
    let mut paren_depth = 0usize;
    let mut bracket_depth = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        if b == b'"' {
            in_string = true;
            i += 1;
            continue;
        }
        match b {
            b'(' => paren_depth += 1,
            b')' => paren_depth = paren_depth.saturating_sub(1),
            b'[' => bracket_depth += 1,
            b']' => bracket_depth = bracket_depth.saturating_sub(1),
            b'+' | b'-' | b'*' | b'/'
                if paren_depth == 0 && bracket_depth == 0 && bytes.get(i + 1) == Some(&b'=') =>
            {
                let op = match b {
                    b'+' => WorkshopModifyOp::Add,
                    b'-' => WorkshopModifyOp::Subtract,
                    b'*' => WorkshopModifyOp::Multiply,
                    _ => WorkshopModifyOp::Divide,
                };
                let value = parse_complete_expr(src, start + i + 2, end)?;
                let target_expr = parse_complete_expr(src, start, start + i)?;
                return match target_expr {
                    WorkshopExpr::GlobalVar(name) => {
                        Ok(Some(WorkshopAction::ModifyGlobalVariable {
                            name,
                            op,
                            value,
                        }))
                    }
                    WorkshopExpr::PlayerVar { target, name } => {
                        Ok(Some(WorkshopAction::ModifyPlayerVariable {
                            target: *target,
                            name,
                            op,
                            value,
                        }))
                    }
                    other => store_element(other, Some(op), value)
                        .map(Some)
                        .ok_or_else(|| syntax_err(src, start + i, "invalid assignment target")),
                };
            }
            b'=' if paren_depth == 0
                && bracket_depth == 0
                && bytes.get(i + 1) != Some(&b'=')
                && (i == 0 || !matches!(bytes[i - 1], b'!' | b'<' | b'>' | b'=')) =>
            {
                let value = parse_complete_expr(src, start + i + 1, end)?;
                let target_expr = parse_complete_expr(src, start, start + i)?;
                return match target_expr {
                    WorkshopExpr::GlobalVar(name) => {
                        Ok(Some(WorkshopAction::SetGlobalVariable { name, value }))
                    }
                    WorkshopExpr::PlayerVar { target, name } => {
                        Ok(Some(WorkshopAction::SetPlayerVariable {
                            target: *target,
                            name,
                            value,
                        }))
                    }
                    other => store_element(other, None, value)
                        .map(Some)
                        .ok_or_else(|| syntax_err(src, start + i, "invalid assignment target")),
                };
            }
            _ => {}
        }
        i += 1;
    }
    Ok(None)
}

fn parse_complete_expr(
    src: &str,
    start: usize,
    end: usize,
) -> Result<WorkshopExpr, WorkshopParseError> {
    let mut parser = Parser::new_slice(src, start, end);
    let expr = parser.parse_expr()?;
    parser.skip_ws();
    if !parser.eof() {
        return Err(syntax_err(
            src,
            parser.pos(),
            "unexpected trailing tokens in expression",
        ));
    }
    Ok(expr)
}

fn parse_modify_op(
    label: &str,
    src: &str,
    pos: usize,
) -> Result<WorkshopModifyOp, WorkshopParseError> {
    match label.to_ascii_lowercase().as_str() {
        "add" => Ok(WorkshopModifyOp::Add),
        "subtract" => Ok(WorkshopModifyOp::Subtract),
        "multiply" => Ok(WorkshopModifyOp::Multiply),
        "divide" => Ok(WorkshopModifyOp::Divide),
        "min" => Ok(WorkshopModifyOp::Min),
        "max" => Ok(WorkshopModifyOp::Max),
        "append to array" => Ok(WorkshopModifyOp::AppendToArray),
        "remove from array by value" => Ok(WorkshopModifyOp::RemoveFromArrayByValue),
        "remove from array by index" => Ok(WorkshopModifyOp::RemoveFromArrayByIndex),
        other => Err(syntax_err(
            src,
            pos,
            format!("unsupported modify operation '{other}'"),
        )),
    }
}

/// `None` as a reevaluation choice. Some languages write it and `Null` with one word.
fn is_none_label(expr: &WorkshopExpr) -> bool {
    matches!(expr, WorkshopExpr::Null) || expr_as_label(expr).eq_ignore_ascii_case("none")
}
