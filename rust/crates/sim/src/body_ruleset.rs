//! Authored mode rulesets, tuning floats, and engine settings read strictly from `GraphStore`.
//!
//! Zero static compatibility tables or hardcoded hero/mode defaults.

use crate::{script_expr::EngineSetting, script_graph::GraphStore, script_wire::Value};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ActorKind {
    Player,
    Npc,
}

pub(crate) fn get(
    graphs: &GraphStore,
    mode: u64,
    hero: u64,
    _actor: ActorKind,
    id: u32,
) -> Option<Value> {
    graphs.mode_ruleset_value(mode, hero, id)
}

pub(crate) fn tuning_float(graphs: &GraphStore, guid: u64) -> Option<f64> {
    graphs.tuning_float(guid)
}

pub(crate) fn engine_setting(graphs: &GraphStore, mode: u64, key: u32) -> EngineSetting {
    graphs
        .mode_engine_setting(mode, key)
        .unwrap_or(EngineSetting::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::{ActorKind::*, *};
    use crate::game_content::{JUNKENSTEIN_ENDLESS, JUNKENSTEIN_REVENGE, PRACTICE_RANGE_MODE};
    use crate::game_heroes::{CASSIDY, SOLDIER};

    #[test]
    fn authored_null_overrides_mode_rule_and_missing_returns_none() {
        let mode = PRACTICE_RANGE_MODE;
        let bundle = serde_json::json!({
            "version": 1, "graphs": [], "bodies": {}, "missing": [],
            "mode_rulesets": [{
                "mode": format!("0x{mode:016X}"),
                "rules": [
                    {"id": 0x2819, "value": 0.75},
                    {"id": 0x2819, "body": format!("0x{SOLDIER:016X}"), "value": null},
                ],
            }],
        });
        let graphs = GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap();
        assert_eq!(
            get(&graphs, mode, SOLDIER, Player, 0x2819),
            Some(Value::Null)
        );
        assert_eq!(get(&graphs, mode, SOLDIER, Player, 0x260f), None);
        assert_eq!(
            get(&graphs, mode, CASSIDY, Player, 0x2819),
            Some(Value::Float(0.75))
        );
    }

    #[test]
    fn authored_engine_table_returns_unavailable_when_mode_omits_it() {
        let mode = JUNKENSTEIN_REVENGE;
        let bundle = serde_json::json!({
            "version": 1, "graphs": [], "bodies": {}, "missing": [],
            "mode_rulesets": [{
                "mode": format!("0x{mode:016X}"),
                "engine_settings": [{"id": 0xe1c1_e402u32, "value": null}],
            }],
        });
        let graphs = GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap();
        assert_eq!(
            engine_setting(&graphs, mode, 0xe1c1_e402),
            EngineSetting::Present(Value::Null)
        );
        assert_eq!(
            engine_setting(&graphs, mode, 0x6ce2_9bab),
            EngineSetting::Missing
        );
        assert_eq!(
            engine_setting(&graphs, JUNKENSTEIN_ENDLESS, 0xe1c1_e402),
            EngineSetting::Unavailable
        );
    }

    #[test]
    fn tuning_float_returns_only_authored_values() {
        let empty = GraphStore::from_json(br#"{"version":1,"graphs":[],"bodies":{},"missing":[]}"#)
            .unwrap();
        assert_eq!(tuning_float(&empty, 0x0F48_0000_0000_015D), None);

        let authored = GraphStore::from_json(
            br#"{"version":1,"graphs":[],"bodies":{},"missing":[],"tuning_floats":{"0x0F4800000000015D":425.0}}"#,
        )
        .unwrap();
        assert_eq!(tuning_float(&authored, 0x0F48_0000_0000_015D), Some(425.0));
    }
}
