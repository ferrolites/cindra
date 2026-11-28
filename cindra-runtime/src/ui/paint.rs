//! Banded painter: render the window in horizontal strips of `BAND_H` rows
//! into one small pixmap, and copy only the damaged region into the
//! softbuffer buffer (which is the persistent frame store).

use std::ops::Range;

use vello_cpu::kurbo::{Affine, Rect, RoundedRect, Shape};
use vello_cpu::peniko::Color;
use vello_cpu::{Pixmap, RenderContext, Resources};

use super::{IRect, NodeId, UiCore};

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
}

impl Painter {
    pub fn new(w: u16) -> Self {
        Self {
            w,
            ctx: RenderContext::new(w, BAND_H as u16),
            pixmap: Pixmap::new(w, BAND_H as u16),
            order: Vec::new(),
        }
    }

    pub fn width(&self) -> u16 {
        self.w
    }

    /// Repaint `damage` (already clipped to the window) into `buf`.
    /// Returns the number of bands rendered.
    pub fn paint(
        &mut self,
        ui: &UiCore,
        resources: &mut Resources,
        buf: &mut [u32],
        stride: usize,
        damage: IRect,
    ) -> u32 {
        ui.arena.paint_order(ui.root, &mut self.order);
        let w = self.w as i32;
        let cols = damage.x0.max(0)..damage.x1.min(w);
        let mut bands = 0;

        for b in band_range(&damage, ui.size.1 as i32) {
            let band_y = b * BAND_H;
            let band = IRect::new(0, band_y, w, band_y + BAND_H);

            self.ctx.reset();
            self.ctx
                .set_transform(Affine::translate((0.0, -(band_y as f64))));
            self.ctx.set_paint(Color::from_rgb8(0, 0, 0));
            self.ctx.fill_rect(&Rect::new(
                0.0,
                band_y as f64,
                w as f64,
                (band_y + BAND_H) as f64,
            ));

            for &id in &self.order {
                let n = ui.arena.node(id);
                if !n.abs_rect.intersects(&band) {
                    continue;
                }
                let [r, g, b8] = node_color(ui, id);
                self.ctx.set_paint(Color::from_rgb8(r, g, b8));
                let rc = &n.abs_rect;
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

fn node_color(ui: &UiCore, id: NodeId) -> [u8; 3] {
    let n = ui.arena.node(id);
    if ui.active == Some(id) && ui.hover == Some(id) {
        n.paint.active
    } else if ui.hover == Some(id) {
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
