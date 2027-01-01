use std::sync::Arc;

use orpheus_workshop::{WorkshopValue, parse_workshop};

use crate::{
    collision_index::{SceneTriangle, TriangleIndex},
    commands::{Command, JUMP},
    contact_world::ContactWorld,
    game_combat::{PlayerBodyState, RoomSimulation},
    game_replication::BodyId,
    mover::Mover,
    mover_posture::IN_AIR,
    mover_settings::MoverSettings,
};

const FLOOR_MASK: u16 = 0x08;
const SYNTHETIC_HERO: u64 = 0x0000_0000_0000_0001;

fn flat_floor() -> TriangleIndex {
    TriangleIndex::new([SceneTriangle {
        vertices: [[-10.0, 0.0, -10.0], [0.0, 0.0, 10.0], [10.0, 0.0, -10.0]],
        mask: FLOOR_MASK,
        surface: 0,
    }])
    .unwrap()
}

fn setup_parkour_room() -> (RoomSimulation, BodyId) {
    let src = include_str!("../../../../../../assets/workshop/parkour_and_arena.ow");
    let program = parse_workshop(src).expect("parse parkour_and_arena.ow");
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.attach_workshop_program(program);

    let body = BodyId {
        entity: 0xa000_0100,
        generation: 1,
    };
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [0.0, 0.0, 0.0],
        0,
        FLOOR_MASK,
    )
    .unwrap();
    let state = PlayerBodyState::new(body, 1, 0, 0, SYNTHETIC_HERO, mover, None, 1, None);
    room.spawn_player_body(state).unwrap();
    (room, body)
}

fn step_player_command(
    room: &mut RoomSimulation,
    body: BodyId,
    floor: &TriangleIndex,
    frame: u32,
    buttons: u32,
) {
    let state = room.player_body_mut(body).unwrap();
    let mut posed = Vec::new();
    state
        .mover
        .step(
            floor,
            Command {
                frame,
                buttons,
                ..Command::default()
            },
            0.016,
            |mover, cmd| {
                let pose = mover.pose();
                posed.push((cmd.buttons, pose.flags, pose.air_ticks));
            },
        )
        .unwrap();
    for (btn, flags, air_ticks) in posed {
        state.record_posed_command(btn, flags, air_ticks);
    }
}

#[test]
fn grounded_jump_pad_boost_fires_on_takeoff_and_not_midair() {
    let floor = flat_floor();
    let (mut room, body) = setup_parkour_room();

    // Tick 1: standing still on ground without pressing Jump.
    step_player_command(&mut room, body, &floor, 1, 0);
    assert_eq!(
        room.player_body(body).unwrap().mover.pose().flags & IN_AIR,
        0
    );
    room.step_workshop_tick(1);
    let vm = room.workshop_vm().unwrap();
    assert_eq!(
        vm.global_var("TotalBoosts"),
        Some(&WorkshopValue::Number(0.0))
    );
    assert_eq!(vm.player_var(1, "JumpCount"), None);

    // Tick 2: press Jump while standing; Mover transitions to IN_AIR on the same pose.
    step_player_command(&mut room, body, &floor, 2, JUMP);
    assert_ne!(
        room.player_body(body).unwrap().mover.pose().flags & IN_AIR,
        0,
        "mover must already be IN_AIR on the jump takeoff pose"
    );
    room.step_workshop_tick(2);
    let vm = room.workshop_vm().unwrap();
    assert_eq!(
        vm.global_var("TotalBoosts"),
        Some(&WorkshopValue::Number(1.0))
    );
    assert_eq!(
        vm.player_var(1, "JumpCount"),
        Some(&WorkshopValue::Number(1.0))
    );

    // Tick 3: airborne, release Jump; queued +12 upward Apply Impulse takes effect.
    step_player_command(&mut room, body, &floor, 3, 0);
    let vy_after_impulse = room.player_body(body).unwrap().mover.pose().velocity[1];
    assert!(
        vy_after_impulse > 10.0,
        "Apply Impulse upward boost must apply on next pose, got vy={vy_after_impulse}"
    );
    room.step_workshop_tick(3);

    // Tick 4: press Jump again while mid-air; grounded rule must not re-fire.
    step_player_command(&mut room, body, &floor, 4, JUMP);
    assert_ne!(
        room.player_body(body).unwrap().mover.pose().flags & IN_AIR,
        0
    );
    room.step_workshop_tick(4);
    let vm = room.workshop_vm().unwrap();
    assert_eq!(
        vm.global_var("TotalBoosts"),
        Some(&WorkshopValue::Number(1.0))
    );
    assert_eq!(
        vm.player_var(1, "JumpCount"),
        Some(&WorkshopValue::Number(1.0))
    );
}

#[test]
fn grounded_jump_pad_boost_fires_across_same_tick_command_burst() {
    let floor = flat_floor();
    let (mut room, body) = setup_parkour_room();

    step_player_command(&mut room, body, &floor, 1, 0);
    room.step_workshop_tick(1);

    // Two commands drained before one Workshop tick: jump on frame 2, release on frame 3.
    step_player_command(&mut room, body, &floor, 2, JUMP);
    step_player_command(&mut room, body, &floor, 3, 0);
    assert_eq!(room.player_body(body).unwrap().last_buttons, 0);
    assert!(room.player_body(body).unwrap().mover.pose().air_ticks >= 1);

    room.step_workshop_tick(2);
    let vm = room.workshop_vm().unwrap();
    assert_eq!(
        vm.global_var("TotalBoosts"),
        Some(&WorkshopValue::Number(1.0))
    );
    assert_eq!(
        vm.player_var(1, "JumpCount"),
        Some(&WorkshopValue::Number(1.0))
    );

    // Following tick must not see a stale grounded-jump latch.
    step_player_command(&mut room, body, &floor, 4, JUMP);
    room.step_workshop_tick(3);
    let vm = room.workshop_vm().unwrap();
    assert_eq!(
        vm.global_var("TotalBoosts"),
        Some(&WorkshopValue::Number(1.0))
    );
}

#[test]
fn dummy_bot_actions_spawn_track_slots_and_destroy_in_room() {
    let heroes = Arc::new(
        crate::game_heroes::HeroCatalog::from_json(
            r#"{
                "0x0000000000001001": {"name": "Dummy Alpha", "class": "Damage", "body": "0x0000000000002001"}
            }"#,
        )
        .unwrap(),
    );
    let src = r#"
rule("Spawn Two Dummy Bots")
{
event
{
    Ongoing - Global;
}
actions
{
    Create Dummy Bot(Hero(Dummy Alpha), Team 2, 0, Vector(1, 0, 2), Vector(1, 0, 0));
    Create Dummy Bot(Hero(Dummy Alpha), Team 2, -1, Vector(3, 0, 4), Forward);
    Wait(0.016, Ignore Condition);
    Destroy Dummy Bot(Team 2, 0);
    Wait(0.016, Ignore Condition);
    Destroy All Dummy Bots;
}
}
"#;
    let program = parse_workshop(src).expect("parse dummy bot lifecycle");
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.set_workshop_heroes(heroes);
    room.attach_workshop_program(program);

    // Tick 1: spawns slot 0 and auto-allocated slot 1 on Team 2 (internal team 1).
    room.step_workshop_tick(1);
    let created = room.take_created();
    assert_eq!(created.len(), 2, "two dummy bot create updates expected");
    assert_eq!(room.services().workshop_state.dummy_bots.len(), 2);
    let slot0_wire = *room
        .services()
        .workshop_state
        .dummy_bots
        .get(&(1, 0))
        .unwrap();
    let slot1_wire = *room
        .services()
        .workshop_state
        .dummy_bots
        .get(&(1, 1))
        .unwrap();
    let slot0_ecs = *room.actors_index().by_wire.get(&slot0_wire).unwrap();
    let slot0_bot = room
        .world
        .get::<crate::game_combat::BotState>(slot0_ecs)
        .unwrap();
    assert_eq!(slot0_bot.bot.spawn.team, 1);
    assert_eq!(slot0_bot.bot.position, [1.0, 0.0, 2.0]);
    assert_eq!(slot0_bot.bot.spawn.yaw, 16_384);

    // Tick 2: Destroy Dummy Bot(Team 2, 0) retires only slot 0.
    room.step_workshop_tick(2);
    let retired = room.take_retired_enemies();
    assert_eq!(retired, vec![slot0_wire]);
    assert!(!room.actors_index().by_wire.contains_key(&slot0_wire));
    assert!(room.actors_index().by_wire.contains_key(&slot1_wire));

    // Tick 3: Destroy All Dummy Bots retires slot 1.
    room.step_workshop_tick(3);
    let retired_all = room.take_retired_enemies();
    assert_eq!(retired_all, vec![slot1_wire]);
    assert!(room.actors_index().by_wire.is_empty());
    assert!(room.services().workshop_state.dummy_bots.is_empty());
}

#[test]
fn snapshot_exposes_dummy_bots_slots_facing_and_roster_queries() {
    let heroes = Arc::new(
        crate::game_heroes::HeroCatalog::from_json(
            r#"{
                "0x0000000000001001": {"name": "Dummy Alpha", "class": "Damage", "body": "0x0000000000002001"}
            }"#,
        )
        .unwrap(),
    );
    let src = r#"
rule("Spawn And Query Dummy Bot")
{
event { Ongoing - Global; }
actions
{
    Create Dummy Bot(Hero(Dummy Alpha), Team 2, 0, Vector(4, 0, 0), Vector(1, 0, 0));
    Wait(0.016, Ignore Condition);
    Global.Bot = Players In Slot(0, Team 2);
    Global.BotCount = Number Of Living Players(Team 2);
    Global.IsDummy = Is Dummy Bot(Global.Bot);
    Global.BotSlot = Slot Of(Global.Bot);
    Global.BotFace = Facing Direction Of(Global.Bot);
    Global.BotEye = Eye Position(Global.Bot);
    Global.InProgress = Is Game In Progress();
}
}
"#;
    let program = parse_workshop(src).expect("parse dummy snapshot query");
    assert!(program.unknown_names.is_empty());
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.set_workshop_heroes(heroes);
    room.attach_workshop_program(program);

    room.step_workshop_tick(1);
    room.step_workshop_tick(2);
    let vm = room.workshop_vm().unwrap();
    assert_eq!(vm.global_var("BotCount"), Some(&WorkshopValue::Number(1.0)));
    assert_eq!(vm.global_var("IsDummy"), Some(&WorkshopValue::Bool(true)));
    assert_eq!(vm.global_var("BotSlot"), Some(&WorkshopValue::Number(0.0)));
    assert_eq!(
        vm.global_var("InProgress"),
        Some(&WorkshopValue::Bool(true))
    );
    match vm.global_var("BotFace") {
        Some(WorkshopValue::Vector(v)) => {
            assert!((v[0] - 1.0).abs() < 1e-3 && v[2].abs() < 1e-3, "got {v:?}");
        }
        other => panic!("expected facing vector, got {other:?}"),
    }
    match vm.global_var("BotEye") {
        Some(WorkshopValue::Vector(v)) => {
            assert!((v[0] - 4.0).abs() < 1e-3 && v[1] > 1.0, "got {v:?}");
        }
        other => panic!("expected eye vector, got {other:?}"),
    }
}

#[test]
fn dummy_bot_strafes_jumps_crouches_faces_and_shoots_via_game_bots_step() {
    let heroes = Arc::new(
        crate::game_heroes::HeroCatalog::from_json(
            r#"{
                "0x0000000000001001": {"name": "Dummy Alpha", "class": "Damage", "body": "0x0000000000002001"}
            }"#,
        )
        .unwrap(),
    );
    let src = r#"
rule("Spawn And Drive Dummy Bot")
{
event { Ongoing - Global; }
actions
{
    Create Dummy Bot(Hero(Dummy Alpha), Team 2, 0, Vector(0, 0, 0), Forward);
    Wait(0.016, Ignore Condition);
    Global.Bot = Players In Slot(0, Team 2);
    Start Facing(Global.Bot, Vector(1, 0, 0), 3600, To World, Direction and Turn Rate);
    Start Throttle In Direction(Global.Bot, Vector(1, 0, 0), 1, To World, Replace existing throttle, Direction and Magnitude);
    Start Holding Button(Global.Bot, Button(Primary Fire));
    Start Holding Button(Global.Bot, Button(Crouch));
    Press Button(Global.Bot, Button(Jump));
}
}
"#;
    let program = parse_workshop(src).expect("parse aim trainer dummy drive");
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.set_workshop_heroes(heroes);
    room.attach_workshop_program(program);

    room.step_workshop_tick(1);
    room.step_workshop_tick(2);
    let patrol = crate::patrol_script::PatrolScript::load().unwrap();
    let mut flat =
        |_x: f64, _z: f64, top: f64, bottom: f64| (bottom <= 0.0 && top >= 0.0).then_some(0.0);
    room.for_each_body_mut(|bot| {
        bot.step(3, &patrol, &mut flat).unwrap();
    })
    .unwrap();

    let bot_wire = *room
        .services()
        .workshop_state
        .dummy_bots
        .get(&(1, 0))
        .unwrap();
    let bot_ecs = *room.actors_index().by_wire.get(&bot_wire).unwrap();
    let state = room
        .world
        .get::<crate::game_combat::BotState>(bot_ecs)
        .unwrap();
    assert!(
        state.bot.position[0] > 0.02,
        "dummy bot must strafe along +X, pos={:?}",
        state.bot.position
    );
    assert!(
        state.bot.position[1] > 0.05,
        "dummy bot must launch upward on Press Button(Jump), pos={:?}",
        state.bot.position
    );
    let pose = state.bot.movement(3);
    assert_ne!(
        pose.flags & crate::mover_posture::CROUCHED,
        0,
        "dummy bot must set CROUCHED flag when holding Crouch"
    );
    assert!(
        state.bot.yaw > 0.0,
        "dummy bot must turn toward +X, yaw={}",
        state.bot.yaw
    );
    assert_eq!(
        state.bot.workshop_command_buttons(3) & crate::commands::FIRE,
        crate::commands::FIRE,
        "held Primary Fire must reach bot command buttons"
    );
    assert_eq!(
        state.bot.workshop_command_buttons(3) & crate::commands::JUMP,
        crate::commands::JUMP,
        "one-tick Jump press must be visible on tick 3"
    );

    // Tick 4: one-tick Jump pulse expires while held Primary Fire stays active.
    room.for_each_body_mut(|bot| {
        bot.step(4, &patrol, &mut flat).unwrap();
    })
    .unwrap();
    let state4 = room
        .world
        .get::<crate::game_combat::BotState>(bot_ecs)
        .unwrap();
    assert_eq!(
        state4.bot.workshop_command_buttons(4) & crate::commands::JUMP,
        0,
        "one-tick Press Button(Jump) must expire on tick 4"
    );
    assert_eq!(
        state4.bot.workshop_command_buttons(4) & crate::commands::FIRE,
        crate::commands::FIRE,
        "Start Holding Button(Primary Fire) must persist on tick 4"
    );
}

#[test]
fn human_player_command_applies_workshop_buttons_facing_and_throttle() {
    let src = r#"
rule("Drive Human Player")
{
event
{
    Ongoing - Each Player;
    All;
    All;
}
actions
{
    Start Holding Button(Event Player, Button(Secondary Fire));
    Start Facing(Event Player, Vector(1, 0, 0), 10000, To World, None);
    Start Throttle In Direction(Event Player, Forward, 1, To Player, Replace existing throttle, None);
}
}
"#;
    let program = parse_workshop(src).expect("parse human control");
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.attach_workshop_program(program);
    let body = BodyId {
        entity: 0xa000_0100,
        generation: 1,
    };
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [0.0, 0.0, 0.0],
        0,
        FLOOR_MASK,
    )
    .unwrap();
    room.spawn_player_body(PlayerBodyState::new(
        body,
        1,
        0,
        0,
        SYNTHETIC_HERO,
        mover,
        None,
        1,
        None,
    ))
    .unwrap();

    room.step_workshop_tick(1);
    let mut cmd = Command {
        frame: 2,
        ..Command::default()
    };
    room.apply_workshop_player_command(1, &mut cmd);
    assert_eq!(
        cmd.buttons & crate::commands::SECONDARY,
        crate::commands::SECONDARY
    );
    assert_eq!(cmd.yaw, 16_384);
    assert_eq!(cmd.forward, 127);
    assert_eq!(cmd.right, 0);
}

#[test]
fn a_program_damages_as_the_players_body() {
    let (room, body) = setup_parkour_room();
    // The room knows this player as owner 1; hits and scripts name the body.
    assert_eq!(room.workshop_body_wire(1), body.entity);
    assert_eq!(room.workshop_body_wire(body.entity), body.entity);
    assert_eq!(room.workshop_body_wire(0xa000_0555), 0xa000_0555);
}

/// Health, damage scale and the events of a hit that a script deals to a player.
#[test]
fn a_program_hits_a_player_and_hears_about_it() {
    let program = parse_workshop(
        r#"
rule("hit")
{
    event
    {
        Ongoing - Each Player;
        All;
        All;
    }
    actions
    {
        Set Damage Received(Event Player, 200);
        Set Player Health(Event Player, 75);
        Wait(0.016, Ignore Condition);
        Global.Health = Health(Event Player);
        Kill(Event Player, Null);
    }
}
rule("died")
{
    event
    {
        Player Died;
        All;
        All;
    }
    actions { Global.Died += 1; }
}
"#,
    )
    .expect("parse");
    assert_eq!(program.unknown_summary_line(), None);
    let (mut room, body) = setup_parkour_room();
    room.player_body_mut(body)
        .unwrap()
        .set_fixture_vitals(crate::vitals::Vitals::new(200.0, 0.0, 0.0));
    room.attach_workshop_program(program);
    for tick in 1..=4 {
        room.step_workshop_tick(tick);
    }
    let number = |name: &str| {
        room.workshop_vm()
            .and_then(|vm| vm.global_var(name))
            .map(WorkshopValue::as_f64)
    };
    assert_eq!(number("Health"), Some(75.0));
    assert_eq!(number("Died"), Some(1.0));
    let (_, received, ..) = room.actor_combat_modifiers(body.entity);
    assert_eq!(received, 2.0);
}

/// Scripts are in English; the client's hero names may not be.
#[test]
fn english_scripts_match_heroes_on_a_localized_client() {
    const ALPHA: u64 = 0x1001;
    const BETA: u64 = 0x1002;
    let heroes = crate::game_heroes::HeroCatalog::from_json(
        r#"{"0x0000000000001001": {"name": "[Localized A]", "en_name": "Dummy Alpha", "class": "Damage", "body": "0x0000000000002001"},
            "0x0000000000001002": {"name": "[Localized B]", "en_name": "Dummy Beta", "class": "Damage", "body": "0x0000000000002002"}}"#,
    )
    .unwrap();
    let program = parse_workshop(
        r#"
rule("Only Beta")
{
event
{
    Ongoing - Each Player;
    All;
    Dummy Beta;
}
actions
{
    Global.Matched = True;
    Global.Counted = Number Of Heroes(Hero(Dummy Beta), All Teams);
    Set Player Allowed Heroes(Event Player, Hero(Dummy Alpha));
}
}
"#,
    )
    .expect("parse");
    assert_eq!(program.unknown_summary_line(), None);
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.set_workshop_heroes(Arc::new(heroes));
    room.attach_workshop_program(program);
    let mover = Mover::new(
        MoverSettings::default(),
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        [0.0, 0.0, 0.0],
        0,
        FLOOR_MASK,
    )
    .unwrap();
    let body = BodyId {
        entity: 0xa000_0100,
        generation: 1,
    };
    room.spawn_player_body(PlayerBodyState::new(
        body, 1, 0, 0, BETA, mover, None, 1, None,
    ))
    .unwrap();

    room.step_workshop_tick(1);
    let vm = room.services().workshop_state.vm.as_ref().unwrap();
    assert_eq!(vm.global_var("Matched"), Some(&WorkshopValue::Bool(true)));
    assert_eq!(vm.global_var("Counted"), Some(&WorkshopValue::Number(1.0)));
    assert!(room.workshop_allows_hero(1, ALPHA));
    assert!(!room.workshop_allows_hero(1, BETA));
    assert!(room.take_workshop_hero_select(1));
}

#[test]
fn an_ability_button_is_read_as_the_game_writes_it() {
    // Logical button 35 is Ability 1.
    for authored in [
        serde_json::json!(35),
        serde_json::json!({"$": "STUConfigVarLogicalButton", "m_logicalButton": 35}),
    ] {
        assert_eq!(
            super::authored_button(&authored).and_then(super::held_button_mask),
            Some(0x0008)
        );
    }
    assert_eq!(super::authored_button(&serde_json::json!({})), None);
}
