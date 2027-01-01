//! Deterministic Layer 2 Overwatch 1 Workshop VM (`orpheus-workshop`).
//!
//! Executes parsed `WorkshopProgram` rules on integer 16ms command ticks (`62.5 Hz`)
//! strictly after Layer 1 ECS/StateScript and strictly before Layer 3 Lua Super-Mods.
//! Emits pure-data `WorkshopEffect` commands so room simulation remains decoupled.

use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

use serde::{Deserialize, Serialize};

use crate::{
    ast::{
        WorkshopAction, WorkshopBinOp, WorkshopEventKind, WorkshopExpr, WorkshopModifyOp,
        WorkshopProgram, WorkshopRule, WorkshopTeamFilter, WorkshopUnaryOp, WorkshopWaitBehavior,
    },
    bot_control::{ActiveFacing, ActiveThrottle},
    control_flow::{BlockTable, ExecFrame, FlowOutcome},
    math::arithmetic,
    values::{DEFAULT_WORKSHOP_SEED, WorkshopRng},
};

pub use crate::world::{
    WorkshopEffect, WorkshopEvent, WorkshopGround, WorkshopPlayerState, WorkshopSight,
    WorkshopSightBarriers, WorkshopWorldSnapshot,
};

pub(crate) const TICKS_PER_SECOND: f64 = 62.5;
const MAX_ACTIONS_PER_RULE_EXEC: usize = 2048;
const MAX_CALL_DEPTH: usize = 32;
pub(crate) const MAX_ACTIONS_PER_STEP: usize = 16_384;
pub(crate) const MAX_ARRAY_LEN: usize = 256;
const MAX_HUD_TEXTS: usize = 128;
const MAX_STARTED_RULES: usize = 1024;
/// Values one variable may hold, nested arrays included.
const MAX_NESTED_VALUES: usize = 16_384;

/// Runtime value stored in OW1 Workshop global/player variables and expression stacks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum WorkshopValue {
    Null,
    Bool(bool),
    Number(f64),
    Vector([f64; 3]),
    Entity(u32),
    String(String),
    Array(Vec<WorkshopValue>),
}

impl WorkshopValue {
    pub fn as_bool(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(b) => *b,
            Self::Number(n) => n.is_finite() && *n != 0.0,
            Self::Vector(v) => v[0] != 0.0 || v[1] != 0.0 || v[2] != 0.0,
            Self::Entity(e) => *e != 0,
            Self::String(s) => !s.is_empty(),
            Self::Array(items) => !items.is_empty(),
        }
    }

    pub fn as_f64(&self) -> f64 {
        match self {
            Self::Number(n) if n.is_finite() => *n,
            Self::Bool(true) => 1.0,
            _ => 0.0,
        }
    }

    pub fn as_vec3(&self) -> [f64; 3] {
        match self {
            Self::Vector(v) => *v,
            _ => [0.0; 3],
        }
    }

    pub fn as_entity(&self) -> Option<u32> {
        match self {
            Self::Entity(e) if *e != 0 => Some(*e),
            _ => None,
        }
    }

    /// Extracts one or more player entity IDs from a single entity or an array of entities.
    pub fn as_entities(&self) -> Vec<u32> {
        match self {
            Self::Entity(e) if *e != 0 => vec![*e],
            Self::Array(items) => items.iter().filter_map(Self::as_entity).collect(),
            _ => Vec::new(),
        }
    }

    pub fn as_array(&self) -> Vec<WorkshopValue> {
        match self {
            Self::Array(items) => items.clone(),
            Self::Null => Vec::new(),
            other => vec![other.clone()],
        }
    }

    pub fn as_display_string(&self) -> String {
        match self {
            Self::Null => String::from("Null"),
            Self::Bool(b) => b.to_string(),
            Self::Number(n) => {
                if (n - n.round()).abs() < 1e-6 {
                    format!("{}", n.round() as i64)
                } else {
                    format!("{n:.2}")
                }
            }
            Self::Vector(v) => format!("({:.2}, {:.2}, {:.2})", v[0], v[1], v[2]),
            Self::Entity(e) => format!("Entity(0x{e:08X})"),
            Self::String(s) => s.clone(),
            Self::Array(items) => {
                let rendered: Vec<String> =
                    items.iter().map(WorkshopValue::as_display_string).collect();
                format!("[{}]", rendered.join(", "))
            }
        }
    }
}

/// Active Workshop HUD Text entry created via `Create HUD Text`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkshopHudText {
    pub id: u32,
    pub audience: Option<u32>,
    pub header: String,
    pub subheader: String,
    pub text: String,
    pub location: String,
    pub sort_order: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct ActiveChase {
    destination: f64,
    rate_per_sec: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct SuspendedRule {
    pub(crate) event_player: Option<u32>,
    pub(crate) attacker: Option<u32>,
    pub(crate) victim: Option<u32>,
    pub(crate) healer: Option<u32>,
    pub(crate) critical: bool,
    damage: f64,
    pub(crate) at: RuleCursor,
    /// Rules waiting for this subroutine, the outermost first.
    pub(crate) callers: Vec<RuleCursor>,
    resume_tick: u32,
    behavior: WorkshopWaitBehavior,
    /// Wakes the rule early once this holds.
    wait_until: Option<WorkshopExpr>,
}

/// A place in a rule's action list.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RuleCursor {
    rule_index: usize,
    next_action: usize,
    pub(crate) frames: Vec<ExecFrame>,
}

impl RuleCursor {
    fn start(rule_index: usize) -> Self {
        Self {
            rule_index,
            next_action: 0,
            frames: Vec::new(),
        }
    }
}

/// Why an action list stopped.
enum RuleStop {
    Finished,
    Waiting(SuspendedRule),
    Calling { callee: usize, back: RuleCursor },
}

/// Diagnostic summary of the active Layer 2 OW1 Workshop VM (for Web 3D Inspector).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkshopStatus {
    pub rule_count: usize,
    pub active_rules: usize,
    pub global_variables: BTreeMap<String, String>,
    pub pending_waits: usize,
    pub active_hud_texts: usize,
    pub active_chases: usize,
}

/// Per-room deterministic Layer 2 OW1 Workshop virtual machine.
#[derive(Clone, Debug)]
pub struct WorkshopVm {
    program: WorkshopProgram,
    /// The program's rules with their block tables, shared so a tick copies nothing.
    rules: Arc<Vec<(WorkshopRule, BlockTable)>>,
    pub(crate) global_vars: BTreeMap<String, WorkshopValue>,
    pub(crate) player_vars: HashMap<u32, BTreeMap<String, WorkshopValue>>,
    /// Edge-triggered condition memory for `Ongoing - Global` / `Ongoing - Each Player` rules.
    pub(crate) ongoing_latched: HashMap<(usize, u32), bool>,
    pub(crate) suspended: Vec<SuspendedRule>,
    /// Rules this tick has yet to look at, last one first.
    resuming: Vec<SuspendedRule>,
    hud_texts: BTreeMap<u32, WorkshopHudText>,
    pub(crate) hud_sources: BTreeMap<u32, crate::hud::HudSource>,
    pub(crate) hud_views: Vec<crate::hud::WorkshopHudView>,
    pub(crate) mark_sources: BTreeMap<u32, crate::marks::MarkSource>,
    pub(crate) mark_views: Vec<crate::marks::WorkshopMarkView>,
    pub(crate) eye_view: Option<crate::marks::WorkshopEyeView>,
    last_text_id: u32,
    global_chases: BTreeMap<String, ActiveChase>,
    pub(crate) player_chases: HashMap<(u32, String), ActiveChase>,
    pub(crate) active_facings: BTreeMap<u32, ActiveFacing>,
    pub(crate) active_throttles: BTreeMap<u32, ActiveThrottle>,
    pub(crate) rng: WorkshopRng,
    pub(crate) last_step_actions: usize,
    pub setting_overrides: BTreeMap<String, f64>,
    pub(crate) last_created_entity: u32,
    pub(crate) created_entities: BTreeMap<u32, (String, Vec<WorkshopValue>)>,
    next_entity_id: u32,
}

impl WorkshopVm {
    pub fn new(program: WorkshopProgram) -> Self {
        Self::with_seed(program, DEFAULT_WORKSHOP_SEED)
    }

    pub fn with_seed(program: WorkshopProgram, seed: u64) -> Self {
        let rules = program
            .rules
            .iter()
            .map(|rule| (rule.clone(), BlockTable::build(&rule.actions)))
            .collect();
        Self {
            program,
            rules: Arc::new(rules),
            global_vars: BTreeMap::new(),
            player_vars: HashMap::new(),
            ongoing_latched: HashMap::new(),
            suspended: Vec::new(),
            resuming: Vec::new(),
            hud_texts: BTreeMap::new(),
            hud_sources: BTreeMap::new(),
            hud_views: Vec::new(),
            mark_sources: BTreeMap::new(),
            mark_views: Vec::new(),
            eye_view: None,
            last_text_id: 0,
            global_chases: BTreeMap::new(),
            player_chases: HashMap::new(),
            active_facings: BTreeMap::new(),
            active_throttles: BTreeMap::new(),
            rng: WorkshopRng::new(seed),
            last_step_actions: 0,
            setting_overrides: BTreeMap::new(),
            last_created_entity: 0,
            created_entities: BTreeMap::new(),
            next_entity_id: 1,
        }
    }

    pub fn program(&self) -> &WorkshopProgram {
        &self.program
    }

    /// Set a Workshop setting override by category and name.
    pub fn set_setting_override(&mut self, category: &str, name: &str, value: f64) {
        self.setting_overrides
            .insert(format!("{category}/{name}").to_ascii_lowercase(), value);
    }

    pub fn global_var(&self, name: &str) -> Option<&WorkshopValue> {
        self.global_vars.get(&name.to_ascii_lowercase())
    }

    pub fn player_var(&self, entity: u32, name: &str) -> Option<&WorkshopValue> {
        self.player_vars
            .get(&entity)
            .and_then(|map| map.get(&name.to_ascii_lowercase()))
    }

    pub fn hud_texts(&self) -> &BTreeMap<u32, WorkshopHudText> {
        &self.hud_texts
    }

    pub fn last_text_id(&self) -> u32 {
        self.last_text_id
    }

    pub fn status(&self) -> WorkshopStatus {
        WorkshopStatus {
            rule_count: self.program.rules.len(),
            active_rules: self.program.rules.iter().filter(|r| !r.disabled).count(),
            global_variables: self
                .global_vars
                .iter()
                .map(|(k, v)| (k.clone(), v.as_display_string()))
                .collect(),
            pending_waits: self.suspended.len(),
            active_hud_texts: self.hud_texts.len(),
            active_chases: self.global_chases.len() + self.player_chases.len(),
        }
    }

    fn advance_chases(&mut self) {
        let dt = 1.0 / TICKS_PER_SECOND;
        let mut finished_globals = Vec::new();
        for (name, chase) in &self.global_chases {
            let cur = self
                .global_vars
                .get(name)
                .map(WorkshopValue::as_f64)
                .unwrap_or(0.0);
            let next = step_chase(cur, chase.destination, chase.rate_per_sec * dt);
            self.global_vars
                .insert(name.clone(), WorkshopValue::Number(next));
            if (next - chase.destination).abs() < 1e-6 {
                finished_globals.push(name.clone());
            }
        }
        for name in finished_globals {
            self.global_chases.remove(&name);
        }

        let mut finished_players = Vec::new();
        for ((entity, name), chase) in &self.player_chases {
            let cur = self
                .player_vars
                .get(entity)
                .and_then(|m| m.get(name))
                .map(WorkshopValue::as_f64)
                .unwrap_or(0.0);
            let next = step_chase(cur, chase.destination, chase.rate_per_sec * dt);
            self.player_vars
                .entry(*entity)
                .or_default()
                .insert(name.clone(), WorkshopValue::Number(next));
            if (next - chase.destination).abs() < 1e-6 {
                finished_players.push((*entity, name.clone()));
            }
        }
        for key in finished_players {
            self.player_chases.remove(&key);
        }
    }

    /// Advance chases, `Wait` timers, and evaluate `Ongoing - Global` & `Ongoing - Each Player` rules.
    pub fn step_tick(&mut self, world: &WorkshopWorldSnapshot) -> Vec<WorkshopEffect> {
        self.advance_chases();
        let mut effects = Vec::new();
        let mut remaining_budget = MAX_ACTIONS_PER_STEP;

        // 1. Resume suspended Wait() rules whose resume_tick has arrived.
        self.resuming = std::mem::take(&mut self.suspended);
        self.resuming.reverse();
        let rules = Arc::clone(&self.rules);
        while let Some(task) = self.resuming.pop() {
            // A subroutine waits under the conditions of the rule that called it.
            let root = task.callers.first().unwrap_or(&task.at).rule_index;
            let Some((rule, _)) = rules.get(root) else {
                continue;
            };
            let ctx = EvalContext {
                world,
                event_player: task.event_player,
                attacker: task.attacker,
                victim: task.victim,
                healer: task.healer,
                critical: task.critical,
                damage: task.damage,
                current_array_element: None,
                current_array_index: None,
            };
            if task.behavior == WorkshopWaitBehavior::AbortWhenFalse
                && !self.conditions_met(rule, &ctx)
            {
                continue;
            }
            let until_met = task
                .wait_until
                .as_ref()
                .is_some_and(|cond| self.eval_expr(cond, &ctx).as_bool());
            if !until_met && world.tick < task.resume_tick {
                self.suspended.push(task);
                continue;
            }
            let mut new_waits = Vec::new();
            self.execute_actions(
                task.at,
                task.callers,
                &ctx,
                &mut effects,
                &mut remaining_budget,
                &mut new_waits,
            );
            self.suspended.extend(new_waits);
        }

        // 2. Evaluate Ongoing - Global & Ongoing - Each Player rules.
        for (rule_index, (rule, _)) in rules.iter().enumerate() {
            if rule.disabled || remaining_budget == 0 {
                continue;
            }
            match rule.event {
                WorkshopEventKind::OngoingGlobal => {
                    let ctx = EvalContext {
                        world,
                        event_player: None,
                        attacker: None,
                        victim: None,
                        healer: None,
                        critical: false,
                        damage: 0.0,
                        current_array_element: None,
                        current_array_index: None,
                    };
                    let met = self.conditions_met(rule, &ctx);
                    let prev = self
                        .ongoing_latched
                        .insert((rule_index, 0), met)
                        .unwrap_or(false);
                    if met && !prev && !self.rule_running(rule_index, None) {
                        let mut new_waits = Vec::new();
                        self.execute_actions(
                            RuleCursor::start(rule_index),
                            Vec::new(),
                            &ctx,
                            &mut effects,
                            &mut remaining_budget,
                            &mut new_waits,
                        );
                        self.suspended.extend(new_waits);
                    }
                }
                WorkshopEventKind::OngoingEachPlayer => {
                    for player in &world.players {
                        if !player_matches_filter(player, rule) {
                            continue;
                        }
                        let ctx = EvalContext {
                            world,
                            event_player: Some(player.entity),
                            attacker: None,
                            victim: None,
                            healer: None,
                            critical: false,
                            damage: 0.0,
                            current_array_element: None,
                            current_array_index: None,
                        };
                        let met = self.conditions_met(rule, &ctx);
                        let prev = self
                            .ongoing_latched
                            .insert((rule_index, player.entity), met)
                            .unwrap_or(false);
                        if met && !prev && !self.rule_running(rule_index, Some(player.entity)) {
                            let mut new_waits = Vec::new();
                            self.execute_actions(
                                RuleCursor::start(rule_index),
                                Vec::new(),
                                &ctx,
                                &mut effects,
                                &mut remaining_budget,
                                &mut new_waits,
                            );
                            self.suspended.extend(new_waits);
                        }
                    }
                }
                _ => {}
            }
        }
        self.reevaluate_continuous_controls(world, &mut effects);
        self.refresh_hud(world);
        self.last_step_actions = MAX_ACTIONS_PER_STEP.saturating_sub(remaining_budget);
        effects
    }

    /// Dispatch a discrete OW1 Workshop event (`Player Dealt Damage`, `Player Joined Match`, etc.).
    pub fn dispatch_event(
        &mut self,
        world: &WorkshopWorldSnapshot,
        event: WorkshopEvent,
    ) -> Vec<WorkshopEffect> {
        let mut effects = Vec::new();
        let mut remaining_budget = MAX_ACTIONS_PER_STEP;
        let rules = Arc::clone(&self.rules);
        for (rule_index, (rule, _)) in rules.iter().enumerate() {
            if rule.disabled || rule.event != event.kind || remaining_budget == 0 {
                continue;
            }
            if let Some(ep) = event.event_player {
                if let Some(player) = world.player(ep) {
                    if !player_matches_filter(player, rule) {
                        continue;
                    }
                }
            }
            let ctx = EvalContext {
                world,
                event_player: event.event_player,
                attacker: event.attacker,
                victim: event.victim,
                healer: event.healer,
                critical: event.critical,
                damage: event.damage,
                current_array_element: None,
                current_array_index: None,
            };
            if !self.rule_running(rule_index, event.event_player) && self.conditions_met(rule, &ctx)
            {
                let mut new_waits = Vec::new();
                self.execute_actions(
                    RuleCursor::start(rule_index),
                    Vec::new(),
                    &ctx,
                    &mut effects,
                    &mut remaining_budget,
                    &mut new_waits,
                );
                self.suspended.extend(new_waits);
            }
        }
        effects
    }

    /// A rule does not start again for a player while it is still waiting for that player.
    fn rule_running(&self, rule_index: usize, event_player: Option<u32>) -> bool {
        self.suspended.iter().any(|task| {
            task.event_player == event_player
                && task.callers.first().unwrap_or(&task.at).rule_index == rule_index
        })
    }

    pub(crate) fn conditions_met(&mut self, rule: &WorkshopRule, ctx: &EvalContext<'_>) -> bool {
        rule.conditions
            .iter()
            .all(|cond| self.eval_expr(cond, ctx).as_bool())
    }

    /// Run a rule to its end or its next `Wait`, going in and out of subroutines.
    #[allow(clippy::too_many_arguments)]
    fn execute_actions(
        &mut self,
        mut at: RuleCursor,
        mut callers: Vec<RuleCursor>,
        ctx: &EvalContext<'_>,
        effects: &mut Vec<WorkshopEffect>,
        remaining_budget: &mut usize,
        waits_out: &mut Vec<SuspendedRule>,
    ) {
        loop {
            at = match self.run_action_list(at, ctx, effects, remaining_budget) {
                RuleStop::Finished => match callers.pop() {
                    Some(caller) => caller,
                    None => return,
                },
                RuleStop::Waiting(mut task) => {
                    task.callers = callers;
                    waits_out.push(task);
                    return;
                }
                RuleStop::Calling { back, .. } if callers.len() >= MAX_CALL_DEPTH => back,
                RuleStop::Calling { callee, back } => {
                    callers.push(back);
                    RuleCursor::start(callee)
                }
            };
        }
    }

    /// Queue a rule to run beside the current one, for the same event player.
    fn start_rule(&mut self, callee: usize, restart: bool, ctx: &EvalContext<'_>) {
        let running = |task: &SuspendedRule| {
            task.event_player == ctx.event_player
                && task.callers.first().unwrap_or(&task.at).rule_index == callee
        };
        if restart {
            self.suspended.retain(|task| !running(task));
            self.resuming.retain(|task| !running(task));
        } else if self.suspended.iter().chain(&self.resuming).any(running) {
            return;
        }
        if self.suspended.len() >= MAX_STARTED_RULES {
            return;
        }
        self.suspended.push(SuspendedRule {
            event_player: ctx.event_player,
            attacker: ctx.attacker,
            victim: ctx.victim,
            healer: ctx.healer,
            critical: ctx.critical,
            damage: ctx.damage,
            at: RuleCursor::start(callee),
            callers: Vec::new(),
            resume_tick: ctx.world.tick,
            behavior: WorkshopWaitBehavior::IgnoreCondition,
            wait_until: None,
        });
    }

    fn subroutine_index(&self, name: &str) -> Option<usize> {
        self.rules
            .iter()
            .position(|(rule, _)| !rule.disabled && rule.subroutine.as_deref() == Some(name))
    }

    fn run_action_list(
        &mut self,
        at: RuleCursor,
        ctx: &EvalContext<'_>,
        effects: &mut Vec<WorkshopEffect>,
        remaining_budget: &mut usize,
    ) -> RuleStop {
        let rules = Arc::clone(&self.rules);
        let RuleCursor {
            rule_index,
            next_action: mut pc,
            mut frames,
        } = at;
        let Some((rule, table)) = rules.get(rule_index) else {
            return RuleStop::Finished;
        };
        let mut rule_steps = 0usize;
        while pc < rule.actions.len() {
            // Out of actions for this tick: go on from here in the next one.
            if *remaining_budget == 0 || rule_steps >= MAX_ACTIONS_PER_RULE_EXEC {
                return RuleStop::Waiting(SuspendedRule {
                    event_player: ctx.event_player,
                    attacker: ctx.attacker,
                    victim: ctx.victim,
                    healer: ctx.healer,
                    critical: ctx.critical,
                    damage: ctx.damage,
                    at: RuleCursor {
                        rule_index,
                        next_action: pc,
                        frames,
                    },
                    callers: Vec::new(),
                    resume_tick: ctx.world.tick.saturating_add(1),
                    behavior: WorkshopWaitBehavior::IgnoreCondition,
                    wait_until: None,
                });
            }
            *remaining_budget -= 1;
            rule_steps += 1;
            let action = &rule.actions[pc];
            match self.try_step_control_flow(rule, action, pc, table, ctx, &mut frames, effects) {
                FlowOutcome::Unhandled => {}
                FlowOutcome::Next => {
                    pc += 1;
                    continue;
                }
                FlowOutcome::Jump(target_pc) => {
                    pc = target_pc;
                    continue;
                }
                FlowOutcome::Break => break,
            }
            if self.try_step_bot_control(action, ctx, effects) {
                pc += 1;
                continue;
            }
            match action {
                WorkshopAction::StoreAtIndex {
                    target,
                    name,
                    index,
                    op,
                    value,
                } => self.store_at_index(target.as_ref(), name, index, *op, value, ctx),
                WorkshopAction::CallSubroutine { name } => {
                    if let Some(callee) = self.subroutine_index(name) {
                        return RuleStop::Calling {
                            callee,
                            back: RuleCursor {
                                rule_index,
                                next_action: pc + 1,
                                frames,
                            },
                        };
                    }
                }
                WorkshopAction::StartRule { name, restart } => {
                    if let Some(callee) = self.subroutine_index(name) {
                        self.start_rule(callee, *restart, ctx);
                    }
                }
                WorkshopAction::SetGlobalVariable { name, value } => {
                    let val = self.eval_expr(value, ctx);
                    self.global_vars.insert(name.to_ascii_lowercase(), val);
                }
                WorkshopAction::ModifyGlobalVariable { name, op, value } => {
                    let key = name.to_ascii_lowercase();
                    let cur = self
                        .global_vars
                        .get(&key)
                        .cloned()
                        .unwrap_or(WorkshopValue::Number(0.0));
                    let rhs = self.eval_expr(value, ctx);
                    let next = apply_modify_op(&cur, *op, &rhs);
                    self.global_vars.insert(key, next);
                }
                WorkshopAction::SetPlayerVariable {
                    target,
                    name,
                    value,
                } => {
                    for entity in self.eval_expr(target, ctx).as_entities() {
                        let val = self.eval_expr(value, ctx);
                        self.player_vars
                            .entry(entity)
                            .or_default()
                            .insert(name.to_ascii_lowercase(), val);
                    }
                }
                WorkshopAction::ModifyPlayerVariable {
                    target,
                    name,
                    op,
                    value,
                } => {
                    for entity in self.eval_expr(target, ctx).as_entities() {
                        let key = name.to_ascii_lowercase();
                        let cur = self
                            .player_vars
                            .get(&entity)
                            .and_then(|m| m.get(&key))
                            .cloned()
                            .unwrap_or(WorkshopValue::Number(0.0));
                        let rhs = self.eval_expr(value, ctx);
                        let next = apply_modify_op(&cur, *op, &rhs);
                        self.player_vars
                            .entry(entity)
                            .or_default()
                            .insert(key, next);
                    }
                }
                WorkshopAction::Teleport { target, position } => {
                    for entity in self.eval_expr(target, ctx).as_entities() {
                        let pos = self.resolve_point(position, ctx);
                        effects.push(WorkshopEffect::Teleport {
                            entity,
                            position: pos,
                        });
                    }
                }
                WorkshopAction::ApplyImpulse {
                    target,
                    direction,
                    speed,
                } => {
                    for entity in self.eval_expr(target, ctx).as_entities() {
                        let dir = self.eval_expr(direction, ctx).as_vec3();
                        let spd = self.eval_expr(speed, ctx).as_f64();
                        let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
                        let vel = if len > 1e-6 {
                            [dir[0] / len * spd, dir[1] / len * spd, dir[2] / len * spd]
                        } else {
                            [0.0, spd, 0.0]
                        };
                        effects.push(WorkshopEffect::ApplyImpulse {
                            entity,
                            velocity: vel,
                        });
                    }
                }
                WorkshopAction::SetGravity { target, percent } => {
                    for entity in self.eval_expr(target, ctx).as_entities() {
                        let percent = self.eval_expr(percent, ctx).as_f64();
                        if percent.is_finite() {
                            effects.push(WorkshopEffect::SetGravityPercent { entity, percent });
                        }
                    }
                }
                WorkshopAction::SetMoveSpeed { target, percent } => {
                    for entity in self.eval_expr(target, ctx).as_entities() {
                        let percent = self.eval_expr(percent, ctx).as_f64();
                        if percent.is_finite() {
                            effects.push(WorkshopEffect::SetMoveSpeedPercent { entity, percent });
                        }
                    }
                }
                WorkshopAction::Damage {
                    target,
                    damager,
                    amount,
                } => {
                    for entity in self.eval_expr(target, ctx).as_entities() {
                        let attacker = damager
                            .as_ref()
                            .and_then(|e| self.eval_expr(e, ctx).as_entity());
                        effects.push(WorkshopEffect::Damage {
                            target: entity,
                            attacker,
                            amount: self.eval_expr(amount, ctx).as_f64().max(0.0),
                        });
                    }
                }
                WorkshopAction::Heal {
                    target,
                    healer,
                    amount,
                } => {
                    for entity in self.eval_expr(target, ctx).as_entities() {
                        let source = healer
                            .as_ref()
                            .and_then(|e| self.eval_expr(e, ctx).as_entity());
                        effects.push(WorkshopEffect::Heal {
                            target: entity,
                            healer: source,
                            amount: self.eval_expr(amount, ctx).as_f64().max(0.0),
                        });
                    }
                }
                WorkshopAction::Kill { target, killer } => {
                    for entity in self.eval_expr(target, ctx).as_entities() {
                        let source = killer
                            .as_ref()
                            .and_then(|e| self.eval_expr(e, ctx).as_entity());
                        effects.push(WorkshopEffect::Kill {
                            target: entity,
                            killer: source,
                        });
                    }
                }
                WorkshopAction::Respawn { target } => {
                    for entity in self.eval_expr(target, ctx).as_entities() {
                        effects.push(WorkshopEffect::Respawn { entity });
                    }
                }
                WorkshopAction::SetStatus {
                    target,
                    status,
                    duration,
                } => {
                    for entity in self.eval_expr(target, ctx).as_entities() {
                        effects.push(WorkshopEffect::SetStatus {
                            entity,
                            status: status.to_ascii_lowercase(),
                            duration: self.eval_expr(duration, ctx).as_f64().max(0.0),
                        });
                    }
                }
                WorkshopAction::ClearStatus { target, status } => {
                    for entity in self.eval_expr(target, ctx).as_entities() {
                        effects.push(WorkshopEffect::ClearStatus {
                            entity,
                            status: status.to_ascii_lowercase(),
                        });
                    }
                }
                WorkshopAction::SetUltimateCharge { target, percent } => {
                    for entity in self.eval_expr(target, ctx).as_entities() {
                        effects.push(WorkshopEffect::SetUltimateCharge {
                            entity,
                            percent: self.eval_expr(percent, ctx).as_f64().clamp(0.0, 100.0),
                        });
                    }
                }
                WorkshopAction::SmallMessage { audience, text } => {
                    effects.push(WorkshopEffect::SmallMessage {
                        audience: self.eval_expr(audience, ctx).as_entities(),
                        text: self.eval_expr(text, ctx).as_display_string(),
                    });
                }
                WorkshopAction::BigMessage { audience, text } => {
                    effects.push(WorkshopEffect::BigMessage {
                        audience: self.eval_expr(audience, ctx).as_entities(),
                        text: self.eval_expr(text, ctx).as_display_string(),
                    });
                }
                WorkshopAction::Loop
                | WorkshopAction::LoopIf { .. }
                | WorkshopAction::LoopIfConditionIsTrue
                | WorkshopAction::LoopIfConditionIsFalse
                | WorkshopAction::Abort
                | WorkshopAction::AbortIf { .. }
                | WorkshopAction::AbortIfConditionIsTrue
                | WorkshopAction::AbortIfConditionIsFalse
                | WorkshopAction::Skip { .. }
                | WorkshopAction::SkipIf { .. }
                | WorkshopAction::If { .. }
                | WorkshopAction::ElseIf { .. }
                | WorkshopAction::Else
                | WorkshopAction::End
                | WorkshopAction::While { .. }
                | WorkshopAction::ForGlobalVariable { .. }
                | WorkshopAction::ForPlayerVariable { .. }
                | WorkshopAction::CreateDummyBot { .. }
                | WorkshopAction::DestroyDummyBot { .. }
                | WorkshopAction::DestroyAllDummyBots => {}
                WorkshopAction::Wait { seconds, behavior } => {
                    let secs = self.eval_expr(seconds, ctx).as_f64().max(0.016);
                    let wait_ticks = (secs * TICKS_PER_SECOND).round().max(1.0) as u32;
                    return RuleStop::Waiting(SuspendedRule {
                        event_player: ctx.event_player,
                        attacker: ctx.attacker,
                        victim: ctx.victim,
                        healer: ctx.healer,
                        critical: ctx.critical,
                        damage: ctx.damage,
                        at: RuleCursor {
                            rule_index,
                            next_action: pc + 1,
                            frames,
                        },
                        callers: Vec::new(),
                        resume_tick: ctx.world.tick.saturating_add(wait_ticks),
                        behavior: *behavior,
                        wait_until: None,
                    });
                }
                WorkshopAction::WaitUntil { condition, timeout } => {
                    if !self.eval_expr(condition, ctx).as_bool() {
                        let secs = self.eval_expr(timeout, ctx).as_f64();
                        if secs.is_finite() && secs > 0.0 {
                            let wait_ticks = (secs * TICKS_PER_SECOND).round().max(1.0) as u32;
                            return RuleStop::Waiting(SuspendedRule {
                                event_player: ctx.event_player,
                                attacker: ctx.attacker,
                                victim: ctx.victim,
                                healer: ctx.healer,
                                critical: ctx.critical,
                                damage: ctx.damage,
                                at: RuleCursor {
                                    rule_index,
                                    next_action: pc + 1,
                                    frames,
                                },
                                callers: Vec::new(),
                                resume_tick: ctx.world.tick.saturating_add(wait_ticks),
                                behavior: WorkshopWaitBehavior::IgnoreCondition,
                                wait_until: Some(condition.clone()),
                            });
                        }
                    }
                }
                WorkshopAction::CreateHudText {
                    visible_to,
                    header,
                    subheader,
                    text,
                    location,
                    sort_order,
                    colors,
                    reevaluation,
                } => {
                    if self.hud_texts.len() < MAX_HUD_TEXTS {
                        let id = self.next_entity_id;
                        self.next_entity_id = self.next_entity_id.saturating_add(1);
                        self.last_text_id = id;
                        let hud = WorkshopHudText {
                            id,
                            audience: self.eval_expr(visible_to, ctx).as_entity(),
                            header: self.eval_expr(header, ctx).as_display_string(),
                            subheader: self.eval_expr(subheader, ctx).as_display_string(),
                            text: self.eval_expr(text, ctx).as_display_string(),
                            location: location.clone(),
                            sort_order: self.eval_expr(sort_order, ctx).as_f64(),
                        };
                        self.hud_texts.insert(id, hud.clone());
                        let args = crate::hud::HudArgs {
                            visible_to,
                            strings: [header, subheader, text],
                            location,
                            sort: sort_order,
                            colors,
                            reevaluation,
                        };
                        self.track_hud(id, &args, ctx);
                        effects.push(WorkshopEffect::CreateHudText { hud });
                    }
                }
                WorkshopAction::DestroyHudText { id } => {
                    let target_id = self.eval_expr(id, ctx).as_f64().round().max(0.0) as u32;
                    self.hud_sources.remove(&target_id);
                    if self.hud_texts.remove(&target_id).is_some() {
                        effects.push(WorkshopEffect::DestroyHudText { id: target_id });
                    }
                }
                WorkshopAction::DestroyAllHudText => {
                    self.hud_texts.clear();
                    self.hud_sources.clear();
                    effects.push(WorkshopEffect::DestroyAllHudText);
                }
                WorkshopAction::ChaseGlobalVariable {
                    name,
                    destination,
                    rate_or_duration,
                    over_time,
                } => {
                    let key = name.to_ascii_lowercase();
                    let cur = self
                        .global_vars
                        .get(&key)
                        .map(WorkshopValue::as_f64)
                        .unwrap_or(0.0);
                    let dest = self.eval_expr(destination, ctx).as_f64();
                    let param = self.eval_expr(rate_or_duration, ctx).as_f64().abs();
                    if let Some(chase) = make_chase(cur, dest, param, *over_time) {
                        self.global_chases.insert(key, chase);
                    } else {
                        self.global_chases.remove(&key);
                        self.global_vars.insert(key, WorkshopValue::Number(dest));
                    }
                }
                WorkshopAction::StopChasingGlobalVariable { name } => {
                    self.global_chases.remove(&name.to_ascii_lowercase());
                }
                WorkshopAction::ChasePlayerVariable {
                    target,
                    name,
                    destination,
                    rate_or_duration,
                    over_time,
                } => {
                    for entity in self.eval_expr(target, ctx).as_entities() {
                        let key = name.to_ascii_lowercase();
                        let cur = self
                            .player_vars
                            .get(&entity)
                            .and_then(|m| m.get(&key))
                            .map(WorkshopValue::as_f64)
                            .unwrap_or(0.0);
                        let dest = self.eval_expr(destination, ctx).as_f64();
                        let param = self.eval_expr(rate_or_duration, ctx).as_f64().abs();
                        if let Some(chase) = make_chase(cur, dest, param, *over_time) {
                            self.player_chases.insert((entity, key), chase);
                        } else {
                            self.player_chases.remove(&(entity, key.clone()));
                            self.player_vars
                                .entry(entity)
                                .or_default()
                                .insert(key, WorkshopValue::Number(dest));
                        }
                    }
                }
                WorkshopAction::StopChasingPlayerVariable { target, name } => {
                    for entity in self.eval_expr(target, ctx).as_entities() {
                        self.player_chases
                            .remove(&(entity, name.to_ascii_lowercase()));
                    }
                }
                WorkshopAction::WorkshopEntity { name, args } => match name.as_str() {
                    "create effect" | "create beam effect" | "create in-world text"
                        if self.created_entities.len() < 128 =>
                    {
                        let id = self.next_entity_id;
                        self.next_entity_id = self.next_entity_id.saturating_add(1);
                        let values: Vec<WorkshopValue> =
                            args.iter().map(|arg| self.eval_expr(arg, ctx)).collect();
                        if name == "create in-world text" {
                            self.last_text_id = id;
                        } else {
                            self.last_created_entity = id;
                        }
                        self.track_mark(id, name, args, ctx);
                        self.created_entities
                            .insert(id, (name.clone(), values.clone()));
                        effects.push(WorkshopEffect::WorkshopEntity {
                            id,
                            name: name.clone(),
                            args: values,
                        });
                    }
                    "destroy effect" | "destroy in-world text" => {
                        if let Some(id) = args.first().map(|arg| {
                            let value = self.eval_expr(arg, ctx);
                            match value.as_entity() {
                                Some(entity) => entity,
                                None => value.as_f64().round().max(0.0) as u32,
                            }
                        }) {
                            self.mark_sources.remove(&id);
                            if self.created_entities.remove(&id).is_some() {
                                effects.push(WorkshopEffect::DestroyWorkshopEntity { id });
                            }
                        }
                    }
                    "destroy all in-world text" => {
                        let texts: Vec<u32> = self
                            .created_entities
                            .iter()
                            .filter(|(_, (name, _))| name == "create in-world text")
                            .map(|(&id, _)| id)
                            .collect();
                        for id in texts {
                            self.created_entities.remove(&id);
                            self.mark_sources.remove(&id);
                            effects.push(WorkshopEffect::DestroyWorkshopEntity { id });
                        }
                    }
                    "destroy all effects" => {
                        let mut gone = Vec::new();
                        self.created_entities.retain(|&id, (name, _)| {
                            let text = name == "create in-world text";
                            if !text {
                                gone.push(id);
                            }
                            text
                        });
                        for id in gone {
                            self.mark_sources.remove(&id);
                            effects.push(WorkshopEffect::DestroyWorkshopEntity { id });
                        }
                    }
                    _ => {}
                },
                WorkshopAction::RoomAction { name, args } => {
                    effects.push(WorkshopEffect::RoomAction {
                        name: name.clone(),
                        args: args.iter().map(|arg| self.eval_expr(arg, ctx)).collect(),
                    });
                }
                WorkshopAction::PressButton { .. }
                | WorkshopAction::StartHoldingButton { .. }
                | WorkshopAction::StopHoldingButton { .. }
                | WorkshopAction::StartFacing { .. }
                | WorkshopAction::SetFacing { .. }
                | WorkshopAction::StopFacing { .. }
                | WorkshopAction::StartThrottleInDirection { .. }
                | WorkshopAction::StopThrottleInDirection { .. }
                | WorkshopAction::SetPlayerHealth { .. }
                | WorkshopAction::SetRespawnMaxTime { .. }
                | WorkshopAction::SetAllowedHeroes { .. }
                | WorkshopAction::SetDamageDealt { .. }
                | WorkshopAction::SetDamageReceived { .. }
                | WorkshopAction::SetAmmo { .. }
                | WorkshopAction::SetMaxAmmo { .. }
                | WorkshopAction::SetAbilityCooldown { .. }
                | WorkshopAction::AllowButton { .. }
                | WorkshopAction::DisallowButton { .. }
                | WorkshopAction::PresentationNoop { .. }
                | WorkshopAction::Unknown { .. } => {}
            }
            pc += 1;
        }
        RuleStop::Finished
    }

    pub(crate) fn eval_expr(
        &mut self,
        expr: &WorkshopExpr,
        ctx: &EvalContext<'_>,
    ) -> WorkshopValue {
        match expr {
            WorkshopExpr::Const(value) => (**value).clone(),
            WorkshopExpr::Number(n) => WorkshopValue::Number(*n),
            WorkshopExpr::Bool(b) => WorkshopValue::Bool(*b),
            WorkshopExpr::String(s) | WorkshopExpr::Button(s) | WorkshopExpr::Hero(s) => {
                WorkshopValue::String(s.clone())
            }
            WorkshopExpr::Ident(s) => match s.trim().to_ascii_lowercase().as_str() {
                "up" => WorkshopValue::Vector([0.0, 1.0, 0.0]),
                "down" => WorkshopValue::Vector([0.0, -1.0, 0.0]),
                "forward" => WorkshopValue::Vector([0.0, 0.0, 1.0]),
                "backward" => WorkshopValue::Vector([0.0, 0.0, -1.0]),
                "left" => WorkshopValue::Vector([1.0, 0.0, 0.0]),
                "right" => WorkshopValue::Vector([-1.0, 0.0, 0.0]),
                "team 1" | "team1" => WorkshopValue::String(String::from("Team 1")),
                "team 2" | "team2" => WorkshopValue::String(String::from("Team 2")),
                "all teams" => WorkshopValue::String(String::from("All Teams")),
                "is game in progress" => WorkshopValue::Bool(ctx.world.game_in_progress),
                "total time elapsed" => WorkshopValue::Number(ctx.world.elapsed_seconds_or_ticks()),
                "server load" => WorkshopValue::Number(self.server_load_value(ctx)),
                "server load average" | "server load peak" => {
                    WorkshopValue::Number(self.server_load_value(ctx))
                }
                "event was critical hit" => WorkshopValue::Bool(ctx.critical),
                "objective index" => WorkshopValue::Number(ctx.world.objective_index as f64),
                "local player" | "host player" => ctx
                    .world
                    .players
                    .iter()
                    .filter(|p| !p.is_dummy_bot)
                    .min_by_key(|p| p.slot)
                    .map_or(WorkshopValue::Null, |p| WorkshopValue::Entity(p.entity)),
                "current map" => WorkshopValue::String(ctx.world.map_name.clone()),
                "last created entity" => {
                    if self.last_created_entity == 0 {
                        WorkshopValue::Null
                    } else {
                        WorkshopValue::Entity(self.last_created_entity)
                    }
                }
                _ => WorkshopValue::String(s.clone()),
            },
            WorkshopExpr::Null => WorkshopValue::Null,
            WorkshopExpr::EventPlayer => ctx
                .event_player
                .map_or(WorkshopValue::Null, WorkshopValue::Entity),
            WorkshopExpr::Attacker => ctx
                .attacker
                .map_or(WorkshopValue::Null, WorkshopValue::Entity),
            WorkshopExpr::Victim => ctx
                .victim
                .map_or(WorkshopValue::Null, WorkshopValue::Entity),
            WorkshopExpr::Healer => ctx
                .healer
                .map_or(WorkshopValue::Null, WorkshopValue::Entity),
            WorkshopExpr::EventDamage => WorkshopValue::Number(ctx.damage),
            WorkshopExpr::EmptyArray => WorkshopValue::Array(Vec::new()),
            WorkshopExpr::CurrentArrayElement => ctx
                .current_array_element
                .cloned()
                .unwrap_or(WorkshopValue::Null),
            WorkshopExpr::CurrentArrayIndex => {
                WorkshopValue::Number(ctx.current_array_index.unwrap_or(0) as f64)
            }
            WorkshopExpr::LastTextId => WorkshopValue::Number(f64::from(self.last_text_id)),
            WorkshopExpr::GlobalVar(name) => self
                .global_vars
                .get(&name.to_ascii_lowercase())
                .cloned()
                .unwrap_or(WorkshopValue::Number(0.0)),
            WorkshopExpr::PlayerVar { target, name } => {
                let Some(entity) = self.eval_expr(target, ctx).as_entity() else {
                    return WorkshopValue::Null;
                };
                self.player_vars
                    .get(&entity)
                    .and_then(|map| map.get(&name.to_ascii_lowercase()))
                    .cloned()
                    .unwrap_or(WorkshopValue::Number(0.0))
            }
            WorkshopExpr::Vector { x, y, z } => WorkshopValue::Vector([
                self.eval_expr(x, ctx).as_f64(),
                self.eval_expr(y, ctx).as_f64(),
                self.eval_expr(z, ctx).as_f64(),
            ]),
            WorkshopExpr::Unary { op, expr } => {
                let v = self.eval_expr(expr, ctx);
                match op {
                    WorkshopUnaryOp::Neg => match v {
                        WorkshopValue::Vector(v) => WorkshopValue::Vector(v.map(|axis| -axis)),
                        v => WorkshopValue::Number(-v.as_f64()),
                    },
                    WorkshopUnaryOp::Not => WorkshopValue::Bool(!v.as_bool()),
                }
            }
            WorkshopExpr::Binary { op, left, right } => {
                let l = self.eval_expr(left, ctx);
                let r = self.eval_expr(right, ctx);
                // An entity used in vector math stands for its position.
                let place = |value: WorkshopValue, other: &WorkshopValue| match (&value, other) {
                    (WorkshopValue::Entity(id), WorkshopValue::Vector(_)) => ctx
                        .world
                        .player(*id)
                        .map_or(value, |p| WorkshopValue::Vector(p.position)),
                    _ => value,
                };
                if let Some(result) = arithmetic(*op, &place(l.clone(), &r), &place(r.clone(), &l))
                {
                    return result;
                }
                match op {
                    WorkshopBinOp::Add
                    | WorkshopBinOp::Sub
                    | WorkshopBinOp::Mul
                    | WorkshopBinOp::Div => WorkshopValue::Null,
                    WorkshopBinOp::Mod => {
                        let denom = r.as_f64();
                        WorkshopValue::Number(if denom.abs() > 1e-12 {
                            l.as_f64() % denom
                        } else {
                            0.0
                        })
                    }
                    WorkshopBinOp::Eq => WorkshopValue::Bool(values_equal(&l, &r)),
                    WorkshopBinOp::Ne => WorkshopValue::Bool(!values_equal(&l, &r)),
                    WorkshopBinOp::Lt => WorkshopValue::Bool(l.as_f64() < r.as_f64()),
                    WorkshopBinOp::Le => WorkshopValue::Bool(l.as_f64() <= r.as_f64()),
                    WorkshopBinOp::Gt => WorkshopValue::Bool(l.as_f64() > r.as_f64()),
                    WorkshopBinOp::Ge => WorkshopValue::Bool(l.as_f64() >= r.as_f64()),
                    WorkshopBinOp::And => WorkshopValue::Bool(l.as_bool() && r.as_bool()),
                    WorkshopBinOp::Or => WorkshopValue::Bool(l.as_bool() || r.as_bool()),
                }
            }
            WorkshopExpr::Call { name, args } => self.eval_call(name, args, ctx),
        }
    }

    pub(crate) fn resolve_point(&mut self, expr: &WorkshopExpr, ctx: &EvalContext<'_>) -> [f64; 3] {
        match self.eval_expr(expr, ctx) {
            WorkshopValue::Vector(v) => v,
            WorkshopValue::Entity(id) => ctx.world.player(id).map_or([0.0; 3], |p| p.position),
            _ => [0.0; 3],
        }
    }
}

pub(crate) struct EvalContext<'a> {
    pub(crate) world: &'a WorkshopWorldSnapshot,
    pub(crate) event_player: Option<u32>,
    pub(crate) attacker: Option<u32>,
    pub(crate) victim: Option<u32>,
    pub(crate) healer: Option<u32>,
    pub(crate) critical: bool,
    pub(crate) damage: f64,
    pub(crate) current_array_element: Option<&'a WorkshopValue>,
    pub(crate) current_array_index: Option<usize>,
}

fn make_chase(cur: f64, dest: f64, param: f64, over_time: bool) -> Option<ActiveChase> {
    if !cur.is_finite() || !dest.is_finite() || !param.is_finite() {
        return None;
    }
    let rate_per_sec = if over_time {
        if param <= 1e-6 {
            return None;
        }
        (dest - cur).abs() / param
    } else {
        param
    };
    Some(ActiveChase {
        destination: dest,
        rate_per_sec,
    })
}

fn step_chase(cur: f64, dest: f64, max_step: f64) -> f64 {
    let diff = dest - cur;
    if diff.abs() <= max_step {
        dest
    } else {
        cur + diff.signum() * max_step
    }
}

fn player_matches_filter(player: &WorkshopPlayerState, rule: &WorkshopRule) -> bool {
    match rule.team_filter {
        WorkshopTeamFilter::All => {}
        WorkshopTeamFilter::Team1 if player.team != 0 => return false,
        WorkshopTeamFilter::Team2 if player.team != 1 => return false,
        _ => {}
    }
    if let Some(hero) = &rule.hero_filter {
        if !player.hero_name.eq_ignore_ascii_case(hero) {
            return false;
        }
    }
    true
}

pub(crate) fn values_equal(a: &WorkshopValue, b: &WorkshopValue) -> bool {
    match (a, b) {
        (WorkshopValue::Number(x), WorkshopValue::Number(y)) => (x - y).abs() < 1e-6,
        (WorkshopValue::Bool(x), WorkshopValue::Bool(y)) => x == y,
        (WorkshopValue::Entity(x), WorkshopValue::Entity(y)) => x == y,
        (WorkshopValue::String(x), WorkshopValue::String(y)) => x.eq_ignore_ascii_case(y),
        (WorkshopValue::Null, WorkshopValue::Null) => true,
        _ => a == b,
    }
}

/// `items` as an array, or `Null` when nesting made it too large: an array that holds itself
/// twice doubles with every step of a loop.
pub(crate) fn bounded_array(items: Vec<WorkshopValue>) -> WorkshopValue {
    fn fits(items: &[WorkshopValue], left: &mut usize) -> bool {
        items.iter().all(|item| {
            let Some(rest) = left.checked_sub(1) else {
                return false;
            };
            *left = rest;
            match item {
                WorkshopValue::Array(items) => fits(items, left),
                _ => true,
            }
        })
    }
    if fits(&items, &mut MAX_NESTED_VALUES.clone()) {
        WorkshopValue::Array(items)
    } else {
        WorkshopValue::Null
    }
}

pub(crate) fn apply_modify_op(
    cur: &WorkshopValue,
    op: WorkshopModifyOp,
    rhs: &WorkshopValue,
) -> WorkshopValue {
    match op {
        WorkshopModifyOp::AppendToArray => {
            let mut arr = cur.as_array();
            if arr.len() < MAX_ARRAY_LEN {
                arr.push(rhs.clone());
            }
            return bounded_array(arr);
        }
        WorkshopModifyOp::RemoveFromArrayByValue => {
            let mut arr = cur.as_array();
            arr.retain(|item| !values_equal(item, rhs));
            return WorkshopValue::Array(arr);
        }
        WorkshopModifyOp::RemoveFromArrayByIndex => {
            let mut arr = cur.as_array();
            let idx = rhs.as_f64().floor();
            if idx >= 0.0 && (idx as usize) < arr.len() {
                arr.remove(idx as usize);
            }
            return WorkshopValue::Array(arr);
        }
        _ => {}
    }
    let vector_op = match op {
        WorkshopModifyOp::Add => Some(WorkshopBinOp::Add),
        WorkshopModifyOp::Subtract => Some(WorkshopBinOp::Sub),
        WorkshopModifyOp::Multiply => Some(WorkshopBinOp::Mul),
        WorkshopModifyOp::Divide => Some(WorkshopBinOp::Div),
        _ => None,
    };
    if let Some(value) = vector_op.and_then(|op| arithmetic(op, cur, rhs)) {
        return value;
    }
    let a = cur.as_f64();
    let b = rhs.as_f64();
    let res = match op {
        WorkshopModifyOp::Add => a + b,
        WorkshopModifyOp::Subtract => a - b,
        WorkshopModifyOp::Multiply => a * b,
        WorkshopModifyOp::Divide => {
            if b.abs() > 1e-12 {
                a / b
            } else {
                0.0
            }
        }
        WorkshopModifyOp::Min => a.min(b),
        WorkshopModifyOp::Max => a.max(b),
        WorkshopModifyOp::AppendToArray
        | WorkshopModifyOp::RemoveFromArrayByValue
        | WorkshopModifyOp::RemoveFromArrayByIndex => unreachable!(),
    };
    WorkshopValue::Number(res)
}

/// Map OW1 Workshop `Button(...)` names onto verified OW 1.74 wire input button masks.
pub fn workshop_button_mask(name: &str) -> u32 {
    match name.trim().to_ascii_lowercase().as_str() {
        "primary fire" | "primary" => 0x0001,
        "secondary fire" | "secondary" => 0x0002,
        "ability 1" | "ability1" => 0x0008,
        "ability 2" | "ability2" => 0x0010,
        "ultimate" => 0x0020,
        "jump" => 0x0040,
        "crouch" => 0x0080,
        "reload" => 0x0400,
        "melee" => 0x0800,
        "interact" => 0x0004,
        _ => 0,
    }
}
