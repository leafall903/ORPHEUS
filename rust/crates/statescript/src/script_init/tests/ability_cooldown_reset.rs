use super::*;

#[test]
fn resetting_a_cooldown_keeps_later_activations_timed_in_both_scopes() {
    let graphs = Arc::new(
        GraphStore::from_json(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../fixtures/behavior/ability-cooldown-reset-v1.json"
        )))
        .unwrap(),
    );
    for graph in [86, 87] {
        let mut world = EmptyWorld;
        let mut component = Component::start(
            Arc::clone(&graphs),
            0xa000_0101,
            Variables::from([(830, Value::Float(0.0)), (831, Value::Bool(false))]),
            vec![Root::new(2, graph)],
            0,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        let owner = if graph == 87 { 0 } else { 2 };
        let read = |component: &Component| {
            let snapshot = component.snapshot().unwrap();
            let value = snapshot.resolved_bindings.get(&(owner, 830)).or_else(|| {
                if owner == 0 {
                    snapshot.variables.get(&830)
                } else {
                    snapshot.instances[&owner].variables.get(&830)
                }
            });
            match value {
                Some(Value::Float(seconds)) => *seconds,
                other => panic!("expected cooldown seconds, got {other:?}"),
            }
        };
        let command = |component: &mut Component, world: &mut EmptyWorld, frame, buttons| {
            component
                .advance_command(
                    Command {
                        frame,
                        buttons,
                        ..Default::default()
                    },
                    world,
                )
                .unwrap();
        };
        component
            .set_instance_variable(2, 831, Value::Bool(true), &mut world)
            .unwrap();
        command(&mut component, &mut world, 1, 8);
        command(&mut component, &mut world, 2, 0);
        assert!(read(&component) > 4.9);
        component
            .set_instance_variable(2, 831, Value::Bool(false), &mut world)
            .unwrap();
        command(&mut component, &mut world, 3, 8);
        command(&mut component, &mut world, 4, 0);
        for reset_frame in [5, 100] {
            assert_eq!(component.reset_all_cooldowns(&mut world).unwrap(), 1);
            assert_eq!(read(&component), 0.0);
            assert!(
                component
                    .snapshot()
                    .unwrap()
                    .resolved_bindings
                    .contains_key(&(owner, 830)),
                "a reset must keep the live cooldown slot for the next authored write"
            );
            component
                .set_instance_variable(2, 831, Value::Bool(true), &mut world)
                .unwrap();
            command(&mut component, &mut world, reset_frame, 8);
            command(&mut component, &mut world, reset_frame + 1, 0);
            assert!(component.snapshot().unwrap().instances[&2].states[&0].ability_running());
            assert!(
                read(&component) > 4.9,
                "the next activation must re-arm its cooldown"
            );
            component
                .set_instance_variable(2, 831, Value::Bool(false), &mut world)
                .unwrap();
            command(&mut component, &mut world, reset_frame + 2, 8);
            command(&mut component, &mut world, reset_frame + 3, 0);
            let armed = read(&component);
            let now = component.now_ms();
            for frame in reset_frame + 4..=reset_frame + 40 {
                command(&mut component, &mut world, frame, 0);
            }
            let remaining = read(&component);
            let elapsed = (component.now_ms() - now) as f64 / 1000.;
            assert!(
                remaining > 0. && (armed - elapsed - remaining).abs() < 0.02,
                "the new timer must decay: armed{armed}, elapsed{elapsed}, left{remaining}"
            );
            component
                .set_instance_variable(2, 831, Value::Bool(true), &mut world)
                .unwrap();
            command(&mut component, &mut world, reset_frame + 41, 8);
            command(&mut component, &mut world, reset_frame + 42, 0);
            assert!(
                !component.snapshot().unwrap().instances[&2].states[&0].ability_running(),
                "an early press after a reset/restart must still be rejected"
            );
            assert!(read(&component) <= remaining);
        }
    }
}

#[test]
fn set_ability_cooldown_updates_only_matching_button_mask() {
    let mut model = graph(
        46,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({"m_outPlug":plug(&[(1,"m_beginPlug")],&[])}),
            ),
            node(
                1,
                "STUStatescriptStateAbility",
                Some(0),
                json!({
                    // Logical button 35 corresponds to command mask 0x0008 (Ability 1).
                    "m_A5F1A77B":{"$":"STUConfigVarLogicalButton","m_logicalButton":35},
                    "m_2BBEEAB8":1,
                    "m_out_CooldownVar":var(830,false),
                }),
            ),
        ],
        json!([1]),
        json!([0]),
    );
    model["fields"]["m_680A2CB2"] = json!([0]);

    let mut world = EmptyWorld;
    let mut component = Component::start(
        Arc::new(store(vec![model])),
        46,
        Variables::from([(830, Value::Float(0.0))]),
        vec![Root::new(2, 46)],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    let read_cd = |component: &Component| match component
        .snapshot()
        .unwrap()
        .resolved_bindings
        .get(&(2, 830))
    {
        Some(Value::Float(seconds)) => *seconds,
        other => panic!("expected cooldown float, got {other:?}"),
    };

    assert_eq!(read_cd(&component), 0.0);
    // Ability 2 (0x0010) does not match button 35.
    assert_eq!(
        component
            .set_ability_cooldown(0x0010, 2.5, &mut world)
            .unwrap(),
        0
    );
    assert_eq!(read_cd(&component), 0.0);
    // Ability 1 (0x0008) matches button 35 and updates the linked cooldown timer.
    assert_eq!(
        component
            .set_ability_cooldown(0x0008, 2.5, &mut world)
            .unwrap(),
        1
    );
    assert!((read_cd(&component) - 2.5).abs() < 1e-4);
    assert_eq!(
        component
            .set_ability_cooldown(0x0008, 0.0, &mut world)
            .unwrap(),
        1
    );
    assert_eq!(read_cd(&component), 0.0);
}

#[test]
fn set_ability_cooldown_brings_the_next_charge_of_an_ability_with_charges() {
    // The shape Blink and the other abilities with charges share: the ability names a charge
    // variable instead of a cooldown, and a chase counts variable 61 down to the next charge.
    let mut model = graph(
        46,
        vec![
            node(
                0,
                "STUStatescriptEntry",
                None,
                json!({"m_outPlug":plug(&[(1,"m_beginPlug"),(2,"m_beginPlug")],&[])}),
            ),
            node(
                1,
                "STUStatescriptStateAbility",
                Some(0),
                json!({
                    "m_A5F1A77B":{"$":"STUConfigVarLogicalButton","m_logicalButton":35},
                    "m_2BBEEAB8":1,
                    "m_83CE3EE8":var(11,false),
                }),
            ),
            node(
                2,
                "STUStatescriptStateChaseVar",
                Some(1),
                json!({
                    "m_out_Var":var(61,false),
                    "m_destination":{"$":"STUConfigVarInt","m_value":0},
                    "m_EB0FC261":{"$":"STUConfigVarFloat","m_value":3.0},
                    "m_onFinishedPlug":plug(&[(3,"m_inPlug")],&[]),
                }),
            ),
            node(
                3,
                "STUStatescriptActionSetVar",
                None,
                json!({"m_out_Var":var(11,false),"m_value":{"$":"STUConfigVarInt","m_value":1}}),
            ),
        ],
        json!([1, 2]),
        json!([0]),
    );
    model["fields"]["m_680A2CB2"] = json!([0]);

    let mut world = EmptyWorld;
    let mut component = Component::start(
        Arc::new(store(vec![model])),
        46,
        Variables::new(),
        vec![Root::new(2, 46)],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    let step = |component: &mut Component, world: &mut EmptyWorld, frame| {
        component
            .advance_command(
                Command {
                    frame,
                    ..Default::default()
                },
                world,
            )
            .unwrap();
    };
    let has_charge = |component: &Component| {
        component.snapshot().unwrap().instances[&2]
            .variables
            .get(&11)
            .is_some_and(|value| crate::script_expr::to_float(value) >= 1.0)
    };

    step(&mut component, &mut world, 1);
    // Another ability's button leaves the timer alone.
    assert_eq!(
        component
            .set_ability_cooldown(0x0010, 0.0, &mut world)
            .unwrap(),
        0
    );
    step(&mut component, &mut world, 2);
    step(&mut component, &mut world, 3);
    assert!(!has_charge(&component));
    // Its own button ends the wait, so the script adds the charge itself.
    assert_eq!(
        component
            .set_ability_cooldown(0x0008, 0.0, &mut world)
            .unwrap(),
        1
    );
    step(&mut component, &mut world, 4);
    step(&mut component, &mut world, 5);
    assert!(has_charge(&component));
    // Nothing is left to refill.
    assert_eq!(
        component
            .set_ability_cooldown(0x0008, 0.0, &mut world)
            .unwrap(),
        0
    );
}
