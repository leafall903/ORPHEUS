use crate::{
    WorkshopAction, WorkshopEffect, WorkshopPlayerState, WorkshopValue, WorkshopVm,
    WorkshopWorldSnapshot, parse_workshop,
};

fn empty_world(tick: u32) -> WorkshopWorldSnapshot {
    WorkshopWorldSnapshot {
        tick,
        players: Vec::new(),
        ..WorkshopWorldSnapshot::default()
    }
}

fn single_player_world(tick: u32, entity: u32, team: u8) -> WorkshopWorldSnapshot {
    WorkshopWorldSnapshot {
        tick,
        players: vec![WorkshopPlayerState {
            entity,
            team,
            hero_name: String::from("Test Hero"),
            position: [2.0, 0.0, 5.0],
            alive: true,
            grounded: true,
            ..WorkshopPlayerState::default()
        }],
        ..WorkshopWorldSnapshot::default()
    }
}

#[test]
fn parses_and_executes_loop_variants_with_tick_bound() {
    let source = r#"
rule("Loop If Counter")
{
    event { Ongoing - Global; }
    actions
    {
        Global.A += 1;
        Loop If(Global.A < 4);
    }
}

rule("Loop With Wait")
{
    event { Ongoing - Global; }
    actions
    {
        Global.W += 1;
        Wait(0.016, Ignore Condition);
        Loop;
    }
}

rule("Loop If Condition Is True")
{
    event { Ongoing - Global; }
    conditions
    {
        Global.KeepGoing == True;
    }
    actions
    {
        Global.C += 1;
        Wait(0.016, Ignore Condition);
        Loop If Condition Is True;
    }
}

rule("Unbounded Infinite Loop Capped")
{
    event { Ongoing - Global; }
    actions
    {
        Global.Inf += 1;
        Loop;
    }
}

rule("After Infinite Loop Still Runs")
{
    event { Ongoing - Global; }
    actions
    {
        Global.After = 99;
    }
}
"#;
    let program = parse_workshop(source).expect("parse loop variants");
    assert_eq!(program.rules.len(), 5);
    assert!(matches!(
        program.rules[0].actions[1],
        WorkshopAction::LoopIf { .. }
    ));
    assert_eq!(program.rules[1].actions[2], WorkshopAction::Loop);
    assert_eq!(
        program.rules[2].actions[2],
        WorkshopAction::LoopIfConditionIsTrue
    );
    assert!(
        parse_workshop(r#"rule("Bad") { event { Ongoing - Global; } actions { Loop(1); } }"#)
            .is_err()
    );

    let mut vm = WorkshopVm::new(program);
    // Tick 1: Loop If reaches 4, Loop With Wait runs once, Infinite Loop caps cleanly,
    // and the rule after the infinite loop still executes.
    let _ = vm.step_tick(&empty_world(1));
    assert_eq!(vm.global_var("A"), Some(&WorkshopValue::Number(4.0)));
    assert_eq!(vm.global_var("W"), Some(&WorkshopValue::Number(1.0)));
    assert_eq!(vm.global_var("After"), Some(&WorkshopValue::Number(99.0)));
    let inf_count = vm
        .global_var("Inf")
        .map(WorkshopValue::as_f64)
        .unwrap_or(0.0);
    assert!(inf_count > 1.0 && inf_count <= 2048.0);

    // Tick 2: Loop With Wait resumes at Loop and increments W again.
    let _ = vm.step_tick(&empty_world(2));
    assert_eq!(vm.global_var("W"), Some(&WorkshopValue::Number(2.0)));

    // Dedicated test for Loop If Condition Is True across ticks.
    let cond_src = r#"
rule("Cond Loop")
{
    event { Ongoing - Global; }
    conditions
    {
        Global.Runs < 3;
    }
    actions
    {
        Global.Runs += 1;
        Wait(0.016, Ignore Condition);
        Loop If Condition Is True;
    }
}
"#;
    let cond_program = parse_workshop(cond_src).expect("parse cond loop");
    let mut cond_vm = WorkshopVm::new(cond_program);
    let _ = cond_vm.step_tick(&empty_world(1));
    assert_eq!(
        cond_vm.global_var("Runs"),
        Some(&WorkshopValue::Number(1.0))
    );
    let _ = cond_vm.step_tick(&empty_world(2));
    assert_eq!(
        cond_vm.global_var("Runs"),
        Some(&WorkshopValue::Number(2.0))
    );
    let _ = cond_vm.step_tick(&empty_world(3));
    assert_eq!(
        cond_vm.global_var("Runs"),
        Some(&WorkshopValue::Number(3.0))
    );
    // On tick 4, resume checks condition (3 < 3 is false) and exits without re-looping.
    let _ = cond_vm.step_tick(&empty_world(4));
    assert_eq!(
        cond_vm.global_var("Runs"),
        Some(&WorkshopValue::Number(3.0))
    );
    assert_eq!(cond_vm.status().pending_waits, 0);
}

#[test]
fn parses_and_executes_abort_if_skip_and_skip_if() {
    let source = r#"
rule("Skip And Abort")
{
    event { Ongoing - Global; }
    actions
    {
        Global.A = 1;
        Skip(2);
        Global.A = 100;
        Global.B = 200;
        Global.C = 3;
        Skip If(Global.C == 3, 1);
        Global.D = 400;
        Skip If(Global.C == 999, 2);
        Global.E = 5;
        Abort If(Global.E == 5);
        Global.F = 600;
    }
}

rule("Abort Condition Variants")
{
    event { Ongoing - Global; }
    conditions
    {
        Global.C == 3;
    }
    actions
    {
        Global.G = 7;
        Abort If Condition Is True;
        Global.H = 800;
    }
}
"#;
    let program = parse_workshop(source).expect("parse abort/skip");
    assert!(matches!(
        program.rules[0].actions[1],
        WorkshopAction::Skip { .. }
    ));
    assert!(matches!(
        program.rules[0].actions[5],
        WorkshopAction::SkipIf { .. }
    ));
    assert!(matches!(
        program.rules[0].actions[9],
        WorkshopAction::AbortIf { .. }
    ));
    assert_eq!(
        program.rules[1].actions[1],
        WorkshopAction::AbortIfConditionIsTrue
    );

    let mut vm = WorkshopVm::new(program);
    let _ = vm.step_tick(&empty_world(1));
    assert_eq!(vm.global_var("A"), Some(&WorkshopValue::Number(1.0)));
    assert_eq!(vm.global_var("B"), None);
    assert_eq!(vm.global_var("C"), Some(&WorkshopValue::Number(3.0)));
    assert_eq!(vm.global_var("D"), None);
    assert_eq!(vm.global_var("E"), Some(&WorkshopValue::Number(5.0)));
    assert_eq!(vm.global_var("F"), None);
    assert_eq!(vm.global_var("G"), Some(&WorkshopValue::Number(7.0)));
    assert_eq!(vm.global_var("H"), None);
}

#[test]
fn parses_and_executes_if_else_if_else_end_including_nested_and_wait() {
    let source = r#"
rule("Branch Chains")
{
    event { Ongoing - Global; }
    actions
    {
        Global.X = 2;
        If(Global.X == 1);
            Global.Out = 10;
        Else If(Global.X == 2);
            If(Global.X > 0);
                Global.Out = 20;
            Else;
                Global.Out = 21;
            End;
            Global.AfterInner = 1;
        Else;
            Global.Out = 30;
        End;

        If(False);
            Global.ElseBranch = 1;
        Else If(False);
            Global.ElseBranch = 2;
        Else;
            Global.ElseBranch = 3;
        End;

        If(True);
            Wait(0.016, Ignore Condition);
            Global.WaitBranch = 1;
        Else;
            Global.WaitBranch = 2;
        End;
        Global.Done = 1;
    }
}
"#;
    let program = parse_workshop(source).expect("parse if/else-if/else/end");
    assert!(matches!(
        program.rules[0].actions[1],
        WorkshopAction::If { .. }
    ));
    assert!(matches!(
        program.rules[0].actions[3],
        WorkshopAction::ElseIf { .. }
    ));
    assert_eq!(program.rules[0].actions[6], WorkshopAction::Else);
    assert_eq!(program.rules[0].actions[8], WorkshopAction::End);

    let mut vm = WorkshopVm::new(program);
    let _ = vm.step_tick(&empty_world(1));
    assert_eq!(vm.global_var("Out"), Some(&WorkshopValue::Number(20.0)));
    assert_eq!(
        vm.global_var("AfterInner"),
        Some(&WorkshopValue::Number(1.0))
    );
    assert_eq!(
        vm.global_var("ElseBranch"),
        Some(&WorkshopValue::Number(3.0))
    );
    assert_eq!(vm.global_var("WaitBranch"), None);
    assert_eq!(vm.status().pending_waits, 1);

    // Tick 2: Wait inside taken If resumes, sets WaitBranch = 1, skips Else, and sets Done = 1.
    let _ = vm.step_tick(&empty_world(2));
    assert_eq!(
        vm.global_var("WaitBranch"),
        Some(&WorkshopValue::Number(1.0))
    );
    assert_eq!(vm.global_var("Done"), Some(&WorkshopValue::Number(1.0)));
    assert_eq!(vm.status().pending_waits, 0);
}

#[test]
fn parses_and_executes_while_end_nested_wait_and_infinite_cap() {
    let source = r#"
rule("While Loops")
{
    event { Ongoing - Global; }
    actions
    {
        Global.I = 0;
        Global.Sum = 0;
        While(Global.I < 5);
            Global.I += 1;
            Global.Sum += Global.I;
        End;

        While(False);
            Global.Never = 1;
        End;

        Global.W = 0;
        While(Global.W < 2);
            Global.W += 1;
            Wait(0.016, Ignore Condition);
        End;
        Global.AfterWaitWhile = 1;
    }
}

rule("Infinite While Capped")
{
    event { Ongoing - Global; }
    actions
    {
        While(True);
            Global.Spin += 1;
        End;
    }
}

rule("Post Infinite While")
{
    event { Ongoing - Global; }
    actions
    {
        Global.Survived = 1;
    }
}
"#;
    let program = parse_workshop(source).expect("parse while/end");
    assert!(matches!(
        program.rules[0].actions[2],
        WorkshopAction::While { .. }
    ));
    assert_eq!(program.rules[0].actions[5], WorkshopAction::End);

    let mut vm = WorkshopVm::new(program);
    let _ = vm.step_tick(&empty_world(1));
    assert_eq!(vm.global_var("I"), Some(&WorkshopValue::Number(5.0)));
    assert_eq!(vm.global_var("Sum"), Some(&WorkshopValue::Number(15.0)));
    assert_eq!(vm.global_var("Never"), None);
    assert_eq!(vm.global_var("W"), Some(&WorkshopValue::Number(1.0)));
    assert_eq!(vm.global_var("AfterWaitWhile"), None);
    let spins = vm
        .global_var("Spin")
        .map(WorkshopValue::as_f64)
        .unwrap_or(0.0);
    assert!(spins > 1.0 && spins <= 2048.0);
    assert_eq!(vm.global_var("Survived"), Some(&WorkshopValue::Number(1.0)));

    let _ = vm.step_tick(&empty_world(2));
    assert_eq!(vm.global_var("W"), Some(&WorkshopValue::Number(2.0)));
    assert_eq!(vm.global_var("AfterWaitWhile"), None);

    let _ = vm.step_tick(&empty_world(3));
    assert_eq!(vm.global_var("W"), Some(&WorkshopValue::Number(2.0)));
    assert_eq!(
        vm.global_var("AfterWaitWhile"),
        Some(&WorkshopValue::Number(1.0))
    );
    // Only the endless loop is still going, a bounded number of actions per tick.
    assert_eq!(vm.status().pending_waits, 1);
}

#[test]
fn parses_and_executes_for_global_and_player_variable_loops() {
    let source = r#"
rule("For Global Loops")
{
    event { Ongoing - Global; }
    actions
    {
        Global.Sum = 0;
        For Global Variable(I, 0, 5, 1);
            Global.Sum += Global.I;
        End;

        Global.Down = 0;
        For Global Variable(J, 6, 0, -2);
            Global.Down += Global.J;
        End;

        For Global Variable(Z, 0, 5, 0);
            Global.ZeroStep = 1;
        End;

        Global.Grid = 0;
        For Global Variable(R, 0, 3, 1);
            For Global Variable(C, 0, 4, 1);
                Global.Grid += 1;
            End;
        End;

        For Global Variable(Huge, 0, 100000, 1);
            Global.HugeTicks += 1;
        End;
    }
}

rule("For Player Loop")
{
    event
    {
        Ongoing - Each Player;
        All;
        All;
    }
    actions
    {
        Event Player.Total = 0;
        For Player Variable(Event Player, P, 1, 4, 1);
            Event Player.Total += Event Player.P;
        End;
    }
}
"#;
    let program = parse_workshop(source).expect("parse for loops");
    assert!(matches!(
        program.rules[0].actions[1],
        WorkshopAction::ForGlobalVariable { .. }
    ));
    assert!(matches!(
        program.rules[1].actions[1],
        WorkshopAction::ForPlayerVariable { .. }
    ));

    let mut vm = WorkshopVm::new(program);
    let world = single_player_world(1, 0x0400_0001, 0);
    let _ = vm.step_tick(&world);

    // 0 + 1 + 2 + 3 + 4 = 10, exit I = 5.
    assert_eq!(vm.global_var("Sum"), Some(&WorkshopValue::Number(10.0)));
    assert_eq!(vm.global_var("I"), Some(&WorkshopValue::Number(5.0)));
    // 6 + 4 + 2 = 12, exit J = 0.
    assert_eq!(vm.global_var("Down"), Some(&WorkshopValue::Number(12.0)));
    assert_eq!(vm.global_var("J"), Some(&WorkshopValue::Number(0.0)));
    // Step 0 runs zero iterations.
    assert_eq!(vm.global_var("ZeroStep"), None);
    // 3 * 4 nested grid.
    assert_eq!(vm.global_var("Grid"), Some(&WorkshopValue::Number(12.0)));
    // Huge loop is bounded per tick.
    let huge = vm
        .global_var("HugeTicks")
        .map(WorkshopValue::as_f64)
        .unwrap_or(0.0);
    assert!(huge > 1.0 && huge <= 2048.0);
    // Player loop: 1 + 2 + 3 = 6, exit P = 4.
    assert_eq!(
        vm.player_var(0x0400_0001, "Total"),
        Some(&WorkshopValue::Number(6.0))
    );
    assert_eq!(
        vm.player_var(0x0400_0001, "P"),
        Some(&WorkshopValue::Number(4.0))
    );
}

#[test]
fn skip_inside_loop_supports_continue_and_break() {
    let source = r#"
rule("Skip Continue And Break")
{
    event { Ongoing - Global; }
    actions
    {
        Global.Sum = 0;
        For Global Variable(I, 0, 10, 1);
            If(Global.I == 2);
                Skip(5);
            End;
            If(Global.I == 5);
                Skip(3);
            End;
            Global.Sum += Global.I;
        End;
        Global.After = 1;
    }
}
"#;
    let program = parse_workshop(source).expect("parse skip inside for");
    let mut vm = WorkshopVm::new(program);
    let _ = vm.step_tick(&empty_world(1));
    // Sum adds 0 + 1 + (skip 2) + 3 + 4, breaks at 5 -> 8.
    assert_eq!(vm.global_var("Sum"), Some(&WorkshopValue::Number(8.0)));
    assert_eq!(vm.global_var("I"), Some(&WorkshopValue::Number(5.0)));
    assert_eq!(vm.global_var("After"), Some(&WorkshopValue::Number(1.0)));
}

#[test]
fn for_loop_with_wait_resumes_across_ticks() {
    let source = r#"
rule("Timed For Loop")
{
    event { Ongoing - Global; }
    actions
    {
        Global.Acc = 0;
        For Global Variable(K, 1, 4, 1);
            Global.Acc += Global.K;
            Wait(0.016, Ignore Condition);
        End;
        Global.Finished = 1;
    }
}
"#;
    let program = parse_workshop(source).expect("parse timed for");
    let mut vm = WorkshopVm::new(program);

    // Tick 1: K = 1, Acc = 1, suspends at Wait.
    let _ = vm.step_tick(&empty_world(1));
    assert_eq!(vm.global_var("Acc"), Some(&WorkshopValue::Number(1.0)));
    assert_eq!(vm.global_var("Finished"), None);

    // Tick 2: End increments K -> 2, Acc = 3, suspends at Wait.
    let _ = vm.step_tick(&empty_world(2));
    assert_eq!(vm.global_var("Acc"), Some(&WorkshopValue::Number(3.0)));
    assert_eq!(vm.global_var("Finished"), None);

    // Tick 3: End increments K -> 3, Acc = 6, suspends at Wait.
    let _ = vm.step_tick(&empty_world(3));
    assert_eq!(vm.global_var("Acc"), Some(&WorkshopValue::Number(6.0)));
    assert_eq!(vm.global_var("Finished"), None);

    // Tick 4: End increments K -> 4 (exits loop), sets Finished = 1.
    let _ = vm.step_tick(&empty_world(4));
    assert_eq!(vm.global_var("K"), Some(&WorkshopValue::Number(4.0)));
    assert_eq!(vm.global_var("Finished"), Some(&WorkshopValue::Number(1.0)));
    assert_eq!(vm.status().pending_waits, 0);
}

#[test]
fn parses_and_executes_dummy_bot_actions() {
    let source = r#"
rule("Dummy Bot Effects")
{
    event
    {
        Ongoing - Each Player;
        All;
        All;
    }
    actions
    {
        Create Dummy Bot(Hero(Unit: 76), Opposite Team Of(Team Of(Event Player)), 0, Position Of(Event Player), Vector(1, 0, 0));
        Create Dummy Bot(Hero(Test Hero), Team(2), -1, Vector(0, 1, 2), Forward);
        Destroy Dummy Bot(Team 2, 0);
        Destroy All Dummy Bots;
    }
}
"#;
    let program = parse_workshop(source).expect("parse dummy bot actions");
    assert_eq!(program.rules[0].actions.len(), 4);
    assert!(matches!(
        program.rules[0].actions[0],
        WorkshopAction::CreateDummyBot { .. }
    ));
    assert!(matches!(
        program.rules[0].actions[2],
        WorkshopAction::DestroyDummyBot { .. }
    ));
    assert_eq!(
        program.rules[0].actions[3],
        WorkshopAction::DestroyAllDummyBots
    );

    let mut vm = WorkshopVm::new(program);
    let world = single_player_world(1, 0x0400_0001, 0);
    let effects = vm.step_tick(&world);
    assert_eq!(
        effects,
        vec![
            WorkshopEffect::CreateDummyBot {
                hero: String::from("Unit: 76"),
                team: 1,
                slot: 0,
                position: [2.0, 0.0, 5.0],
                facing: [1.0, 0.0, 0.0],
            },
            WorkshopEffect::CreateDummyBot {
                hero: String::from("Test Hero"),
                team: 1,
                slot: -1,
                position: [0.0, 1.0, 2.0],
                facing: [0.0, 0.0, 1.0],
            },
            WorkshopEffect::DestroyDummyBot { team: 1, slot: 0 },
            WorkshopEffect::DestroyAllDummyBots,
        ]
    );
}

#[test]
fn vectors_add_scale_and_accept_entities_as_positions() {
    let source = r#"
rule("Vector Math")
{
    event
    {
        Ongoing - Each Player;
        All;
        All;
    }
    actions
    {
        Global.A = Position Of(Event Player) + Vector(1, 2, 3);
        Global.B = Add(Event Player, Multiply(Vector(0, 0, 1), 5));
        Global.C = Vector(2, 4, 6) / 2;
        Global.C += Vector(1, 0, 0);
        Global.D = 2 + 3 * 4;
    }
}
"#;
    let program = parse_workshop(source).expect("parse vector math");
    let mut vm = WorkshopVm::new(program);
    let _ = vm.step_tick(&single_player_world(1, 0x10, 0));
    let global = |name: &str| vm.global_var(name).cloned();
    assert_eq!(global("a"), Some(WorkshopValue::Vector([3.0, 2.0, 8.0])));
    assert_eq!(global("b"), Some(WorkshopValue::Vector([2.0, 0.0, 10.0])));
    assert_eq!(global("c"), Some(WorkshopValue::Vector([2.0, 2.0, 3.0])));
    assert_eq!(global("d"), Some(WorkshopValue::Number(14.0)));
}

#[test]
fn a_rule_out_of_actions_goes_on_in_the_next_tick() {
    let source = r#"
rule("Long Setup")
{
    event { Ongoing - Global; }
    actions
    {
        For Global Variable(I, 0, 3000, 1);
            Global.Count += 1;
        End;
        Global.Done = True;
    }
}
"#;
    let mut vm = WorkshopVm::new(parse_workshop(source).expect("parse long setup"));
    let _ = vm.step_tick(&empty_world(1));
    assert_eq!(vm.global_var("Done"), None);
    for tick in 2..10 {
        let _ = vm.step_tick(&empty_world(tick));
    }
    let count = vm.global_var("Count").map(WorkshopValue::as_f64);
    assert_eq!(count, Some(3000.0));
    assert_eq!(vm.global_var("Done"), Some(&WorkshopValue::Bool(true)));
}

#[test]
fn a_wait_longer_than_the_clock_never_ends_early() {
    let source = r#"
rule("Endless Wait")
{
    event { Ongoing - Global; }
    actions
    {
        Global.Before = True;
        Wait(999999999999, Ignore Condition);
        Global.After = True;
    }
}
"#;
    let mut vm = WorkshopVm::new(parse_workshop(source).expect("parse endless wait"));
    for tick in 5..10 {
        let _ = vm.step_tick(&empty_world(tick));
    }
    assert_eq!(vm.global_var("Before"), Some(&WorkshopValue::Bool(true)));
    assert_eq!(vm.global_var("After"), None);
}

#[test]
fn a_restarted_rule_never_runs_twice_at_once() {
    let source = r#"
rule("Starter")
{
    event { Ongoing - Global; }
    actions
    {
        Start Rule(Slow, Restart Rule);
        Wait(0.016, Ignore Condition);
        Loop;
    }
}

rule("Slow")
{
    event { Subroutine; Slow; }
    actions
    {
        Wait(10, Ignore Condition);
        Global.Ended += 1;
    }
}
"#;
    let mut vm = WorkshopVm::new(parse_workshop(source).expect("parse restart"));
    for tick in 1..60 {
        let _ = vm.step_tick(&empty_world(tick));
    }
    assert!(vm.status().pending_waits <= 2);
}

#[test]
fn values_that_feed_on_themselves_stay_bounded() {
    let source = r#"
rule("Doubling")
{
    event { Ongoing - Global; }
    actions
    {
        Global.S = Custom String("ab");
        Global.A = Array(1, 2);
        For Global Variable(I, 0, 40, 1);
            Global.S = Custom String("{0}{0}", Global.S);
            Global.A = Array(Global.A, Global.A);
        End;
        Global.Done = True;
    }
}
"#;
    let mut vm = WorkshopVm::new(parse_workshop(source).expect("parse doubling"));
    let _ = vm.step_tick(&empty_world(1));
    assert_eq!(vm.global_var("Done"), Some(&WorkshopValue::Bool(true)));
    let text = vm.global_var("S").map(WorkshopValue::as_display_string);
    assert!(text.is_some_and(|text| text.len() <= 4096));
}

#[test]
fn an_expression_too_deep_for_the_stack_is_refused() {
    let rule = |value: &str| {
        parse_workshop(&format!(
            "rule(\"Deep\") {{ event {{ Ongoing - Global; }} actions {{ Global.X = {value}; }} }}"
        ))
    };
    let nested = |depth: usize| format!("{}1{}", "(".repeat(depth), ")".repeat(depth));
    assert!(rule(&nested(20)).is_ok());
    assert!(rule(&nested(20_000)).is_err());
    assert!(rule(&"!".repeat(20_000)).is_err());
    assert!(rule(&format!("1{}", " + 1".repeat(100))).is_ok());
    assert!(rule(&format!("1{}", " + 1".repeat(20_000))).is_err());
}

#[test]
fn player_variables_take_arrays_and_vectors_can_be_negated() {
    let source = r#"
rule("Everyone")
{
    event { Ongoing - Global; }
    actions
    {
        Set Player Variable(All Players(All Teams), Score, 5);
        Global.Back = -Vector(1, 2, 3);
    }
}
"#;
    let mut vm = WorkshopVm::new(parse_workshop(source).expect("parse everyone"));
    let _ = vm.step_tick(&single_player_world(1, 0x10, 0));
    let score = vm.player_var(0x10, "Score");
    assert_eq!(score, Some(&WorkshopValue::Number(5.0)));
    let back = vm.global_var("Back");
    assert_eq!(back, Some(&WorkshopValue::Vector([-1.0, -2.0, -3.0])));
}
