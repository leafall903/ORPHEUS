use crate::{WorkshopPlayerState, WorkshopVm, WorkshopWorldSnapshot, parse_workshop};

fn step(vm: &mut WorkshopVm, tick: u32) {
    let human = WorkshopPlayerState {
        entity: 7,
        alive: true,
        eye_position: [1.0, 1.6, 2.0],
        ..Default::default()
    };
    vm.step_tick(&WorkshopWorldSnapshot {
        tick,
        players: vec![human],
        ..Default::default()
    });
}

#[test]
fn effects_and_world_texts_reach_their_audience_until_destroyed() {
    let source = "rule(\"r\") { event { Ongoing - Global; } actions { \
        Set Global Variable(A, 1); \
        Create Effect(All Players(All Teams), Sphere, Color(Red), Vector(1, 2, 3), Global.A, Visible To Position and Radius); \
        Create Effect(All Players(All Teams), Light Shaft, Color(Red), Vector(1, 2, 3), 1, None); \
        Create In-World Text(All Players(All Teams), Custom String(\"{0}%\", Global.A), Vector(4, 5, 6), 1, Do Not Clip, Visible To Position and String, Color(White), Default Visibility); \
        Wait(1, Ignore Condition); \
        Set Global Variable(A, 2); \
        Wait(1, Ignore Condition); \
        Destroy All Effects; Destroy All In-World Text; } }";
    let mut vm = WorkshopVm::new(parse_workshop(source).unwrap());
    let mut seen = Vec::new();
    for tick in 1..=200 {
        step(&mut vm, tick);
        if [12, 90, 198].contains(&tick) {
            seen.push(vm.overlay());
        }
    }
    let marks = |i: usize| {
        seen[i]
            .marks
            .iter()
            .map(|m| {
                (
                    m.effect.as_str(),
                    m.position,
                    m.radius,
                    m.text.as_str(),
                    m.color,
                )
            })
            .collect::<Vec<_>>()
    };
    let red = [230, 30, 30, 255];
    let white = [255, 255, 255, 255];
    assert_eq!(
        marks(0),
        [
            ("sphere", [1.0, 2.0, 3.0], 1.0, "", red),
            ("light shaft", [1.0, 2.0, 3.0], 1.0, "", red),
            ("", [4.0, 5.0, 6.0], 0.0, "1%", white)
        ]
    );
    assert_eq!(marks(1)[0].2, 2.0);
    assert_eq!(marks(1)[1].2, 1.0); // `None` keeps the first radius
    assert_eq!(marks(1)[2].3, "2%");
    assert!(seen[0].marks.iter().all(|m| m.audience == [7]));
    assert!(seen[2].marks.is_empty());
    assert_eq!(seen[0].eye.unwrap().position, [1.0, 1.6, 2.0]);
}

#[test]
fn in_world_texts_are_destroyed_by_their_own_actions() {
    let text = |label: &str| {
        format!(
            "Create In-World Text(All Players(All Teams), Custom String(\"{label}\"), \
             Vector(0, 0, 0), 1, Do Not Clip, Visible To, Color(White), Default Visibility); "
        )
    };
    let source = format!(
        "rule(\"r\") {{ event {{ Ongoing - Global; }} actions {{ {} \
         Global.A = Last Text ID; {} \
         Create Effect(All Players(All Teams), Sphere, Color(Red), Vector(0, 0, 0), 1, None); \
         Wait(1, Ignore Condition); Destroy In-World Text(Global.A); \
         Wait(1, Ignore Condition); Destroy All In-World Text; }} }}",
        text("first"),
        text("second"),
    );
    let mut vm = WorkshopVm::new(parse_workshop(&source).unwrap());
    let mut left = Vec::new();
    for tick in 1..=200 {
        step(&mut vm, tick);
        if [12, 90, 198].contains(&tick) {
            let marks = vm.mark_views().iter();
            left.push(marks.map(|m| m.text.clone()).collect::<Vec<_>>());
        }
    }
    assert_eq!(
        left,
        [vec!["first", "second", ""], vec!["second", ""], vec![""]]
    );
}
