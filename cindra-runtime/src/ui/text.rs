//! Text inside the tree: shaping it, measuring it for layout, and holding it for
//! the painter.
//!
//! A node's text is a [`TextBlock`]: the string, how it looks, and the paragraph
//! Parley shapes from them. Shaping is the costly step, so it is done once per
//! change; breaking the paragraph into lines for a width is cheap and is redone
//! whenever layout asks.
//!
//! Fonts come from the system, looked up by name only when text is first used.
//! The default family list is `Arial, Helvetica, sans-serif`.
//!
//! Limits for now: a node with text must be a leaf, text is not clipped to its
//! box, and there is no alignment, wrapping control or font family choice.

use parley::{FontContext, FontFamily, Layout, LayoutContext, StyleProperty};
use taffy::{AvailableSpace, Size};

use super::Rgb;

/// What a node's text looks like when nothing says otherwise.
pub const DEFAULT_FONT_SIZE: f32 = 16.0;
/// Looked up in this order, as in CSS.
pub const DEFAULT_FAMILIES: &str = "Arial, Helvetica, sans-serif";
/// White, since boxes with no background paint black.
pub const DEFAULT_TEXT_COLOR: Rgb = [255, 255, 255];

/// How a node's text looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    /// Font size in pixels.
    pub size: f32,
    /// Colour of every glyph.
    pub color: Rgb,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            size: DEFAULT_FONT_SIZE,
            color: DEFAULT_TEXT_COLOR,
        }
    }
}

/// The font database and scratch space Parley needs. One per tree, made when
/// text is first used, because creating it is not free.
pub(crate) struct TextSystem {
    fonts: FontContext,
    layouts: LayoutContext,
}

impl TextSystem {
    pub(crate) fn new() -> Self {
        Self {
            fonts: FontContext::new(),
            layouts: LayoutContext::new(),
        }
    }
}

/// One node's text.
pub(crate) struct TextBlock {
    content: String,
    style: TextStyle,
    /// Shaped text. `None` until needed, and again after any change.
    layout: Option<Layout<[u8; 4]>>,
    /// Where the text starts inside the node: its padding and border.
    origin: (f32, f32),
}

impl TextBlock {
    pub(crate) fn new(content: &str, style: TextStyle) -> Self {
        Self {
            content: content.to_owned(),
            style,
            layout: None,
            origin: (0.0, 0.0),
        }
    }

    pub(crate) fn content(&self) -> &str {
        &self.content
    }

    /// Returns whether anything changed.
    pub(crate) fn set_content(&mut self, content: &str) -> bool {
        if self.content == content {
            return false;
        }
        self.content = content.to_owned();
        self.layout = None;
        true
    }

    /// Returns whether anything changed.
    pub(crate) fn set_style(&mut self, style: TextStyle) -> bool {
        if self.style == style {
            return false;
        }
        self.style = style;
        self.layout = None;
        true
    }

    /// How big the text wants to be, given what layout knows about the space.
    pub(crate) fn measure(
        &mut self,
        system: &mut TextSystem,
        known: Size<Option<f32>>,
        available: Size<AvailableSpace>,
    ) -> Size<f32> {
        if self.content.is_empty() {
            return Size::ZERO;
        }
        let limit = known.width.or(match available.width {
            AvailableSpace::Definite(width) => Some(width),
            // Narrowest possible: every line break that is allowed is taken.
            AvailableSpace::MinContent => Some(0.0),
            AvailableSpace::MaxContent => None,
        });

        self.shape(system);
        let layout = self.layout.as_mut().expect("shaped above");
        layout.break_all_lines(limit);
        Size {
            width: known.width.unwrap_or_else(|| layout.width().ceil()),
            height: known.height.unwrap_or_else(|| layout.height().ceil()),
        }
    }

    /// Breaks the lines for the width the node ended up with, and remembers where
    /// inside the node the text starts.
    pub(crate) fn fit(&mut self, width: f32, origin: (f32, f32)) {
        self.origin = origin;
        if let Some(layout) = self.layout.as_mut() {
            layout.break_all_lines(Some(width));
        }
    }

    /// What the painter needs, once the text has been shaped and fitted.
    pub(crate) fn paint(&self) -> Option<TextPaint<'_>> {
        Some(TextPaint {
            layout: self.layout.as_ref()?,
            color: self.style.color,
            origin: self.origin,
        })
    }

    fn shape(&mut self, system: &mut TextSystem) {
        if self.layout.is_some() {
            return;
        }
        let mut builder =
            system
                .layouts
                .ranged_builder(&mut system.fonts, &self.content, 1.0, true);
        builder.push_default(StyleProperty::FontSize(self.style.size));
        builder.push_default(StyleProperty::FontFamily(FontFamily::from(
            DEFAULT_FAMILIES,
        )));
        self.layout = Some(builder.build(&self.content));
    }
}

/// A node's shaped text, ready to draw.
pub struct TextPaint<'a> {
    /// The shaped, line-broken paragraph.
    pub layout: &'a Layout<[u8; 4]>,
    /// Colour of every glyph.
    pub color: Rgb,
    /// Where the text starts, relative to the node's top-left corner.
    pub origin: (f32, f32),
}
