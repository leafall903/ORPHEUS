use crate::{
    WorkshopEffect, WorkshopPlayerState, WorkshopValue, WorkshopVm, WorkshopWorldSnapshot,
    parse_workshop,
};

fn run(rule: &str) -> WorkshopVm {
    let program = parse_workshop(rule).expect("rule parses");
    assert!(
        program.unknown_names.is_empty(),
        "unknown names: {:?}",
        program.unknown_names
    );
    let mut vm = WorkshopVm::new(program);
    vm.step_tick(&WorkshopWorldSnapshot::default());
    vm
}

#[test]
fn if_then_else_is_lazy_and_known() {
    let vm = run(
        "rule(\"r\") { event { Ongoing - Global; } actions { Set Global Variable(A, If-Then-Else(True, 7, 9)); } }",
    );
    assert_eq!(vm.global_var("A").map(|v| v.as_f64()), Some(7.0));
}

#[test]
fn conditional_operator_reads_as_if_then_else() {
    let vm = run(
        "rule(\"r\") { event { Ongoing - Global; } actions { Set Global Variable(A, 1 == 2 || False ? 7 : True ? 8 : 9); Set Global Variable(B, Count Of(True ? Array(1, 2) : Empty Array)); } }",
    );
    assert_eq!(vm.global_var("A").map(|v| v.as_f64()), Some(8.0));
    assert_eq!(vm.global_var("B").map(|v| v.as_f64()), Some(2.0));
}

#[test]
fn setting_defaults_clamps_and_override() {
    let mut vm = run(
        "rule(\"r\") { event { Ongoing - Global; } actions { Set Global Variable(A, Workshop Setting Integer(General, Count, 20, 1, 10, 0)); Set Global Variable(B, Workshop Setting Combo(General, Mode, 2, Array(\"A\", \"B\"), 0)); } }",
    );
    assert_eq!(vm.global_var("A").map(|v| v.as_f64()), Some(10.0));
    assert_eq!(vm.global_var("B").map(|v| v.as_f64()), Some(2.0));
    vm.set_setting_override("GENERAL", "Count", 4.4);
    assert_eq!(vm.setting_overrides.get("general/count"), Some(&4.4));
}

#[test]
fn color_map_values() {
    let vm = run(
        "rule(\"r\") { event { Ongoing - Global; } actions { Set Global Variable(A, Color(Red)); Set Global Variable(B, Map(Kings Row)); Set Global Variable(C, Custom Color(1, 0, 0, 1)); Set Global Variable(D, Current Map); } }",
    );
    assert_eq!(
        vm.global_var("A").map(|v| v.as_display_string()),
        Some("Red".into())
    );
    assert_eq!(
        vm.global_var("B").map(|v| v.as_display_string()),
        Some("Kings Row".into())
    );
    assert!(vm.global_var("C").is_some());
}

#[test]
fn local_and_host_choose_lowest_slot_human() {
    let program = parse_workshop("rule(\"r\") { event { Ongoing - Global; } actions { Set Global Variable(A, Local Player); Set Global Variable(B, Host Player); } }").expect("parses");
    let mut vm = WorkshopVm::new(program);
    let players = vec![
        WorkshopPlayerState {
            entity: 9,
            slot: 0,
            is_dummy_bot: true,
            ..WorkshopPlayerState::default()
        },
        WorkshopPlayerState {
            entity: 4,
            slot: 4,
            ..WorkshopPlayerState::default()
        },
        WorkshopPlayerState {
            entity: 2,
            slot: 2,
            ..WorkshopPlayerState::default()
        },
    ];
    vm.step_tick(&WorkshopWorldSnapshot {
        players,
        ..WorkshopWorldSnapshot::default()
    });
    assert_eq!(vm.global_var("A"), Some(&WorkshopValue::Entity(2)));
    assert_eq!(vm.global_var("B"), Some(&WorkshopValue::Entity(2)));
}

#[test]
fn fallback_queries_are_known() {
    let vm = run(
        "rule(\"r\") { event { Ongoing - Global; } actions { Set Global Variable(A, Raise To Power(2, 3)); Set Global Variable(B, String Split(\"a,b\", \",\")); Set Global Variable(D, Throttle Of(Event Player)); Set Global Variable(E, Hero Of(Event Player)); Set Global Variable(F, Number Of Heroes(Tracer, All Teams)); Set Global Variable(G, Input Binding String(Button(Jump))); Set Global Variable(H, Hero Icon String(Tracer)); Set Global Variable(I, Is In Spawn Room(Event Player)); Set Global Variable(J, Server Load Average); Set Global Variable(K, Server Load Peak); Set Global Variable(L, Event Was Critical Hit); } }",
    );
    assert_eq!(vm.global_var("A").map(|v| v.as_f64()), Some(8.0));
}

#[test]
fn presentation_effects_store_capped_ids_and_emit() {
    let program = parse_workshop("rule(\"r\") { event { Ongoing - Global; } actions { Create Effect(Red, Spark, Vector(0, 0, 0), 1); } }").expect("parses");
    let mut vm = WorkshopVm::new(program);
    let effects = vm.step_tick(&WorkshopWorldSnapshot::default());
    assert_eq!(vm.last_created_entity, 1);
    assert_eq!(vm.created_entities.len(), 1);
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, crate::WorkshopEffect::WorkshopEntity { id: 1, .. }))
    );
}

#[test]
fn presentation_actions_are_enabled_noops() {
    let vm = run(
        "rule(\"r\") { event { Ongoing - Global; } actions { Disable Game Mode HUD(All Players(All Teams)); Enable Hero HUD(Host Player); Disable Inspector Recording(); } }",
    );
    assert!(vm.program().unknown_names.is_empty());
}

#[test]
fn spawn_room_map_and_critical_hits_read_the_room() {
    let program = parse_workshop(
        "rule(\"g\") { event { Ongoing - Global; } actions { Set Global Variable(A, Is In Spawn Room(Host Player)); Set Global Variable(B, Compare(Current Map, ==, Map(Hanamura))); Set Global Variable(D, Objective Index); } } rule(\"d\") { event { \nPlayer Dealt Damage;\nAll;\nAll;\n} actions { Wait(0.1, Ignore Condition); Set Global Variable(C, Event Was Critical Hit); } }",
    )
    .expect("parses");
    assert!(
        program.unknown_names.is_empty(),
        "{:?}",
        program.unknown_names
    );
    let mut vm = WorkshopVm::new(program);
    let mut world = WorkshopWorldSnapshot {
        players: vec![WorkshopPlayerState {
            entity: 2,
            in_spawn_room: true,
            alive: true,
            ..WorkshopPlayerState::default()
        }],
        map_name: "HANAMURA".into(),
        objective_index: 1,
        ..WorkshopWorldSnapshot::default()
    };
    vm.step_tick(&world);
    assert_eq!(vm.global_var("A"), Some(&WorkshopValue::Bool(true)));
    assert_eq!(vm.global_var("B"), Some(&WorkshopValue::Bool(true)));
    assert_eq!(vm.global_var("D"), Some(&WorkshopValue::Number(1.0)));
    vm.dispatch_event(
        &world,
        crate::WorkshopEvent {
            kind: crate::WorkshopEventKind::PlayerDealtDamage,
            event_player: Some(2),
            attacker: Some(2),
            victim: None,
            healer: None,
            damage: 40.0,
            critical: true,
        },
    );
    for tick in 1..20 {
        world.tick = tick;
        vm.step_tick(&world);
    }
    assert_eq!(vm.global_var("C"), Some(&WorkshopValue::Bool(true)));
}

#[test]
fn nearest_walkable_position_asks_the_room() {
    let program = parse_workshop(
        "rule(\"r\") { event { Ongoing - Global; } actions { Set Global Variable(A, Nearest Walkable Position(Vector(1, 9, 2))); Set Global Variable(B, Nearest Walkable Position(Vector(50, 9, 2))); } }",
    )
    .expect("parses");
    assert!(program.unknown_names.is_empty());
    let mut vm = WorkshopVm::new(program);
    vm.step_tick(&WorkshopWorldSnapshot {
        ground: crate::WorkshopGround::new(|[x, _, z]| (x < 10.0).then_some([x, 0.0, z])),
        ..WorkshopWorldSnapshot::default()
    });
    assert_eq!(
        vm.global_var("A"),
        Some(&WorkshopValue::Vector([1.0, 0.0, 2.0]))
    );
    assert_eq!(vm.global_var("B"), Some(&WorkshopValue::Null));
}

#[test]
fn line_of_sight_asks_the_room_and_names_the_barriers() {
    use crate::WorkshopSightBarriers::{All, EnemiesOf, Ignore};
    let program = parse_workshop(
        "rule(\"r\") { event { Ongoing - Global; } actions { \
         Set Global Variable(A, Is In Line of Sight(Vector(0, 1, 0), Vector(5, 1, 0), Barriers Do Not Block LOS)); \
         Set Global Variable(B, Is In Line of Sight(Vector(0, 1, 0), Vector(5, 1, 0), All Barriers Block LOS)); \
         Set Global Variable(C, Is In Line of Sight(Vector(0, 1, 0), Vector(5, 1, 0), Enemy Barriers Block LOS)); \
         Set Global Variable(D, Is In Line of Sight(Null, Vector(5, 1, 0), Barriers Do Not Block LOS)); } }",
    )
    .expect("parses");
    assert!(program.unknown_names.is_empty());
    let mut vm = WorkshopVm::new(program);
    vm.step_tick(&WorkshopWorldSnapshot {
        sight: crate::WorkshopSight::new(|from, to, barriers| {
            assert_eq!((from, to), ([0.0, 1.0, 0.0], [5.0, 1.0, 0.0]));
            match barriers {
                Ignore => true,
                All => false,
                EnemiesOf(team) => team.is_none(),
            }
        }),
        ..WorkshopWorldSnapshot::default()
    });
    for (name, seen) in [("A", true), ("B", false), ("C", true), ("D", false)] {
        assert_eq!(
            vm.global_var(name),
            Some(&WorkshopValue::Bool(seen)),
            "{name}"
        );
    }
}

#[test]
fn max_and_min_pick_the_larger_and_smaller_number() {
    let program = parse_workshop(
        "rule(\"r\") { event { Ongoing - Global; } actions { \
         Set Global Variable(A, Max(1, 4 - 1)); \
         Set Global Variable(B, Min(1, 4 - 1)); } }",
    )
    .expect("parses");
    assert!(program.unknown_names.is_empty());
    let mut vm = WorkshopVm::new(program);
    vm.step_tick(&WorkshopWorldSnapshot::default());
    assert_eq!(vm.global_var("A"), Some(&WorkshopValue::Number(3.0)));
    assert_eq!(vm.global_var("B"), Some(&WorkshopValue::Number(1.0)));
}

#[test]
fn hero_stats_count_the_shots_of_that_hero() {
    let program = parse_workshop(
        "rule(\"r\") { event { Ongoing - Global; } actions { \
            Set Global Variable(P, First Of(All Players(All Teams))); \
            Set Global Variable(A, Player Hero Stat(Global.P, Hero(Tracer), Shots Fired)); \
            Set Global Variable(B, Player Hero Stat(Global.P, Hero(Tracer), Weapon Accuracy)); \
            Set Global Variable(C, Player Hero Stat(Global.P, Hero(Ana), Shots Missed)); \
            Set Respawn Max Time(Global.P, 2); } }",
    )
    .unwrap();
    assert!(program.unknown_names.is_empty());
    let mut vm = WorkshopVm::new(program);
    let effects = vm.step_tick(&WorkshopWorldSnapshot {
        players: vec![WorkshopPlayerState {
            entity: 7,
            shots: vec![("Tracer".into(), [40, 10]), ("Ana".into(), [3, 1])],
            ..Default::default()
        }],
        ..Default::default()
    });
    let number = |name| vm.global_var(name).map(WorkshopValue::as_f64);
    assert_eq!(number("A"), Some(40.0));
    assert_eq!(number("B"), Some(25.0));
    assert_eq!(number("C"), Some(2.0));
    assert!(effects.contains(&WorkshopEffect::SetRespawnMaxTime {
        entity: 7,
        seconds: 2.0
    }));
}

#[test]
fn settings_text_is_read_without_its_quotes() {
    let source = "settings { main {\n Mode Name: \"Aim (test)\"\n Description: \"Hits: 5\"\n Empty: \"\"\n } }";
    let program = crate::parse_workshop(source).unwrap();
    assert_eq!(program.setting_text("mode name"), Some("Aim (test)"));
    assert_eq!(program.setting_text("Description"), Some("Hits: 5"));
    assert_eq!(program.setting_text("Empty"), None);
    assert_eq!(program.setting_text("Missing"), None);
}
