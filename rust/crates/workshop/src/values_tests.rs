use crate::{
    WorkshopPlayerState, WorkshopValue, WorkshopVm, WorkshopWorldSnapshot, parse_workshop,
};

fn assert_num_close(actual: Option<&WorkshopValue>, expected: f64, eps: f64) {
    match actual {
        Some(WorkshopValue::Number(n)) => {
            assert!(
                (*n - expected).abs() <= eps,
                "expected {expected} +- {eps}, got {n}"
            );
        }
        other => panic!("expected Number({expected}), got {other:?}"),
    }
}

fn assert_vec_close(actual: Option<&WorkshopValue>, expected: [f64; 3], eps: f64) {
    match actual {
        Some(WorkshopValue::Vector(v)) => {
            for axis in 0..3 {
                assert!(
                    (v[axis] - expected[axis]).abs() <= eps,
                    "axis {axis}: expected {}, got {} (full={v:?})",
                    expected[axis],
                    v[axis]
                );
            }
        }
        other => panic!("expected Vector({expected:?}), got {other:?}"),
    }
}

fn sample_world() -> WorkshopWorldSnapshot {
    WorkshopWorldSnapshot {
        tick: 125, // 2.0s at 62.5 Hz
        game_in_progress: true,
        elapsed_seconds: 0.0,
        server_load: 12.5,
        map_name: String::new(),
        objective_index: 0,
        ground: Default::default(),
        sight: Default::default(),
        players: vec![
            WorkshopPlayerState {
                entity: 1,
                slot: 0,
                team: 0,
                hero_name: String::from("Alpha"),
                position: [0.0, 0.0, 0.0],
                eye_position: [0.0, 1.65, 0.0],
                facing: [1.0, 0.0, 0.0], // facing +X; Left = (0, 0, -1)
                velocity: [3.0, 4.0, 0.0],
                altitude: 2.5,
                health: 75.0,
                max_health: 200.0,
                ult_charge: 50.0,
                alive: true,
                grounded: false,
                crouching: false,
                is_dummy_bot: false,
                has_spawned: true,
                using_ultimate: true,
                using_ability_1: true,
                using_ability_2: false,
                in_alternate_form: true,
                ammo: [12.0, 4.0],
                max_ammo: [25.0, 10.0],
                held_buttons: 0,
                throttle: [0.0; 3],
                in_spawn_room: true,
                statuses: Vec::new(),
                shots: Vec::new(),
            },
            WorkshopPlayerState {
                entity: 0xc000_1000,
                slot: 0,
                team: 1,
                hero_name: String::from("BotA"),
                position: [10.0, 0.0, 0.0],
                eye_position: [10.0, 1.65, 0.0],
                facing: [-1.0, 0.0, 0.0],
                velocity: [0.0, 0.0, 0.0],
                altitude: 0.0,
                health: 200.0,
                max_health: 200.0,
                alive: true,
                grounded: true,
                is_dummy_bot: true,
                has_spawned: true,
                using_ability_2: true,
                ..WorkshopPlayerState::default()
            },
            WorkshopPlayerState {
                entity: 0xc000_1001,
                slot: 1,
                team: 1,
                hero_name: String::from("BotB"),
                position: [5.0, 0.0, 5.0],
                eye_position: [5.0, 1.65, 5.0],
                facing: [0.0, 0.0, -1.0],
                health: 0.0,
                max_health: 200.0,
                alive: false,
                grounded: true,
                is_dummy_bot: true,
                has_spawned: true,
                ..WorkshopPlayerState::default()
            },
        ],
    }
}

#[test]
fn parses_and_evaluates_math_vector_and_coordinate_space_values() {
    let source = r#"
rule("Math And Vector Suite")
{
    event { Ongoing - Global; }
    actions
    {
        Global.Dir = Direction Towards(Vector(1, 2, 3), Vector(1, 2, 8));
        Global.Dot = Dot Product(Vector(1, 2, 3), Vector(4, -5, 6));
        Global.Cross = Cross Product(Up, Forward);
        Global.Norm = Normalize(Vector(0, 3, 4));
        Global.Sqrt = Square Root(81);
        Global.SinD = Sine From Degrees(90);
        Global.CosD = Cosine From Degrees(180);
        Global.SinR = Sine From Radians(0);
        Global.CosR = Cosine From Radians(0);
        Global.Abs = Absolute Value(-42.5);
        Global.RoundUp = Round To Integer(2.1, Up);
        Global.RoundDown = Round To Integer(2.9, Down);
        Global.RoundNear = Round To Integer(2.6, To Nearest);
        Global.CompX = X Component Of(Vector(7, 8, 9));
        Global.CompY = Y Component Of(Vector(7, 8, 9));
        Global.CompZ = Z Component Of(Vector(7, 8, 9));
        Global.EvalOnce = Evaluate Once(10 + 5);

        Global.P1 = Players In Slot(0, Team 1);
        Global.WRot = World Vector Of(Vector(1, 2, 3), Global.P1, Rotation);
        Global.LRot = Local Vector Of(Global.WRot, Global.P1, Rotation);
        Global.WTrans = World Vector Of(Vector(0, 0, 4), Players In Slot(0, Team 2), Rotation And Translation);
        Global.LTrans = Local Vector Of(Global.WTrans, Players In Slot(0, Team 2), Rotation And Translation);
    }
}
"#;
    let program = parse_workshop(source).expect("parse math/vector suite");
    assert!(program.unknown_names.is_empty(), "all values must be known");
    assert!(!program.rules[0].disabled);

    let mut vm = WorkshopVm::new(program);
    let _ = vm.step_tick(&sample_world());

    assert_vec_close(vm.global_var("Dir"), [0.0, 0.0, 1.0], 1e-6);
    assert_num_close(vm.global_var("Dot"), 12.0, 1e-6);
    assert_vec_close(vm.global_var("Cross"), [1.0, 0.0, 0.0], 1e-6);
    assert_vec_close(vm.global_var("Norm"), [0.0, 0.6, 0.8], 1e-6);
    assert_num_close(vm.global_var("Sqrt"), 9.0, 1e-6);
    assert_num_close(vm.global_var("SinD"), 1.0, 1e-6);
    assert_num_close(vm.global_var("CosD"), -1.0, 1e-6);
    assert_num_close(vm.global_var("SinR"), 0.0, 1e-6);
    assert_num_close(vm.global_var("CosR"), 1.0, 1e-6);
    assert_num_close(vm.global_var("Abs"), 42.5, 1e-6);
    assert_num_close(vm.global_var("RoundUp"), 3.0, 1e-6);
    assert_num_close(vm.global_var("RoundDown"), 2.0, 1e-6);
    assert_num_close(vm.global_var("RoundNear"), 3.0, 1e-6);
    assert_num_close(vm.global_var("CompX"), 7.0, 1e-6);
    assert_num_close(vm.global_var("CompY"), 8.0, 1e-6);
    assert_num_close(vm.global_var("CompZ"), 9.0, 1e-6);
    assert_num_close(vm.global_var("EvalOnce"), 15.0, 1e-6);

    // P1 faces +X so Left=(0,0,-1), Up=(0,1,0), Forward=(1,0,0) -> local (1,2,3) maps to (3,2,-1).
    assert_vec_close(vm.global_var("WRot"), [3.0, 2.0, -1.0], 1e-6);
    assert_vec_close(vm.global_var("LRot"), [1.0, 2.0, 3.0], 1e-6);

    // BotA at (10,0,0) faces -X -> 4m forward in world is (6,0,0); inverse returns (0,0,4).
    assert_vec_close(vm.global_var("WTrans"), [6.0, 0.0, 0.0], 1e-6);
    assert_vec_close(vm.global_var("LTrans"), [0.0, 0.0, 4.0], 1e-6);
}

#[test]
fn parses_and_evaluates_player_roster_spatial_and_match_values() {
    let source = r#"
rule("Roster And Player Queries")
{
    event { Ongoing - Global; }
    actions
    {
        Global.P1 = Players In Slot(0, Team 1);
        Global.Bot0 = Players In Slot(0, Team 2);
        Global.Bot1 = Players In Slot(1, Team 2);
        Global.Slot0All = Players In Slot(0, All Teams);

        Global.Eye = Eye Position(Global.P1);
        Global.Face = Facing Direction Of(Global.P1);
        Global.NormHp = Normalized Health(Global.P1);
        Global.SlotB1 = Slot Of(Global.Bot1);
        Global.P1Dummy = Is Dummy Bot(Global.P1);
        Global.BotDummy = Is Dummy Bot(Global.Bot0);
        Global.UsingUlt = Is Using Ultimate(Global.P1);
        Global.UsingAb1 = Is Using Ability 1(Global.P1);
        Global.UsingAb2 = Is Using Ability 2(Global.Bot0);
        Global.AltForm = Is In Alternate Form(Global.P1);
        Global.Bot1Dead = Is Dead(Global.Bot1);
        Global.P1Dead = Is Dead(Global.P1);
        Global.Spawned = Has Spawned(Global.Bot0);
        Global.NotSpawned = Has Spawned(Null);
        Global.Ammo0 = Ammo(Global.P1, 0);
        Global.Ammo1 = Ammo(Global.P1, 1);
        Global.MaxAmmo0 = Max Ammo(Global.P1, 0);
        Global.MaxAmmo1 = Max Ammo(Global.P1, 1);
        Global.Speed = Speed Of(Global.P1);
        Global.VSpeed = Vertical Speed Of(Global.P1);
        Global.AltAir = Altitude Of(Global.P1);
        Global.AltGround = Altitude Of(Global.Bot0);

        Global.AllCount = Number Of Players(All Teams);
        Global.T2Count = Number Of Players(Team 2);
        Global.LivingT2 = Number Of Living Players(Team 2);
        Global.AllList = All Players(Team 2);
        Global.LivingList = All Living Players(Team 2);
        Global.DeadList = All Dead Players(Team 2);
        Global.Radius = Players Within Radius(Vector(0, 0, 0), 8, Team 2, Off);
        Global.Closest = Closest Player To(Vector(0, 0, 0), Team 2);
        Global.Farthest = Farthest Player From(Vector(0, 0, 0), Team 2);
        Global.Reticle = Player Closest To Reticle(Global.P1, Team 2);

        Global.InProgFn = Is Game In Progress();
        Global.InProgBare = Is Game In Progress;
        Global.ElapsedFn = Total Time Elapsed();
        Global.ElapsedBare = Total Time Elapsed;
        Global.LoadFn = Server Load();
        Global.LoadBare = Server Load;
    }
}
"#;
    let program = parse_workshop(source).expect("parse player/roster suite");
    assert!(program.unknown_names.is_empty(), "all values must be known");
    assert!(!program.rules[0].disabled);

    let mut vm = WorkshopVm::new(program);
    let _ = vm.step_tick(&sample_world());

    assert_eq!(vm.global_var("P1"), Some(&WorkshopValue::Entity(1)));
    assert_eq!(
        vm.global_var("Bot0"),
        Some(&WorkshopValue::Entity(0xc000_1000))
    );
    assert_eq!(
        vm.global_var("Bot1"),
        Some(&WorkshopValue::Entity(0xc000_1001))
    );
    assert_eq!(
        vm.global_var("Slot0All"),
        Some(&WorkshopValue::Array(vec![
            WorkshopValue::Entity(1),
            WorkshopValue::Entity(0xc000_1000),
        ]))
    );
    assert_vec_close(vm.global_var("Eye"), [0.0, 1.65, 0.0], 1e-6);
    assert_vec_close(vm.global_var("Face"), [1.0, 0.0, 0.0], 1e-6);
    assert_num_close(vm.global_var("NormHp"), 0.375, 1e-6);
    assert_num_close(vm.global_var("SlotB1"), 1.0, 1e-6);
    assert_eq!(vm.global_var("P1Dummy"), Some(&WorkshopValue::Bool(false)));
    assert_eq!(vm.global_var("BotDummy"), Some(&WorkshopValue::Bool(true)));
    assert_eq!(vm.global_var("UsingUlt"), Some(&WorkshopValue::Bool(true)));
    assert_eq!(vm.global_var("UsingAb1"), Some(&WorkshopValue::Bool(true)));
    assert_eq!(vm.global_var("UsingAb2"), Some(&WorkshopValue::Bool(true)));
    assert_eq!(vm.global_var("AltForm"), Some(&WorkshopValue::Bool(true)));
    assert_eq!(vm.global_var("Bot1Dead"), Some(&WorkshopValue::Bool(true)));
    assert_eq!(vm.global_var("P1Dead"), Some(&WorkshopValue::Bool(false)));
    assert_eq!(vm.global_var("Spawned"), Some(&WorkshopValue::Bool(true)));
    assert_eq!(
        vm.global_var("NotSpawned"),
        Some(&WorkshopValue::Bool(false))
    );
    assert_num_close(vm.global_var("Ammo0"), 12.0, 1e-6);
    assert_num_close(vm.global_var("Ammo1"), 4.0, 1e-6);
    assert_num_close(vm.global_var("MaxAmmo0"), 25.0, 1e-6);
    assert_num_close(vm.global_var("MaxAmmo1"), 10.0, 1e-6);
    assert_num_close(vm.global_var("Speed"), 5.0, 1e-6);
    assert_num_close(vm.global_var("VSpeed"), 4.0, 1e-6);
    assert_num_close(vm.global_var("AltAir"), 2.5, 1e-6);
    assert_num_close(vm.global_var("AltGround"), 0.0, 1e-6);

    assert_num_close(vm.global_var("AllCount"), 3.0, 1e-6);
    assert_num_close(vm.global_var("T2Count"), 2.0, 1e-6);
    assert_num_close(vm.global_var("LivingT2"), 1.0, 1e-6);
    assert_eq!(
        vm.global_var("AllList"),
        Some(&WorkshopValue::Array(vec![
            WorkshopValue::Entity(0xc000_1000),
            WorkshopValue::Entity(0xc000_1001),
        ]))
    );
    assert_eq!(
        vm.global_var("LivingList"),
        Some(&WorkshopValue::Array(vec![WorkshopValue::Entity(
            0xc000_1000
        )]))
    );
    assert_eq!(
        vm.global_var("DeadList"),
        Some(&WorkshopValue::Array(vec![WorkshopValue::Entity(
            0xc000_1001
        )]))
    );
    // BotB at (5,0,5) is ~7.07m from origin (within 8m), BotA at (10,0,0) is 10m (outside).
    assert_eq!(
        vm.global_var("Radius"),
        Some(&WorkshopValue::Array(vec![WorkshopValue::Entity(
            0xc000_1001
        )]))
    );
    assert_eq!(
        vm.global_var("Closest"),
        Some(&WorkshopValue::Entity(0xc000_1001))
    );
    assert_eq!(
        vm.global_var("Farthest"),
        Some(&WorkshopValue::Entity(0xc000_1000))
    );
    // P1 faces +X directly at BotA (10, 1.65, 0), whereas BotB is 45 deg off axis.
    assert_eq!(
        vm.global_var("Reticle"),
        Some(&WorkshopValue::Entity(0xc000_1000))
    );

    assert_eq!(vm.global_var("InProgFn"), Some(&WorkshopValue::Bool(true)));
    assert_eq!(
        vm.global_var("InProgBare"),
        Some(&WorkshopValue::Bool(true))
    );
    assert_num_close(vm.global_var("ElapsedFn"), 2.0, 1e-6);
    assert_num_close(vm.global_var("ElapsedBare"), 2.0, 1e-6);
    assert_num_close(vm.global_var("LoadFn"), 12.5, 1e-6);
    assert_num_close(vm.global_var("LoadBare"), 12.5, 1e-6);
}

#[test]
fn array_higher_order_values_and_seeded_rng_are_deterministic() {
    let source = r#"
rule("Array HOF And Seeded RNG")
{
    event { Ongoing - Global; }
    actions
    {
        Global.Base = Array(30, 10, 20);
        Global.Doubled = Mapped Array(Global.Base, Current Array Element * 2 + Current Array Index);
        Global.Sorted = Sorted Array(Global.Base, Current Array Element);
        Global.Idx20 = Index Of Array Value(Global.Base, 20);
        Global.IdxMiss = Index Of Array Value(Global.Base, 999);
        Global.AnyGt25 = Is True For Any(Global.Base, Current Array Element > 25);
        Global.AnyGt99 = Is True For Any(Global.Base, Current Array Element > 99);
        Global.AllPos = Is True For All(Global.Base, Current Array Element > 0);
        Global.AllGt15 = Is True For All(Global.Base, Current Array Element > 15);

        Global.RReal = Random Real(2.0, 5.0);
        Global.RInt = Random Integer(-3, 3);
        Global.RVal = Random Value In Array(Global.Base);
        Global.Shuffled = Randomized Array(Array(1, 2, 3, 4, 5, 6));
    }
}
"#;
    let program = parse_workshop(source).expect("parse array hof & rng");
    assert!(program.unknown_names.is_empty());

    let world = WorkshopWorldSnapshot {
        tick: 1,
        ..WorkshopWorldSnapshot::default()
    };
    let mut vm_a = WorkshopVm::with_seed(program.clone(), 42);
    let mut vm_b = WorkshopVm::with_seed(program.clone(), 42);
    let mut vm_c = WorkshopVm::with_seed(program, 999);
    let _ = vm_a.step_tick(&world);
    let _ = vm_b.step_tick(&world);
    let _ = vm_c.step_tick(&world);

    assert_eq!(
        vm_a.global_var("Doubled"),
        Some(&WorkshopValue::Array(vec![
            WorkshopValue::Number(60.0),
            WorkshopValue::Number(21.0),
            WorkshopValue::Number(42.0),
        ]))
    );
    assert_eq!(
        vm_a.global_var("Sorted"),
        Some(&WorkshopValue::Array(vec![
            WorkshopValue::Number(10.0),
            WorkshopValue::Number(20.0),
            WorkshopValue::Number(30.0),
        ]))
    );
    assert_num_close(vm_a.global_var("Idx20"), 2.0, 1e-6);
    assert_num_close(vm_a.global_var("IdxMiss"), -1.0, 1e-6);
    assert_eq!(vm_a.global_var("AnyGt25"), Some(&WorkshopValue::Bool(true)));
    assert_eq!(
        vm_a.global_var("AnyGt99"),
        Some(&WorkshopValue::Bool(false))
    );
    assert_eq!(vm_a.global_var("AllPos"), Some(&WorkshopValue::Bool(true)));
    assert_eq!(
        vm_a.global_var("AllGt15"),
        Some(&WorkshopValue::Bool(false))
    );

    // Same seed produces bit-identical RNG outcomes.
    assert_eq!(vm_a.global_var("RReal"), vm_b.global_var("RReal"));
    assert_eq!(vm_a.global_var("RInt"), vm_b.global_var("RInt"));
    assert_eq!(vm_a.global_var("RVal"), vm_b.global_var("RVal"));
    assert_eq!(vm_a.global_var("Shuffled"), vm_b.global_var("Shuffled"));
    // Different seed diverges on at least one random draw.
    assert!(
        vm_a.global_var("RReal") != vm_c.global_var("RReal")
            || vm_a.global_var("Shuffled") != vm_c.global_var("Shuffled")
    );

    let r_real = vm_a
        .global_var("RReal")
        .map(WorkshopValue::as_f64)
        .unwrap_or(-1.0);
    assert!((2.0..=5.0).contains(&r_real));
    let r_int = vm_a
        .global_var("RInt")
        .map(WorkshopValue::as_f64)
        .unwrap_or(99.0);
    assert!((-3.0..=3.0).contains(&r_int) && (r_int - r_int.round()).abs() < 1e-9);
    let shuffled = vm_a
        .global_var("Shuffled")
        .map(WorkshopValue::as_array)
        .unwrap_or_default();
    assert_eq!(shuffled.len(), 6);
}
