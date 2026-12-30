//! The retained node tree: layout, text, hit-testing, focus and damage.
//!
//! The tree knows nothing about the app. Each node carries a `payload`, and
//! [`UiTree::release`] returns the clicked node.

mod arena;
mod canvas;
mod damage;
mod geometry;
mod history;
mod input;
mod layout;
mod text;

use crate::rich::RichText;
use arena::Arena;
pub use arena::{Node, NodeSpec, PaintStyle, Rgb};
pub use canvas::{Anchor, Canvas, Color, Path};
pub(crate) use canvas::{Drawing, Op};
pub use cindra_ir::{NodeKey, NodeKind};
pub use damage::{DAMAGE_PAD, Damage};
pub use geometry::IRect;
use taffy::{Dimension, Size, style_helpers::length};
pub use text::{
    DEFAULT_FAMILIES, DEFAULT_FONT_SIZE, DEFAULT_TEXT_COLOR, Edit, Ink, Motion, TextPaint,
    TextStyle,
};
use text::{Spans, TextSystem};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId {
    index: u32,
    /// Bumped each time a slot is freed, so old ids stop matching.
    generation: u32,
}

#[derive(Default, Clone, Copy)]
pub struct Stats {
    pub layouts: u64,
    pub paints: u64,
    pub bands: u64,
    pub damaged_px: u64,
    /// Render + blit time of the last paint (excludes present).
    pub last_paint_ms: f64,
    pub last_present_ms: f64,
}

/// A text input's contents, caret and undo history, lifted out of a tree.
pub struct InputMemory {
    block: text::TextBlock,
    /// Whether the app owns the string, through `x-model`.
    has_model: bool,
}

/// The retained UI tree plus its layout, input and damage state.
pub struct UiTree {
    arena: Arena,
    root: NodeId,
    size: (u32, u32),
    layout_dirty: bool,
    pub damage: Damage,
    hover: Option<NodeId>,
    active: Option<NodeId>,
    cursor: Option<(i32, i32)>,
    focus: Option<NodeId>,
    pub stats: Stats,
    /// Made when text is first used, since fonts are not free.
    text_system: Option<TextSystem>,
}

impl UiTree {
    /// Create a UI whose root fills a window of `size` pixels.
    pub fn new(mut root: NodeSpec, size: (u32, u32)) -> Self {
        root.style.size = window_size(size.0, size.1);
        let has_text = root.text.is_some();
        let mut arena = Arena::new();
        let root = arena.add(None, root);
        Self {
            arena,
            root,
            size,
            layout_dirty: true,
            damage: Damage::default(),
            hover: None,
            active: None,
            cursor: None,
            focus: None,
            stats: Stats::default(),
            text_system: has_text.then(TextSystem::new),
        }
    }

    pub fn root(&self) -> NodeId {
        self.root
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// `None` if the node has been removed. Use this when that is expected.
    pub fn get(&self, id: NodeId) -> Option<&Node> {
        self.arena.get(id)
    }

    /// # Panics
    /// If `id` is stale. This also applies to every method that changes a node.
    #[track_caller]
    pub fn node(&self, id: NodeId) -> &Node {
        self.arena.node(id)
    }

    pub fn hover(&self) -> Option<NodeId> {
        self.hover
    }

    pub fn active(&self) -> Option<NodeId> {
        self.active
    }

    /// Fills `out` with the visible nodes, parents before children and siblings
    /// in order: the order to paint them in.
    pub fn paint_order(&self, out: &mut Vec<NodeId>) {
        self.arena.paint_order(self.root, out);
    }

    /// How far a scroll container is scrolled, in pixels.
    pub fn scroll(&self, id: NodeId) -> i32 {
        self.arena.node(id).scroll
    }

    /// Scrolls a container to `offset` pixels, within what its contents allow.
    /// Returns whether it moved.
    pub fn set_scroll(&mut self, id: NodeId, offset: i32) -> bool {
        let node = self.arena.node_mut(id);
        let offset = offset.clamp(0, node.scroll_max);
        if !node.kind.scrolls() || node.scroll == offset {
            return false;
        }
        node.scroll = offset;
        self.layout_dirty = true;
        true
    }

    /// Scrolls the closest scroll container under the pointer by `dy` pixels
    /// (positive shows what is further down). Returns whether anything moved.
    pub fn scroll_under_cursor(&mut self, dy: i32) -> bool {
        let Some((x, y)) = self.cursor else {
            return false;
        };
        let mut current = self.hit_test(x, y);
        while let Some(id) = current {
            let node = self.arena.node(id);
            if node.kind.scrolls() && node.scroll_max > 0 {
                let target = node.scroll + dy;
                return self.set_scroll(id, target);
            }
            current = node.parent;
        }
        false
    }

    /// The input that keys go to.
    pub fn focus(&self) -> Option<NodeId> {
        self.focus
    }

    /// Gives an input the keys, or takes them from every input with `None`. A node
    /// that is not an input cannot be focused.
    pub fn set_focus(&mut self, id: Option<NodeId>) {
        let id = id.filter(|&id| self.arena.node(id).kind == NodeKind::TextInput);
        if self.focus == id {
            return;
        }
        // A composition left behind is dropped, not typed.
        if let (Some(old), Some(system)) = (self.focus, self.text_system.as_mut())
            && let Some(block) = self.arena.node_mut(old).text.as_mut()
        {
            block.compose(system, "", None);
        }
        for changed in [self.focus, id].into_iter().flatten() {
            let rect = self.arena.node(changed).abs_rect;
            self.damage.add(rect);
        }
        self.focus = id;
    }

    /// Moves the focus to the next input on screen, in paint order, going round.
    pub fn focus_next(&mut self) {
        let mut order = Vec::new();
        self.paint_order(&mut order);
        order.retain(|&id| self.arena.node(id).kind == NodeKind::TextInput);
        let after = self
            .focus
            .and_then(|now| order.iter().position(|&id| id == now))
            .map_or(0, |at| at + 1);
        let next = order.get(after).or(order.first()).copied();
        self.set_focus(next);
    }

    /// Applies a key's change to the focused input. Returns the input and its new
    /// string if the string changed.
    pub fn edit(&mut self, edit: Edit) -> Option<(NodeId, String)> {
        let id = self.focus?;
        let system = self.text_system.get_or_insert_with(TextSystem::new);
        let block = self.arena.node_mut(id).text.as_mut()?;
        let changed = block.edit(system, edit);
        let content = changed.then(|| block.content().to_owned());
        let rect = self.arena.node(id).abs_rect;
        self.damage.add(rect);
        content.map(|content| (id, content))
    }

    /// Focuses the input under the pointer and puts its caret there, or drops the
    /// focus if the pointer is not on an input.
    pub fn focus_under_cursor(&mut self) {
        let under = self
            .cursor
            .and_then(|(x, y)| Some((self.hit_test(x, y)?, x)));
        self.set_focus(under.map(|(id, _)| id));
        if let (Some(id), Some((_, x)), Some(system)) =
            (self.focus, under, self.text_system.as_mut())
        {
            let node = self.arena.node_mut(id);
            let inside = (x - node.abs_rect.x0) as f32;
            if let Some(block) = node.text.as_mut() {
                block.caret_to(system, inside);
            }
            let rect = node.abs_rect;
            self.damage.add(rect);
        }
    }

    /// Extends the selection to the pointer, while the button is held on the
    /// focused input.
    pub fn drag_select(&mut self) {
        let (Some(id), Some((x, _))) = (self.focus, self.cursor) else {
            return;
        };
        if self.active != Some(id) {
            return;
        }
        let node = self.arena.node_mut(id);
        let inside = (x - node.abs_rect.x0) as f32;
        if let (Some(system), Some(block)) = (self.text_system.as_mut(), node.text.as_mut()) {
            block.drag_to(system, inside);
        }
        let rect = node.abs_rect;
        self.damage.add(rect);
    }

    /// Shows an input method's unfinished text in the focused input.
    pub fn compose(&mut self, text: &str, cursor: Option<(usize, usize)>) {
        let Some(id) = self.focus else {
            return;
        };
        let node = self.arena.node_mut(id);
        if let (Some(system), Some(block)) = (self.text_system.as_mut(), node.text.as_mut()) {
            block.compose(system, text, cursor);
        }
        let rect = node.abs_rect;
        self.damage.add(rect);
    }

    /// Whether the focused input holds an input method's unfinished text.
    pub fn is_composing(&self) -> bool {
        self.focus
            .and_then(|id| self.arena.node(id).text.as_ref())
            .is_some_and(|block| block.is_composing())
    }

    /// Types an input method's finished text into the focused input. Returns the
    /// input and its new string if the string changed.
    pub fn commit(&mut self, text: &str) -> Option<(NodeId, String)> {
        let id = self.focus?;
        let node = self.arena.node_mut(id);
        let block = node.text.as_mut()?;
        let changed = block.commit(self.text_system.as_mut()?, text);
        let content = changed.then(|| block.content().to_owned());
        let rect = node.abs_rect;
        self.damage.add(rect);
        content.map(|content| (id, content))
    }

    /// Selects the word under the pointer in the focused input.
    pub fn select_word(&mut self) {
        self.at_pointer(text::TextBlock::select_word);
    }

    /// Extends the focused input's selection to the pointer.
    pub fn extend_selection(&mut self) {
        self.at_pointer(text::TextBlock::extend_to);
    }

    /// Applies something to the focused input at the pointer, if it is on it.
    fn at_pointer(&mut self, apply: fn(&mut text::TextBlock, &mut TextSystem, f32)) {
        let (Some(id), Some((x, y))) = (self.focus, self.cursor) else {
            return;
        };
        if self.hit_test(x, y) != Some(id) {
            return;
        }
        let node = self.arena.node_mut(id);
        let inside = (x - node.abs_rect.x0) as f32;
        if let (Some(system), Some(block)) = (self.text_system.as_mut(), node.text.as_mut()) {
            apply(block, system, inside);
        }
        let rect = node.abs_rect;
        self.damage.add(rect);
    }

    /// Where the pointer is, while it is over the window.
    pub fn cursor(&self) -> Option<(i32, i32)> {
        self.cursor
    }

    /// The node under the pointer.
    pub fn under_cursor(&self) -> Option<NodeId> {
        let (x, y) = self.cursor?;
        self.hit_test(x, y)
    }

    /// Lifts an input's editor out, leaving the node without text. `None` for a
    /// node that is not an input.
    pub fn take_input(&mut self, id: NodeId, has_model: bool) -> Option<InputMemory> {
        let node = self.arena.node_mut(id);
        if node.kind != NodeKind::TextInput {
            return None;
        }
        let block = node.text.take()?;
        Some(InputMemory { block, has_model })
    }

    /// Gives an input the editor of one from another tree, keeping the look this
    /// node has. If the app owns the string and it now differs, the app wins.
    pub fn put_input(&mut self, id: NodeId, memory: InputMemory) {
        let node = self.arena.node(id);
        let Some(current) = node.text.as_ref() else {
            return;
        };
        if node.kind != NodeKind::TextInput
            || (memory.has_model && current.content() != memory.block.content())
        {
            return;
        }
        let style = current.style();
        let mut block = memory.block;
        block.set_style(style);
        self.arena.node_mut(id).text = Some(block);
        self.reshape_input(id);
        self.text_changed(id);
    }

    /// The text selected in the focused input.
    pub fn selected_text(&self) -> Option<&str> {
        self.arena.node(self.focus?).text.as_ref()?.selected()
    }

    /// Pastes into the focused input. Returns the input and its new string if the
    /// string changed.
    pub fn paste(&mut self, text: &str) -> Option<(NodeId, String)> {
        let id = self.focus?;
        let node = self.arena.node_mut(id);
        let block = node.text.as_mut()?;
        let changed = block.paste(self.text_system.as_mut()?, text);
        let content = changed.then(|| block.content().to_owned());
        let rect = node.abs_rect;
        self.damage.add(rect);
        content.map(|content| (id, content))
    }

    /// Where the focused input's caret is in the window, for an input method to
    /// put its candidates beside.
    pub fn caret_area(&self) -> Option<IRect> {
        let node = self.arena.node(self.focus?);
        let [x0, y0, x1, y1] = node.text.as_ref()?.caret_area()?;
        let (x, y) = (node.abs_rect.x0, node.abs_rect.y0);
        Some(IRect::new(
            x + x0 as i32,
            y + y0 as i32,
            x + x1.ceil() as i32,
            y + y1.ceil() as i32,
        ))
    }

    /// Anything that needs a redraw?
    pub fn is_dirty(&self) -> bool {
        self.layout_dirty || !self.damage.is_empty()
    }

    /// Append a new node as the last child of `parent`.
    pub fn add(&mut self, parent: NodeId, spec: NodeSpec) -> NodeId {
        self.layout_dirty = true;
        if spec.text.is_some() {
            self.text_system.get_or_insert_with(TextSystem::new);
        }
        let id = self.arena.add(Some(parent), spec);
        self.make_input(id);
        id
    }

    /// Insert a new node as child number `index` of `parent` (last if there are
    /// fewer). Used when a node appears between existing siblings.
    pub fn insert(&mut self, parent: NodeId, index: usize, spec: NodeSpec) -> NodeId {
        self.layout_dirty = true;
        if spec.text.is_some() {
            self.text_system.get_or_insert_with(TextSystem::new);
        }
        let id = self.arena.add_at(Some(parent), index, spec);
        self.make_input(id);
        id
    }

    /// Sets a node's text, making it a text node if it was not one. A node with
    /// text must have no children.
    pub fn set_text(&mut self, id: NodeId, text: &str) {
        self.set_spans(id, text, &[]);
    }

    /// [`set_text`](Self::set_text), for text with more than one style. An input
    /// shows it without them.
    pub fn set_rich_text(&mut self, id: NodeId, text: &RichText) {
        self.set_spans(id, text.as_str(), text.spans());
    }

    fn set_spans(&mut self, id: NodeId, text: &str, spans: &Spans) {
        self.text_system.get_or_insert_with(TextSystem::new);
        let node = self.arena.node_mut(id);
        let changed = match node.text.as_mut() {
            Some(block) => block.set_content(text, spans),
            None => {
                let mut block = text::TextBlock::new("", TextStyle::default());
                block.set_content(text, spans);
                node.text = Some(block);
                true
            }
        };
        if changed {
            self.reshape_input(id);
            self.text_changed(id);
        }
    }

    /// An input shapes its own text, and has to before it is next painted.
    fn reshape_input(&mut self, id: NodeId) {
        if let (Some(system), Some(block)) = (
            self.text_system.as_mut(),
            self.arena.node_mut(id).text.as_mut(),
        ) {
            block.refresh(system);
        }
    }

    /// Changes how a node's text looks. Does nothing for a node with no text.
    pub fn set_text_style(&mut self, id: NodeId, style: TextStyle) {
        let node = self.arena.node_mut(id);
        if node.text.as_mut().is_some_and(|b| b.set_style(style)) {
            self.reshape_input(id);
            self.text_changed(id);
        }
    }

    /// A node's text, if it has any.
    pub fn text(&self, id: NodeId) -> Option<&str> {
        self.arena.node(id).text.as_ref().map(|b| b.content())
    }

    /// A node's shaped text, ready to draw. `None` for a node with no text, or
    /// before the first layout.
    pub fn text_paint(&self, id: NodeId) -> Option<TextPaint<'_>> {
        let focused = self.focus == Some(id);
        self.arena.node(id).text.as_ref()?.paint(focused)
    }

    /// What the app last drew in a canvas.
    pub(crate) fn drawing(&self, id: NodeId) -> Option<&Drawing> {
        self.arena.node(id).drawing.as_ref()
    }

    /// Gives a canvas what the app drew. Damages it only if the drawing changed.
    pub(crate) fn set_drawing(&mut self, id: NodeId, canvas: Canvas, revision: u64) {
        let node = self.arena.node_mut(id);
        if let Some(old) = node.drawing.as_mut()
            && *old.canvas() == canvas
        {
            old.revision = revision;
            return;
        }
        node.drawing = Some(Drawing::new(canvas, revision, &mut self.text_system));
        let rect = node.abs_rect;
        self.damage.add(rect);
    }

    /// Gives a new text input its editor. Does nothing for other nodes.
    fn make_input(&mut self, id: NodeId) {
        let node = self.arena.node_mut(id);
        if node.kind != NodeKind::TextInput {
            return;
        }
        let system = self.text_system.get_or_insert_with(TextSystem::new);
        let (content, style) = node.text.as_ref().map_or_else(Default::default, |block| {
            (block.content().to_owned(), block.style())
        });
        node.text = Some(text::TextBlock::input(&content, style, system));
    }

    /// New text means a new size and new pixels.
    fn text_changed(&mut self, id: NodeId) {
        let node = self.arena.node(id);
        let (taffy, rect) = (node.taffy, node.abs_rect);
        // Taffy remembers measurements, so it has to be told this one is stale.
        self.arena.taffy.mark_dirty(taffy).expect("mark_dirty");
        self.damage.add(rect);
        self.layout_dirty = true;
    }

    /// Remove a leaf node. Its id stays invalid, even once the slot is reused.
    ///
    /// # Panics
    /// If `id` is stale, is the root or still has children.
    pub fn remove(&mut self, id: NodeId) {
        assert!(id != self.root, "cannot remove the root");
        self.forget(id);
        let rect = self.arena.remove(id);
        self.damage.add(rect);
        self.layout_dirty = true;
    }

    /// Change how a node is painted. Damages only that node.
    pub fn set_paint(&mut self, id: NodeId, paint: PaintStyle) {
        let n = self.arena.node_mut(id);
        if n.paint != paint {
            n.paint = paint;
            let rect = n.abs_rect;
            self.damage.add(rect);
        }
    }

    /// Replaces a node's layout style and lays the tree out again. The root
    /// always keeps the window's size.
    pub fn set_style(&mut self, id: NodeId, mut style: taffy::Style) {
        if id == self.root {
            style.size = window_size(self.size.0, self.size.1);
        }
        if self.arena.set_style(id, style) {
            let rect = self.arena.node(id).abs_rect;
            self.damage.add(rect);
            self.layout_dirty = true;
        }
    }

    /// Show or hide a node and its subtree. Hidden nodes are kept, but take no
    /// layout space and are neither painted nor hit-tested.
    pub fn set_visible(&mut self, id: NodeId, visible: bool) {
        if self.arena.node(id).visible == visible {
            return;
        }
        if !visible {
            self.forget_subtree(id);
        }
        self.arena.set_visible(id, visible);
        // A node that keeps its rect still needs repainting.
        let rect = self.arena.node(id).abs_rect;
        self.damage.add(rect);
        self.layout_dirty = true;
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        self.size = (w, h);
        let t = self.arena.node(self.root).taffy;
        let mut style = self.arena.taffy.style(t).expect("root style").clone();
        style.size = window_size(w, h);
        self.arena.taffy.set_style(t, style).expect("set_style");
        self.layout_dirty = true;
    }
}

fn window_size(w: u32, h: u32) -> Size<Dimension> {
    Size {
        width: length(w as f32),
        height: length(h as f32),
    }
}

#[cfg(test)]
mod tests {
    use taffy::Style;

    use super::*;

    fn button() -> NodeSpec {
        NodeSpec {
            style: Style {
                size: window_size(20, 20),
                flex_shrink: 0.0,
                ..Default::default()
            },
            interactive: true,
            ..Default::default()
        }
    }

    /// Root row with two 20x20 buttons side by side.
    fn two_buttons() -> (UiTree, NodeId, NodeId) {
        let mut ui = UiTree::new(NodeSpec::default(), (100, 100));
        let a = ui.add(ui.root(), button());
        let b = ui.add(ui.root(), button());
        ui.run_layout();
        ui.damage.take(ui.size());
        (ui, a, b)
    }

    #[test]
    fn click_needs_press_and_release_on_same_node() {
        let (mut ui, a, _) = two_buttons();
        ui.cursor_moved(5, 5);
        ui.press();
        assert_eq!(ui.release(), Some(a));

        ui.press();
        ui.cursor_moved(25, 5);
        assert_eq!(ui.release(), None);
    }

    #[test]
    fn hidden_node_leaves_layout_and_hit_test_then_returns() {
        let (mut ui, a, b) = two_buttons();
        let (ra, rb) = (ui.node(a).abs_rect, ui.node(b).abs_rect);
        ui.cursor_moved(5, 5);
        assert_eq!(ui.hover(), Some(a));

        ui.set_visible(a, false);
        assert_eq!(ui.hover(), None);
        ui.run_layout();
        assert!(ui.node(a).abs_rect.is_empty());
        assert_eq!(ui.node(b).abs_rect, ra, "sibling takes the space");
        assert_eq!(ui.hover(), Some(b), "pointer is now over the sibling");
        assert!(ui.damage.take(ui.size()).unwrap().intersects(&rb));

        ui.set_visible(a, true);
        ui.run_layout();
        assert_eq!(ui.node(a).abs_rect, ra);
        assert_eq!(ui.node(b).abs_rect, rb);
    }

    #[test]
    fn removing_the_hovered_node_clears_state() {
        let (mut ui, a, _) = two_buttons();
        ui.cursor_moved(5, 5);
        ui.press();
        ui.remove(a);
        assert_eq!(ui.active(), None);
        assert_eq!(ui.release(), None);
        assert!(ui.is_dirty());
    }

    #[test]
    fn reused_slot_does_not_revive_old_id() {
        let (mut ui, _, b) = two_buttons();
        ui.remove(b);
        assert!(ui.get(b).is_none());

        let c = ui.add(ui.root(), button());
        assert_eq!(c.index, b.index, "slot is reused");
        assert_ne!(c, b);
        assert!(ui.get(b).is_none());
        assert!(ui.get(c).is_some());
    }

    #[test]
    fn insert_puts_a_node_between_siblings() {
        let (mut ui, a, b) = two_buttons();
        let middle = ui.insert(ui.root(), 1, button());
        assert_eq!(ui.node(ui.root()).children, vec![a, middle, b]);
        let last = ui.insert(ui.root(), 99, button());
        assert_eq!(ui.node(ui.root()).children, vec![a, middle, b, last]);
    }

    #[test]
    #[should_panic(expected = "stale NodeId")]
    fn changing_a_removed_node_panics() {
        let (mut ui, _, b) = two_buttons();
        ui.remove(b);
        ui.add(ui.root(), button());
        ui.set_paint(b, PaintStyle::flat([1, 2, 3], 0.0));
    }

    #[test]
    fn set_paint_damages_only_on_change() {
        let (mut ui, a, _) = two_buttons();
        let same = ui.node(a).paint;
        ui.set_paint(a, same);
        assert!(ui.damage.is_empty());
        ui.set_paint(a, PaintStyle::flat([1, 2, 3], 0.0));
        let window = IRect::new(0, 0, 100, 100);
        let expected = ui.node(a).abs_rect.expand(DAMAGE_PAD).clip(&window);
        assert_eq!(ui.damage.take(ui.size()), expected);
    }

    /// Text is measured, then drawn at the width the node ends up with. Whatever the
    /// two make of that width, no line may be left outside the node.
    #[test]
    fn wrapped_text_never_loses_its_last_line() {
        const PADDING: f32 = 12.0;
        let text = "These words come one at a time, and wrap where the bubble ends.";
        let spec = NodeSpec {
            style: Style {
                padding: taffy::Rect::length(PADDING),
                flex_shrink: 0.0,
                ..Style::default()
            },
            text: Some(text.to_string()),
            ..NodeSpec::default()
        };
        // In a row in a column, so that nothing stretches the text's height.
        let mut column = NodeSpec::default();
        column.style.flex_direction = taffy::FlexDirection::Column;
        let mut ui = UiTree::new(column, (800, 600));
        let row = ui.add(ui.root(), NodeSpec::default());
        let id = ui.add(row, spec.clone());

        let mut cut = Vec::new();
        for tenths in 1000..4000 {
            let width = tenths as f32 / 10.0;
            let mut style = spec.style.clone();
            style.max_size.width = taffy::style_helpers::length(width);
            ui.set_style(id, style);
            ui.run_layout();
            let room = ui.node(id).abs_rect.height() as f32 - PADDING * 2.0;
            let drawn = ui.text_paint(id).expect("text").layout.height();
            if drawn > room {
                cut.push(width);
            }
        }
        assert!(cut.is_empty(), "{} widths, such as {:?}", cut.len(), cut[0]);
    }
}
