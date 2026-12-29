//! Taffy bridge: compute layout, derive absolute pixel rects, and damage
//! whatever moved.

use taffy::prelude::*;

use super::{IRect, UiTree};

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
            // Text breaks its lines for the width the node ended up with. That is the
            // width before rounding, which its height was measured for: a fraction
            // less could break one more line than there is room for.
            let exact = *self.arena.taffy.unrounded_layout(self.arena.node(id).taffy);
            if let Some(block) = self.arena.node_mut(id).text.as_mut() {
                let inset_x = l.padding.left + l.border.left;
                let inset_y = l.padding.top + l.border.top;
                let width = exact.content_box_width();
                block.fit(width.max(0.0), (inset_x, inset_y));
            }
            let old = self.arena.node(id).abs_rect;
            if old != rect {
                self.damage.add(old);
                self.damage.add(rect);
                self.arena.node_mut(id).abs_rect = rect;
            }
            // A scroll container moves what is inside it, and stops moving it once
            // the last of its contents is showing.
            let mut inside_y = ay;
            if self.arena.node(id).kind.scrolls() {
                let mut bottom = 0.0f32;
                for &c in &self.arena.node(id).children {
                    let child = self
                        .arena
                        .taffy
                        .layout(self.arena.node(c).taffy)
                        .expect("layout");
                    bottom = bottom.max(child.location.y + child.size.height);
                }
                bottom += l.padding.bottom + l.border.bottom;
                let node = self.arena.node_mut(id);
                // Asked of the last layout, before the contents changed.
                let follows = node.follows_end();
                node.scroll_max = (bottom - l.size.height).max(0.0).round() as i32;
                node.scroll = if follows {
                    node.scroll_max
                } else {
                    node.scroll.clamp(0, node.scroll_max)
                };
                inside_y -= node.scroll as f32;
            }
            for &c in &self.arena.node(id).children {
                stack.push((c, ax, inside_y));
            }
        }
        self.refresh_hover();
        true
    }
}
