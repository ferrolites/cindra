//! Event bindings carry input back to the state: when something happens to a
//! node, run an action.

use serde::{Deserialize, Serialize};

use crate::{ActionIdx, ExprIdx, NodeIdx};

/// One `@event` attribute.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventBinding {
    /// The node being listened to.
    pub node: NodeIdx,
    /// What has to happen.
    pub event: Event,
    /// What to run when it does.
    pub action: Action,
}

/// Something the user does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    /// Pressed and released on the same node.
    Click,
}

/// What an event runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    /// A method of the app. The arguments are evaluated when the event happens,
    /// not when the node is created.
    Call(ActionIdx, Vec<ExprIdx>),
}
