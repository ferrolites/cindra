//! Painter: render the window in horizontal strips of `BAND_H` rows
//! into one small pixmap, and copy only the damaged region into the
//! softbuffer buffer (which is the persistent frame store).

use std::ops::Range;

use parley::PositionedLayoutItem;
use vello_cpu::kurbo::{Affine, Rect, RoundedRect, Shape, Stroke};
use vello_cpu::peniko::Color;
use vello_cpu::{Glyph, Pixmap, RenderContext, Resources};

use crate::ui::{IRect, NodeId, NodeKind, TextPaint, UiTree};

pub const BAND_H: i32 = 64;

/// Indices of the bands that intersect `damage` in a window `window_h` tall.
pub fn band_range(damage: &IRect, window_h: i32) -> Range<i32> {
    let y0 = damage.y0.max(0);
    let y1 = damage.y1.min(window_h);
    if y1 <= y0 {
        return 0..0;
    }
    (y0 / BAND_H)..((y1 - 1) / BAND_H + 1)
}

pub struct Painter {
    w: u16,
    ctx: RenderContext,
    pixmap: Pixmap,
    order: Vec<NodeId>,
    scale: f32,
}

impl Painter {
    pub fn new(w: u16) -> Self {
        Self {
            w,
            ctx: RenderContext::new(w, BAND_H as u16),
            pixmap: Pixmap::new(w, BAND_H as u16),
            order: Vec::new(),
            scale: 1.0,
        }
    }

    pub fn width(&self) -> u16 {
        self.w
    }

    /// Sets how many pixels of the buffer one pixel of the tree covers.
    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale;
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Repaint `damage`, in buffer pixels and clipped to the window, into `buf`.
    /// Returns the number of bands rendered.
    pub fn paint(
        &mut self,
        ui: &UiTree,
        resources: &mut Resources,
        buf: &mut [u32],
        stride: usize,
        damage: IRect,
    ) -> u32 {
        ui.paint_order(&mut self.order);
        let w = self.w as i32;
        let cols = damage.x0.max(0)..damage.x1.min(w);
        let mut bands = 0;

        // Bands are in buffer pixels; the tree is drawn through the scale.
        let height = (ui.size().1 as f32 * self.scale).ceil() as i32;
        for b in band_range(&damage, height.min(damage.y1)) {
            let band_y = b * BAND_H;
            let band = IRect::new(0, band_y, w, band_y + BAND_H).scaled(self.scale.recip());

            self.ctx.reset();
            self.ctx.set_transform(
                Affine::translate((0.0, -(band_y as f64))) * Affine::scale(f64::from(self.scale)),
            );
            self.ctx.set_paint(Color::from_rgb8(0, 0, 0));
            self.ctx.fill_rect(&Rect::new(
                0.0,
                f64::from(band.y0),
                f64::from(band.x1),
                f64::from(band.y1),
            ));

            for &id in &self.order {
                let n = ui.node(id);
                if !n.abs_rect.intersects(&band) {
                    continue;
                }
                let rc = &n.abs_rect;
                // Inside a scroll container, only what is within it shows.
                let clip = scroll_clip(ui, id);
                if clip.is_some_and(|clip| !clip.intersects(rc)) {
                    continue;
                }
                if let Some(clip) = clip {
                    self.ctx.push_clip_rect(&Rect::new(
                        clip.x0 as f64,
                        clip.y0 as f64,
                        clip.x1 as f64,
                        clip.y1 as f64,
                    ));
                }
                if n.paint.fill {
                    let [r, g, b8] = node_color(ui, id);
                    self.ctx.set_paint(Color::from_rgb8(r, g, b8));
                    if n.paint.radius > 0.0 {
                        let rr = RoundedRect::new(
                            rc.x0 as f64,
                            rc.y0 as f64,
                            rc.x1 as f64,
                            rc.y1 as f64,
                            n.paint.radius,
                        );
                        self.ctx.fill_path(&rr.to_path(0.1));
                    } else {
                        self.ctx.fill_rect(&Rect::new(
                            rc.x0 as f64,
                            rc.y0 as f64,
                            rc.x1 as f64,
                            rc.y1 as f64,
                        ));
                    }
                }
                if n.paint.border_width > 0.0 {
                    // A stroke is centred on its path, so the path is inset by half.
                    let width = n.paint.border_width;
                    let half = width / 2.0;
                    let path = RoundedRect::new(
                        rc.x0 as f64 + half,
                        rc.y0 as f64 + half,
                        rc.x1 as f64 - half,
                        rc.y1 as f64 - half,
                        (n.paint.radius - half).max(0.0),
                    );
                    let [r, g, b8] = n.paint.border;
                    self.ctx.set_paint(Color::from_rgb8(r, g, b8));
                    self.ctx.set_stroke(Stroke::new(width));
                    self.ctx.stroke_path(&path.to_path(0.1));
                }
                if let Some(text) = ui.text_paint(id) {
                    self.ctx.push_clip_rect(&Rect::new(
                        rc.x0 as f64,
                        rc.y0 as f64,
                        rc.x1 as f64,
                        rc.y1 as f64,
                    ));
                    draw_text(&mut self.ctx, resources, &text, rc);
                    self.ctx.pop_clip();
                }
                if clip.is_some() {
                    self.ctx.pop_clip();
                }
            }
            self.ctx.flush();
            self.ctx.render(&mut self.pixmap, resources);
            bands += 1;

            // Copy only the damaged rows/columns of this band.
            let data = self.pixmap.data();
            let row0 = damage.y0.max(band_y);
            let row1 = damage.y1.min(band_y + BAND_H);
            for y in row0..row1 {
                let src = (y - band_y) as usize * self.w as usize;
                let dst = y as usize * stride;
                let (c0, c1) = (cols.start as usize, cols.end as usize);
                for (d, p) in buf[dst + c0..dst + c1]
                    .iter_mut()
                    .zip(&data[src + c0..src + c1])
                {
                    *d = ((p.r as u32) << 16) | ((p.g as u32) << 8) | (p.b as u32);
                }
            }
        }
        bands
    }
}

/// The area a node is cut to by the scroll containers above it, if any.
fn scroll_clip(ui: &UiTree, id: NodeId) -> Option<IRect> {
    let mut clip: Option<IRect> = None;
    let mut current = ui.node(id).parent;
    while let Some(parent) = current {
        let node = ui.node(parent);
        if node.kind == NodeKind::Scroll {
            clip = match clip {
                Some(so_far) => Some(so_far.intersect(&node.abs_rect).unwrap_or_default()),
                None => Some(node.abs_rect),
            };
        }
        current = node.parent;
    }
    clip
}

/// Draws a node's text, starting inside its box. The caller clips it to the box.
fn draw_text(
    ctx: &mut RenderContext,
    resources: &mut Resources,
    text: &TextPaint<'_>,
    rect: &IRect,
) {
    let dx = rect.x0 as f32 + text.origin.0;
    let dy = rect.y0 as f32 + text.origin.1;
    let area = |[x0, y0, x1, y1]: [f32; 4]| {
        Rect::new(
            f64::from(dx + x0),
            f64::from(dy + y0),
            f64::from(dx + x1),
            f64::from(dy + y1),
        )
    };

    ctx.set_paint(Color::from_rgb8(0x1d, 0x4e, 0x89));
    for &selected in &text.selection {
        ctx.fill_rect(&area(selected));
    }
    let [r, g, b] = text.color;
    ctx.set_paint(Color::from_rgb8(r, g, b));
    if let Some(caret) = text.caret {
        ctx.fill_rect(&area(caret));
    }

    for line in text.layout.lines() {
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(run) = item else {
                continue;
            };
            let glyphs = run.positioned_glyphs().map(|glyph| Glyph {
                id: glyph.id,
                x: glyph.x + dx,
                y: glyph.y + dy,
            });
            // A glyph that fails to draw is skipped; the rest of the text still shows.
            let _ = ctx
                .glyph_run(resources, run.run().font())
                .font_size(run.run().font_size())
                .hint(true)
                .fill_glyphs(glyphs);
        }
    }
}

fn node_color(ui: &UiTree, id: NodeId) -> [u8; 3] {
    let n = ui.node(id);
    if ui.active() == Some(id) && ui.hover() == Some(id) {
        n.paint.active
    } else if ui.hover() == Some(id) {
        n.paint.hover
    } else {
        n.paint.base
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn band_selection() {
        // Within one band.
        assert_eq!(band_range(&IRect::new(0, 10, 50, 20), 1080), 0..1);
        // Exactly one band: y1 on the boundary does not spill into the next.
        assert_eq!(band_range(&IRect::new(0, 0, 50, 64), 1080), 0..1);
        assert_eq!(band_range(&IRect::new(0, 0, 50, 65), 1080), 0..2);
        // Straddling a boundary.
        assert_eq!(band_range(&IRect::new(0, 60, 50, 130), 1080), 0..3);
        // Last partial band (1080 = 16*64 + 56).
        assert_eq!(band_range(&IRect::new(0, 1000, 50, 1080), 1080), 15..17);
        // Clipped to the window; empty/offscreen gives nothing.
        assert_eq!(band_range(&IRect::new(0, 1070, 50, 2000), 1080), 16..17);
        assert_eq!(band_range(&IRect::new(0, 2000, 50, 2100), 1080), 0..0);
        // Full window.
        assert_eq!(band_range(&IRect::new(0, 0, 1920, 1080), 1080), 0..17);
    }
}
