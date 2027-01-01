use crate::{
    WorkshopAction, WorkshopEffect, WorkshopPlayerState, WorkshopValue, WorkshopVm,
    WorkshopWorldSnapshot, parse_workshop,
};

fn world_with_player(tick: u32, entity: u32) -> WorkshopWorldSnapshot {
    WorkshopWorldSnapshot {
        tick,
        game_in_progress: true,
        players: vec![WorkshopPlayerState {
            entity,
            slot: 0,
            team: 0,
            alive: true,
            grounded: true,
            ..WorkshopPlayerState::default()
        }],
        ..WorkshopWorldSnapshot::default()
    }
}

#[test]
fn parses_and_emits_health_damage_ammo_cooldown_and_button_restriction_actions() {
    let source = r#"
rule("Combat Stat And Button Actions")
{
    event
    {
        Ongoing - Each Player;
        All;
        All;
    }
    actions
    {
        Set Player Health(Event Player, 125);
        Set Damage Dealt(Event Player, 140);
        Set Damage Received(Event Player, 50);
        Set Max Ammo(Event Player, 0, 40);
        Set Ammo(Event Player, 0, 22);
        Set Ability Cooldown(Event Player, Button(Ability 1), 1.5);
        Disallow Button(Event Player, Button(Ultimate));
        Allow Button(Event Player, Button(Ultimate));
    }
}
"#;
    let program = parse_workshop(source).expect("parse combat actions");
    assert!(program.unknown_names.is_empty());
    assert!(!program.rules[0].disabled);
    assert!(matches!(
        program.rules[0].actions[0],
        WorkshopAction::SetPlayerHealth { .. }
    ));
    assert!(matches!(
        program.rules[0].actions[1],
        WorkshopAction::SetDamageDealt { .. }
    ));
    assert!(matches!(
        program.rules[0].actions[2],
        WorkshopAction::SetDamageReceived { .. }
    ));
    assert!(matches!(
        program.rules[0].actions[3],
        WorkshopAction::SetMaxAmmo { .. }
    ));
    assert!(matches!(
        program.rules[0].actions[4],
        WorkshopAction::SetAmmo { .. }
    ));
    assert!(matches!(
        program.rules[0].actions[5],
        WorkshopAction::SetAbilityCooldown { .. }
    ));
    assert!(matches!(
        program.rules[0].actions[6],
        WorkshopAction::DisallowButton { .. }
    ));
    assert!(matches!(
        program.rules[0].actions[7],
        WorkshopAction::AllowButton { .. }
    ));

    let mut vm = WorkshopVm::new(program);
    let effects = vm.step_tick(&world_with_player(1, 7));
    assert_eq!(
        effects,
        vec![
            WorkshopEffect::SetPlayerHealth {
                entity: 7,
                amount: 125.0,
            },
            WorkshopEffect::SetDamageDealtPercent {
                entity: 7,
                percent: 140.0,
            },
            WorkshopEffect::SetDamageReceivedPercent {
                entity: 7,
                percent: 50.0,
            },
            WorkshopEffect::SetMaxAmmo {
                entity: 7,
                clip: 0,
                ammo: 40.0,
            },
            WorkshopEffect::SetAmmo {
                entity: 7,
                clip: 0,
                ammo: 22.0,
            },
            WorkshopEffect::SetAbilityCooldown {
                entity: 7,
                button_mask: 0x0008,
                cooldown: 1.5,
            },
            WorkshopEffect::DisallowButton {
                entity: 7,
                button_mask: 0x0020,
            },
            WorkshopEffect::AllowButton {
                entity: 7,
                button_mask: 0x0020,
            },
        ]
    );
}

#[test]
fn wait_until_resumes_early_on_condition_and_expires_on_timeout() {
    let source = r#"
rule("Early Resume Rule")
{
    event { Ongoing - Global; }
    actions
    {
        Wait Until(True, 5);
        Global.Immediate = 1;
        Wait Until(Global.Trigger == 1, 2.0);
        Global.EarlyDone = 1;
    }
}

rule("Trigger On Tick 3")
{
    event { Ongoing - Global; }
    conditions
    {
        Total Time Elapsed >= 0.032;
    }
    actions
    {
        Global.Trigger = 1;
    }
}

rule("Timeout Rule")
{
    event { Ongoing - Global; }
    actions
    {
        Wait Until(False, 0.048);
        Global.TimedOut = 1;
    }
}
"#;
    let program = parse_workshop(source).expect("parse wait until");
    assert!(program.unknown_names.is_empty());
    assert!(matches!(
        program.rules[0].actions[0],
        WorkshopAction::WaitUntil { .. }
    ));

    let mut vm = WorkshopVm::new(program);
    let empty = |tick| WorkshopWorldSnapshot {
        tick,
        ..WorkshopWorldSnapshot::default()
    };

    // Tick 1: Wait Until(True, 5) continues immediately; second Wait Until and Timeout suspend.
    let _ = vm.step_tick(&empty(1));
    assert_eq!(
        vm.global_var("Immediate"),
        Some(&WorkshopValue::Number(1.0))
    );
    assert_eq!(vm.global_var("EarlyDone"), None);
    assert_eq!(vm.global_var("TimedOut"), None);
    assert_eq!(vm.status().pending_waits, 2);

    // Tick 2: elapsed = 2/62.5 = 0.032s -> Trigger becomes 1; Timeout is at tick 1+3=4 so still waiting.
    let _ = vm.step_tick(&empty(2));
    assert_eq!(vm.global_var("Trigger"), Some(&WorkshopValue::Number(1.0)));
    assert_eq!(vm.global_var("TimedOut"), None);

    // Tick 3: Early Resume Rule sees Global.Trigger == 1 and resumes well before its 2.0s timeout!
    let _ = vm.step_tick(&empty(3));
    assert_eq!(
        vm.global_var("EarlyDone"),
        Some(&WorkshopValue::Number(1.0))
    );
    assert_eq!(vm.global_var("TimedOut"), None);

    // Tick 4: 0.048s (3 ticks after tick 1) timeout elapses -> Timeout Rule resumes.
    let _ = vm.step_tick(&empty(4));
    assert_eq!(vm.global_var("TimedOut"), Some(&WorkshopValue::Number(1.0)));
    assert_eq!(vm.status().pending_waits, 0);
}

#[test]
fn deferred_actions_disable_only_their_rules_while_part3_rules_still_load() {
    let source = r#"
rule("Deferred Set Invisible")
{
    event { Ongoing - Global; }
    actions
    {
        Set Invisible(Players In Slot(0, Team 1), All);
    }
}

rule("Supported Rule Still Active")
{
    event { Ongoing - Global; }
    actions
    {
        Global.Loaded = 1;
    }
}
"#;
    let program = parse_workshop(source).expect("parse mixed program");
    assert!(program.rules[0].disabled);
    assert!(!program.rules[1].disabled);
    assert_eq!(program.unknown_names.get("set invisible"), Some(&1));

    let mut vm = WorkshopVm::new(program);
    let _ = vm.step_tick(&WorkshopWorldSnapshot {
        tick: 1,
        ..WorkshopWorldSnapshot::default()
    });
    assert_eq!(vm.global_var("Loaded"), Some(&WorkshopValue::Number(1.0)));
}
