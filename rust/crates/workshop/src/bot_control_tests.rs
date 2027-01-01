use crate::{
    WorkshopAction, WorkshopEffect, WorkshopPlayerState, WorkshopVm, WorkshopWorldSnapshot,
    parse_workshop,
};

fn two_actor_world(tick: u32, player_pos: [f64; 3], bot_pos: [f64; 3]) -> WorkshopWorldSnapshot {
    WorkshopWorldSnapshot {
        tick,
        game_in_progress: true,
        players: vec![
            WorkshopPlayerState {
                entity: 1,
                slot: 0,
                team: 0,
                position: player_pos,
                eye_position: [player_pos[0], player_pos[1] + 1.65, player_pos[2]],
                alive: true,
                grounded: true,
                is_dummy_bot: false,
                ..WorkshopPlayerState::default()
            },
            WorkshopPlayerState {
                entity: 0xc000_1000,
                slot: 0,
                team: 1,
                position: bot_pos,
                eye_position: [bot_pos[0], bot_pos[1] + 1.65, bot_pos[2]],
                alive: true,
                grounded: true,
                is_dummy_bot: true,
                ..WorkshopPlayerState::default()
            },
        ],
        ..WorkshopWorldSnapshot::default()
    }
}

#[test]
fn parses_and_executes_bot_control_buttons_facing_and_throttle_with_reevaluation() {
    let source = r#"
rule("Aim Trainer Bot Setup")
{
    event
    {
        Ongoing - Each Player;
        Team 2;
        All;
    }
    conditions
    {
        Is Dummy Bot(Event Player) == True;
    }
    actions
    {
        Event Player.Dir = Vector(1, 0, 0);
        Press Button(Event Player, Button(Jump));
        Start Holding Button(Event Player, Button(Primary Fire));
        Start Facing(Event Player, Direction Towards(Eye Position(Event Player), Eye Position(Closest Player To(Event Player, Team 1))), 360, To World, Direction and Turn Rate);
        Start Throttle In Direction(Event Player, Event Player.Dir, 1, To World, Replace existing throttle, Direction and Magnitude);
        Wait(0.032, Ignore Condition);
        Event Player.Dir = Vector(-1, 0, 0);
        Wait(0.032, Ignore Condition);
        Stop Holding Button(Event Player, Button(Primary Fire));
        Stop Facing(Event Player);
        Stop Throttle In Direction(Event Player);
    }
}
"#;
    let program = parse_workshop(source).expect("parse bot control actions");
    assert!(program.unknown_names.is_empty());
    assert!(!program.rules[0].disabled);
    assert!(matches!(
        program.rules[0].actions[1],
        WorkshopAction::PressButton { .. }
    ));
    assert!(matches!(
        program.rules[0].actions[2],
        WorkshopAction::StartHoldingButton { .. }
    ));
    assert!(matches!(
        program.rules[0].actions[3],
        WorkshopAction::StartFacing {
            to_player: false,
            reevaluate: true,
            ..
        }
    ));
    assert!(matches!(
        program.rules[0].actions[4],
        WorkshopAction::StartThrottleInDirection {
            to_player: false,
            add_to_existing: false,
            reevaluate: true,
            ..
        }
    ));

    let mut vm = WorkshopVm::new(program);
    // Tick 1: player at (0,0,10), bot at (0,0,0) -> direction towards player is (0,0,1).
    let effects1 = vm.step_tick(&two_actor_world(1, [0.0, 0.0, 10.0], [0.0, 0.0, 0.0]));
    assert!(effects1.contains(&WorkshopEffect::PressButton {
        entity: 0xc000_1000,
        button_mask: 0x0040,
    }));
    assert!(effects1.contains(&WorkshopEffect::StartHoldingButton {
        entity: 0xc000_1000,
        button_mask: 0x0001,
    }));
    assert!(effects1.iter().any(|e| matches!(
        e,
        WorkshopEffect::SetFacingControl {
            entity: 0xc000_1000,
            direction,
            turn_rate,
            to_player: false,
        } if (direction[2] - 1.0).abs() < 1e-6 && (*turn_rate - 360.0).abs() < 1e-6
    )));
    assert!(effects1.iter().any(|e| matches!(
        e,
        WorkshopEffect::SetThrottleControl {
            entity: 0xc000_1000,
            direction,
            magnitude,
            to_player: false,
            add_to_existing: false,
        } if (direction[0] - 1.0).abs() < 1e-6 && (*magnitude - 1.0).abs() < 1e-6
    )));

    // Tick 2: player moved to (10,0,0) -> reevaluation updates facing to +X!
    let effects2 = vm.step_tick(&two_actor_world(2, [10.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
    assert!(effects2.iter().any(|e| matches!(
        e,
        WorkshopEffect::SetFacingControl {
            entity: 0xc000_1000,
            direction,
            ..
        } if (direction[0] - 1.0).abs() < 1e-6 && direction[2].abs() < 1e-6
    )));

    // Tick 3: first Wait(0.032 = 2 ticks) resumes -> Event Player.Dir becomes (-1,0,0) -> reeval emits -X throttle!
    let effects3 = vm.step_tick(&two_actor_world(3, [10.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
    assert!(effects3.iter().any(|e| matches!(
        e,
        WorkshopEffect::SetThrottleControl {
            entity: 0xc000_1000,
            direction,
            ..
        } if (direction[0] + 1.0).abs() < 1e-6
    )));

    // Tick 5: second Wait resumes -> Stop Holding Button, Stop Facing, Stop Throttle.
    let _ = vm.step_tick(&two_actor_world(4, [10.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
    let effects5 = vm.step_tick(&two_actor_world(5, [10.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
    assert!(effects5.contains(&WorkshopEffect::StopHoldingButton {
        entity: 0xc000_1000,
        button_mask: 0x0001,
    }));
    assert!(effects5.contains(&WorkshopEffect::StopFacingControl {
        entity: 0xc000_1000,
    }));
    assert!(effects5.contains(&WorkshopEffect::StopThrottleControl {
        entity: 0xc000_1000,
    }));

    // Tick 6: stopped controls no longer reevaluate.
    let effects6 = vm.step_tick(&two_actor_world(6, [0.0, 0.0, -10.0], [0.0, 0.0, 0.0]));
    assert!(effects6.is_empty());
}

#[test]
fn evaluate_once_freezes_facing_direction_and_none_reevaluation_stops_updates() {
    let source = r#"
rule("Frozen Facing And Throttle")
{
    event { Ongoing - Global; }
    actions
    {
        Start Facing(Players In Slot(0, Team 2), Evaluate Once(Direction Towards(Vector(0, 0, 0), Position Of(Players In Slot(0, Team 1)))), 180, To World, Direction and Turn Rate);
        Start Throttle In Direction(All Players(Team 2), Forward, 0.5, To Player, Add to existing throttle, None);
    }
}
"#;
    let program = parse_workshop(source).expect("parse frozen controls");
    assert!(program.unknown_names.is_empty());

    let mut vm = WorkshopVm::new(program);
    let effects1 = vm.step_tick(&two_actor_world(1, [0.0, 0.0, 10.0], [0.0, 0.0, 0.0]));
    assert!(effects1.iter().any(|e| matches!(
        e,
        WorkshopEffect::SetFacingControl {
            entity: 0xc000_1000,
            direction,
            ..
        } if (direction[2] - 1.0).abs() < 1e-6
    )));
    assert!(effects1.iter().any(|e| matches!(
        e,
        WorkshopEffect::SetThrottleControl {
            entity: 0xc000_1000,
            magnitude,
            to_player: true,
            add_to_existing: true,
            ..
        } if (*magnitude - 0.5).abs() < 1e-6
    )));

    // Move player to +X: Evaluate Once keeps direction locked to +Z (0,0,1), and None throttle does not re-emit.
    let effects2 = vm.step_tick(&two_actor_world(2, [10.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
    assert!(effects2.iter().any(|e| matches!(
        e,
        WorkshopEffect::SetFacingControl {
            direction,
            ..
        } if (direction[2] - 1.0).abs() < 1e-6 && direction[0].abs() < 1e-6
    )));
    assert!(
        !effects2
            .iter()
            .any(|e| matches!(e, WorkshopEffect::SetThrottleControl { .. }))
    );
}

#[test]
fn a_control_ends_when_its_player_leaves() {
    let source = r#"
rule("Follow")
{
    event { Ongoing - Global; }
    actions
    {
        Start Facing(Players In Slot(0, Team 2), Direction Towards(Vector(0, 0, 0), Position Of(Players In Slot(0, Team 1))), 180, To World, Direction and Turn Rate);
    }
}
"#;
    let mut vm = WorkshopVm::new(parse_workshop(source).expect("parse follow"));
    let turns = |effects: &[WorkshopEffect]| {
        effects
            .iter()
            .any(|e| matches!(e, WorkshopEffect::SetFacingControl { .. }))
    };
    let both = |tick| two_actor_world(tick, [0.0, 0.0, 10.0], [0.0, 0.0, 0.0]);
    let _ = vm.step_tick(&both(1));
    assert!(turns(&vm.step_tick(&both(2))));
    let mut left = both(3);
    left.players.retain(|player| player.entity != 0xc000_1000);
    let _ = vm.step_tick(&left);
    // Whoever takes over the same entity id starts without the old control.
    assert!(!turns(&vm.step_tick(&both(4))));
}
