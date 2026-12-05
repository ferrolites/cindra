//! Hit-testing and hover/active tracking.

use super::arena::Arena;
use super::{NodeId, NodeKind, UiTree};

/// Topmost, deepest visible node under (x, y): reverse paint order.
fn hit_test(arena: &Arena, root: NodeId, x: i32, y: i32) -> Option<NodeId> {
    let n = arena.node(root);
    if !n.visible {
        return None;
    }
    // What a scroll container holds is only there inside it.
    if n.kind == NodeKind::Scroll && !n.abs_rect.contains(x, y) {
        return None;
    }
    for &c in n.children.iter().rev() {
        if let Some(h) = hit_test(arena, c, x, y) {
            return Some(h);
        }
    }
    n.abs_rect.contains(x, y).then_some(root)
}

impl UiTree {
    /// Topmost, deepest visible node under (x, y).
    pub fn hit_test(&self, x: i32, y: i32) -> Option<NodeId> {
        hit_test(&self.arena, self.root, x, y)
    }

    /// The node that gets the pointer at (x, y): the deepest node there, or the
    /// closest interactive one above it. So a click on a label inside a button
    /// is a click on the button, as in a browser.
    fn interactive_at(&self, x: i32, y: i32) -> Option<NodeId> {
        let mut current = self.hit_test(x, y);
        while let Some(id) = current {
            let node = self.arena.node(id);
            if node.interactive {
                return Some(id);
            }
            current = node.parent;
        }
        None
    }

    fn damage_node(&mut self, id: NodeId) {
        let r = self.arena.node(id).abs_rect;
        self.damage.add(r);
    }

    fn set_hover(&mut self, new: Option<NodeId>) {
        if self.hover == new {
            return;
        }
        for id in [self.hover, new].into_iter().flatten() {
            self.damage_node(id);
        }
        self.hover = new;
    }

    fn set_active(&mut self, new: Option<NodeId>) {
        if self.active == new {
            return;
        }
        for id in [self.active, new].into_iter().flatten() {
            self.damage_node(id);
        }
        self.active = new;
    }

    pub fn cursor_moved(&mut self, x: i32, y: i32) {
        self.cursor = Some((x, y));
        let h = self.interactive_at(x, y);
        self.set_hover(h);
    }

    pub fn cursor_left(&mut self) {
        self.cursor = None;
        self.set_hover(None);
    }

    pub fn press(&mut self) {
        if let Some((x, y)) = self.cursor {
            let h = self.interactive_at(x, y);
            self.set_active(h);
        }
    }

    /// End a press. Returns the clicked node when the pointer is released on
    /// the same node it was pressed on.
    pub fn release(&mut self) -> Option<NodeId> {
        let pressed = self.active;
        self.set_active(None);
        let under = self.cursor.and_then(|(x, y)| self.interactive_at(x, y));
        pressed.filter(|&p| under == Some(p))
    }

    /// Re-run hit-testing at the last cursor position (after layout moved
    /// things under a stationary pointer).
    pub(super) fn refresh_hover(&mut self) {
        if let Some((x, y)) = self.cursor {
            let h = self.interactive_at(x, y);
            self.set_hover(h);
        }
    }

    /// Forget hover/active state pointing at a node about to disappear.
    pub(super) fn forget(&mut self, id: NodeId) {
        if self.focus == Some(id) {
            self.focus = None;
        }
        if self.hover == Some(id) {
            self.hover = None;
        }
        if self.active == Some(id) {
            self.active = None;
        }
    }

    pub(super) fn forget_subtree(&mut self, id: NodeId) {
        let mut stack = vec![id];
        while let Some(id) = stack.pop() {
            self.forget(id);
            stack.extend(self.arena.node(id).children.iter().copied());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{IRect, NodeSpec};
    use super::*;

    fn add(a: &mut Arena, p: Option<NodeId>, r: IRect) -> NodeId {
        let id = a.add(p, NodeSpec::default());
        a.node_mut(id).abs_rect = r;
        id
    }

    #[test]
    fn topmost_sibling_wins() {
        let mut a = Arena::new();
        let root = add(&mut a, None, IRect::new(0, 0, 100, 100));
        let first = add(&mut a, Some(root), IRect::new(10, 10, 60, 60));
        let second = add(&mut a, Some(root), IRect::new(40, 40, 90, 90));
        assert_eq!(hit_test(&a, root, 20, 20), Some(first));
        assert_eq!(hit_test(&a, root, 50, 50), Some(second)); // overlap: later = on top
        assert_eq!(hit_test(&a, root, 95, 95), Some(root));
        assert_eq!(hit_test(&a, root, 100, 100), None);
    }

    #[test]
    fn deepest_child_wins() {
        let mut a = Arena::new();
        let root = add(&mut a, None, IRect::new(0, 0, 100, 100));
        let mid = add(&mut a, Some(root), IRect::new(10, 10, 80, 80));
        let leaf = add(&mut a, Some(mid), IRect::new(20, 20, 40, 40));
        assert_eq!(hit_test(&a, root, 25, 25), Some(leaf));
        assert_eq!(hit_test(&a, root, 70, 70), Some(mid));
    }
}
