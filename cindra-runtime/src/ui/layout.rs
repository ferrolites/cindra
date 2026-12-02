//! Taffy bridge: compute layout, derive absolute pixel rects, and damage
//! whatever moved.

use taffy::prelude::*;

use super::IRect;
use super::UiTree;

impl UiTree {
    /// Run Taffy only if the layout is dirty. Returns true if it ran.
    pub fn run_layout(&mut self) -> bool {
        if !self.layout_dirty {
            return false;
        }
        self.layout_dirty = false;
        self.stats.layouts += 1;

        let root_t = self.arena.node(self.root).taffy;
        let space = Size {
            width: AvailableSpace::Definite(self.size.0 as f32),
            height: AvailableSpace::Definite(self.size.1 as f32),
        };
        self.arena
            .compute_layout(root_t, space, self.text_system.as_mut());

        // Walk the tree with absolute (float) origins; round edges, not sizes.
        let mut stack = vec![(self.root, 0.0f32, 0.0f32)];
        while let Some((id, px, py)) = stack.pop() {
            let l = *self
                .arena
                .taffy
                .layout(self.arena.node(id).taffy)
                .expect("layout");
            let ax = px + l.location.x;
            let ay = py + l.location.y;
            let rect = IRect::new(
                ax.round() as i32,
                ay.round() as i32,
                (ax + l.size.width).round() as i32,
                (ay + l.size.height).round() as i32,
            );
            // Text breaks its lines for the width the node ended up with.
            if let Some(block) = self.arena.node_mut(id).text.as_mut() {
                let inset_x = l.padding.left + l.border.left;
                let inset_y = l.padding.top + l.border.top;
                let width = l.size.width - inset_x - l.padding.right - l.border.right;
                block.fit(width.max(0.0), (inset_x, inset_y));
            }
            let old = self.arena.node(id).abs_rect;
            if old != rect {
                self.damage.add(old);
                self.damage.add(rect);
                self.arena.node_mut(id).abs_rect = rect;
            }
            for &c in &self.arena.node(id).children {
                stack.push((c, ax, ay));
            }
        }
        self.refresh_hover();
        true
    }
}
