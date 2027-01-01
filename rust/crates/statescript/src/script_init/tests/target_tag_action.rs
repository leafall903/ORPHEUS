use super::*;

const TARGET: u32 = 1;
const CONTINUED: u32 = 2;
const ADD_TAG: &str = "STU_3E5D9838";
const REMOVE_TAG: &str = "STU_85438EDF";

struct TagWorld {
    admitted: bool,
    live_tags: BTreeMap<u32, BTreeSet<u64>>,
    requests: Vec<(Site, u32, u64, bool)>,
}

impl World for TagWorld {
    fn entity_variable(&mut self, _: u32, _: u32) -> Option<Value> {
        None
    }
    fn position(&mut self, _: u32) -> Option<[f64; 3]> {
        None
    }
    fn entities(&self) -> Option<&dyn WorldEntities> {
        Some(self)
    }
    fn entities_mut(&mut self) -> Option<&mut dyn WorldEntities> {
        Some(self)
    }
}
impl WorldEntities for TagWorld {
    fn add_target_tag(&mut self, site: Site, entity: u32, tag: u64) -> Option<bool> {
        if !self.admitted {
            return None;
        }
        if !script_expr::valid_entity(entity) || tag == 0 {
            return Some(false);
        }
        self.requests.push((site, entity, tag, true));
        let Some(tags) = self.live_tags.get_mut(&entity) else {
            return Some(false);
        };
        tags.insert(tag);
        Some(true)
    }
    fn remove_target_tag(&mut self, site: Site, entity: u32, tag: u64) -> Option<bool> {
        if !self.admitted {
            return None;
        }
        if !script_expr::valid_entity(entity) || tag == 0 {
            return Some(false);
        }
        self.requests.push((site, entity, tag, false));
        let Some(tags) = self.live_tags.get_mut(&entity) else {
            return Some(false);
        };
        tags.remove(&tag);
        Some(true)
    }
    fn has_target_tag(&self, _: Site, entity: u32, tag: u64) -> Option<bool> {
        Some(self.live_tags.get(&entity)?.contains(&tag))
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

fn tag_nodes(position: u16, action: &str, message: &str, tag: &Json, target: &Json) -> [Json; 3] {
    let mut tag_action = node(
        position + 1,
        action,
        None,
        json!({
            "m_31714AFC": target,
            "m_targetTags": {"$":"STU_357DABBB", "m_7D7C86A1":tag},
            "m_outPlug": plug(&[(position + 2, "m_inPlug")], &[]),
        }),
    );
    tag_action["fields"]["m_ADEB6E05"] = json!(true);
    [
        node(
            position,
            "STUStatescriptEntryGameMessage",
            None,
            json!({
                "m_gameMessage":{"m_gameMessage":message},
                "m_outPlug":plug(&[(position + 1, "m_inPlug")], &[]),
            }),
        ),
        tag_action,
        node(
            position + 2,
            "STUStatescriptActionSetVar",
            None,
            json!({
                "m_out_Var":var(CONTINUED,true),
                "m_value":{"$":"STU_25ECB55F", "m_88B0050A":tag, "m_entity":target},
            }),
        ),
    ]
}

fn action_graph(index: u32, add: &str, remove: &str, tag: &Json, target: &Json) -> Json {
    let nodes = tag_nodes(0, ADD_TAG, add, tag, target)
        .into_iter()
        .chain(tag_nodes(3, REMOVE_TAG, remove, tag, target))
        .collect();
    graph(index, nodes, json!([]), json!([0, 3]))
}

#[test]
fn message_action_grants_an_entity_lifetime_tag_before_continuing() {
    fn entity(value: &Json) -> Option<u32> {
        u32::try_from(value.as_u64()?).ok()
    }

    let fixture: Json = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/behavior/statescript-entity-lifetime-target-tag-v1.json"
    )))
    .unwrap();
    assert_eq!(fixture["schema_version"], 1);
    assert_eq!(
        fixture["case_id"],
        "statescript-entity-lifetime-target-tag.synthetic.v1"
    );
    assert_eq!(fixture["evidence"], "synthetic-rust");
    let owner = entity(&fixture["owner"]).unwrap();
    let second = entity(&fixture["second_entity"]).unwrap();
    let add = fixture["message"].as_str().unwrap();
    let remove = fixture["remove_message"].as_str().unwrap();
    let add_id = orpheus_runtime::format::parse_guid(add).unwrap();
    let remove_id = orpheus_runtime::format::parse_guid(remove).unwrap();
    let tag = orpheus_runtime::format::parse_guid(fixture["tag"].as_str().unwrap()).unwrap();

    for index in fixture["graphs"].as_array().unwrap() {
        let index = entity(index).unwrap();
        for case in fixture["cases"].as_array().unwrap() {
            if case["generic_player_runtime"] == true {
                // Dual-engine `admits_generic_player_runtime` bypass was removed in C-01:
                // unadmitted hosts must strictly reject with `UnsupportedAction`.
                continue;
            }
            let removes = case["remove"] == true;
            let input = entity(&case["entity"])
                .map(Value::Entity)
                .or_else(|| case["integer_operand"].as_i64().map(Value::Integer));
            let target = if input.is_some() {
                var(TARGET, true)
            } else {
                json!({"$":"STU_B5A0CAF0"})
            };
            let graph = action_graph(
                index,
                add,
                remove,
                case.get("tag").unwrap_or(&fixture["tag"]),
                &target,
            );
            let graph_store = Arc::new(store(vec![graph]));
            let mut world = TagWorld {
                admitted: case["admitted"].as_bool().unwrap_or(true),
                live_tags: BTreeMap::from([(owner, BTreeSet::new()), (second, BTreeSet::new())]),
                requests: Vec::new(),
            };
            let mut component = Component::start(
                graph_store,
                owner,
                input.into_iter().map(|value| (TARGET, value)).collect(),
                vec![Root::new(1, index)],
                0,
                &mut world,
                MAX_INIT_WORK,
            )
            .unwrap();
            assert!(world.requests.is_empty(), "{case}");
            assert!(
                !component
                    .snapshot()
                    .unwrap()
                    .variables
                    .contains_key(&CONTINUED),
                "{case}"
            );
            let deliveries = case["deliveries"].as_u64().unwrap_or(1);
            for _ in 0..deliveries {
                assert_eq!(
                    component
                        .queue_message(
                            1,
                            if removes { remove_id } else { add_id },
                            Variables::new()
                        )
                        .unwrap(),
                    1,
                    "{case}"
                );
                component.run_now(&mut world).unwrap();
            }

            let site = Site {
                entity: owner,
                instance: 1,
                graph: index,
                node: Some(if removes { 4 } else { 1 }),
            };
            let expected_requests: Vec<_> = (0..deliveries)
                .filter_map(|_| {
                    entity(&case["requested_entity"]).map(|entity| (site, entity, tag, !removes))
                })
                .collect();
            assert_eq!(world.requests, expected_requests, "{case}");
            let granted = entity(&case["granted_entity"]);
            for (&entity, tags) in &world.live_tags {
                let expected_tags: BTreeSet<_> = (granted == Some(entity))
                    .then_some(tag)
                    .into_iter()
                    .collect();
                assert_eq!(tags, &expected_tags, "{case}");
            }

            let snapshot = component.snapshot().unwrap();
            assert_eq!(
                snapshot.variables.get(&CONTINUED),
                (case["continue"] == true).then_some(&Value::Bool(granted.is_some())),
                "{case}"
            );
            let expected_issue = case["diagnostic"]
                .as_str()
                .map(|diagnostic| match diagnostic {
                    "unsupported" => {
                        Issue::UnsupportedAction(if removes { REMOVE_TAG } else { ADD_TAG }.into())
                    }
                    "target tag action" => Issue::UnsupportedField("target tag action"),
                    _ => panic!("unexpected diagnosis in {case}"),
                });
            assert_eq!(
                snapshot.diagnostics.len(),
                usize::from(expected_issue.is_some()),
                "{case}"
            );
            if let Some(expected_issue) = expected_issue {
                assert_eq!(snapshot.diagnostics[0].site, site, "{case}");
                assert_eq!(snapshot.diagnostics[0].issue, expected_issue, "{case}");
            }
        }

        let graph = action_graph(
            index,
            add,
            remove,
            &fixture["tag"],
            &json!({"$":"STU_B5A0CAF0"}),
        );
        let mut world = TagWorld {
            admitted: true,
            live_tags: BTreeMap::from([(owner, BTreeSet::new())]),
            requests: Vec::new(),
        };
        let mut component = Component::start(
            Arc::new(store(vec![graph])),
            owner,
            Variables::new(),
            vec![Root::new(1, index)],
            0,
            &mut world,
            MAX_INIT_WORK,
        )
        .unwrap();
        for (step, operation) in fixture["lifecycle"].as_array().unwrap().iter().enumerate() {
            let adds = operation["add"].as_bool().unwrap();
            let message = if adds { add_id } else { remove_id };
            assert_eq!(
                component
                    .queue_message(1, message, Variables::new())
                    .unwrap(),
                1
            );
            component.run_now(&mut world).unwrap();

            let snapshot = component.snapshot().unwrap();
            let present = operation["present"].as_bool().unwrap();
            assert!(
                snapshot.diagnostics.is_empty(),
                "{:?}",
                snapshot.diagnostics
            );
            assert_eq!(
                snapshot.variables.get(&CONTINUED),
                Some(&Value::Bool(present))
            );
            assert_eq!(world.live_tags[&owner].contains(&tag), present);
            assert_eq!(world.requests.len(), step + 1);
            assert_eq!(
                world.requests[step],
                (
                    Site {
                        entity: owner,
                        instance: 1,
                        graph: index,
                        node: Some(if adds { 1 } else { 4 })
                    },
                    owner,
                    tag,
                    adds
                ),
            );
        }
    }
}
