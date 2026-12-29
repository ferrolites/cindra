//! Node arena: a flat `Vec` of generational slots addressed by [`NodeId`], with a parallel
//! `TaffyTree` that owns the layout.

use taffy::{AvailableSpace, Display, Size, Style, TaffyTree, compute_leaf_layout};

use super::canvas::Drawing;
use super::geometry::IRect;
use super::text::{TextBlock, TextStyle, TextSystem};
use super::{NodeId, NodeKey, NodeKind};

pub type Rgb = [u8; 3];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PaintStyle {
    /// Whether the node paints a box at all. When false the colours are unused
    /// and whatever is behind the node shows through; its text still draws.
    pub fill: bool,
    pub base: Rgb,
    pub hover: Rgb,
    pub active: Rgb,
    pub radius: f64,
    /// Zero for no border.
    pub border_width: f64,
    pub border: Rgb,
}

impl PaintStyle {
    pub const fn flat(color: Rgb, radius: f64) -> Self {
        Self {
            fill: true,
            base: color,
            hover: color,
            active: color,
            radius,
            border_width: 0.0,
            border: [0, 0, 0],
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
    /// Text to show. A node with text must have no children.
    pub text: Option<String>,
    /// How the text looks. Ignored while there is no text.
    pub text_style: TextStyle,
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
            text: None,
            text_style: TextStyle::default(),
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
    /// How far a scroll container's contents are moved up, in pixels. Always 0
    /// for any other node.
    pub scroll: i32,
    /// The furthest `scroll` can go, as of the last layout.
    pub scroll_max: i32,
    pub(crate) taffy: taffy::NodeId,
    pub(crate) text: Option<TextBlock>,
    /// What the app last drew, for a canvas.
    pub(crate) drawing: Option<Drawing>,
    shown_display: Display,
}

impl Node {
    /// Whether this is a container that sticks to its end and is there now.
    pub fn follows_end(&self) -> bool {
        self.kind == NodeKind::StickyScroll && self.scroll == self.scroll_max
    }
}

struct Slot {
    generation: u32,
    node: Option<Node>,
}

pub(crate) struct Arena {
    slots: Vec<Slot>,
    /// Each Taffy node carries the position of its slot, which is how the
    /// measure callback finds the node's text.
    pub(crate) taffy: TaffyTree<u32>,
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

    /// Add a node (and its Taffy twin) as the last child of `parent`.
    #[track_caller]
    pub fn add(&mut self, parent: Option<NodeId>, spec: NodeSpec) -> NodeId {
        self.add_at(parent, usize::MAX, spec)
    }

    /// Add a node as child number `index` of `parent`, or last if there are
    /// fewer children than that. Siblings are painted in this order.
    #[track_caller]
    pub fn add_at(&mut self, parent: Option<NodeId>, index: usize, spec: NodeSpec) -> NodeId {
        // Check the parent before creating anything, so a stale one leaks nothing.
        let parent_taffy = parent.map(|p| self.node(p).taffy);
        let shown_display = spec.style.display;
        // The Taffy node is told which slot it belongs to, so the slot is chosen
        // first.
        let slot_index = self.free.pop().unwrap_or(self.slots.len() as u32);
        let t = self
            .taffy
            .new_leaf_with_context(spec.style, slot_index)
            .expect("taffy leaf");
        let text = spec.text.map(|text| TextBlock::new(&text, spec.text_style));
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
            scroll: 0,
            scroll_max: 0,
            taffy: t,
            text,
            drawing: None,
            shown_display,
        };
        if slot_index as usize == self.slots.len() {
            self.slots.push(Slot {
                generation: 0,
                node: Some(node),
            });
        } else {
            self.slots[slot_index as usize].node = Some(node);
        }
        let id = NodeId {
            index: slot_index,
            generation: self.slots[slot_index as usize].generation,
        };
        if let (Some(p), Some(pt)) = (parent, parent_taffy) {
            let at = index.min(self.node(p).children.len());
            self.taffy
                .insert_child_at_index(pt, at, t)
                .expect("taffy insert_child_at_index");
            self.node_mut(p).children.insert(at, id);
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

    /// Lays the whole tree out. Text nodes are sized by asking their text.
    pub fn compute_layout(
        &mut self,
        root: taffy::NodeId,
        space: Size<AvailableSpace>,
        mut text: Option<&mut TextSystem>,
    ) {
        let slots = &mut self.slots;
        self.taffy
            .compute_layout_with_measure(root, space, |inputs, _node, context, style| {
                compute_leaf_layout(
                    inputs,
                    style,
                    |_, _| 0.0,
                    |known, available| {
                        let block = context
                            .and_then(|slot| slots.get_mut(*slot as usize))
                            .and_then(|slot| slot.node.as_mut())
                            .and_then(|node| node.text.as_mut());
                        match (block, text.as_deref_mut()) {
                            (Some(block), Some(system)) => block.measure(system, known, available),
                            _ => Size::ZERO,
                        }
                    },
                )
            })
            .expect("compute_layout");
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
