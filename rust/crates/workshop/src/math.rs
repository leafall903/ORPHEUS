//! Arithmetic shared by Workshop expressions and `Modify Variable` actions.

use crate::{ast::WorkshopBinOp, vm::WorkshopValue};

fn quotient(value: f64, divisor: f64) -> f64 {
    if divisor.abs() > 1e-12 {
        value / divisor
    } else {
        0.0
    }
}

/// Add, subtract, multiply and divide numbers and vectors. A vector combines with a
/// vector component by component; a number scales every component of a vector.
pub(crate) fn arithmetic(
    op: WorkshopBinOp,
    left: &WorkshopValue,
    right: &WorkshopValue,
) -> Option<WorkshopValue> {
    let apply: fn(f64, f64) -> f64 = match op {
        WorkshopBinOp::Add => |a, b| a + b,
        WorkshopBinOp::Sub => |a, b| a - b,
        WorkshopBinOp::Mul => |a, b| a * b,
        WorkshopBinOp::Div => quotient,
        _ => return None,
    };
    let scales = matches!(op, WorkshopBinOp::Mul | WorkshopBinOp::Div);
    Some(match (left, right) {
        (WorkshopValue::Vector(a), WorkshopValue::Vector(b)) => {
            WorkshopValue::Vector(std::array::from_fn(|i| apply(a[i], b[i])))
        }
        (WorkshopValue::Vector(a), b) if scales => {
            WorkshopValue::Vector(a.map(|axis| apply(axis, b.as_f64())))
        }
        (a, WorkshopValue::Vector(b)) if op == WorkshopBinOp::Mul => {
            WorkshopValue::Vector(b.map(|axis| apply(a.as_f64(), axis)))
        }
        // Adding nothing (an unset variable reads as 0) to a vector keeps the vector.
        (WorkshopValue::Vector(a), _) => WorkshopValue::Vector(*a),
        (_, WorkshopValue::Vector(b)) if op == WorkshopBinOp::Add => WorkshopValue::Vector(*b),
        (a, b) => WorkshopValue::Number(apply(a.as_f64(), b.as_f64())),
    })
}
