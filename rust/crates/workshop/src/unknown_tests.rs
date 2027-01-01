use crate::{
    WorkshopAction, WorkshopParseError, WorkshopValue, WorkshopVm, WorkshopWorldSnapshot,
    parse_workshop,
};

fn empty_world(tick: u32) -> WorkshopWorldSnapshot {
    WorkshopWorldSnapshot {
        tick,
        players: Vec::new(),
        ..WorkshopWorldSnapshot::default()
    }
}

#[test]
fn unknown_action_and_value_disable_only_affected_rules_with_summary() {
    let source = r#"
subroutines
{
    0: ResetArena
}

rule("Valid Before")
{
    event { Ongoing - Global; }
    actions
    {
        Global.Before = 10;
    }
}

rule("Uses Unknown Action")
{
    event { Ongoing - Global; }
    actions
    {
        Disable Built-In Game Mode Scoring;
        Create Effect(Null, Sphere, Null, Vector(0, 0, 0), 1, Visible To Position and Radius);
        Global.BadAction = 99;
    }
}

rule("Uses Unknown Value Call")
{
    event { Ongoing - Global; }
    conditions
    {
        Workshop Setting Integer("Bots", 4, 1, 12, 0) > 0;
    }
    actions
    {
        Global.BadVal = Ray Cast Hit Position(Vector(0, 0, 0), Forward, Null, Null, True);
    }
}

rule("Uses Unknown Bare Value")
{
    event { Ongoing - Global; }
    conditions
    {
        Host Player != Null;
    }
    actions
    {
        Create Effect(Null, Ring, Null, Vector(1, 0, 1), 2, None);
        Global.BadBare = 77;
    }
}

rule("Uses Unknown Event")
{
    event
    {
        Player Dealt Knockback;
        All;
        All;
    }
    actions
    {
        Global.BadEvent = 55;
    }
}

rule("Valid After")
{
    event { Ongoing - Global; }
    actions
    {
        Global.After = Global.Before + 5;
        Small Message(Null, Custom String("Total: {0}", Global.After));
    }
}
"#;

    let program = parse_workshop(source).expect("unknown names must not reject whole program");
    assert_eq!(program.rules.len(), 6);
    assert!(!program.rules[0].disabled);
    assert!(program.rules[1].disabled);
    assert!(program.rules[2].disabled);
    assert!(!program.rules[3].disabled);
    assert!(program.rules[4].disabled);
    assert!(!program.rules[5].disabled);

    assert!(matches!(
        &program.rules[1].actions[0],
        WorkshopAction::Unknown { name, args }
            if name == "disable built-in game mode scoring" && args.is_empty()
    ));
    assert!(matches!(
        &program.rules[1].actions[1],
        WorkshopAction::WorkshopEntity { name, args }
            if name == "create effect" && args.len() == 6
    ));

    assert_eq!(program.unknown_names.get("create effect"), None);
    assert_eq!(
        program
            .unknown_names
            .get("disable built-in game mode scoring"),
        Some(&1)
    );
    assert_eq!(program.unknown_names.get("workshop setting integer"), None);
    assert_eq!(program.unknown_names.get("ray cast hit position"), Some(&1));
    assert_eq!(program.unknown_names.get("host player"), None);
    assert_eq!(
        program.unknown_names.get("player dealt knockback"),
        Some(&1)
    );
    // Bare enum labels inside unknown actions must not pollute the unknown summary.
    assert!(!program.unknown_names.contains_key("sphere"));
    assert!(!program.unknown_names.contains_key("ring"));

    let summary = program
        .unknown_summary_line()
        .expect("summary line expected");
    assert!(!summary.contains('\n'), "summary must be a single line");
    assert!(summary.contains("disabled 3 rule(s)"));
    assert!(!summary.contains("create effect"));
    assert!(!summary.contains("host player"));
    assert!(summary.contains("ray cast hit position (1)"));

    let mut vm = WorkshopVm::new(program);
    assert_eq!(vm.status().rule_count, 6);
    assert_eq!(vm.status().active_rules, 3);
    let effects = vm.step_tick(&empty_world(1));
    assert_eq!(vm.global_var("Before"), Some(&WorkshopValue::Number(10.0)));
    assert_eq!(vm.global_var("After"), Some(&WorkshopValue::Number(15.0)));
    assert_eq!(vm.global_var("BadAction"), None);
    assert_eq!(vm.global_var("BadVal"), None);
    assert_eq!(vm.global_var("BadBare"), None);
    assert_eq!(vm.global_var("BadEvent"), None);
    assert!(effects.iter().any(|e| matches!(
        e,
        crate::WorkshopEffect::SmallMessage { text, .. } if text == "Total: 15"
    )));
}

#[test]
fn syntax_errors_still_fail_with_exact_line_numbers() {
    let missing_paren = "rule(\"A\")\n{\n    event { Ongoing - Global; }\n    actions\n    {\n        Global.A = (1 + 2;\n    }\n}\n";
    let err = parse_workshop(missing_paren).expect_err("unterminated paren must fail");
    assert!(matches!(err, WorkshopParseError::Syntax { line: 6, .. }));
    assert!(err.to_string().contains("line 6"));

    let trailing_tokens = "rule(\"B\")\n{\n    event { Ongoing - Global; }\n    actions\n    {\n        Global.A = 1 2;\n    }\n}\n";
    let err = parse_workshop(trailing_tokens).expect_err("trailing tokens must fail");
    assert!(matches!(err, WorkshopParseError::Syntax { line: 6, .. }));

    let bad_arity = "rule(\"C\")\n{\n    event { Ongoing - Global; }\n    actions\n    {\n        Global.A = 1;\n        Loop(1);\n    }\n}\n";
    let err = parse_workshop(bad_arity).expect_err("wrong arity on known action must fail");
    assert!(matches!(err, WorkshopParseError::Syntax { line: 7, .. }));

    let bad_top = "rule(\"D\")\n{\n    event { Ongoing - Global; }\n    actions { Global.A = 1; }\n}\n\ngarbage_token\n";
    let err = parse_workshop(bad_top).expect_err("unexpected top-level token must fail");
    assert!(matches!(err, WorkshopParseError::Syntax { line: 7, .. }));
}

#[test]
fn clean_program_has_no_unknown_summary_and_supports_bracket_indexing() {
    let source = r#"
rule("Array Index Shorthand")
{
    event { Ongoing - Global; }
    actions
    {
        Global.Items = Array(10, 20, 30);
        Global.Second = Global.Items[1];
    }
}
"#;
    let program = parse_workshop(source).expect("parse array index shorthand");
    assert!(program.unknown_names.is_empty());
    assert_eq!(program.unknown_summary_line(), None);

    let mut vm = WorkshopVm::new(program);
    let _ = vm.step_tick(&empty_world(1));
    assert_eq!(vm.global_var("Second"), Some(&WorkshopValue::Number(20.0)));
}

#[test]
fn reads_comments_compare_and_map_names() {
    let source = r#"
rule("Written By The Game")
{
    event { Ongoing - Global; }
    conditions
    {
        "only here"
        Compare(Global.A, ==, 0) == True;
    }
    actions
    {
        "a note"
        Global.A = Map(King's Row);
        Global.B = Compare(2, >=, 3);
    }
}
"#;
    let program = parse_workshop(source).expect("parse");
    assert_eq!(program.rules[0].conditions.len(), 1);
    assert_eq!(program.rules[0].actions.len(), 2);
    assert!(program.unknown_names.is_empty());
}

#[test]
fn shipped_sample_modes_have_no_disabled_rules() {
    for (name, source) in [
        (
            "parkour_and_arena",
            include_str!("../../../../assets/workshop/parkour_and_arena.ow"),
        ),
        (
            "tracer_warmup",
            include_str!("../../../../assets/workshop/tracer_warmup.ow"),
        ),
        (
            "genji_duel",
            include_str!("../../../../assets/workshop/genji_duel.ow"),
        ),
        (
            "aim_trainer",
            include_str!("../../../../assets/workshop/VAXTA.ow"),
        ),
    ] {
        let program = parse_workshop(source).unwrap();
        assert_eq!(program.unknown_summary_line(), None, "{name}");
    }
}
