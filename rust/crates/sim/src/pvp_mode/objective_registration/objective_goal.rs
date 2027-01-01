use std::{collections::BTreeSet, io};

use serde_json::Value as Config;

use super::{MODE_ROOT_INSTANCE, state_number};
use crate::{
    pvp_mode::cart_progress::push_block::linked,
    room_script_world::RoomScriptWorld,
    script_expr::{self, Scope, Variable},
    script_graph::{Graph, Node, asset_guid},
    script_init::Component,
    script_wire::{Value, Variables},
};

pub(in crate::pvp_mode) const HUD_GOAL: u32 = 0x34f3;
const IDENTIFIER: u64 = 0x0d80_0000_0000_34f3;
const POINT_THRESHOLD: u32 = 12391;
const ROUND_INDEX: u32 = 7901;

pub(super) struct ObjectiveGoal {
    selector: u16,
    kind: Config,
    branches: Vec<GoalBranch>,
    output: Variable,
}

struct GoalBranch {
    kind: Value,
    assignments: Vec<(u32, Config)>,
}

impl ObjectiveGoal {
    pub(super) fn bind(
        graph: &Graph,
        entry: &Node,
        nodes: &mut BTreeSet<u16>,
        initial: &mut Variables,
    ) -> io::Result<Option<Self>> {
        if !graph
            .sync_vars
            .iter()
            .any(|slot| slot.0 == Some(HUD_GOAL) && slot.1 == 0)
        {
            return Ok(None);
        }
        let mut binding = || {
            let publisher = entry
                .links("m_outPlug")
                .filter(|&(_, port)| port == "m_beginPlug")
                .filter_map(|(pos, _)| graph.node(pos?))
                .find(|node| {
                    node.runs_on_server()
                        && node.class == crate::schema::classes::OBJECTIVE_GOAL_BINDING
                        && node.field("m_values[0].m_identifier").and_then(asset_guid)
                            == Some(IDENTIFIER)
                })?;
            let output = variable(publisher.field("m_values[0].m_value")?)
                .filter(|variable| variable.scope == Scope::Instance)?;
            let mut candidates = graph.nodes.iter().filter_map(|node| {
                if !node.runs_on_server()
                    || node.class != crate::schema::classes::SOUND_EFFECT_CALLOUT
                {
                    return None;
                }
                let kind = node.field(crate::schema::fields::ASSEMBLY_EFFECT_ASSET)?;
                let cases = node
                    .field(crate::schema::fields::OBJECTIVE_HEADING_ASSET)?
                    .as_array()?;
                let branches = cases
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| row.get("m_value").is_some_and(|value| !value.is_null()))
                    .map(|(index, _)| goal_branch(graph, node, index, output))
                    .collect::<Option<Vec<_>>>()?;
                (branches.len() > 1).then_some((node, kind.clone(), branches))
            });
            let (selector, kind, branches) =
                candidates.next().filter(|_| candidates.next().is_none())?;
            nodes.insert(publisher.pos);
            // The compatibility room hosts the original first round only.
            initial.insert(ROUND_INDEX, Value::Integer(0));
            Some(Self {
                selector: state_number(selector).ok()?,
                kind,
                branches,
                output,
            })
        };
        binding()
            .map(Some)
            .ok_or_else(|| io::Error::other("missing authored objective HUD goal"))
    }

    pub(super) fn sync(
        &self,
        mode: &mut Component,
        selected: bool,
        world: &mut RoomScriptWorld<'_>,
    ) -> io::Result<Option<Value>> {
        let evaluate = |mode: &Component, config: &Config, world: &mut RoomScriptWorld<'_>| {
            mode.evaluate_state_config(MODE_ROOT_INSTANCE, self.selector, config, world)
                .map_err(io::Error::other)
        };
        if selected {
            // Execute the authored value expressions in their case order. The
            // surrounding battle state also owns separate announcements and settlement.
            let kind = evaluate(mode, &self.kind, world)?;
            let branch = self
                .branches
                .iter()
                .find(|branch| branch.kind == kind)
                .ok_or_else(|| io::Error::other("unrecognized authored objective HUD goal case"))?;
            for (output, operand) in &branch.assignments {
                let value = evaluate(mode, operand, world)?;
                mode.set_instance_variable(MODE_ROOT_INSTANCE, *output, value, world)
                    .map_err(io::Error::other)?;
            }
        }
        if !selected
            && mode
                .resolved_variable(MODE_ROOT_INSTANCE, self.output)
                .is_none_or(|value| value == Value::Null)
        {
            return Ok(None);
        }
        let (registered, goal) = mode
            .code_value(IDENTIFIER, Value::Null, world)
            .map_err(io::Error::other)?;
        let goal = match goal {
            Value::Float(value) if registered && value.is_finite() => value,
            Value::Integer(value) if registered => value as f64,
            _ => return Err(io::Error::other("missing numeric objective HUD goal")),
        };
        Ok(Some(Value::Float(goal)))
    }
}

fn goal_branch(
    graph: &Graph,
    selector: &Node,
    index: usize,
    output: Variable,
) -> Option<GoalBranch> {
    let path = format!(
        "{}[{index}]",
        crate::schema::fields::OBJECTIVE_HEADING_ASSET
    );
    let kind = script_expr::evaluate(
        selector.field(&format!("{path}.m_value"))?,
        &mut script_expr::EmptyContext,
    )
    .ok()?;
    let mut node = linked(graph, selector, &path, "m_inPlug")?;
    let mut seen = BTreeSet::new();
    let mut assignments = Vec::new();
    while seen.insert(node.pos) {
        if node.class == "STUStatescriptActionSetVar" {
            let target = node.field("m_out_Var").and_then(variable);
            if target == Some(output) {
                assignments.push((output.id, node.field("m_value")?.clone()));
                return Some(GoalBranch { kind, assignments });
            }
            if target
                == Some(Variable {
                    scope: Scope::Instance,
                    id: POINT_THRESHOLD,
                })
            {
                assignments.push((POINT_THRESHOLD, node.field("m_value")?.clone()));
            }
        }
        node = linked(graph, node, "m_outPlug", "m_inPlug")?;
    }
    None
}

fn variable(operand: &Config) -> Option<Variable> {
    script_expr::dynamic(operand).ok().flatten()
}
