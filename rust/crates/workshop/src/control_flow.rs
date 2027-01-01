//! Structured control-flow tables and runtime helpers for `orpheus-workshop`.

use crate::{
    ast::{WorkshopAction, WorkshopRule},
    vm::{EvalContext, WorkshopEffect, WorkshopValue, WorkshopVm},
};

/// Result of executing a control-flow or dummy-bot action in `WorkshopVm`.
pub(crate) enum FlowOutcome {
    Unhandled,
    Next,
    Jump(usize),
    Break,
}

/// Active block frame maintained across ticks when a rule suspends at `Wait`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ExecFrame {
    If {
        end_idx: usize,
    },
    While {
        start_idx: usize,
        end_idx: usize,
    },
    For {
        start_idx: usize,
        end_idx: usize,
        target: Option<u32>,
        var_name: String,
    },
}

impl ExecFrame {
    pub(crate) fn end_idx(&self) -> usize {
        match self {
            Self::If { end_idx } | Self::While { end_idx, .. } | Self::For { end_idx, .. } => {
                *end_idx
            }
        }
    }
}

enum OpenBlock {
    If { branches: Vec<usize> },
    While { start: usize },
    For { start: usize },
}

/// Precomputed jump targets for `If`/`Else If`/`Else`/`While`/`For`/`End` actions.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BlockTable {
    block_end: Vec<Option<usize>>,
    next_branch: Vec<Option<usize>>,
}

impl BlockTable {
    pub(crate) fn build(actions: &[WorkshopAction]) -> Self {
        let len = actions.len();
        let mut block_end = vec![None; len];
        let mut next_branch = vec![None; len];
        let mut stack: Vec<OpenBlock> = Vec::new();

        for (idx, action) in actions.iter().enumerate() {
            match action {
                WorkshopAction::If { .. } => {
                    stack.push(OpenBlock::If {
                        branches: vec![idx],
                    });
                }
                WorkshopAction::ElseIf { .. } | WorkshopAction::Else => {
                    if let Some(OpenBlock::If { branches }) = stack.last_mut() {
                        if let Some(&prev) = branches.last() {
                            next_branch[prev] = Some(idx);
                        }
                        branches.push(idx);
                    }
                }
                WorkshopAction::While { .. } => {
                    stack.push(OpenBlock::While { start: idx });
                }
                WorkshopAction::ForGlobalVariable { .. }
                | WorkshopAction::ForPlayerVariable { .. } => {
                    stack.push(OpenBlock::For { start: idx });
                }
                WorkshopAction::End => {
                    if let Some(open) = stack.pop() {
                        Self::close_block(open, idx, &mut block_end, &mut next_branch);
                    }
                }
                _ => {}
            }
        }

        // Unclosed blocks implicitly terminate at the end of the rule's actions.
        while let Some(open) = stack.pop() {
            Self::close_block(open, len, &mut block_end, &mut next_branch);
        }

        Self {
            block_end,
            next_branch,
        }
    }

    fn close_block(
        open: OpenBlock,
        end_idx: usize,
        block_end: &mut [Option<usize>],
        next_branch: &mut [Option<usize>],
    ) {
        match open {
            OpenBlock::If { branches } => {
                for &branch in &branches {
                    block_end[branch] = Some(end_idx);
                }
                if let Some(&last) = branches.last() {
                    if next_branch[last].is_none() {
                        next_branch[last] = Some(end_idx);
                    }
                }
            }
            OpenBlock::While { start } | OpenBlock::For { start } => {
                block_end[start] = Some(end_idx);
            }
        }
    }

    pub(crate) fn block_end(&self, idx: usize) -> Option<usize> {
        self.block_end.get(idx).copied().flatten()
    }

    pub(crate) fn end_of(&self, idx: usize, action_count: usize) -> usize {
        self.block_end(idx).unwrap_or(action_count)
    }

    pub(crate) fn next_branch_of(&self, idx: usize, fallback: usize) -> usize {
        self.next_branch
            .get(idx)
            .copied()
            .flatten()
            .unwrap_or(fallback)
    }
}

/// OW1 Workshop `For` loops use an exclusive stop bound and exit immediately when step == 0.
pub(crate) fn for_continues(cur: f64, stop: f64, step: f64) -> bool {
    if !cur.is_finite() || !stop.is_finite() || !step.is_finite() || step == 0.0 {
        return false;
    }
    if step > 0.0 { cur < stop } else { cur > stop }
}

/// Drop any active block frames whose `End` lies strictly before `target_pc`.
pub(crate) fn pop_exited_frames(frames: &mut Vec<ExecFrame>, target_pc: usize) {
    while frames
        .last()
        .is_some_and(|frame| frame.end_idx() < target_pc)
    {
        frames.pop();
    }
}

/// Compute the destination action index for `Skip(count)` / `Skip If(cond, count)`.
pub(crate) fn skip_target(pc: usize, count: f64, action_count: usize) -> usize {
    let skip = if count.is_finite() && count > 0.0 {
        count.round().min(action_count as f64) as usize
    } else {
        0
    };
    pc.saturating_add(1).saturating_add(skip)
}

/// Map OW1 Workshop team expressions (`Team 1`, `Team 2`, `Team(1)`, `Team(2)`) to 0 or 1.
pub(crate) fn parse_team_index(val: &WorkshopValue) -> u8 {
    match val {
        WorkshopValue::Number(n) if n.is_finite() => {
            if n.round() as i64 == 2 {
                1
            } else {
                0
            }
        }
        WorkshopValue::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "team 2" | "team2" | "2" => 1,
            _ => 0,
        },
        _ => 0,
    }
}

/// Parse an OW1 Workshop dummy-bot slot (`-1` = auto-allocate, `>= 0` = explicit slot).
pub(crate) fn parse_slot_index(val: &WorkshopValue) -> i32 {
    let n = val.as_f64();
    if !n.is_finite() {
        return -1;
    }
    let rounded = n.round();
    if rounded < 0.0 {
        -1
    } else {
        rounded.min(255.0) as i32
    }
}

/// Resolve a facing argument from either a vector or a Workshop direction constant name.
pub(crate) fn resolve_direction(val: &WorkshopValue) -> [f64; 3] {
    match val {
        WorkshopValue::Vector(v) => *v,
        WorkshopValue::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "up" => [0.0, 1.0, 0.0],
            "down" => [0.0, -1.0, 0.0],
            "backward" => [0.0, 0.0, -1.0],
            "left" => [1.0, 0.0, 0.0],
            "right" => [-1.0, 0.0, 0.0],
            _ => [0.0, 0.0, 1.0],
        },
        _ => [0.0, 0.0, 1.0],
    }
}

impl WorkshopVm {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn try_step_control_flow(
        &mut self,
        rule: &WorkshopRule,
        action: &WorkshopAction,
        pc: usize,
        table: &BlockTable,
        ctx: &EvalContext<'_>,
        frames: &mut Vec<ExecFrame>,
        effects: &mut Vec<WorkshopEffect>,
    ) -> FlowOutcome {
        let len = rule.actions.len();
        match action {
            WorkshopAction::Loop => {
                frames.clear();
                FlowOutcome::Jump(0)
            }
            WorkshopAction::LoopIf { condition } => {
                if self.eval_expr(condition, ctx).as_bool() {
                    frames.clear();
                    FlowOutcome::Jump(0)
                } else {
                    FlowOutcome::Next
                }
            }
            WorkshopAction::LoopIfConditionIsTrue => {
                if self.conditions_met(rule, ctx) {
                    frames.clear();
                    FlowOutcome::Jump(0)
                } else {
                    FlowOutcome::Next
                }
            }
            WorkshopAction::LoopIfConditionIsFalse => {
                if !self.conditions_met(rule, ctx) {
                    frames.clear();
                    FlowOutcome::Jump(0)
                } else {
                    FlowOutcome::Next
                }
            }
            WorkshopAction::Abort => FlowOutcome::Break,
            WorkshopAction::AbortIf { condition } => {
                if self.eval_expr(condition, ctx).as_bool() {
                    FlowOutcome::Break
                } else {
                    FlowOutcome::Next
                }
            }
            WorkshopAction::AbortIfConditionIsTrue => {
                if self.conditions_met(rule, ctx) {
                    FlowOutcome::Break
                } else {
                    FlowOutcome::Next
                }
            }
            WorkshopAction::AbortIfConditionIsFalse => {
                if !self.conditions_met(rule, ctx) {
                    FlowOutcome::Break
                } else {
                    FlowOutcome::Next
                }
            }
            WorkshopAction::Skip { count } => {
                let n = self.eval_expr(count, ctx).as_f64();
                let dst = skip_target(pc, n, len);
                pop_exited_frames(frames, dst);
                FlowOutcome::Jump(dst)
            }
            WorkshopAction::SkipIf { condition, count } => {
                if self.eval_expr(condition, ctx).as_bool() {
                    let n = self.eval_expr(count, ctx).as_f64();
                    let dst = skip_target(pc, n, len);
                    pop_exited_frames(frames, dst);
                    FlowOutcome::Jump(dst)
                } else {
                    FlowOutcome::Next
                }
            }
            WorkshopAction::If { condition } => {
                let end_idx = table.end_of(pc, len);
                if self.eval_expr(condition, ctx).as_bool() {
                    frames.push(ExecFrame::If { end_idx });
                    FlowOutcome::Next
                } else {
                    let next = table.next_branch_of(pc, end_idx);
                    let dst = if next == end_idx {
                        end_idx.saturating_add(1)
                    } else {
                        next
                    };
                    FlowOutcome::Jump(dst)
                }
            }
            WorkshopAction::ElseIf { condition } => {
                let Some(end_idx) = table.block_end(pc) else {
                    return FlowOutcome::Next;
                };
                if matches!(frames.last(), Some(ExecFrame::If { end_idx: top }) if *top == end_idx)
                {
                    frames.pop();
                    return FlowOutcome::Jump(end_idx.saturating_add(1));
                }
                if self.eval_expr(condition, ctx).as_bool() {
                    frames.push(ExecFrame::If { end_idx });
                    FlowOutcome::Next
                } else {
                    let next = table.next_branch_of(pc, end_idx);
                    let dst = if next == end_idx {
                        end_idx.saturating_add(1)
                    } else {
                        next
                    };
                    FlowOutcome::Jump(dst)
                }
            }
            WorkshopAction::Else => {
                let Some(end_idx) = table.block_end(pc) else {
                    return FlowOutcome::Next;
                };
                if matches!(frames.last(), Some(ExecFrame::If { end_idx: top }) if *top == end_idx)
                {
                    frames.pop();
                    return FlowOutcome::Jump(end_idx.saturating_add(1));
                }
                frames.push(ExecFrame::If { end_idx });
                FlowOutcome::Next
            }
            WorkshopAction::While { condition } => {
                let end_idx = table.end_of(pc, len);
                if self.eval_expr(condition, ctx).as_bool() {
                    frames.push(ExecFrame::While {
                        start_idx: pc,
                        end_idx,
                    });
                    FlowOutcome::Next
                } else {
                    FlowOutcome::Jump(end_idx.saturating_add(1))
                }
            }
            WorkshopAction::ForGlobalVariable {
                name,
                range_start,
                range_stop,
                step,
            } => {
                let end_idx = table.end_of(pc, len);
                let start = self.eval_expr(range_start, ctx).as_f64();
                let stop = self.eval_expr(range_stop, ctx).as_f64();
                let step_val = self.eval_expr(step, ctx).as_f64();
                let key = name.to_ascii_lowercase();
                self.global_vars
                    .insert(key.clone(), WorkshopValue::Number(start));
                if for_continues(start, stop, step_val) {
                    frames.push(ExecFrame::For {
                        start_idx: pc,
                        end_idx,
                        target: None,
                        var_name: key,
                    });
                    FlowOutcome::Next
                } else {
                    FlowOutcome::Jump(end_idx.saturating_add(1))
                }
            }
            WorkshopAction::ForPlayerVariable {
                target,
                name,
                range_start,
                range_stop,
                step,
            } => {
                let end_idx = table.end_of(pc, len);
                let Some(entity) = self.eval_expr(target, ctx).as_entity() else {
                    return FlowOutcome::Jump(end_idx.saturating_add(1));
                };
                let start = self.eval_expr(range_start, ctx).as_f64();
                let stop = self.eval_expr(range_stop, ctx).as_f64();
                let step_val = self.eval_expr(step, ctx).as_f64();
                let key = name.to_ascii_lowercase();
                self.player_vars
                    .entry(entity)
                    .or_default()
                    .insert(key.clone(), WorkshopValue::Number(start));
                if for_continues(start, stop, step_val) {
                    frames.push(ExecFrame::For {
                        start_idx: pc,
                        end_idx,
                        target: Some(entity),
                        var_name: key,
                    });
                    FlowOutcome::Next
                } else {
                    FlowOutcome::Jump(end_idx.saturating_add(1))
                }
            }
            WorkshopAction::End => self.step_end_action(rule, pc, ctx, frames),
            WorkshopAction::CreateDummyBot {
                hero,
                team,
                slot,
                position,
                facing,
            } => {
                let hero_name = self.eval_expr(hero, ctx).as_display_string();
                let team_idx = parse_team_index(&self.eval_expr(team, ctx));
                let slot_idx = parse_slot_index(&self.eval_expr(slot, ctx));
                let pos = self.resolve_point(position, ctx);
                let dir = resolve_direction(&self.eval_expr(facing, ctx));
                effects.push(WorkshopEffect::CreateDummyBot {
                    hero: hero_name,
                    team: team_idx,
                    slot: slot_idx,
                    position: pos,
                    facing: dir,
                });
                FlowOutcome::Next
            }
            WorkshopAction::DestroyDummyBot { team, slot } => {
                let team_idx = parse_team_index(&self.eval_expr(team, ctx));
                let slot_val = self.eval_expr(slot, ctx).as_f64();
                if slot_val.is_finite() && slot_val >= 0.0 {
                    effects.push(WorkshopEffect::DestroyDummyBot {
                        team: team_idx,
                        slot: slot_val.round().min(255.0) as u8,
                    });
                }
                FlowOutcome::Next
            }
            WorkshopAction::DestroyAllDummyBots => {
                effects.push(WorkshopEffect::DestroyAllDummyBots);
                FlowOutcome::Next
            }
            _ => FlowOutcome::Unhandled,
        }
    }

    fn step_end_action(
        &mut self,
        rule: &WorkshopRule,
        pc: usize,
        ctx: &EvalContext<'_>,
        frames: &mut Vec<ExecFrame>,
    ) -> FlowOutcome {
        if !frames.last().is_some_and(|f| f.end_idx() == pc) {
            return FlowOutcome::Next;
        }
        let Some(frame) = frames.pop() else {
            return FlowOutcome::Next;
        };
        match frame {
            ExecFrame::If { .. } => FlowOutcome::Next,
            ExecFrame::While { start_idx, .. } => FlowOutcome::Jump(start_idx),
            ExecFrame::For {
                start_idx,
                end_idx,
                target,
                var_name,
            } => {
                let (stop, step_val) = match rule.actions.get(start_idx) {
                    Some(WorkshopAction::ForGlobalVariable {
                        range_stop, step, ..
                    })
                    | Some(WorkshopAction::ForPlayerVariable {
                        range_stop, step, ..
                    }) => (
                        self.eval_expr(range_stop, ctx).as_f64(),
                        self.eval_expr(step, ctx).as_f64(),
                    ),
                    _ => return FlowOutcome::Next,
                };
                let cur = match target {
                    None => self
                        .global_vars
                        .get(&var_name)
                        .map(WorkshopValue::as_f64)
                        .unwrap_or(0.0),
                    Some(entity) => self
                        .player_vars
                        .get(&entity)
                        .and_then(|m| m.get(&var_name))
                        .map(WorkshopValue::as_f64)
                        .unwrap_or(0.0),
                };
                let next = cur + step_val;
                match target {
                    None => {
                        self.global_vars
                            .insert(var_name.clone(), WorkshopValue::Number(next));
                    }
                    Some(entity) => {
                        self.player_vars
                            .entry(entity)
                            .or_default()
                            .insert(var_name.clone(), WorkshopValue::Number(next));
                    }
                }
                if for_continues(next, stop, step_val) {
                    frames.push(ExecFrame::For {
                        start_idx,
                        end_idx,
                        target,
                        var_name,
                    });
                    FlowOutcome::Jump(start_idx.saturating_add(1))
                } else {
                    FlowOutcome::Next
                }
            }
        }
    }
}
