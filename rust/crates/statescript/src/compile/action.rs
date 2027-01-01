//! Compile-time decoding for StateScript action nodes and velocity ops.

use serde_json::Value as Json;

use orpheus_stu::schema::{classes, fields};

/// Strongly-typed classification of common StateScript action node classes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompiledActionClass {
    SetVar,
    DeployableServerGate,
    PlayScript,
    Other,
}

/// Decode a raw action STU class string into a [`CompiledActionClass`].
pub fn compile_action_class(class: &str) -> CompiledActionClass {
    match class {
        "STUStatescriptActionSetVar" => CompiledActionClass::SetVar,
        classes::DEPLOYABLE_SERVER_GATE_STATE => CompiledActionClass::DeployableServerGate,
        "STUStatescriptActionPlayScript" => CompiledActionClass::PlayScript,
        _ => CompiledActionClass::Other,
    }
}

/// Axis mode decoded from a velocity modifier row (`m_A9561CA0`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompiledVelocityAxis {
    All,
    Horizontal,
    Vertical,
    VerticalUp,
}

/// Strongly-typed velocity operation kind decoded from `m_BC5E91CF` entries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompiledVelocityOpKind {
    AddVector,
    SetVector,
    SetSpeed,
    CapSpeed,
    ScaleSpeed,
    ClampSpeed,
    Unknown,
}

/// Pre-decoded velocity operation entry retaining its original row index for
/// operand expression evaluation at runtime.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CompiledVelocityOp {
    pub row_index: usize,
    pub axis: CompiledVelocityAxis,
    pub kind: CompiledVelocityOpKind,
}

/// Compile the `m_BC5E91CF` velocity-op array on a node once at load time.
pub fn compile_velocity_ops(node_fields: &Json) -> Vec<CompiledVelocityOp> {
    let Some(rows) = node_fields
        .get(fields::DEPLOYABLE_STEP_PARAM_B)
        .and_then(Json::as_array)
    else {
        return Vec::new();
    };
    let mut ops = Vec::with_capacity(rows.len());
    for (row_index, row) in rows.iter().enumerate() {
        let axis = match row
            .get(fields::DEPLOYABLE_STEP_PARAM_A)
            .and_then(Json::as_u64)
        {
            Some(0) => CompiledVelocityAxis::All,
            Some(1) => CompiledVelocityAxis::Horizontal,
            Some(2) => CompiledVelocityAxis::Vertical,
            Some(3) => CompiledVelocityAxis::VerticalUp,
            _ => CompiledVelocityAxis::All,
        };
        let kind = match row.get("$").and_then(Json::as_str) {
            Some(classes::SHAPE_CLASS_4635C5E2) => CompiledVelocityOpKind::AddVector,
            Some(classes::NODE_CLASS_95A10547) => CompiledVelocityOpKind::SetVector,
            Some(classes::HEALTH_MODIFIER_COND_A) => CompiledVelocityOpKind::SetSpeed,
            Some(classes::NODE_CLASS_748FC65A) => CompiledVelocityOpKind::CapSpeed,
            Some(classes::NODE_CLASS_1308AA6A | classes::NODE_CLASS_EC4841E7) => {
                CompiledVelocityOpKind::ScaleSpeed
            }
            Some(classes::SHAPE_CLASS_20E18047) => CompiledVelocityOpKind::ClampSpeed,
            _ => CompiledVelocityOpKind::Unknown,
        };
        ops.push(CompiledVelocityOp {
            row_index,
            axis,
            kind,
        });
    }
    ops
}
