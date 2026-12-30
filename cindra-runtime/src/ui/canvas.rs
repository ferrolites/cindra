//! What an app draws in a `<canvas>`.
//!
//! A [`Canvas`] records shapes instead of painting them. The painter works in
//! strips and may repaint part of a window many times, and replaying a list needs
//! no call into the app. Two lists can also be compared, so a drawing that comes
//! out the same repaints nothing.

use taffy::{AvailableSpace, Size};
use vello_cpu::kurbo::{self, BezPath, Rect, RoundedRect, Shape};

use super::text::{TextBlock, TextPaint, TextStyle, TextSystem};

/// How far a curve may be from its true shape, in pixels.
const TOLERANCE: f64 = 0.1;

/// Furthest a coordinate may be from the canvas's corner. Anything past this is
/// far outside any window.
const MAX_COORDINATE: f64 = 1_000_000.0;

/// A colour, which may be see-through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    pub(crate) rgb: [u8; 3],
    pub(crate) alpha: u8,
}

impl Color {
    pub const WHITE: Color = Color::rgb(255, 255, 255);
    pub const BLACK: Color = Color::rgb(0, 0, 0);

    /// A solid colour from red, green and blue.
    pub const fn rgb(red: u8, green: u8, blue: u8) -> Self {
        Self {
            rgb: [red, green, blue],
            alpha: 255,
        }
    }

    /// A solid colour written as in CSS: `Color::hex(0x2563eb)` is `#2563eb`.
    pub const fn hex(rgb: u32) -> Self {
        Self::rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
    }

    /// The same colour with this opacity: 0.0 is invisible and 1.0 is solid.
    pub fn alpha(self, opacity: f32) -> Self {
        Self {
            alpha: (opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
            ..self
        }
    }
}

/// Which part of a text is at the point it is drawn at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Anchor {
    #[default]
    Start,
    Middle,
    End,
}

/// An outline of lines and curves, for [`Canvas::fill`] and [`Canvas::stroke`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path(BezPath);

impl Path {
    /// An empty path. Start it with [`move_to`](Self::move_to).
    pub fn new() -> Self {
        Self::default()
    }

    /// A circle around `(x, y)`. Empty if it is too big or far away to draw.
    pub fn circle(x: f32, y: f32, radius: f32) -> Self {
        // Checked first, since a curve takes more pieces the bigger it is.
        if !drawable(rect(x - radius, y - radius, 2.0 * radius, 2.0 * radius)) {
            return Self::new();
        }
        Self(kurbo::Circle::new(point(x, y), f64::from(radius.abs())).to_path(TOLERANCE))
    }

    /// A rectangle with its corners rounded.
    pub fn rounded_rect(x: f32, y: f32, width: f32, height: f32, radius: f32) -> Self {
        let rect = rect(x, y, width, height);
        if !drawable(rect) || !radius.is_finite() {
            return Self::new();
        }
        Self(RoundedRect::from_rect(rect, f64::from(radius)).to_path(TOLERANCE))
    }

    /// `BezPath::is_empty` is no use for this: it also says so of a path that has
    /// only its first point.
    fn started(&self) -> bool {
        !self.0.elements().is_empty()
    }

    /// The path's top and bottom, or `None` if it has nothing that can be drawn.
    fn rows(&self) -> Option<(f64, f64)> {
        let bounds = self.0.control_box();
        // The box ignores points that are not numbers, so they are looked for too.
        let good = !self.0.is_empty() && self.0.is_finite() && drawable(bounds);
        good.then_some((bounds.y0, bounds.y1))
    }

    /// Starts a new outline at a point.
    pub fn move_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.0.move_to(point(x, y));
        self
    }

    /// Adds a straight line. The first line of a path starts it instead.
    pub fn line_to(&mut self, x: f32, y: f32) -> &mut Self {
        if !self.started() {
            return self.move_to(x, y);
        }
        self.0.line_to(point(x, y));
        self
    }

    /// Adds a curve to `(x, y)`, pulled towards two control points. It is left out
    /// if the path has not been started.
    pub fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) -> &mut Self {
        if self.started() {
            self.0.curve_to(point(x1, y1), point(x2, y2), point(x, y));
        }
        self
    }

    /// Joins the end of the outline to its start.
    pub fn close(&mut self) -> &mut Self {
        if self.started() {
            self.0.close_path();
        }
        self
    }
}

/// One recorded shape.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Op {
    Rect {
        rect: Rect,
        color: Color,
    },
    Fill {
        path: BezPath,
        /// The path's top and bottom.
        bounds: (f64, f64),
        color: Color,
    },
    Stroke {
        path: BezPath,
        /// The path's top and bottom.
        bounds: (f64, f64),
        width: f64,
        color: Color,
    },
    Text {
        text: String,
        at: (f32, f32),
        size: f32,
        color: Color,
        anchor: Anchor,
    },
}

impl Op {
    /// The rows it can touch, from top to bottom, with room for smooth edges. Text
    /// says every row, since its height is not known until it is shaped.
    pub(crate) fn rows(&self) -> (f64, f64) {
        let (top, bottom, reach) = match self {
            Op::Rect { rect, .. } => (rect.y0, rect.y1, 0.0),
            Op::Fill { bounds, .. } => (bounds.0, bounds.1, 0.0),
            // A sharp corner sticks out by up to the miter limit, which is 4.
            Op::Stroke { bounds, width, .. } => (bounds.0, bounds.1, width * 4.0),
            Op::Text { .. } => return (f64::NEG_INFINITY, f64::INFINITY),
        };
        (top - reach - 1.0, bottom + reach + 1.0)
    }
}

/// Where an app draws, given to the function that draws a `<canvas>`.
///
/// Positions are logical pixels from the canvas's top-left corner, and later
/// shapes cover earlier ones. What falls outside the canvas is cut off. It starts
/// empty each time, showing the element's background.
///
/// A shape with a position that is not a number, such as the result of `0.0 / 0.0`,
/// is left out.
#[derive(Clone, Debug, PartialEq)]
pub struct Canvas {
    width: f32,
    height: f32,
    pub(crate) ops: Vec<Op>,
}

impl Canvas {
    pub(crate) fn new(width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            ops: Vec::new(),
        }
    }

    /// Width in logical pixels.
    pub fn width(&self) -> f32 {
        self.width
    }

    /// Height in logical pixels.
    pub fn height(&self) -> f32 {
        self.height
    }

    /// Fills a rectangle.
    pub fn fill_rect(&mut self, x: f32, y: f32, width: f32, height: f32, color: Color) {
        let rect = rect(x, y, width, height);
        if drawable(rect) {
            self.ops.push(Op::Rect { rect, color });
        }
    }

    /// Fills a circle around `(x, y)`.
    pub fn fill_circle(&mut self, x: f32, y: f32, radius: f32, color: Color) {
        self.fill(&Path::circle(x, y, radius), color);
    }

    /// Draws a straight line.
    pub fn line(&mut self, from: (f32, f32), to: (f32, f32), width: f32, color: Color) {
        self.lines(&[from, to], width, color);
    }

    /// Draws lines joining the points in order, as in a line chart.
    pub fn lines(&mut self, points: &[(f32, f32)], width: f32, color: Color) {
        let mut path = Path::new();
        for &(x, y) in points {
            path.line_to(x, y);
        }
        self.stroke(&path, width, color);
    }

    /// Fills the inside of a path.
    pub fn fill(&mut self, path: &Path, color: Color) {
        if let Some(bounds) = path.rows() {
            self.ops.push(Op::Fill {
                path: path.0.clone(),
                bounds,
                color,
            });
        }
    }

    /// Draws along a path with a line this wide.
    pub fn stroke(&mut self, path: &Path, width: f32, color: Color) {
        let width = f64::from(width);
        if let Some(bounds) = path.rows()
            && width > 0.0
            && width < MAX_COORDINATE
        {
            self.ops.push(Op::Stroke {
                path: path.0.clone(),
                bounds,
                width,
                color,
            });
        }
    }

    /// Draws text with its top at `y` and its start at `x`. `size` is the font
    /// size in pixels.
    pub fn text(&mut self, text: &str, x: f32, y: f32, size: f32, color: Color) {
        self.text_at(Anchor::Start, text, x, y, size, color);
    }

    /// [`text`](Self::text), with `anchor` saying which part of it is at `x`.
    pub fn text_at(&mut self, anchor: Anchor, text: &str, x: f32, y: f32, size: f32, color: Color) {
        // A glyph is drawn at its size, so the size has a sensible limit too.
        let sized = size > 0.0 && size <= 1000.0;
        if text.is_empty() || !sized || !drawable(rect(x, y, 0.0, 0.0)) {
            return;
        }
        self.ops.push(Op::Text {
            text: text.to_owned(),
            at: (x, y),
            size,
            color,
            anchor,
        });
    }
}

/// A canvas that has been drawn, with its text shaped.
pub(crate) struct Drawing {
    canvas: Canvas,
    /// One for each [`Op::Text`], in order: the text, and how far left its anchor
    /// moves it.
    texts: Vec<(TextBlock, f32)>,
    /// Which state of the app it shows. Only the view knows what the number means.
    pub(crate) revision: u64,
}

impl Drawing {
    pub(crate) fn new(canvas: Canvas, revision: u64, system: &mut Option<TextSystem>) -> Self {
        let mut texts = Vec::new();
        for op in &canvas.ops {
            let Op::Text {
                text,
                size,
                color,
                anchor,
                ..
            } = op
            else {
                continue;
            };
            let style = TextStyle {
                size: *size,
                color: color.rgb,
                ..TextStyle::default()
            };
            let mut block = TextBlock::new(text, style);
            let measured = block.measure(
                system.get_or_insert_with(TextSystem::new),
                Size::NONE,
                Size {
                    width: AvailableSpace::MaxContent,
                    height: AvailableSpace::MaxContent,
                },
            );
            let left = match anchor {
                Anchor::Start => 0.0,
                Anchor::Middle => measured.width / 2.0,
                Anchor::End => measured.width,
            };
            texts.push((block, left));
        }
        Self {
            canvas,
            texts,
            revision,
        }
    }

    pub(crate) fn canvas(&self) -> &Canvas {
        &self.canvas
    }

    /// The shaped text of each [`Op::Text`], in order.
    pub(crate) fn texts(&self) -> impl Iterator<Item = (TextPaint<'_>, f32)> {
        self.texts
            .iter()
            .map(|(block, left)| (block.paint(false).expect("shaped when made"), *left))
    }
}

fn point(x: f32, y: f32) -> kurbo::Point {
    kurbo::Point::new(f64::from(x), f64::from(y))
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(point(x, y), (f64::from(width), f64::from(height))).abs()
}

/// Whether every corner is a number, and near enough to draw.
fn drawable(bounds: Rect) -> bool {
    [bounds.x0, bounds.y0, bounds.x1, bounds.y1]
        .iter()
        .all(|n| n.abs() <= MAX_COORDINATE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours() {
        assert_eq!(Color::hex(0x2563eb), Color::rgb(0x25, 0x63, 0xeb));
        assert_eq!(Color::WHITE.alpha(0.5).alpha, 128);
        assert_eq!(Color::WHITE.alpha(7.0).alpha, 255);
        assert_eq!(Color::WHITE.alpha(f32::NAN).alpha, 0);
    }

    #[test]
    fn shapes_that_cannot_be_drawn_are_left_out() {
        let mut canvas = Canvas::new(10.0, 10.0);
        for bad in [f32::NAN, f32::INFINITY, 1e30] {
            canvas.fill_rect(bad, 0.0, 1.0, 1.0, Color::WHITE);
            canvas.fill_circle(0.0, bad, 1.0, Color::WHITE);
            canvas.lines(&[(0.0, 0.0), (1.0, bad), (2.0, 2.0)], 1.0, Color::WHITE);
            canvas.line((0.0, 0.0), (1.0, 1.0), bad, Color::WHITE);
            canvas.text("a", bad, 0.0, 12.0, Color::WHITE);
            canvas.text("a", 0.0, 0.0, bad, Color::WHITE);
        }
        canvas.line((0.0, 0.0), (1.0, 1.0), 0.0, Color::WHITE);
        canvas.text("", 0.0, 0.0, 12.0, Color::WHITE);
        assert_eq!(canvas.ops, []);
    }

    #[test]
    fn a_path_that_was_not_started_does_not_panic() {
        let mut path = Path::new();
        path.close().curve_to(1.0, 1.0, 2.0, 2.0, 3.0, 3.0);
        assert_eq!(path, Path::new());
        path.line_to(1.0, 1.0).line_to(2.0, 2.0).close();
        assert_eq!(path.0.elements().len(), 3, "a start, a line and an end");
        let mut canvas = Canvas::new(10.0, 10.0);
        canvas.fill(&path, Color::WHITE);
        canvas.stroke(&Path::new(), 1.0, Color::WHITE);
        canvas.lines(&[], 1.0, Color::WHITE);
        canvas.lines(&[(1.0, 1.0)], 1.0, Color::WHITE);
        assert_eq!(canvas.ops.len(), 1, "only the fill has anything to show");
    }
}
