//! AST types for the Layer 2 native Overwatch 1 Workshop engine (`orpheus-workshop`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// A parsed OW1 Workshop program consisting of optional settings/variables blocks and rules.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkshopProgram {
    pub settings: Vec<(String, String)>,
    pub global_vars: Vec<(u16, String)>,
    pub player_vars: Vec<(u16, String)>,
    pub rules: Vec<WorkshopRule>,
    /// Unsupported action, value, or event names encountered while parsing, mapped to occurrence count.
    #[serde(default)]
    pub unknown_names: BTreeMap<String, usize>,
}

impl WorkshopProgram {
    /// Text of a `settings` line such as `Mode Name: "Aim Trainer"`, without its quotes.
    pub fn setting_text(&self, name: &str) -> Option<&str> {
        let (_, value) = self
            .settings
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))?;
        let text = value.trim_matches('"').trim();
        (!text.is_empty()).then_some(text)
    }

    /// Format one deterministic summary line listing every unknown name with its count.
    pub fn unknown_summary_line(&self) -> Option<String> {
        if self.unknown_names.is_empty() {
            return None;
        }
        let disabled_rules = self
            .rules
            .iter()
            .filter(|r| !r.disabled_reasons.is_empty())
            .count();
        let items: Vec<String> = self
            .unknown_names
            .iter()
            .map(|(name, count)| format!("{name} ({count})"))
            .collect();
        Some(format!(
            "disabled {disabled_rules} rule(s) with unknown workshop names: {}",
            items.join(", ")
        ))
    }
}

/// A single `rule("...") { event { ... } conditions { ... } actions { ... } }` block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkshopRule {
    pub name: String,
    pub disabled: bool,
    #[serde(default)]
    pub disabled_reasons: Vec<String>,
    pub event: WorkshopEventKind,
    pub team_filter: WorkshopTeamFilter,
    pub hero_filter: Option<String>,
    /// Name of the subroutine this rule implements, in lower case.
    #[serde(default)]
    pub subroutine: Option<String>,
    pub conditions: Vec<WorkshopExpr>,
    pub actions: Vec<WorkshopAction>,
}

/// Supported OW1 Workshop event triggers.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub enum WorkshopEventKind {
    OngoingGlobal,
    OngoingEachPlayer,
    PlayerDealtDamage,
    PlayerTookDamage,
    PlayerEarnedElimination,
    PlayerJoinedMatch,
    PlayerDied,
    PlayerDealtFinalBlow,
    PlayerDealtHealing,
    PlayerReceivedHealing,
    PlayerLeftMatch,
    /// Runs only through `Call Subroutine` or `Start Rule`.
    Subroutine,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum WorkshopTeamFilter {
    All,
    Team1,
    Team2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum WorkshopBinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum WorkshopUnaryOp {
    Neg,
    Not,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum WorkshopModifyOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Min,
    Max,
    AppendToArray,
    RemoveFromArrayByValue,
    RemoveFromArrayByIndex,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum WorkshopWaitBehavior {
    IgnoreCondition,
    AbortWhenFalse,
    RestartWhenTrue,
}

/// Expression AST for OW1 Workshop conditions and action arguments.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum WorkshopExpr {
    /// A value fixed when a HUD text was made; the parser never produces it.
    Const(Box<crate::vm::WorkshopValue>),
    Number(f64),
    Bool(bool),
    String(String),
    /// Unquoted multi-word Workshop identifier (enum label or bare 0-arg value).
    Ident(String),
    Null,
    EventPlayer,
    Attacker,
    Victim,
    Healer,
    EventDamage,
    EmptyArray,
    CurrentArrayElement,
    CurrentArrayIndex,
    LastTextId,
    GlobalVar(String),
    PlayerVar {
        target: Box<WorkshopExpr>,
        name: String,
    },
    Vector {
        x: Box<WorkshopExpr>,
        y: Box<WorkshopExpr>,
        z: Box<WorkshopExpr>,
    },
    Button(String),
    Hero(String),
    Call {
        name: String,
        args: Vec<WorkshopExpr>,
    },
    Unary {
        op: WorkshopUnaryOp,
        expr: Box<WorkshopExpr>,
    },
    Binary {
        op: WorkshopBinOp,
        left: Box<WorkshopExpr>,
        right: Box<WorkshopExpr>,
    },
}

/// Action AST for OW1 Workshop rule bodies.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum WorkshopAction {
    /// `Set` (no `op`) or `Modify` `Global`/`Player Variable At Index`.
    StoreAtIndex {
        target: Option<WorkshopExpr>,
        name: String,
        index: WorkshopExpr,
        op: Option<WorkshopModifyOp>,
        value: WorkshopExpr,
    },
    /// Run a subroutine rule now; this rule goes on when it is done.
    CallSubroutine {
        name: String,
    },
    /// Run a subroutine rule beside this one.
    StartRule {
        name: String,
        restart: bool,
    },
    SetGlobalVariable {
        name: String,
        value: WorkshopExpr,
    },
    ModifyGlobalVariable {
        name: String,
        op: WorkshopModifyOp,
        value: WorkshopExpr,
    },
    SetPlayerVariable {
        target: WorkshopExpr,
        name: String,
        value: WorkshopExpr,
    },
    ModifyPlayerVariable {
        target: WorkshopExpr,
        name: String,
        op: WorkshopModifyOp,
        value: WorkshopExpr,
    },
    Teleport {
        target: WorkshopExpr,
        position: WorkshopExpr,
    },
    ApplyImpulse {
        target: WorkshopExpr,
        direction: WorkshopExpr,
        speed: WorkshopExpr,
    },
    SetGravity {
        target: WorkshopExpr,
        percent: WorkshopExpr,
    },
    SetMoveSpeed {
        target: WorkshopExpr,
        percent: WorkshopExpr,
    },
    Damage {
        target: WorkshopExpr,
        damager: Option<WorkshopExpr>,
        amount: WorkshopExpr,
    },
    Heal {
        target: WorkshopExpr,
        healer: Option<WorkshopExpr>,
        amount: WorkshopExpr,
    },
    Kill {
        target: WorkshopExpr,
        killer: Option<WorkshopExpr>,
    },
    Respawn {
        target: WorkshopExpr,
    },
    SetStatus {
        target: WorkshopExpr,
        status: String,
        duration: WorkshopExpr,
    },
    ClearStatus {
        target: WorkshopExpr,
        status: String,
    },
    SetUltimateCharge {
        target: WorkshopExpr,
        percent: WorkshopExpr,
    },
    SmallMessage {
        audience: WorkshopExpr,
        text: WorkshopExpr,
    },
    BigMessage {
        audience: WorkshopExpr,
        text: WorkshopExpr,
    },
    Loop,
    LoopIf {
        condition: WorkshopExpr,
    },
    LoopIfConditionIsTrue,
    LoopIfConditionIsFalse,
    Abort,
    AbortIf {
        condition: WorkshopExpr,
    },
    AbortIfConditionIsTrue,
    AbortIfConditionIsFalse,
    Skip {
        count: WorkshopExpr,
    },
    SkipIf {
        condition: WorkshopExpr,
        count: WorkshopExpr,
    },
    If {
        condition: WorkshopExpr,
    },
    ElseIf {
        condition: WorkshopExpr,
    },
    Else,
    End,
    While {
        condition: WorkshopExpr,
    },
    ForGlobalVariable {
        name: String,
        range_start: WorkshopExpr,
        range_stop: WorkshopExpr,
        step: WorkshopExpr,
    },
    ForPlayerVariable {
        target: WorkshopExpr,
        name: String,
        range_start: WorkshopExpr,
        range_stop: WorkshopExpr,
        step: WorkshopExpr,
    },
    CreateDummyBot {
        hero: WorkshopExpr,
        team: WorkshopExpr,
        slot: WorkshopExpr,
        position: WorkshopExpr,
        facing: WorkshopExpr,
    },
    DestroyDummyBot {
        team: WorkshopExpr,
        slot: WorkshopExpr,
    },
    DestroyAllDummyBots,
    Wait {
        seconds: WorkshopExpr,
        behavior: WorkshopWaitBehavior,
    },
    CreateHudText {
        visible_to: WorkshopExpr,
        header: WorkshopExpr,
        subheader: WorkshopExpr,
        text: WorkshopExpr,
        location: String,
        sort_order: WorkshopExpr,
        /// Header, subheader and text.
        colors: [WorkshopExpr; 3],
        reevaluation: String,
    },
    DestroyHudText {
        id: WorkshopExpr,
    },
    DestroyAllHudText,
    ChaseGlobalVariable {
        name: String,
        destination: WorkshopExpr,
        rate_or_duration: WorkshopExpr,
        over_time: bool,
    },
    StopChasingGlobalVariable {
        name: String,
    },
    ChasePlayerVariable {
        target: WorkshopExpr,
        name: String,
        destination: WorkshopExpr,
        rate_or_duration: WorkshopExpr,
        over_time: bool,
    },
    StopChasingPlayerVariable {
        target: WorkshopExpr,
        name: String,
    },
    PressButton {
        target: WorkshopExpr,
        button: WorkshopExpr,
    },
    StartHoldingButton {
        target: WorkshopExpr,
        button: WorkshopExpr,
    },
    StopHoldingButton {
        target: WorkshopExpr,
        button: WorkshopExpr,
    },
    StartFacing {
        target: WorkshopExpr,
        direction: WorkshopExpr,
        turn_rate: WorkshopExpr,
        to_player: bool,
        reevaluate: bool,
    },
    SetFacing {
        target: WorkshopExpr,
        direction: WorkshopExpr,
        to_player: bool,
    },
    StopFacing {
        target: WorkshopExpr,
    },
    StartThrottleInDirection {
        target: WorkshopExpr,
        direction: WorkshopExpr,
        magnitude: WorkshopExpr,
        to_player: bool,
        add_to_existing: bool,
        reevaluate: bool,
    },
    StopThrottleInDirection {
        target: WorkshopExpr,
    },
    SetPlayerHealth {
        target: WorkshopExpr,
        amount: WorkshopExpr,
    },
    SetRespawnMaxTime {
        target: WorkshopExpr,
        seconds: WorkshopExpr,
    },
    /// `heroes` is `None` for `Reset Player Hero Availability`.
    SetAllowedHeroes {
        target: WorkshopExpr,
        heroes: Option<WorkshopExpr>,
    },
    SetDamageDealt {
        target: WorkshopExpr,
        percent: WorkshopExpr,
    },
    SetDamageReceived {
        target: WorkshopExpr,
        percent: WorkshopExpr,
    },
    SetAmmo {
        target: WorkshopExpr,
        clip: WorkshopExpr,
        ammo: WorkshopExpr,
    },
    SetMaxAmmo {
        target: WorkshopExpr,
        clip: WorkshopExpr,
        ammo: WorkshopExpr,
    },
    SetAbilityCooldown {
        target: WorkshopExpr,
        button: WorkshopExpr,
        cooldown: WorkshopExpr,
    },
    WaitUntil {
        condition: WorkshopExpr,
        timeout: WorkshopExpr,
    },
    AllowButton {
        target: WorkshopExpr,
        button: WorkshopExpr,
    },
    DisallowButton {
        target: WorkshopExpr,
        button: WorkshopExpr,
    },
    PresentationNoop {
        name: String,
    },
    WorkshopEntity {
        name: String,
        args: Vec<WorkshopExpr>,
    },
    /// A parsed room action whose effects are interpreted by the simulation bridge.
    RoomAction {
        name: String,
        args: Vec<WorkshopExpr>,
    },
    /// Syntactically valid action whose name is not yet supported by the VM.
    Unknown {
        name: String,
        args: Vec<WorkshopExpr>,
    },
}
