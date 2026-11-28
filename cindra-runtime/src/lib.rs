//! CPU-first native GUI runtime for Cindra.
//!
//! The retained UI core lives in [`ui`]: a node arena, Taffy layout,
//! hit-testing, damage tracking and a banded `vello_cpu` painter.

pub mod ui;

/// Re-exported so users build [`taffy::Style`] values with the same version.
pub use taffy;
