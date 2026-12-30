//! [`RichText`]: one text with more than one style in it.
//!
//! It is a value like a `String`: an app keeps it in a field, and `x-text` shows it.
//! Size, base colour and base weight still come from the element.

use std::hash::Hash;
use std::ops::Range;

use crate::ui::Color;

/// How one part of a [`RichText`] differs from the text around it.
///
/// ```
/// use cindra_runtime::rich::SpanStyle;
///
/// let warning = SpanStyle::new().bold().italic();
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[must_use]
pub struct SpanStyle {
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) strike: bool,
    pub(crate) mono: bool,
    pub(crate) code: bool,
    pub(crate) color: Option<Color>,
}

impl SpanStyle {
    /// No difference at all.
    pub const fn new() -> Self {
        Self {
            bold: false,
            italic: false,
            strike: false,
            mono: false,
            code: false,
            color: None,
        }
    }

    /// Heavier letters.
    pub const fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    /// Slanted letters.
    pub const fn italic(mut self) -> Self {
        self.italic = true;
        self
    }

    /// A line through the text.
    pub const fn strike(mut self) -> Self {
        self.strike = true;
        self
    }

    /// Letters of one width, for text whose columns have to line up.
    pub const fn mono(mut self) -> Self {
        self.mono = true;
        self
    }

    /// Letters of one width on a faint background, for code inside a sentence.
    pub const fn code(mut self) -> Self {
        self.code = true;
        self
    }

    /// Letters in `color`, whatever the element's own is.
    pub const fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }
}

/// Text whose parts can look different: bold, italic, struck through, code, or in a
/// colour. A field can hold it, and `x-text` shows it.
///
/// ```
/// use cindra_runtime::rich::RichText;
///
/// let text = RichText::new()
///     .push("Run ")
///     .code("cargo test")
///     .push(" before you ")
///     .bold("push")
///     .push(".");
/// assert_eq!(text.as_str(), "Run cargo test before you push.");
/// ```
///
/// Use [`add`](Self::add) to add to one that is already in a field.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct RichText {
    text: String,
    /// The parts that have a style, in order and not touching unless they differ.
    spans: Vec<(Range<usize>, SpanStyle)>,
}

impl RichText {
    /// An empty text.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `text` with no style of its own.
    #[must_use = "this returns the longer text; `add` changes one in place"]
    pub fn push(self, text: &str) -> Self {
        self.styled(text, SpanStyle::new())
    }

    /// Adds bold text.
    #[must_use = "this returns the longer text; `add` changes one in place"]
    pub fn bold(self, text: &str) -> Self {
        self.styled(text, SpanStyle::new().bold())
    }

    /// Adds italic text.
    #[must_use = "this returns the longer text; `add` changes one in place"]
    pub fn italic(self, text: &str) -> Self {
        self.styled(text, SpanStyle::new().italic())
    }

    /// Adds text with a line through it.
    #[must_use = "this returns the longer text; `add` changes one in place"]
    pub fn strike(self, text: &str) -> Self {
        self.styled(text, SpanStyle::new().strike())
    }

    /// Adds code: letters of one width, on a faint background.
    #[must_use = "this returns the longer text; `add` changes one in place"]
    pub fn code(self, text: &str) -> Self {
        self.styled(text, SpanStyle::new().code())
    }

    /// Adds text in a colour.
    #[must_use = "this returns the longer text; `add` changes one in place"]
    pub fn colored(self, text: &str, color: Color) -> Self {
        self.styled(text, SpanStyle::new().color(color))
    }

    /// Adds text with several styles at once.
    #[must_use = "this returns the longer text; `add` changes one in place"]
    pub fn styled(mut self, text: &str, style: SpanStyle) -> Self {
        self.add(text, style);
        self
    }

    /// Adds text to the end, in place.
    pub fn add(&mut self, text: &str, style: SpanStyle) {
        let start = self.text.len();
        self.text.push_str(text);
        let end = self.text.len();
        if start == end || style == SpanStyle::new() {
            return;
        }
        match self.spans.last_mut() {
            // Text that arrives in pieces is still one part.
            Some((range, last)) if range.end == start && *last == style => range.end = end,
            _ => self.spans.push((start..end, style)),
        }
    }

    /// Removes everything.
    pub fn clear(&mut self) {
        self.text.clear();
        self.spans.clear();
    }

    /// The text without its styles.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Whether there is no text.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// The parts that have a style.
    pub(crate) fn spans(&self) -> &[(Range<usize>, SpanStyle)] {
        &self.spans
    }
}

impl From<&str> for RichText {
    fn from(text: &str) -> Self {
        Self::new().push(text)
    }
}

impl From<String> for RichText {
    fn from(text: String) -> Self {
        Self {
            text,
            spans: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_that_look_alike_become_one_part() {
        let bold = SpanStyle::new().bold();
        let mut streamed = RichText::new().push("a ");
        for piece in ["bo", "", "ld"] {
            streamed.add(piece, bold);
        }
        assert_eq!(streamed, RichText::new().push("a ").bold("bold"));
        assert_eq!(streamed.spans(), [(2..6, bold)]);

        // Text in between keeps them apart, and so does another style.
        let apart = RichText::new().bold("a").push("b").bold("c").code("d");
        assert_eq!(apart.spans().len(), 3);
        assert_eq!(apart.as_str(), "abcd");
    }
}
