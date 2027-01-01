//! Junkenstein castle gate and spawn anchor map-asset definitions.

use super::*;

/// Authored server placement and script for the castle gate.
#[derive(Clone, Debug, PartialEq)]
pub struct JunkensteinGate {
    pub entity: u32,
    pub position: [f64; 3],
    pub graph: u32,
}

impl JunkensteinGate {
    pub const TAG: u64 = 0x0d60_0000_0000_030e;
}

pub(super) struct SpawnAnchor {
    pub(super) position: [f64; 3],
    pub(super) forward: [f64; 3],
}

#[derive(Default)]
pub struct SpawnAnchors {
    pub(super) transforms: BTreeMap<u32, SpawnAnchor>,
    pub(super) tagged: BTreeMap<u64, Option<Vec<u32>>>,
}

impl SpawnAnchors {
    pub fn targets(&self, tag: u64) -> Option<&[u32]> {
        match self.tagged.get(&tag) {
            Some(targets) => targets.as_deref(),
            None => Some(&[]),
        }
    }

    pub fn position(&self, entity: u32) -> Option<[f64; 3]> {
        self.transforms.get(&entity).map(|anchor| anchor.position)
    }

    pub fn forward(&self, entity: u32) -> Option<[f64; 3]> {
        self.transforms.get(&entity).map(|anchor| anchor.forward)
    }
}

// Mode variables consumed by the authored encounter and its difficulty query.
pub(super) const DIFFICULTY_SETTING: u32 = 6751;
const ENDLESS_SETTING: u32 = 11386;

impl SceneAssets {
    pub fn prepare_custom(
        &self,
        map: GameMap,
        slot: i8,
        start_mode: u32,
    ) -> io::Result<PreparedScene> {
        self.prepare_custom_mode(map, slot, start_mode, None)
    }

    fn prepare_custom_mode(
        &self,
        map: GameMap,
        slot: i8,
        start_mode: u32,
        rules: Option<&crate::pvp_rules::CustomModeRules>,
    ) -> io::Result<PreparedScene> {
        let start_mode = (map.mode_guid != PRACTICE_RANGE_MODE).then_some(start_mode);
        self.prepare_scene(map, Some(slot), start_mode, rules)
    }

    pub fn supports_custom_encounter(&self, mode: u64) -> bool {
        self.graphs
            .mode_scripts(mode)
            .filter(|scripts| scripts.is_pve_encounter() && !scripts.scripted_loading)
            .and_then(|scripts| scripts.graph)
            .and_then(|index| self.graphs.graph(index))
            .is_some_and(|graph| {
                graph.nodes.iter().any(|node| {
                    node.class == "STUStatescriptActionSetVar"
                        && node.fields["m_out_Var"]["m_identifier"] == DIFFICULTY_SETTING
                        && native_shape(
                            &node.fields["m_value"],
                            crate::schema::classes::NATIVE_ENCOUNTER_QUERY,
                            Some("m_resourceKey"),
                        )
                        && node.fields["m_value"]["m_resourceKey"].is_null()
                })
            })
    }

    pub fn prepare_custom_room(
        &self,
        map: GameMap,
        slot: i8,
        rules: &crate::pvp_rules::CustomModeRules,
    ) -> io::Result<PreparedScene> {
        if !self.supports_custom_encounter(map.mode_guid) {
            return self.prepare_custom_mode(map, slot, rules.start_mode(), Some(rules));
        }
        if map.free_for_all || !matches!(map.team_sizes.as_slice(), [1..=u8::MAX, 0]) {
            return Err(invalid("encounter requires a single defending player team"));
        }
        let mut variables = authored_mode_variables(&self.graphs, map.mode_guid)
            .ok_or_else(|| invalid("missing authored custom encounter mode variables"))?;
        for id in [DIFFICULTY_SETTING, ENDLESS_SETTING] {
            if let Some(value) = self.graphs.mode_ruleset_value(map.mode_guid, 0, id) {
                variables.entry(id).or_insert(value);
            }
        }
        if map.preset_guid != 0 {
            let preset = self
                .graphs
                .preset_mode_variables(map.mode_guid, map.preset_guid)
                .ok_or_else(|| invalid("missing authored custom encounter preset"))?;
            variables.extend(preset.iter().map(|(&id, &value)| (id, Value::from(value))));
        }
        rules.apply_mode_variables(&mut variables);
        let Some(Value::Asset(difficulty)) = variables.shift_remove(&DIFFICULTY_SETTING) else {
            return Err(invalid("missing custom encounter difficulty"));
        };
        self.prepare_encounter(map, Some(slot), variables, difficulty)
    }

    pub(super) fn encounter_roots(&self, mode_guid: u64) -> io::Result<(u32, u32)> {
        let mode = self
            .graphs
            .mode_scripts(mode_guid)
            .filter(|mode| mode.is_pve_encounter() && !mode.scripted_loading)
            .ok_or_else(|| invalid("missing Junkenstein mode scripts"))?;
        let shared = mode
            .shared_graph
            .ok_or_else(|| invalid("missing Junkenstein shared graph"))?;
        let encounter = mode
            .graph
            .ok_or_else(|| invalid("missing Junkenstein encounter graph"))?;
        let body = mode.teams.get(&0).and_then(|team| team.body);
        for (graph, label) in [(Some(shared), "shared"), (body, "defender body")] {
            if graph.and_then(|index| self.graphs.graph(index)).is_none() {
                return Err(invalid(format!("missing Junkenstein {label} graph")));
            }
        }
        Ok((shared, encounter))
    }
}
