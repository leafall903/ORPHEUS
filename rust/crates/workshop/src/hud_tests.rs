use crate::{WorkshopPlayerState, WorkshopVm, WorkshopWorldSnapshot, parse_workshop};

fn player(entity: u32, slot: usize, bot: bool) -> WorkshopPlayerState {
    WorkshopPlayerState {
        entity,
        slot: slot.try_into().unwrap(),
        is_dummy_bot: bot,
        ..Default::default()
    }
}
fn run(vm: &mut WorkshopVm, tick: u32) {
    let world = WorkshopWorldSnapshot {
        tick,
        players: vec![player(9, 0, true), player(7, 1, false)],
        ..Default::default()
    };
    vm.step_tick(&world);
}
fn vm(actions: &str, extra: &str) -> WorkshopVm {
    let source =
        format!("rule(\"r\") {{ event {{ Ongoing - Global; }} actions {{ {actions} }} }} {extra}");
    WorkshopVm::new(parse_workshop(&source).unwrap())
}
/// Sets A to 1 at once and to 2 after a second.
const LATER: &str = "Wait(1, Ignore Condition); Set Global Variable(A, 2);";
fn both(create: &str) -> [Vec<crate::WorkshopHudView>; 2] {
    let mut vm = vm(&format!("Set Global Variable(A, 1); {create} {LATER}"), "");
    run(&mut vm, 6);
    let first = vm.hud_views().to_vec();
    for tick in 7..=90 {
        run(&mut vm, tick);
    }
    [first, vm.hud_views().to_vec()]
}

#[test]
fn text_and_visibility_follow_variables() {
    let [first, second] = both(
        "Create HUD Text(If-Then-Else(Compare(Global.A, ==, 1), Local Player, Empty Array), Null, Null, Custom String(\"open\"), Left, 0, Null, Null, Color(White), Visible To and String, Default Visibility); \
         Create HUD Text(Local Player, Null, Null, Custom String(\"n {0}\", Global.A), Left, 1, Null, Null, Color(Red), Visible To and String, Default Visibility);",
    );
    let texts = |v: &[crate::WorkshopHudView]| v.iter().map(|t| t.text.clone()).collect::<Vec<_>>();
    assert_eq!(texts(&first), ["open", "n 1"]);
    assert_eq!(texts(&second), ["n 2"]);
    assert_eq!(second[0].header, "", "Null is empty, not the word Null");
    assert_eq!(second[0].text_color, [230, 30, 30, 255]);
}
#[test]
fn frozen_parts_keep_their_first_value() {
    for (mode, text, color) in [
        ("None", "1", [0, 0, 1, 255]),
        ("Visible To", "1", [0, 0, 1, 255]),
        ("Visible To and String", "2", [0, 0, 1, 255]),
        ("Visible To String and Color", "2", [0, 0, 2, 255]),
    ] {
        let [_, second] = both(&format!(
            "Create HUD Text(Local Player, Null, Null, Global.A, Top, 0, Null, Null, Custom Color(0, 0, Global.A, 255), {mode}, Default Visibility);"
        ));
        assert_eq!(
            (second[0].text.as_str(), second[0].text_color),
            (text, color),
            "{mode}"
        );
    }
}
#[test]
fn evaluate_once_inside_a_live_text_is_fixed() {
    let [_, second] = both(
        "Create HUD Text(Local Player, Custom String(\"{0} {1}\", Evaluate Once(Global.A), Global.A), Null, Null, Top, 0, Null, Null, Null, Visible To and String, Default Visibility);",
    );
    assert_eq!(second[0].header, "1 2");
}
#[test]
fn audience_order_and_destroy() {
    let mut vm = vm(
        "Create HUD Text(All Players(All Teams), Null, Null, Custom String(\"b\"), Left, 5, Null, Null, Null, Visible To and String, Default Visibility); \
         Create HUD Text(All Players(All Teams), Null, Null, Custom String(\"a\"), Left, -5, Null, Null, Null, Visible To and String, Default Visibility); \
         Create HUD Text(Null, Null, Null, Custom String(\"nobody\"), Left, 0, Null, Null, Null, Visible To and String, Default Visibility); \
         Create HUD Text(Empty Array, Null, Null, Custom String(\"nobody\"), Left, 0, Null, Null, Null, Visible To and String, Default Visibility); \
         Wait(1, Ignore Condition); Destroy HUD Text(1); Wait(1, Ignore Condition); Destroy All HUD Text;",
        "",
    );
    let mut seen = Vec::new();
    for tick in 6..=180 {
        run(&mut vm, tick);
        let texts: String = vm.hud_views().iter().map(|t| t.text.as_str()).collect();
        if seen.last() != Some(&texts) {
            seen.push(texts);
        }
    }
    assert_eq!(seen, ["ab", "a", ""]);
}
#[test]
fn interact_uses_the_bit_the_client_sends_and_shows_its_key() {
    assert_eq!(crate::workshop_button_mask("Interact"), 0x04);
    let [first, _] = both(
        "Create HUD Text(Local Player, Null, Null, Custom String(\"Press {0}\", Input Binding String(Button(Interact))), Left, 0, Null, Null, Null, Visible To and String, Default Visibility);",
    );
    assert_eq!(first[0].text, "Press F");
}
#[test]
fn throttle_of_a_person_is_their_movement_keys() {
    let source = "rule(\"r\") { event { Ongoing - Global; } actions { Create HUD Text(Local Player, Null, Null, If-Then-Else(Compare(Throttle Of(Local Player), ==, Backward), Custom String(\"down\"), Custom String(\"still\")), Left, 0, Null, Null, Null, Visible To and String, Default Visibility); } }";
    let mut vm = WorkshopVm::new(parse_workshop(source).unwrap());
    let mut seen = Vec::new();
    for (tick, throttle) in [(6, [0.0; 3]), (12, [-0.0, 0.0, -1.0])] {
        let mut me = player(7, 0, false);
        me.throttle = throttle;
        let world = WorkshopWorldSnapshot {
            tick,
            players: vec![me],
            ..Default::default()
        };
        vm.step_tick(&world);
        seen.push(vm.hud_views()[0].text.clone());
    }
    assert_eq!(seen, ["still", "down"]);
}

#[test]
fn translated_texts_keep_their_letters_and_values() {
    let [first, _] = both(
        "Create HUD Text(Local Player, Null, Null, Custom String(\"击杀：{0}\", Global.A), Left, 0, Null, Null, Color(White), Visible To and String, Default Visibility);",
    );
    assert_eq!(first[0].text, "击杀：1");
}
