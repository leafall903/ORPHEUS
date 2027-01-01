//! Load/compile-time STU decoding layer for StateScript graphs.
//!
//! This module is the **single boundary inside `orpheus-statescript`** allowed
//! to inspect raw `STU_XXXXXXXX` class hashes and `m_XXXXXXXX` field hashes
//! (alongside `orpheus-stu` and `orpheus-assets`). Every graph node is decoded
//! once into a strongly-typed [`CompiledNode`] IR; the VM runtime and
//! expression evaluator dispatch exclusively on compiled IR variants and
//! semantic constants from [`crate::schema`].

pub mod action;
pub mod config_var;
pub mod state;

pub use action::{
    CompiledActionClass, CompiledVelocityAxis, CompiledVelocityOp, CompiledVelocityOpKind,
    compile_action_class, compile_velocity_ops,
};
pub use config_var::{CompiledConfigVarKind, classify_config_var};
pub use state::{CompiledStateClass, compile_state_class};

use crate::script_graph::Node;

/// Pre-decoded immutable IR attached to every [`Node`] in a loaded StateScript graph.
#[derive(Clone, Debug)]
pub struct CompiledNode {
    pub state_class: CompiledStateClass,
    pub action_class: CompiledActionClass,
    pub velocity_ops: Vec<CompiledVelocityOp>,
}

impl CompiledNode {
    /// Compile a raw [`Node`] into its strongly-typed runtime IR once.
    pub fn from_node(node: &Node) -> Self {
        let state_class = compile_state_class(&node.class);
        let action_class = compile_action_class(&node.class);
        let velocity_ops = compile_velocity_ops(&node.fields);
        Self {
            state_class,
            action_class,
            velocity_ops,
        }
    }
}
