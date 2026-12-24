//! Per-viewer identity re-keying of shared deployed-actor baselines and
//! viewer-local resolution of entity references, exercised on projected
//! snapshots directly (no room required).

use super::*;

const SERVER_ACTOR: u32 = 0xc001_0000;
const VIEWER_ACTOR: u32 = 0xa000_0303;
const CREATOR: u32 = 0xa000_0101;
const GUEST: u32 = 0xa000_0202;
const SENDER_VARIABLE: u32 = 0x0000_001f;
const VOLLEY_GRAPH: u32 = 0x0102;

fn baseline() -> ProjectedSnapshot {
    let mut snapshot = ProjectedSnapshot::scene(
        SERVER_ACTOR,
        Variables::from([
            (SENDER_VARIABLE, Value::Entity(CREATOR)),
            (41, Value::Entity(SERVER_ACTOR)),
            (
                42,
                Value::Array(vec![Value::Entity(SERVER_ACTOR), Value::Entity(CREATOR)]),
            ),
        ]),
    );
    let mut instance = ProjectedInstance {
        graph: VOLLEY_GRAPH,
        start_ms: 7,
        parent: None,
        source_entity: None,
        variables: ProjectedVariables {
            values: Variables::from([
                (SENDER_VARIABLE, Value::Entity(CREATOR)),
                (43, Value::Entity(GUEST)),
                (44, Value::Entity(SERVER_ACTOR)),
            ]),
            ..Default::default()
        },
        states: BTreeMap::new(),
        events: Vec::new(),
        revision: 0,
        variables_revision: 0,
        time_dependent: false,
    };
    instance
        .variables
        .seed_value(45, Value::Entity(SERVER_ACTOR));
    snapshot.instances.insert(1, Arc::new(instance));
    snapshot
}

#[test]
fn a_shared_baseline_rekeys_only_the_actor_onto_the_viewer_wire() {
    let rekeyed = baseline().for_scene_entity(VIEWER_ACTOR);
    assert_eq!(rekeyed.entity(), VIEWER_ACTOR);
    let values = rekeyed.entity_variables();
    assert_eq!(
        values[&SENDER_VARIABLE],
        Value::Entity(CREATOR),
        "foreign ids stay"
    );
    assert_eq!(
        values[&41],
        Value::Entity(VIEWER_ACTOR),
        "actor refs follow the re-key"
    );
    assert_eq!(
        values[&42],
        Value::Array(vec![Value::Entity(VIEWER_ACTOR), Value::Entity(CREATOR)]),
        "arrays are rewritten element-wise",
    );
    let instance = rekeyed
        .instance_variables(1)
        .expect("instance survives the re-key");
    assert_eq!(
        instance[&43],
        Value::Entity(GUEST),
        "other identities are authored room-global"
    );
    assert_eq!(instance[&44], Value::Entity(VIEWER_ACTOR));
    assert_eq!(
        instance[&45],
        Value::Entity(VIEWER_ACTOR),
        "seeded values follow too"
    );
}

#[test]
fn rekeying_for_the_authoring_wire_is_a_no_op() {
    assert_eq!(baseline().for_scene_entity(SERVER_ACTOR), baseline());
}

#[test]
fn a_resolver_may_collapse_unacknowledged_actors_to_the_neutral_entity() {
    let mut snapshot = baseline();
    snapshot.resolve_entity_values(&|wire| match wire {
        SERVER_ACTOR => 0,
        other => other,
    });
    assert_eq!(snapshot.entity_variables()[&41], Value::Entity(0));
    assert_eq!(
        snapshot.entity_variables()[&SENDER_VARIABLE],
        Value::Entity(CREATOR)
    );
    let instance = snapshot.instance_variables(1).expect("instance retained");
    assert_eq!(instance[&44], Value::Entity(0));
    assert_eq!(instance[&43], Value::Entity(GUEST));
}
