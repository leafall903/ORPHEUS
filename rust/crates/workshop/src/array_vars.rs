//! `Set/Modify ... Variable At Index`: one element of a variable that holds an array.

use crate::{
    ast::{WorkshopExpr, WorkshopModifyOp},
    vm::{EvalContext, MAX_ARRAY_LEN, WorkshopValue, WorkshopVm, apply_modify_op, bounded_array},
};

impl WorkshopVm {
    /// Write `value` at `index`, growing the array with zeroes. A negative index or one
    /// past the array limit leaves the variable alone.
    pub(crate) fn store_at_index(
        &mut self,
        target: Option<&WorkshopExpr>,
        name: &str,
        index: &WorkshopExpr,
        op: Option<WorkshopModifyOp>,
        value: &WorkshopExpr,
        ctx: &EvalContext<'_>,
    ) {
        let owners: Vec<Option<u32>> = match target {
            Some(expr) => {
                let players = self.eval_expr(expr, ctx).as_entities();
                players.into_iter().map(Some).collect()
            }
            None => vec![None],
        };
        let index = self.eval_expr(index, ctx).as_f64().trunc();
        if !(0.0..MAX_ARRAY_LEN as f64).contains(&index) {
            return;
        }
        let index = index as usize;
        let value = self.eval_expr(value, ctx);
        let key = name.to_ascii_lowercase();
        for owner in owners {
            self.store_element(owner, &key, index, op, value.clone());
        }
    }

    fn store_element(
        &mut self,
        owner: Option<u32>,
        key: &str,
        index: usize,
        op: Option<WorkshopModifyOp>,
        value: WorkshopValue,
    ) {
        let vars = match owner {
            Some(entity) => self.player_vars.entry(entity).or_default(),
            None => &mut self.global_vars,
        };
        let slot = vars.entry(key.to_owned()).or_insert(WorkshopValue::Null);
        let mut items = match std::mem::replace(slot, WorkshopValue::Null) {
            WorkshopValue::Array(items) => items,
            other => other.as_array(),
        };
        if items.len() <= index {
            items.resize(index + 1, WorkshopValue::Number(0.0));
        }
        if let Some(item) = items.get_mut(index) {
            *item = match op {
                Some(op) => apply_modify_op(item, op, &value),
                None => value,
            };
        }
        *slot = bounded_array(items);
    }
}
