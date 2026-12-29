//! Keeps scroll positions, focus, carets and typed text across a new module.
//!
//! Nodes are matched by key and order of appearance. A node without an `id` is keyed
//! by its position in the file.

use std::collections::{HashMap, HashSet};

use cindra_ir::{NodeKey, NodeKind};

use crate::ui::{InputMemory, NodeId, UiTree};

/// Which node: its key, and which one of that key.
type Place = (NodeKey, usize);

pub(super) struct Retained {
    scrolls: Vec<(Place, i32)>,
    inputs: Vec<(Place, InputMemory)>,
    focus: Option<Place>,
    cursor: Option<(i32, i32)>,
}

/// Every node on screen with its place, in document order.
fn places(tree: &UiTree) -> Vec<(Place, NodeId)> {
    let mut order = Vec::new();
    tree.paint_order(&mut order);
    let mut seen: HashMap<NodeKey, usize> = HashMap::new();
    order
        .into_iter()
        .map(|id| {
            let key = tree.node(id).key;
            let count = seen.entry(key).or_default();
            let place = (key, *count);
            *count += 1;
            (place, id)
        })
        .collect()
}

impl Retained {
    /// Takes what is worth keeping out of a tree that is about to be dropped.
    /// `modelled` are the inputs whose string comes from the app.
    pub fn take(tree: &mut UiTree, modelled: &HashSet<NodeId>) -> Self {
        let mut retained = Retained {
            scrolls: Vec::new(),
            inputs: Vec::new(),
            focus: None,
            cursor: tree.cursor(),
        };
        for (place, id) in places(tree) {
            if tree.focus() == Some(id) {
                retained.focus = Some(place);
            }
            // Where a new container starts needs no keeping: a plain one at the top,
            // and one that sticks to its end there, however long it now is.
            let node = tree.node(id);
            let as_new = match node.kind {
                NodeKind::StickyScroll => node.follows_end(),
                _ => node.scroll == 0,
            };
            if !as_new {
                retained.scrolls.push((place, tree.scroll(id)));
            }
            if let Some(memory) = tree.take_input(id, modelled.contains(&id)) {
                retained.inputs.push((place, memory));
            }
        }
        retained
    }

    /// Puts it back into the new tree, which has been laid out.
    pub fn restore(self, tree: &mut UiTree) {
        let now: HashMap<Place, NodeId> = places(tree).into_iter().collect();
        for (place, memory) in self.inputs {
            if let Some(&id) = now.get(&place) {
                tree.put_input(id, memory);
            }
        }
        for (place, offset) in self.scrolls {
            if let Some(&id) = now.get(&place) {
                tree.set_scroll(id, offset);
            }
        }
        if let Some(&id) = self.focus.and_then(|place| now.get(&place)) {
            tree.set_focus(Some(id));
        }
        if let Some((x, y)) = self.cursor {
            tree.cursor_moved(x, y);
        }
    }
}
