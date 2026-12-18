#[cfg(test)]
mod tests;

use std::{collections::BTreeSet, io};

use super::{MODE_ROOT_INSTANCE, ROUND_NUMBER_INPUT, STAGE, entry_children, synced_stack_binding};
use crate::{
    pvp_rules::CustomModeRules,
    script_expr::{Scope, Variable, dynamic},
    script_graph::{Graph, Node, asset_guid},
    script_init::{Component, StateKind},
    script_wire::Value,
};

const STAGE_INPUT: Variable = Variable {
    scope: Scope::Instance,
    id: STAGE,
};
const STAGE_OUTPUT: Variable = Variable {
    scope: Scope::Entity,
    id: STAGE,
};

pub(super) struct StageSelection {
    rule: u32,
    choices: BTreeSet<u64>,
    selector: u16,
    rotation: u16,
    stack: u16,
}

impl StageSelection {
    pub(super) fn bind(graph: &Graph, nodes: &mut BTreeSet<u16>) -> io::Result<Self> {
        // RoomScriptWorld does not yet supply native indexed samples.
        Self::bind_for_host(graph, nodes, false)
    }

    fn bind_for_host(
        graph: &Graph,
        nodes: &mut BTreeSet<u16>,
        indexed_queries: bool,
    ) -> io::Result<Self> {
        let missing = || io::Error::other("missing or ambiguous authored Control stage selector");
        let (publisher, stack) = synced_stack_binding(graph, STAGE_OUTPUT, &[STAGE])?;
        if variable(publisher, "m_value") != Some(STAGE_INPUT) {
            return Err(missing());
        }
        let mut entries = graph
            .entries
            .iter()
            .flatten()
            .filter_map(|&position| graph.node(position))
            .filter(|entry| {
                entry.runs_on_server()
                    && entry.class == "STUStatescriptEntry"
                    && entry_children(graph, entry).any(|node| node.pos == publisher.pos)
            });
        let entry = entries
            .next()
            .filter(|_| entries.next().is_none())
            .ok_or_else(missing)?;
        let mut selectors = entry_children(graph, entry).filter_map(|node| {
            let operand = node.field("m_262AE982")?;
            if node.class != "STU_DEBD057B" || operand["$"] != "STU_3832D36C" {
                return None;
            }
            let rule = variable(node, "m_262AE982.m_value")?;
            (rule.scope == Scope::Entity).then_some((node, rule.id))
        });
        let (selector, rule) = selectors
            .next()
            .filter(|_| selectors.next().is_none())
            .ok_or_else(missing)?;
        let rotation = linked(graph, selector, "m_A5EF385D", "m_beginPlug")
            .filter(|node| {
                node.class == "STU_2F4E2E3F"
                    && variable(node, "m_B7A3CF78") == Some(ROUND_NUMBER_INPUT)
            })
            .ok_or_else(missing)?;
        let rows = selector
            .field("m_05706D1C")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(missing)?;
        let mut choices = BTreeSet::new();
        for (index, row) in rows.iter().enumerate() {
            let operand = &row["m_value"];
            let plug = format!("m_05706D1C[{index}]");
            if operand.is_null() && selector.links(&plug).next().is_none() {
                continue;
            }
            let identifier = operand
                .get("m_identifier")
                .and_then(asset_guid)
                .filter(|_| operand["$"] == "STUConfigVarIdentifier")
                .ok_or_else(missing)?;
            let assignment = linked(graph, selector, &plug, "m_inPlug")
                .filter(|node| {
                    node.class == "STUStatescriptActionSetVar"
                        && variable(node, "m_out_Var") == Some(STAGE_INPUT)
                })
                .ok_or_else(missing)?;
            if !choices.insert(identifier) {
                return Err(missing());
            }
            nodes.insert(assignment.pos);
        }
        if choices.is_empty() {
            return Err(missing());
        }
        if indexed_queries {
            nodes.extend(rotation_actions(graph, rotation).ok_or_else(missing)?);
        }
        nodes.extend([entry.pos, selector.pos, publisher.pos, rotation.pos]);
        Ok(Self {
            rule,
            choices,
            selector: selector.state.ok_or_else(missing)?,
            rotation: rotation.state.ok_or_else(missing)?,
            stack,
        })
    }

    pub(super) fn input(
        &self,
        default: Option<Value>,
        overrides: Option<&CustomModeRules>,
    ) -> Option<(u32, Value)> {
        let selection = overrides
            .and_then(|rules| {
                rules.identifier_override(self.rule, |identifier| {
                    default == Some(Value::Asset(identifier)) || self.choices.contains(&identifier)
                })
            })
            .map(Value::Asset)
            .or(default);
        selection.map(|value| (self.rule, value))
    }

    pub(super) fn rule(&self) -> u32 {
        self.rule
    }

    pub(super) fn initial_stage(
        &self,
        mode: &Component,
        count: usize,
    ) -> io::Result<Option<usize>> {
        let invalid = || io::Error::other("invalid authored Control stage selection");
        let snapshot = mode.snapshot().ok_or_else(invalid)?;
        let instance = snapshot
            .instances
            .get(&MODE_ROOT_INSTANCE)
            .ok_or_else(invalid)?;
        let selected = instance.states.get(&self.selector).ok_or_else(invalid)?;
        let rotation_active = instance
            .states
            .get(&self.rotation)
            .is_some_and(|state| state.active);
        let stage = mode.resolved_variable(MODE_ROOT_INSTANCE, STAGE_OUTPUT);
        match (selected.active, selected.kind, rotation_active, stage) {
            (true, StateKind::Switch { case: Some(_) }, false, Some(Value::Integer(index))) => {
                let [source] = snapshot
                    .bindings
                    .get(&(0, STAGE))
                    .ok_or_else(invalid)?
                    .as_slice()
                else {
                    return Err(invalid());
                };
                if (source.instance, source.raw_state) != (MODE_ROOT_INSTANCE, self.stack) {
                    return Err(invalid());
                }
                usize::try_from(index)
                    .ok()
                    .filter(|&stage| stage < count)
                    .map(Some)
                    .ok_or_else(invalid)
            }
            (true, StateKind::Switch { case: None }, true, Some(Value::Null)) => Ok(None),
            _ => Err(invalid()),
        }
    }
}

fn variable(node: &Node, path: &str) -> Option<Variable> {
    dynamic(node.field(path)?).ok().flatten()
}

fn linked<'a>(graph: &'a Graph, node: &Node, path: &str, input: &str) -> Option<&'a Node> {
    let mut links = node.links(path);
    let (position, destination) = links.next()?;
    let target = graph.node(position?)?;
    (destination == input && links.next().is_none() && target.runs_on_server()).then_some(target)
}

// The initial and changed-value outputs share one action tree. Follow only
// branches and instance assignments. Do not mount unrelated watch lifecycle effects.
fn rotation_actions(graph: &Graph, watch: &Node) -> Option<BTreeSet<u16>> {
    let entry = linked(graph, watch, "m_onBeginPlug", "m_inPlug")?;
    if linked(graph, watch, "m_A70DB860", "m_inPlug")?.pos != entry.pos {
        return None;
    }
    let mut pending = vec![entry];
    let mut scope = BTreeSet::new();
    let mut writes_stage = false;
    while let Some(node) = pending.pop() {
        if !scope.insert(node.pos) {
            return None;
        }
        match node.class.as_str() {
            "STU_3387AB5D" => {
                for output in ["m_truePlug", "m_falsePlug"] {
                    pending.push(linked(graph, node, output, "m_inPlug")?);
                }
            }
            "STUStatescriptActionSetVar" => {
                let target = variable(node, "m_out_Var")?;
                if target.scope != Scope::Instance {
                    return None;
                }
                writes_stage |= target == STAGE_INPUT;
                if node.links("m_outPlug").next().is_some() {
                    pending.push(linked(graph, node, "m_outPlug", "m_inPlug")?);
                }
            }
            _ => return None,
        }
    }
    writes_stage.then_some(scope)
}
