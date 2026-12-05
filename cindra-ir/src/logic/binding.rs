//! Bindings carry state to the screen: when an expression's value changes,
//! update one node.

use serde::{Deserialize, Serialize};

use crate::{ExprIdx, NodeIdx, StyleIdx};

/// One value on one node that follows the state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    /// The node to update.
    pub node: NodeIdx,
    /// What about the node changes.
    pub target: Target,
    /// Gives the value.
    pub expr: ExprIdx,
}

/// The part of a node a binding controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    /// `x-text`: the node shows the value as its text.
    Text,
    /// `x-show`: the node is visible while the value is true.
    Show,
    /// `:class`: this style applies on top of the node's own while the value is
    /// true.
    Class(StyleIdx),
    /// `x-model`: a text input shows the value, and what is typed is written
    /// back. The expression must be a path, since it names the place to write.
    Model,
}
