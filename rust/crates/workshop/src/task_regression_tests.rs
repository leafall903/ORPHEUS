use crate::{WorkshopEffect, WorkshopValue, WorkshopVm, WorkshopWorldSnapshot, parse_workshop};

#[test]
fn update_every_frame_returns_its_argument() {
    let program = parse_workshop(
        r#"rule("frame") { event { Ongoing - Global; } actions { Global.Value = Update Every Frame(0.125); } }"#,
    )
    .expect("parse Update Every Frame");
    assert!(program.unknown_names.is_empty());
    let mut vm = WorkshopVm::new(program);
    vm.step_tick(&WorkshopWorldSnapshot::default());
    assert_eq!(vm.global_var("value"), Some(&WorkshopValue::Number(0.125)));
}

#[test]
fn aim_trainer_room_actions_keep_their_arguments() {
    let program = parse_workshop(
        r#"
rule("aim trainer controls") { event { Ongoing - Global; } actions {
    Start Forcing Dummy Bot Name(Players In Slot(0, Team 2), "Practice Bot");
    Stop Forcing Dummy Bot Name(Players In Slot(0, Team 2));
    Resurrect(Players In Slot(0, Team 2));
    Start Forcing Player To Be Hero(Players In Slot(0, Team 2), Hero(Tracer));
    Stop Forcing Player To Be Hero(Players In Slot(0, Team 2));
    Set Match Time(300);
    Pause Match Time();
    Unpause Match Time();
} }
"#,
    )
    .expect("parse aim trainer actions");
    assert!(program.unknown_names.is_empty());
    let mut vm = WorkshopVm::new(program);
    let effects = vm.step_tick(&WorkshopWorldSnapshot::default());
    let names: Vec<_> = effects
        .iter()
        .filter_map(|effect| match effect {
            WorkshopEffect::RoomAction { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        names,
        [
            "start forcing dummy bot name",
            "stop forcing dummy bot name",
            "resurrect",
            "start forcing player to be hero",
            "stop forcing player to be hero",
            "set match time",
            "pause match time",
            "unpause match time",
        ]
    );
    assert!(matches!(&effects[0], WorkshopEffect::RoomAction { args, .. } if args.len() == 2));
}
