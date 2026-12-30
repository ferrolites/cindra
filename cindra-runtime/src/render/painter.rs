//! Painter: render the window in horizontal strips of `BAND_H` rows
//! into one small pixmap, and copy only the damaged region into the
//! softbuffer buffer (which is the persistent frame store).

use std::ops::Range;

use parley::{Line, PositionedLayoutItem};
use vello_cpu::kurbo::{Affine, Rect, RoundedRect, Shape, Stroke};
use vello_cpu::peniko::{BlendMode, Color, Compose, Mix};
use vello_cpu::{Glyph, Pixmap, RenderContext, Resources};

use crate::ui::{Drawing, IRect, Ink, NodeId, NodeKind, Op, TextPaint, UiTree};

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
    layered: bool,
}

impl Painter {
    pub fn new(w: u16) -> Self {
        Self {
            w,
            ctx: RenderContext::new(w, BAND_H as u16),
            pixmap: Pixmap::new(w, BAND_H as u16),
            order: Vec::new(),
            scale: 1.0,
            layered: false,
        }
    }

    pub fn width(&self) -> u16 {
        self.w
    }

    /// Sets how many pixels of the buffer one pixel of the tree covers.
    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale;
    }

    /// Paints for a GPU to lay over its own drawing: a `<canvas gpu>` becomes a
    /// see-through hole, and the pixels are `0xAARRGGBB` with the colours already
    /// multiplied by the alpha. Off, they are `0x00RRGGBB`.
    pub fn set_layered(&mut self, layered: bool) {
        self.layered = layered;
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
                if self.layered && n.kind == NodeKind::GpuCanvas {
                    let hole = RoundedRect::new(
                        rc.x0 as f64,
                        rc.y0 as f64,
                        rc.x1 as f64,
                        rc.y1 as f64,
                        n.paint.radius,
                    );
                    let normal = self.ctx.blend_mode();
                    self.ctx
                        .set_blend_mode(BlendMode::new(Mix::Normal, Compose::DestOut));
                    self.ctx.set_paint(Color::BLACK);
                    self.ctx.fill_path(&hole.to_path(0.1));
                    self.ctx.set_blend_mode(normal);
                } else if n.paint.fill {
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
                if let Some(drawing) = ui.drawing(id) {
                    self.ctx.push_clip_rect(&Rect::new(
                        rc.x0 as f64,
                        rc.y0 as f64,
                        rc.x1 as f64,
                        rc.y1 as f64,
                    ));
                    let outer = *self.ctx.transform();
                    let corner = Affine::translate((rc.x0 as f64, rc.y0 as f64));
                    self.ctx.set_transform(outer * corner);
                    let rows = (f64::from(band.y0 - rc.y0), f64::from(band.y1 - rc.y0));
                    draw_canvas(&mut self.ctx, resources, drawing, rows);
                    self.ctx.set_transform(outer);
                    self.ctx.pop_clip();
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
                    let alpha = if self.layered { p.a as u32 } else { 0 };
                    *d = (alpha << 24) | ((p.r as u32) << 16) | ((p.g as u32) << 8) | (p.b as u32);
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
        if node.kind.scrolls() {
            clip = match clip {
                Some(so_far) => Some(so_far.intersect(&node.abs_rect).unwrap_or_default()),
                None => Some(node.abs_rect),
            };
        }
        current = node.parent;
    }
    clip
}

/// Replays what the app drew, from the canvas's corner, leaving out what is outside
/// `rows` of it.
fn draw_canvas(
    ctx: &mut RenderContext,
    resources: &mut Resources,
    drawing: &Drawing,
    rows: (f64, f64),
) {
    let paint = |color: crate::ui::Color| {
        let [r, g, b] = color.rgb;
        Color::from_rgba8(r, g, b, color.alpha)
    };
    let mut texts = drawing.texts();
    for op in &drawing.canvas().ops {
        let (top, bottom) = op.rows();
        if bottom < rows.0 || top > rows.1 {
            continue;
        }
        match op {
            Op::Rect { rect, color } => {
                ctx.set_paint(paint(*color));
                ctx.fill_rect(rect);
            }
            Op::Fill { path, color, .. } => {
                ctx.set_paint(paint(*color));
                ctx.fill_path(path);
            }
            Op::Stroke {
                path, width, color, ..
            } => {
                ctx.set_paint(paint(*color));
                ctx.set_stroke(Stroke::new(*width));
                ctx.stroke_path(path);
            }
            Op::Text { at, color, .. } => {
                let (text, left) = texts.next().expect("one for each text");
                draw_glyphs(ctx, resources, &text, paint(*color), at.0 - left, at.1);
            }
        }
    }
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
    let color = Color::from_rgb8(r, g, b);
    if let Some(caret) = text.caret {
        ctx.set_paint(color);
        ctx.fill_rect(&area(caret));
    }
    draw_glyphs(ctx, resources, text, color, dx, dy);
}

/// How strongly the background of code shows, which is in the colour of the text so
/// that it suits a light and a dark element.
const CODE_BACKGROUND: f32 = 0.14;
/// How far that background reaches past the text on both sides, in pixels.
const CODE_REACH: f32 = 2.0;
const CODE_RADIUS: f64 = 3.0;

/// The background of each stretch of code in a line. One stretch may be several runs,
/// as when a character comes from another font, and must not show a seam.
fn draw_code_background(
    ctx: &mut RenderContext,
    line: &Line<'_, Ink>,
    color: Color,
    dx: f32,
    dy: f32,
) {
    let mut fill = |[x0, y0, x1, y1]: [f32; 4]| {
        let area = RoundedRect::new(
            f64::from(dx + x0 - CODE_REACH),
            f64::from(dy + y0),
            f64::from(dx + x1 + CODE_REACH),
            f64::from(dy + y1),
            CODE_RADIUS,
        );
        ctx.set_paint(color.multiply_alpha(CODE_BACKGROUND));
        ctx.fill_path(&area.to_path(0.1));
    };
    let mut open: Option<[f32; 4]> = None;
    for item in line.items() {
        let run = match item {
            PositionedLayoutItem::GlyphRun(run) if run.style().brush.code => run,
            _ => {
                open.take().into_iter().for_each(&mut fill);
                continue;
            }
        };
        let metrics = run.run().font_metrics();
        let (x0, x1) = (run.offset(), run.offset() + run.advance());
        let (y0, y1) = (
            run.baseline() - metrics.ascent,
            run.baseline() + metrics.descent,
        );
        open = Some(match open {
            Some([left, top, right, bottom]) => {
                [left.min(x0), top.min(y0), right.max(x1), bottom.max(y1)]
            }
            None => [x0, y0, x1, y1],
        });
    }
    open.into_iter().for_each(fill);
}

/// Draws shaped text with its corner at `(dx, dy)`. Glyphs are in `color` unless
/// their ink has one.
fn draw_glyphs(
    ctx: &mut RenderContext,
    resources: &mut Resources,
    text: &TextPaint<'_>,
    color: Color,
    dx: f32,
    dy: f32,
) {
    for line in text.layout.lines() {
        draw_code_background(ctx, &line, color, dx, dy);
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(run) = item else {
                continue;
            };
            let own = run.style().brush.color;
            let color = own.map_or(color, |own| {
                let [r, g, b] = own.rgb;
                Color::from_rgba8(r, g, b, own.alpha)
            });
            ctx.set_paint(color);
            let glyphs = run.positioned_glyphs().map(|glyph| Glyph {
                id: glyph.id,
                x: glyph.x + dx,
                y: glyph.y + dy,
            });
            // A glyph that fails to draw is skipped; the rest of the text still shows.
            // Which variant of a variable font this is. Most fonts have none.
            let coords: Vec<i16> = run
                .run()
                .normalized_coords()
                .iter()
                .map(|coord| coord.to_bits())
                .collect();
            let mut builder = ctx
                .glyph_run(resources, run.run().font())
                .font_size(run.run().font_size())
                .normalized_coords(&coords)
                .hint(true);
            // For a font that has no italic of its own.
            if let Some(degrees) = run.run().synthesis().skew() {
                let slant = f64::from(degrees).to_radians().tan();
                builder = builder.glyph_transform(Affine::skew(slant, 0.0));
            }
            let _ = builder.fill_glyphs(glyphs);

            if let Some(strike) = &run.style().strikethrough {
                let metrics = run.run().font_metrics();
                let middle = strike.offset.unwrap_or(metrics.strikethrough_offset);
                let height = strike.size.unwrap_or(metrics.strikethrough_size).max(1.0);
                let x = f64::from(dx + run.offset());
                let y = f64::from(dy + run.baseline() - middle);
                ctx.fill_rect(&Rect::new(
                    x,
                    y,
                    x + f64::from(run.advance()),
                    y + f64::from(height),
                ));
            }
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
    use crate::ui::{NodeSpec, PaintStyle};

    /// A red window with a rounded GPU canvas, and a green box over part of it.
    fn with_gpu_canvas(layered: bool) -> Vec<u32> {
        let sized = |width, height| taffy::Style {
            size: taffy::Size {
                width: taffy::style_helpers::length(width),
                height: taffy::style_helpers::length(height),
            },
            flex_shrink: 0.0,
            ..taffy::Style::default()
        };
        let flat = |color, radius| PaintStyle::flat(color, radius);
        let mut ui = UiTree::new(
            NodeSpec {
                paint: flat([255, 0, 0], 0.0),
                ..NodeSpec::default()
            },
            (100, 100),
        );
        let canvas = NodeSpec {
            kind: NodeKind::GpuCanvas,
            style: sized(60.0, 80.0),
            paint: flat([0, 0, 255], 20.0),
            ..NodeSpec::default()
        };
        let mut above = NodeSpec {
            style: sized(20.0, 20.0),
            paint: flat([0, 255, 0], 0.0),
            ..NodeSpec::default()
        };
        above.style.margin.left = taffy::style_helpers::length(-40.0);
        above.style.margin.top = taffy::style_helpers::length(30.0);
        ui.add(ui.root(), canvas);
        ui.add(ui.root(), above);
        ui.run_layout();

        let mut painter = Painter::new(100);
        painter.set_layered(layered);
        let mut pixels = vec![0; 100 * 100];
        let window = IRect::new(0, 0, 100, 100);
        painter.paint(&ui, &mut Resources::new(), &mut pixels, 100, window);
        pixels
    }

    #[test]
    fn a_gpu_canvas_is_a_hole_only_when_layered() {
        let at = |pixels: &[u32], x: usize, y: usize| pixels[y * 100 + x];

        let layered = with_gpu_canvas(true);
        assert_eq!(at(&layered, 80, 10), 0xffff0000, "beside it: solid");
        assert_eq!(at(&layered, 50, 40), 0, "in it: see-through, no colour");
        assert_eq!(at(&layered, 50, 70), 0, "in the next band too");
        assert_eq!(at(&layered, 0, 0), 0xffff0000, "outside its round corner");
        assert_eq!(at(&layered, 30, 40), 0xff00ff00, "what is above covers it");

        let plain = with_gpu_canvas(false);
        assert_eq!(at(&plain, 80, 10), 0x00ff0000);
        assert_eq!(at(&plain, 50, 40), 0x000000ff, "its own background");
    }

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
