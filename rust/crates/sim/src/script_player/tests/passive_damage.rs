//! Reaper-style on-damage passives share a topic with ultimate charge.
use super::*;
use crate::{
    game_combat::AppliedDamage, game_hitscan::DamageTags, script_entity_state::EntityScriptState,
    script_init::HealthTargetFacts,
};
use serde_json::json;

const CONTRACT: &str =
    include_str!("../../../../../../fixtures/behavior/passive-damage-routing-v1.json");
const TOTAL: u32 = 83;
const TARGET: u32 = 82;

fn listeners(contract: &Json, with_meter: bool) -> (PlayerBodyRuntime, AppliedDamage) {
    let (base, spawn) = fixture_body_factory();
    let hero = Hero {
        en_name: None,
        guid: base.hero,
        body: base.body,
        name: "Fixture".into(),
        role: "Damage".into(),
    };
    let passive = &contract["input"]["listener"];
    let mut graphs = vec![passive.clone()];
    if with_meter {
        // The common meter is identified by subscribing to both damage and healing.
        let mut meter = passive.clone();
        meter["index"] = json!(732);
        meter["items"] = json!(3);
        meter["entries"] = json!([0, 2]);
        meter["nodes"].as_array_mut().unwrap().push(json!({
            "pos":2,"uid":2,"rid":2,"remote":-1,"state":null,
            "class":"STUStatescriptEntryGameMessage","client_only":false,"server_only":true,
            "fields":{"m_gameMessage":{"m_gameMessage":"0x0240000000000044"}}
        }));
        graphs.push(meter);
    }
    let roots: Vec<_> = graphs
        .iter()
        .map(|graph| json!({"graph": graph["index"], "m_75408640":0}))
        .collect();
    let bundle = json!({
        "version":1, "missing":[], "graphs":graphs, "bodies":{
            format!("0x{:016X}",hero.body):{
                "hero":format!("0x{:016X}",hero.guid), "name":"Fixture",
                "graphs":roots, "manager":null, "weapons":[]
            }
        }
    });
    let graphs = GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap();
    let mut factory = PlayerBodyFactory::from_body(
        Arc::new(graphs),
        base.codecs,
        base.mode,
        &hero,
        Some(crate::game_pools::HealthPools {
            health: 200.0,
            armour: 0.0,
            shields: 0.0,
        }),
        false,
    )
    .unwrap();
    for root in &mut factory.roots {
        root.variables.insert(TOTAL, Value::Float(0.0));
    }
    let runtime = factory.start(spawn).unwrap();
    assert_eq!(runtime.charge_binding.is_some(), with_meter);
    let hit = AppliedDamage {
        source: spawn.entity,
        amount: 0.0,
        named_pool_losses: Vec::new(),
        tags: DamageTags::EMPTY,
        target_facts: HealthTargetFacts {
            target: spawn.entity + 1,
            room_status: None,
            filter_flags: None,
            tags: Default::default(),
            script_state: EntityScriptState::Unavailable,
        },
    };
    (runtime, hit)
}

#[test]
fn reaper_passive_receives_each_hit_once_independent_of_ultimate_charge() {
    let contract: Json = serde_json::from_str(CONTRACT).unwrap();
    for case in contract["expected"].as_array().unwrap() {
        let (mut body, mut hit) = listeners(&contract, true);
        body.set_ult_charge_scale(case["scale"].as_f64().unwrap());
        body.set_ult_charge_inhibited(case["inhibited"].as_bool().unwrap());
        let mut total = 0.0;
        for (index, amount) in contract["input"]["hits"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            hit.target_facts.target = hit.source + 1 + index as u32;
            hit.amount = amount.as_f64().unwrap();
            total += hit.amount;
            body.receive_applied_damage(hit.clone()).unwrap();
            let passive = &body.snapshot().unwrap().instances[&1].variables;
            assert_eq!(passive[&TOTAL], Value::Float(total), "passive {case}");
        }
        let snap = body.snapshot().unwrap();
        assert!(snap.diagnostics.is_empty(), "{:?}", snap.diagnostics);
        for (id, key) in [(1, "passive"), (2, "meter")] {
            let vars = &snap.instances[&id].variables;
            let expected = case[key].as_f64().unwrap();
            assert_eq!(vars[&TOTAL], Value::Float(expected), "{key} {case}");
            assert_eq!(
                vars.get(&TARGET).cloned(),
                (expected > 0.0).then_some(Value::Entity(hit.target_facts.target)),
                "{key} {case}"
            );
        }
    }
}

#[test]
fn passive_without_a_charge_graph_ignores_charge_settings_and_foreign_hits() {
    let contract: Json = serde_json::from_str(CONTRACT).unwrap();
    let (mut body, mut hit) = listeners(&contract, false);
    hit.amount = 9.0;
    let mut foreign = hit.clone();
    foreign.source = hit.target_facts.target;
    body.receive_applied_damage(foreign).unwrap();
    for amount in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        body.receive_applied_damage(AppliedDamage {
            amount,
            ..hit.clone()
        })
        .unwrap();
    }
    assert_eq!(
        body.snapshot().unwrap().instances[&1].variables[&TOTAL],
        Value::Float(0.0)
    );
    body.set_ult_charge_scale(0.0);
    body.receive_applied_damage(hit).unwrap();
    assert_eq!(
        body.snapshot().unwrap().instances[&1].variables[&TOTAL],
        Value::Float(9.0)
    );
}
