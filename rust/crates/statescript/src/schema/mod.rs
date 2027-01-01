//! Centralized STU class/field identifier registry and typed domain decoders.
//!
//! This module is the **single upper-layer boundary** allowed to reference raw
//! reverse-engineered `STU_XXXXXXXX` class hashes and `m_XXXXXXXX` field hashes.
//! Downstream crates (`orpheus-sim`, `orpheus-physics`, `orpheus-collision`,
//! `orpheus-wire`, `orpheus-lobby`, `orpheus-bnet`, `orpheus-core`) consume the
//! semantic constants and typed structs/helpers exported here and are barred by
//! `code_quality_gates` from embedding raw STU/field hash literals.

pub use orpheus_stu::schema::{classes, fields};
pub mod weapons;

use serde_json::Value as Json;

/// Return the `$` STU type tag of a JSON object, if present.
#[inline]
pub fn stu_type(value: &Json) -> Option<&str> {
    value.get("$").and_then(Json::as_str)
}

/// Check whether `value` is a JSON object whose `$` STU type equals `expected`.
#[inline]
pub fn is_stu_type(value: &Json, expected: &str) -> bool {
    stu_type(value) == Some(expected)
}

/// Check whether a [`crate::script_graph::Node`] has class `expected`.
#[inline]
pub fn is_node_class(node: &crate::script_graph::Node, expected: &str) -> bool {
    node.class == expected
}

/// Look up a named field on a JSON object if it exists and is not `null`.
#[inline]
pub fn non_null_field<'a>(value: &'a Json, key: &str) -> Option<&'a Json> {
    value.get(key).filter(|v| !v.is_null())
}

/// Look up a string field on a JSON object.
#[inline]
pub fn str_field<'a>(value: &'a Json, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Json::as_str)
}

/// Look up an unsigned integer field on a JSON object.
#[inline]
pub fn u64_field(value: &Json, key: &str) -> Option<u64> {
    value.get(key).and_then(Json::as_u64)
}

/// Look up a signed integer field on a JSON object.
#[inline]
pub fn i64_field(value: &Json, key: &str) -> Option<i64> {
    value.get(key).and_then(Json::as_i64)
}

/// Walk a sequence of JSON object keys starting from a [`crate::script_graph::Node`].
#[inline]
pub fn node_field_chain<'a>(
    node: &'a crate::script_graph::Node,
    path: &[&str],
) -> Option<&'a Json> {
    let (&first, rest) = path.split_first()?;
    let mut current = node.field(first)?;
    for key in rest {
        current = current.get(*key)?;
    }
    Some(current)
}

/// Walk a sequence of JSON object keys starting from a JSON value.
#[inline]
pub fn json_field_chain<'a>(value: &'a Json, path: &[&str]) -> Option<&'a Json> {
    let mut current = value;
    for key in path {
        current = current.get(*key)?;
    }
    Some(current)
}

/// Resolve the nested subgraph reference `m_36F7B64C.m_36F7B64C.m_C974E369.m_graph`.
#[inline]
pub fn nested_subgraph_field(node: &crate::script_graph::Node) -> Option<&Json> {
    node_field_chain(
        node,
        &[
            fields::SUBGRAPH_WRAPPER,
            fields::SUBGRAPH_WRAPPER,
            fields::SUBGRAPH_DESCRIPTOR,
            "m_graph",
        ],
    )
}
