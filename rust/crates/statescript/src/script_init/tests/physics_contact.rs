use super::*;

const AREA: u32 = 0xa000_0100;
const CANDIDATE: u32 = 31;
const REQUIRED: u64 = 0x0d60_0000_0000_02f7;

#[test]
fn settled_contact_is_relative_and_rejects_invalid_input() {
    let case: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/physics-contact-v1.json"
    )))
    .unwrap();
    let contact: PhysicsContactCase = serde_json::from_value(case["input"].clone()).unwrap();
    let contact = PhysicsContact {
        entities: contact.entities,
        position: contact.position,
        direction_from_first: contact.direction,
    };
    for row in case["expected"].as_array().unwrap() {
        let recipient = serde_json::from_value(row["recipient"].clone()).unwrap();
        let other = serde_json::from_value(row["other"].clone()).unwrap();
        let direction = serde_json::from_value(row["direction"].clone()).unwrap();
        let message = contact.message_for(recipient).unwrap();
        assert_eq!(message.id, 0x0240_0000_0000_1040);
        assert_eq!(
            message.parameters,
            Variables::from([
                (0x085b, Value::Vector(contact.position)),
                (0x085c, Value::Vector(direction)),
                (0x093d, Value::Entity(other)),
            ])
        );
    }
    let first = contact.entities[0];
    assert!(contact.message_for(AREA).is_none());
    for invalid in [
        PhysicsContact {
            entities: [first; 2],
            ..contact
        },
        PhysicsContact {
            position: [0.0, f64::NAN, 1.0],
            ..contact
        },
        PhysicsContact {
            direction_from_first: [f64::INFINITY, 0.0, 0.0],
            ..contact
        },
    ] {
        assert!(invalid.message_for(first).is_none());
    }
}

#[derive(serde::Deserialize)]
struct PhysicsContactCase {
    entities: [u32; 2],
    position: [f64; 3],
    direction: [f64; 3],
}

#[test]
#[ignore = "tier:t3a-runtime: requires the current 104319 graph pack"]
fn native_contact_parameters_feed_the_authored_touch_receiver() {
    const PLAYER: u32 = 23;
    const OTHER_PLAYER: u32 = 24;
    const OTHER_BALL: u32 = 32;
    struct TouchWorld {
        other_touch_age: f64,
    }

    impl World for TouchWorld {
        fn entity_variable(&mut self, entity: u32, id: u32) -> Option<Value> {
            Some(match (entity, id) {
                (OTHER_BALL, 8118) => Value::Entity(OTHER_PLAYER),
                (OTHER_BALL, 31530) => Value::Float(self.other_touch_age),
                _ => Value::Null,
            })
        }
        fn position(&mut self, _: u32) -> Option<[f64; 3]> {
            Some([0.0; 3])
        }
        fn messaging(&self) -> Option<&dyn WorldMessaging> {
            Some(self)
        }
        fn messaging_mut(&mut self) -> Option<&mut dyn WorldMessaging> {
            Some(self)
        }
        fn entities(&self) -> Option<&dyn WorldEntities> {
            Some(self)
        }
        fn entities_mut(&mut self) -> Option<&mut dyn WorldEntities> {
            Some(self)
        }
    }
    impl WorldMessaging for TouchWorld {
        fn nested_graph_scope(&self, _graph: u32) -> Option<Arc<BTreeSet<u16>>> {
            // Stop after the touch identity writes. Presentation and stat
            // effects use room services outside this contact test.
            Some(Arc::new(BTreeSet::from([
                4, 5, 17, 33, 35, 112, 113, 122, 124, 125, 127,
            ])))
        }
        fn observe_local_game_message(&mut self, _site: Site, _message: u64) -> bool {
            false
        }
        fn route_game_message(
            &mut self,
            _site: Site,
            _message: u64,
            _parameters: &Variables,
        ) -> bool {
            false
        }
        fn play_script(&mut self, _site: Site, _target: u32, _request: PlayScript) -> bool {
            false
        }
    }
    impl WorldEntities for TouchWorld {
        fn entity_filter_flags(&self, _: Site, entity: u32) -> Option<u64> {
            Some(if entity == PLAYER { 0x40000 } else { 0 })
        }
        fn entity_team(&self, _: Site, entity: u32) -> Option<i8> {
            matches!(entity, PLAYER | OTHER_PLAYER).then_some(0)
        }
        fn has_target_tag(&self, _: Site, entity: u32, tag: u64) -> Option<bool> {
            Some(entity == OTHER_BALL && tag == REQUIRED)
        }
        fn assign_team(&mut self, _site: Site, _entity: u32, _team: i8) -> bool {
            false
        }
        fn write_foreign_entity_variable(
            &mut self,
            _site: Site,
            _target: u32,
            _variable: u32,
            _value: Value,
        ) -> bool {
            false
        }
    }

    let runtime = PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    let graphs = Arc::new(GraphStore::load(runtime.join("data/game_graphs_174.json.gz")).unwrap());
    let contact = PhysicsContact {
        entities: [PLAYER, CANDIDATE],
        position: [1.0, 2.0, 3.0],
        direction_from_first: [0.0, 0.0, 1.0],
    };
    let first = contact.message_for(PLAYER).unwrap();
    let second = contact.message_for(CANDIDATE).unwrap();
    assert_eq!(first.id, 0x0240_0000_0000_1040);
    assert_eq!(first.parameters[&0x093d], Value::Entity(CANDIDATE));
    assert_eq!(second.parameters[&0x093d], Value::Entity(PLAYER));
    assert_eq!(first.parameters[&0x085b], second.parameters[&0x085b]);
    assert_eq!(first.parameters[&0x085c], Value::Vector([0.0, 0.0, 1.0]));
    assert_eq!(second.parameters[&0x085c], Value::Vector([0.0, 0.0, -1.0]));
    assert!(contact.message_for(AREA).is_none());

    let mut world = TouchWorld {
        other_touch_age: 4.0,
    };
    let mut ball = Component::start(
        graphs,
        CANDIDATE,
        Variables::from([(31530, Value::Float(3.0))]),
        vec![Root::listener(1, 0x0c43, None)],
        0,
        &mut world,
        MAX_INIT_WORK,
    )
    .unwrap();
    assert_eq!(ball.queue_physics_contact(contact).unwrap(), 1);
    ball.run_now(&mut world).unwrap();
    let snapshot = ball.snapshot().unwrap();
    assert!(
        snapshot.diagnostics.is_empty(),
        "{:?}",
        snapshot.diagnostics
    );
    assert_eq!(snapshot.variables[&8118], Value::Entity(PLAYER));
    assert_eq!(
        snapshot.variables[&8119],
        Value::Array(vec![Value::Entity(PLAYER)])
    );

    let pair = PhysicsContact {
        entities: [CANDIDATE, OTHER_BALL],
        ..contact
    };
    for (age, expected) in [(4.0, PLAYER), (2.0, OTHER_PLAYER)] {
        world.other_touch_age = age;
        assert_eq!(ball.queue_physics_contact(pair).unwrap(), 1);
        ball.run_now(&mut world).unwrap();
        let snapshot = ball.snapshot().unwrap();
        assert!(
            snapshot.diagnostics.is_empty(),
            "{:?}",
            snapshot.diagnostics
        );
        assert_eq!(snapshot.variables[&8118], Value::Entity(expected));
    }
}
