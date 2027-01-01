use super::*;
use crate::{
    game_content::MapCatalog,
    game_instance::RETAIL_QUANTA,
    pvp_mode::{MODE_ESCORT, PvpObjectiveRuntime, START_IMMEDIATELY},
    room_primitives::{ActorSample, MAP_ENTITY_BIT},
};

pub(super) fn send(world: &mut WorldDelivery, entity: u32) -> Arc<Record> {
    let ready = world
        .ready()
        .into_iter()
        .find(|ready| ready.record.update.entity == entity && ready.record.update.chunk.is_some())
        .expect("objective chunk ready");
    let record = ready.tracked();
    world.sent(&[ready.index]);
    record
}

pub(super) fn flush(world: &mut WorldDelivery) {
    let ready = world.ready();
    let records: Vec<_> = ready.iter().map(|record| record.tracked()).collect();
    let indices: Vec<_> = ready.iter().map(|record| record.index).collect();
    world.sent(&indices);
    for record in records {
        world.acknowledge(outcome(record, true), Duration::ZERO);
    }
}

pub(super) fn assert_timed_objective_hud(world: &WorldDelivery, cart: Option<u32>) {
    let mode = world.payload_mode_view.as_ref().unwrap();
    let states = mode.instance_states(1).unwrap();
    assert!(states.contains(&95) && states.contains(&160));
    assert_eq!(
        mode.instance_variables(1).unwrap()[&0x4f21],
        cart.map_or(
            crate::script_wire::Value::Float(0.0),
            crate::script_wire::Value::Entity
        )
    );
}

pub(super) fn timed_objective_contract() -> serde_json::Value {
    serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/timed-objective-registration-v1.json"
    ))
    .unwrap()
}

pub(super) fn cart_unlock_contract() -> serde_json::Value {
    serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/payload-cart-unlock-v1.json"
    ))
    .unwrap()
}

pub(super) fn cart_settlement_contract() -> serde_json::Value {
    serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/payload-cart-settlement-v1.json"
    ))
    .unwrap()
}

pub(super) fn assert_timed_live_score(world: &WorldDelivery, expected: &str) {
    use crate::script_wire::Value as ScriptValue;

    let fixture = timed_objective_contract();
    let contract = &fixture["live_score"];
    let id = contract["variable"].as_u64().unwrap() as u32;
    let state = contract["stack"].as_u64().unwrap() as u16;
    let scores: Vec<i64> = serde_json::from_value(contract[expected].clone()).unwrap();
    let score = ScriptValue::Array(scores.into_iter().map(ScriptValue::Integer).collect());
    let mode = world.payload_mode_view.as_ref().unwrap();
    assert_eq!(mode.entity_variables()[&id], score);
    assert_eq!(mode.instance_variables(1).unwrap()[&id], score);
    let payload = mode.state_payload(1, state).expect("live score stack");
    assert_eq!(payload.get("top"), Some(&ScriptValue::Bool(true)));
    assert_eq!(payload.get("under"), Some(&ScriptValue::Bool(false)));
}

pub(super) fn assert_cart_progress(world: &WorldDelivery, cart: u32, expected: f64) {
    use crate::script_wire::Value as ScriptValue;

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/behavior/payload-cart-progress-v1.json"
    ))
    .unwrap();
    let fields = &fixture["expected"];
    let shared = fields["shared_progress"].as_u64().unwrap() as u32;
    let input = fields["instance_rail_sample"].as_u64().unwrap() as u32;
    let stack = fields["stack_state"].as_u64().unwrap() as u16;
    let snapshot = &world.objective_views[&cart].snapshot;
    assert_eq!(
        snapshot.entity_variables()[&shared],
        ScriptValue::Float(expected)
    );
    assert_eq!(
        snapshot.instance_variables(1).unwrap()[&input],
        ScriptValue::Float(expected)
    );
    assert!(snapshot.instance_states(1).unwrap().contains(&stack));
}

pub(super) fn assert_cart_activation(world: &WorldDelivery, cart: u32, active: bool) {
    let snapshot = &world.objective_views[&cart].snapshot;
    assert_eq!(
        snapshot.entity_variables()[&699],
        crate::script_wire::Value::Bool(active)
    );
    assert_eq!(snapshot.state_payload(1, 34).is_some(), active);
}

pub(super) fn assert_cart_forward_motion(
    world: &WorldDelivery,
    cart: u32,
    contract: &serde_json::Value,
    counter: Option<i64>,
) {
    use crate::script_wire::Value as ScriptValue;

    let snapshot = &world.objective_views[&cart].snapshot;
    let slot = |key: &str| contract[key].as_u64().unwrap() as u16;
    let direction = snapshot.state_payload(1, slot("direction_stack"));
    let animation = snapshot.state_payload(1, slot("animation"));
    let mapping = snapshot.state_payload(1, slot("mapping"));
    assert_eq!(direction.is_some(), counter.is_some());
    assert_eq!(animation.is_some(), counter.is_some());
    assert_eq!(mapping.is_some(), counter.is_some());
    if let Some(counter) = counter {
        assert_eq!(
            direction.unwrap().get("top"),
            Some(&ScriptValue::Bool(true))
        );
        assert_eq!(
            animation.unwrap().get("counter"),
            Some(&ScriptValue::Integer(counter))
        );
        assert!(mapping.unwrap().is_empty());
        let variable = contract["shared_direction"].as_u64().unwrap() as u32;
        assert_eq!(
            crate::script_expr::to_int(&snapshot.entity_variables()[&variable], -1),
            1,
        );
    }
}

pub(super) fn assert_payload_hud_progress(world: &WorldDelivery, expected: f64) {
    use crate::script_wire::Value as ScriptValue;

    let mode = world.payload_mode_view.as_ref().unwrap();
    let stack = mode
        .state_payload(1, 112)
        .expect("payload HUD progress stack");
    assert_eq!(stack.get("top"), Some(&ScriptValue::Bool(true)));
    assert_eq!(stack.get("under"), Some(&ScriptValue::Bool(false)));
    assert_eq!(
        mode.entity_variables()[&0x349c],
        ScriptValue::Float(expected)
    );
    assert!(!mode.instance_variables(1).unwrap().contains_key(&0x349c));
}

pub(super) fn assert_timed_hud_goal(world: &WorldDelivery, active_or_finished: bool) {
    use crate::script_wire::Value as ScriptValue;

    let mode = world.payload_mode_view.as_ref().unwrap();
    let expected = active_or_finished.then(|| {
        let goal = timed_objective_contract()["prepared_room"]["standard_hud_goal"]
            .as_f64()
            .unwrap();
        ScriptValue::Float(goal)
    });
    assert_eq!(
        mode.instance_variables(1).unwrap().get(&0x34f3),
        expected.as_ref()
    );
    assert!(!mode.entity_variables().contains_key(&0x34f3));
}

pub(super) fn assert_cart_refreshes(scene: &PreparedScene, expected: u64) {
    let actions = &scene.simulation().timed_objectives().unwrap().frame_actions;
    assert_eq!(actions.len() as u64, expected);
}

pub(super) fn start_payload_settlement_room(scene: &mut PreparedScene) -> (u32, Duration) {
    use crate::pvp_rules::ASSEMBLY_TIME;

    step_payload_settlement_room(scene, FIRST_TICK + 1, Duration::ZERO);
    step_payload_settlement_room(scene, FIRST_TICK + 2, ASSEMBLY_TIME);
    let round = scene.payload_round().unwrap();
    assert_eq!(round.phase, MatchPhase::Setup);
    let active_time = Duration::from_secs_f64(round.deadline);
    let active_frame = FIRST_TICK + 3;
    step_payload_settlement_room(scene, active_frame, active_time);
    assert_eq!(scene.payload_round().unwrap().phase, MatchPhase::Active);
    (active_frame, active_time)
}

pub(super) fn step_payload_settlement_room(scene: &mut PreparedScene, frame: u32, now: Duration) {
    scene.advance_custom_mode(now, [1, 1]).unwrap();
    let (room, queries) = scene.bot_simulation();
    room.finish_tick(&queries, frame, now).unwrap();
}

mod movement_and_routes;
mod settlement_and_credit;
mod targeting_and_healing;
pub(super) use movement_and_routes::assert_checkpoint_baselines;
pub(super) use targeting_and_healing::cart_visible_feet;
