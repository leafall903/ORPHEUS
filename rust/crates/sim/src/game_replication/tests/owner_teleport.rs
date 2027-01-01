//! Synthetic Shadow Step regression from a confirmed destination to the owner pose.
use super::*;
use crate::{
    game_heroes::Hero,
    mover_ground::standing_capsule,
    script_player::{PlayerBodyFactory, fixture_body_factory},
};

#[derive(serde::Deserialize)]
struct Contract {
    input: Input,
    expected: Expected,
}

#[derive(serde::Deserialize)]
struct Input {
    buttons: Vec<u32>,
    bundle: serde_json::Value,
}

#[derive(serde::Deserialize)]
struct Expected {
    destination: [f64; 3],
    queued_steps: [usize; 2],
}

fn run_teleport(block_first: bool) {
    let Contract { input, expected } = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/owner-teleport-press-v1.json"
    ))
    .unwrap();
    let graphs = GraphStore::from_json(&serde_json::to_vec(&input.bundle).unwrap()).unwrap();
    let (&body, definition) = graphs.bodies().iter().next().unwrap();
    let hero = Hero {
        en_name: None,
        guid: orpheus_core::parse_guid(definition.hero.as_deref().unwrap()).unwrap(),
        name: "Teleport fixture".into(),
        role: "Damage".into(),
        body,
    };
    let (_, spawn) = fixture_body_factory();
    let factory = PlayerBodyFactory::from_body(
        Arc::new(graphs),
        Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap()),
        crate::game_content::PRACTICE_RANGE_MODE,
        &hero,
        Some(crate::game_pools::HealthPools {
            health: 200.0,
            armour: 0.0,
            shields: 0.0,
        }),
        false,
    )
    .unwrap()
    .with_strict(true);
    let mut runtime = factory.start(spawn).unwrap();
    let settings = MoverSettings {
        gravity_scale: 0.0,
        ..Default::default()
    };
    let blocker = standing_capsule(&settings, expected.destination);
    let rays = TriangleIndex::new([]).unwrap();
    let mut mover = Mover::new(
        settings,
        Arc::new(ContactWorld::new(Vec::new()).unwrap()),
        spawn.pose.position,
        0,
        0x18,
    )
    .unwrap();
    let first_arrival = expected.queued_steps[0] + 1;
    assert!(input.buttons.len() > expected.queued_steps[1]);
    let landing = if block_first {
        expected.queued_steps[1] + 1
    } else {
        first_arrival
    };
    for (index, buttons) in input.buttons.into_iter().enumerate() {
        let step = index + 1;
        let frame = spawn.frame + step as u32;
        let command = Command {
            frame,
            buttons,
            ..Command::default()
        };
        // Remove the blocker immediately. A rejected attempt must not replay on its own.
        let blockers = if block_first && step == first_arrival {
            std::slice::from_ref(&blocker)
        } else {
            &[]
        };
        mover
            .step_against(&rays, command, 0.016, blockers, |_, _| {})
            .unwrap();
        runtime.advance(command, &mover, BodyStep::Posed).unwrap();
        stage_scripted_motion(&mut runtime, &mut mover);
        let position = if step < landing {
            spawn.pose.position
        } else {
            expected.destination
        };
        assert_eq!(mover.pose().position, position, "step {step}");
        assert_eq!(
            mover.scripted_motion_at(frame),
            step == landing,
            "step {step}"
        );
        assert_eq!(
            mover.has_pending_script_motion(),
            expected.queued_steps.contains(&step),
            "step {step}"
        );
        let snapshot = runtime.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{:?}",
            snapshot.diagnostics
        );
    }
}

#[test]
fn shadow_step_moves_once_per_press_and_recasting_in_place_does_not_lift() {
    run_teleport(false);
}

#[test]
fn shadow_step_rejects_an_occupied_destination_until_a_fresh_press() {
    run_teleport(true);
}
