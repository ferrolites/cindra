//! Nodes of the tree, including the `If` and `For` templates.

use serde::{Deserialize, Serialize};

use crate::index::{ExprIdx, LocalIdx, NodeIdx, StrIdx, StyleIdx};

/// Stable node identity: the `id` attribute if present, otherwise a hash of the
/// structural path. Row keys are mixed in at runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NodeKey(pub u64);

impl NodeKey {
    /// The key of the node whose `id` attribute is `id`. The compiler and the
    /// tests both use this, so a test can name a node by the id in the HTML.
    pub const fn from_id(id: &str) -> Self {
        Self(crate::schema::fnv1a(id.as_bytes()))
    }
}

/// UI primitives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NodeKind {
    Box,
    Text,
    TextInput,
    Scroll,
    /// `<input type="checkbox">`: a click flips the `bool` its `x-model` names.
    Checkbox,
    /// `<canvas>`: the app draws what is in it. It holds nothing and is never
    /// inside a `For`, so its key names one canvas.
    Canvas,
    /// `<canvas gpu>`: the same, drawn on the GPU.
    GpuCanvas,
    /// `x-stick="bottom"`: a [`Scroll`](Self::Scroll) that stays at its end as its
    /// contents grow, until the user scrolls away from it.
    StickyScroll,
}

impl NodeKind {
    /// Whether what is inside can be scrolled.
    pub const fn scrolls(self) -> bool {
        matches!(self, Self::Scroll | Self::StickyScroll)
    }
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
