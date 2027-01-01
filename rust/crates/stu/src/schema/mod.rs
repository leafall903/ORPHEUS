//! Centralized STU class and field hash registry shared across ORPHEUS.
//!
//! Raw `STU_XXXXXXXX` class hashes and `m_XXXXXXXX` field hashes are defined
//! here once and re-exported to downstream crates.

pub mod classes;
pub mod fields;
