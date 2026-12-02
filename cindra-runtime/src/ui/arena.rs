//! Node arena: a flat `Vec` of generational slots addressed by [`NodeId`], with a parallel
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
    pub(crate) taffy: taffy::NodeId,
    shown_display: Display,
}

struct Slot {
    generation: u32,
    node: Option<Node>,
}

pub(crate) struct Arena {
    slots: Vec<Slot>,
    pub(crate) taffy: TaffyTree<()>,
    free: Vec<u32>,
}

impl Arena {
    pub fn new() -> Self {
        Self {
            slots: Vec::new(),
            taffy: TaffyTree::new(),
            free: Vec::new(),
        }
    }

    /// `None` once the node has been removed, even if its slot was reused.
    pub fn get(&self, id: NodeId) -> Option<&Node> {
        let slot = self.slots.get(id.index as usize)?;
        if slot.generation != id.generation {
            return None;
        }
        slot.node.as_ref()
    }

    #[track_caller]
    pub fn node(&self, id: NodeId) -> &Node {
        match self.get(id) {
            Some(n) => n,
            None => panic!("stale {id:?}"),
        }
    }

    #[track_caller]
    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        let slot = self.slots.get_mut(id.index as usize);
        let live = slot.filter(|s| s.generation == id.generation);
        match live.and_then(|s| s.node.as_mut()) {
            Some(n) => n,
            None => panic!("stale {id:?}"),
        }
    }

    /// Add a node (and its Taffy twin) under `parent`.
    #[track_caller]
    pub fn add(&mut self, parent: Option<NodeId>, spec: NodeSpec) -> NodeId {
        // Check the parent before creating anything, so a stale one leaks nothing.
        let parent_taffy = parent.map(|p| self.node(p).taffy);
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
            taffy: t,
            shown_display,
        };
        let id = match self.free.pop() {
            Some(index) => {
                let slot = &mut self.slots[index as usize];
                slot.node = Some(node);

                NodeId {
                    index,
                    generation: slot.generation,
                }
            }
            None => {
                self.slots.push(Slot {
                    generation: 0,
                    node: Some(node),
                });
                NodeId {
                    index: self.slots.len() as u32 - 1,
                    generation: 0,
                }
            }
        };
        if let (Some(p), Some(pt)) = (parent, parent_taffy) {
            self.taffy.add_child(pt, t).expect("taffy add_child");
            self.node_mut(p).children.push(id);
        }
        id
    }

    /// Remove a leaf node. Returns its last on-screen rect so the caller can
    /// damage it.
    #[track_caller]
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
        let slot = &mut self.slots[id.index as usize];
        slot.node = None;
        // A slot whose generation would wrap is retired rather than reused.
        if let Some(next) = slot.generation.checked_add(1) {
            slot.generation = next;
            self.free.push(id.index);
        }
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

    /// Replaces a node's layout style. A hidden node stays hidden, and shows
    /// the new `display` once it is visible again. Returns whether anything
    /// changed.
    pub fn set_style(&mut self, id: NodeId, mut style: Style) -> bool {
        let n = self.node_mut(id);
        n.shown_display = style.display;
        if !n.visible {
            style.display = Display::None;
        }
        let t = n.taffy;
        if self.taffy.style(t).expect("style") == &style {
            return false;
        }
        self.taffy.set_style(t, style).expect("set_style");
        true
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
