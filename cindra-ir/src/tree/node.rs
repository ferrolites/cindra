//! Nodes of the tree, including the `If` and `For` templates.

use serde::{Deserialize, Serialize};

use crate::index::{ExprIdx, LocalIdx, NodeIdx, StrIdx, StyleIdx};

/// Stable node identity: the `id` attribute if present, otherwise a hash of the
/// structural path. Row keys are mixed in at runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NodeKey(pub u64);

/// UI primitives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NodeKind {
    Box,
    Text,
    TextInput,
    Scroll,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IrNode {
    pub key: NodeKey,
    /// `None` only for the root.
    pub parent: Option<NodeIdx>,
    /// One past this node's last descendant.
    pub end: NodeIdx,
    pub content: Content,
    pub style: StyleIdx,
}

/// What a node is. `If` and `For` are templates: their descendants are mounted
/// zero, one or many times.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Content {
    Element {
        kind: NodeKind,
        /// Static text; bound text comes from a binding.
        text: Option<StrIdx>,
    },
    If {
        cond: ExprIdx,
    },
    For {
        list: ExprIdx,
        key: ExprIdx,
        item: LocalIdx,
        index: Option<LocalIdx>,
    },
}
