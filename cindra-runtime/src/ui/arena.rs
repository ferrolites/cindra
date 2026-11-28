//! Node arena: a flat `Vec<Node>` indexed by [`NodeId`], with a parallel
//! `TaffyTree` that owns the layout.

use taffy::{Display, Style, TaffyTree};

use super::geometry::IRect;
use super::{NodeId, NodeKey, NodeKind};

pub type Rgb = [u8; 3];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PaintStyle {
    pub base: Rgb,
    pub hover: Rgb,
    pub active: Rgb,
    pub radius: f64,
}

impl PaintStyle {
    pub const fn flat(color: Rgb, radius: f64) -> Self {
        Self {
            base: color,
            hover: color,
            active: color,
            radius,
        }
    }
}

/// Everything needed to create a node.
#[derive(Clone, Debug)]
pub struct NodeSpec {
    pub key: NodeKey,
    pub kind: NodeKind,
    pub style: Style,
    pub paint: PaintStyle,
    pub interactive: bool,
    /// Opaque to the runtime; the app uses it to map nodes to behaviour.
    pub payload: u32,
}

impl Default for NodeSpec {
    fn default() -> Self {
        Self {
            key: NodeKey(0),
            kind: NodeKind::Box,
            style: Style::default(),
            paint: PaintStyle::default(),
            interactive: false,
            payload: 0,
        }
    }
}

pub struct Node {
    pub key: NodeKey,
    pub kind: NodeKind,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub abs_rect: IRect,
    pub paint: PaintStyle,
    pub interactive: bool,
    pub visible: bool,
    pub payload: u32,
    alive: bool,
    pub(crate) taffy: taffy::NodeId,
    shown_display: Display,
}

pub(crate) struct Arena {
    nodes: Vec<Node>,
    pub(crate) taffy: TaffyTree<()>,
    free: Vec<u32>,
}

impl Arena {
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            taffy: TaffyTree::new(),
            free: Vec::new(),
        }
    }

    pub fn node(&self, id: NodeId) -> &Node {
        let n = &self.nodes[id.0 as usize];
        debug_assert!(n.alive, "stale NodeId {id:?}");
        n
    }

    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        let n = &mut self.nodes[id.0 as usize];
        debug_assert!(n.alive, "stale NodeId {id:?}");
        n
    }

    /// Add a node (and its Taffy twin) under `parent`.
    pub fn add(&mut self, parent: Option<NodeId>, spec: NodeSpec) -> NodeId {
        let shown_display = spec.style.display;
        let t = self.taffy.new_leaf(spec.style).expect("taffy leaf");
        let node = Node {
            key: spec.key,
            kind: spec.kind,
            parent,
            children: Vec::new(),
            abs_rect: IRect::default(),
            paint: spec.paint,
            interactive: spec.interactive,
            visible: true,
            payload: spec.payload,
            alive: true,
            taffy: t,
            shown_display,
        };
        let id = match self.free.pop() {
            Some(i) => {
                self.nodes[i as usize] = node;
                NodeId(i)
            }
            None => {
                self.nodes.push(node);
                NodeId(self.nodes.len() as u32 - 1)
            }
        };
        if let Some(p) = parent {
            let pt = self.node(p).taffy;
            self.taffy.add_child(pt, t).expect("taffy add_child");
            self.node_mut(p).children.push(id);
        }
        id
    }

    /// Remove a leaf node. Returns its last on-screen rect so the caller can
    /// damage it.
    pub fn remove(&mut self, id: NodeId) -> IRect {
        assert!(self.node(id).children.is_empty(), "remove leaves only");
        let (parent, t, rect) = {
            let n = self.node(id);
            (n.parent, n.taffy, n.abs_rect)
        };
        if let Some(p) = parent {
            self.node_mut(p).children.retain(|c| *c != id);
        }
        self.taffy.remove(t).expect("taffy remove");
        let n = self.node_mut(id);
        n.alive = false;
        n.parent = None;
        self.free.push(id.0);
        rect
    }

    pub fn set_visible(&mut self, id: NodeId, visible: bool) {
        let n = self.node_mut(id);
        n.visible = visible;
        let (t, shown) = (n.taffy, n.shown_display);
        let mut style = self.taffy.style(t).expect("style").clone();
        style.display = if visible { shown } else { Display::None };
        self.taffy.set_style(t, style).expect("set_style");
    }

    /// Visible nodes in paint order (parents before children, siblings in
    /// order). A hidden node hides its whole subtree.
    pub fn paint_order(&self, root: NodeId, out: &mut Vec<NodeId>) {
        out.clear();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            let n = self.node(id);
            if !n.visible {
                continue;
            }
            out.push(id);
            stack.extend(n.children.iter().rev().copied());
        }
    }
}
