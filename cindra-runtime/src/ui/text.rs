//! Text in the tree: shaping, measuring and input editing.
//!
//! Shaping happens once per change. Inputs use Parley's [`PlainEditor`], are one
//! line, and slide sideways to keep the caret visible. Fonts come from the system.

use std::ops::Range;

use parley::{
    FontContext, FontFamily, FontStyle, FontWeight, Layout, LayoutContext, PlainEditor,
    PlainEditorDriver, StyleProperty,
};
use taffy::{AvailableSpace, Size};

use super::history::{History, Run, Snapshot};
use super::{Color, Rgb};
use crate::rich::SpanStyle;

/// What a node's text looks like when nothing says otherwise.
pub const DEFAULT_FONT_SIZE: f32 = 16.0;
/// Looked up in this order, as in CSS. The symbol fonts of each system come last,
/// for characters such as arrows and key caps that the others lack.
pub const DEFAULT_FAMILIES: &str =
    "Arial, Helvetica, sans-serif, Segoe UI Symbol, Apple Symbols, Noto Sans Symbols2";
/// The same, for letters of one width.
const MONO_FAMILIES: &str = "Consolas, Menlo, DejaVu Sans Mono, Courier New, monospace";
/// Weight of bold text, unless the element is heavier still.
const BOLD: u16 = 700;
/// White, since boxes with no background paint black.
pub const DEFAULT_TEXT_COLOR: Rgb = [255, 255, 255];

/// Height of an input's line, in multiples of the font size.
const LINE_HEIGHT: f32 = 1.25;
/// Width of an input's caret, in pixels.
const CARET_WIDTH: f32 = 1.5;

/// A change a key press makes to the focused input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Insert(char),
    Backspace { word: bool },
    Delete { word: bool },
    Move { to: Motion, select: bool },
    SelectAll,
    DeleteSelection,
    Undo,
    Redo,
}

/// Where a caret can move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    Start,
    End,
}

/// How a node's text looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    /// Font size in pixels.
    pub size: f32,
    /// Colour of every glyph.
    pub color: Rgb,
    /// From 100 to 900.
    pub weight: u16,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            size: DEFAULT_FONT_SIZE,
            color: DEFAULT_TEXT_COLOR,
            weight: 400,
        }
    }
}

/// The parts of a text that have a style, as byte ranges in order.
pub(crate) type Spans = [(Range<usize>, SpanStyle)];

/// What the painter has to know about a stretch of glyphs. Shaping carries it along,
/// so the painter need not look up which part of the text a glyph is from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ink {
    /// `None` for the colour of the element.
    pub color: Option<Color>,
    /// Whether it has the background of code.
    pub code: bool,
}

/// The font database and scratch space Parley needs. One per tree, made when
/// text is first used, because creating it is not free.
pub(crate) struct TextSystem {
    fonts: FontContext,
    layouts: LayoutContext<Ink>,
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
    /// Empty for text with one style, as most text is.
    spans: Vec<(Range<usize>, SpanStyle)>,
    style: TextStyle,
    /// Shaped text. `None` until needed, and again after any change.
    layout: Option<Layout<Ink>>,
    /// Where the text starts inside the node: its padding and border.
    origin: (f32, f32),
    /// The room for text inside the node, as of the last layout.
    width: f32,
    /// Set for a text input. It then holds the string, and `content` and `layout`
    /// above are kept as a copy of the string and unused.
    editor: Option<Box<PlainEditor<Ink>>>,
    /// An input's undo and redo.
    history: History,
}

impl TextBlock {
    pub(crate) fn new(content: &str, style: TextStyle) -> Self {
        Self {
            content: content.to_owned(),
            spans: Vec::new(),
            style,
            layout: None,
            origin: (0.0, 0.0),
            width: 0.0,
            editor: None,
            history: History::default(),
        }
    }

    /// The text of an input.
    pub(crate) fn input(content: &str, style: TextStyle, system: &mut TextSystem) -> Self {
        let mut editor = PlainEditor::new(style.size);
        editor
            .edit_styles()
            .insert(StyleProperty::FontFamily(FontFamily::from(
                DEFAULT_FAMILIES,
            )));
        editor
            .edit_styles()
            .insert(StyleProperty::FontWeight(weight(style)));
        editor.set_text(content);
        editor.refresh_layout(&mut system.fonts, &mut system.layouts);
        let mut block = Self::new(content, style);
        block.editor = Some(Box::new(editor));
        block
    }

    /// Applies a key's change to an input. Returns whether the string changed.
    pub(crate) fn edit(&mut self, system: &mut TextSystem, edit: Edit) -> bool {
        let Some(editor) = self.editor.as_mut() else {
            return false;
        };
        // While an input method is composing, the keys are its own.
        if editor.is_composing() {
            return false;
        }
        if matches!(edit, Edit::Undo | Edit::Redo) {
            return self.step_history(system, edit == Edit::Redo);
        }
        let before = snapshot(editor);
        let selecting = before.anchor != before.focus;
        let mut driver = editor.driver(&mut system.fonts, &mut system.layouts);
        apply(&mut driver, edit);
        let changed = self.take_editor_text(system);
        if changed {
            let run = match edit {
                // A space ends the word being typed.
                Edit::Insert(c) if !selecting && !c.is_whitespace() => Run::Typing,
                Edit::Backspace { word: false } if !selecting => Run::Backspace,
                Edit::Delete { word: false } if !selecting => Run::Delete,
                _ => Run::Single,
            };
            self.history.record(before, run);
        } else {
            self.history.break_run();
        }
        changed
    }

    /// Goes one step back or forward. Returns whether the string changed.
    fn step_history(&mut self, system: &mut TextSystem, forward: bool) -> bool {
        let Some(editor) = self.editor.as_mut() else {
            return false;
        };
        let now = snapshot(editor);
        let to = if forward {
            self.history.redo(now)
        } else {
            self.history.undo(now)
        };
        let Some(to) = to else {
            return false;
        };
        editor.set_text(&to.text);
        editor
            .driver(&mut system.fonts, &mut system.layouts)
            .select_byte_range(to.anchor, to.focus);
        self.take_editor_text(system)
    }

    /// Selects from where the selection started to the pointer, as a click with
    /// Shift held does.
    pub(crate) fn extend_to(&mut self, system: &mut TextSystem, x: f32) {
        self.history.break_run();
        self.drag_to(system, x);
    }

    /// Selects the word at `x` pixels into the node, as a double click does.
    pub(crate) fn select_word(&mut self, system: &mut TextSystem, x: f32) {
        let x = x - self.origin.0 + self.slide();
        self.history.break_run();
        if let Some(editor) = self.editor.as_mut() {
            let y = editor.get_font_size() / 2.0;
            editor
                .driver(&mut system.fonts, &mut system.layouts)
                .select_word_at_point(x, y);
            editor.refresh_layout(&mut system.fonts, &mut system.layouts);
        }
    }

    /// Reshapes after an edit and copies the string out of the editor, leaving out
    /// anything still being composed. Returns whether the string changed.
    fn take_editor_text(&mut self, system: &mut TextSystem) -> bool {
        let Some(editor) = self.editor.as_mut() else {
            return false;
        };
        editor.refresh_layout(&mut system.fonts, &mut system.layouts);
        let text = editor.text().to_string();
        let changed = text != self.content;
        if changed {
            self.content = text;
        }
        changed
    }

    /// Shows what an input method is composing, in place at the caret. It is not
    /// part of the string until it is committed. Empty text ends the composition.
    pub(crate) fn compose(
        &mut self,
        system: &mut TextSystem,
        text: &str,
        cursor: Option<(usize, usize)>,
    ) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let mut driver = editor.driver(&mut system.fonts, &mut system.layouts);
        if text.is_empty() {
            driver.clear_compose();
        } else {
            driver.set_compose(text, cursor);
        }
        editor.refresh_layout(&mut system.fonts, &mut system.layouts);
    }

    /// Whether an input method has unfinished text here.
    pub(crate) fn is_composing(&self) -> bool {
        self.editor.as_ref().is_some_and(|e| e.is_composing())
    }

    /// Types what an input method settled on. Returns whether the string changed.
    pub(crate) fn commit(&mut self, system: &mut TextSystem, text: &str) -> bool {
        let Some(editor) = self.editor.as_mut() else {
            return false;
        };
        editor
            .driver(&mut system.fonts, &mut system.layouts)
            .clear_compose();
        let before = snapshot(editor);
        editor
            .driver(&mut system.fonts, &mut system.layouts)
            .insert_or_replace_selection(text);
        let changed = self.take_editor_text(system);
        if changed {
            self.history.record(before, Run::Single);
        }
        changed
    }

    /// The selected part of an input's text, if any.
    pub(crate) fn selected(&self) -> Option<&str> {
        self.editor.as_ref()?.selected_text()
    }

    /// Replaces the selection with pasted text. An input is one line, so line
    /// breaks are dropped and tabs become spaces. Returns whether the string
    /// changed.
    pub(crate) fn paste(&mut self, system: &mut TextSystem, text: &str) -> bool {
        let line: String = text
            .chars()
            .map(|c| if c == '\t' { ' ' } else { c })
            .filter(|c| !c.is_control())
            .collect();
        let Some(editor) = self.editor.as_mut() else {
            return false;
        };
        if line.is_empty() || editor.is_composing() {
            return false;
        }
        let before = snapshot(editor);
        editor
            .driver(&mut system.fonts, &mut system.layouts)
            .insert_or_replace_selection(&line);
        let changed = self.take_editor_text(system);
        if changed {
            self.history.record(before, Run::Single);
        }
        changed
    }

    /// Selects from where the selection started to `x` pixels into the node.
    pub(crate) fn drag_to(&mut self, system: &mut TextSystem, x: f32) {
        let x = x - self.origin.0 + self.slide();
        if let Some(editor) = self.editor.as_mut() {
            let y = editor.get_font_size() / 2.0;
            editor
                .driver(&mut system.fonts, &mut system.layouts)
                .extend_selection_to_point(x, y);
            editor.refresh_layout(&mut system.fonts, &mut system.layouts);
        }
    }

    /// The caret of an input as `[x0, y0, x1, y1]` from the node's corner.
    pub(crate) fn caret_area(&self) -> Option<[f32; 4]> {
        let caret = self.editor.as_ref()?.cursor_geometry(CARET_WIDTH)?;
        let (x, y) = (self.origin.0 - self.slide(), self.origin.1);
        Some([
            x + caret.x0 as f32,
            y + caret.y0 as f32,
            x + caret.x1 as f32,
            y + caret.y1 as f32,
        ])
    }

    /// Puts an input's caret where the pointer is, `x` pixels into the node.
    pub(crate) fn caret_to(&mut self, system: &mut TextSystem, x: f32) {
        self.history.break_run();
        let slide = self.slide();
        let origin = self.origin.0;
        if let Some(editor) = self.editor.as_mut() {
            let y = editor.get_font_size() / 2.0;
            editor
                .driver(&mut system.fonts, &mut system.layouts)
                .move_to_point(x - origin + slide, y);
            editor.refresh_layout(&mut system.fonts, &mut system.layouts);
        }
    }

    /// Reshapes an input after its string or style was set from outside.
    pub(crate) fn refresh(&mut self, system: &mut TextSystem) {
        if let Some(editor) = self.editor.as_mut() {
            editor.refresh_layout(&mut system.fonts, &mut system.layouts);
        }
    }

    /// How far an input's text has slid left to keep the caret in view.
    fn slide(&self) -> f32 {
        let caret = self
            .editor
            .as_ref()
            .and_then(|editor| editor.cursor_geometry(CARET_WIDTH));
        caret.map_or(0.0, |caret| (caret.x1 as f32 - self.width).max(0.0))
    }

    pub(crate) fn content(&self) -> &str {
        &self.content
    }

    pub(crate) fn style(&self) -> TextStyle {
        self.style
    }

    /// Returns whether anything changed.
    pub(crate) fn set_content(&mut self, content: &str, spans: &Spans) -> bool {
        // A change from the app must not pull the text from under a composition.
        // What the user commits is written over it.
        if self.is_composing() {
            return false;
        }
        if self.content == content && self.spans == spans {
            return false;
        }
        self.content = content.to_owned();
        self.spans = spans.to_vec();
        self.layout = None;
        if let Some(editor) = self.editor.as_mut() {
            editor.set_text(content);
            // Undoing past a change the app made would undo the app.
            self.history.clear();
        }
        true
    }

    /// Returns whether anything changed.
    pub(crate) fn set_style(&mut self, style: TextStyle) -> bool {
        if self.style == style {
            return false;
        }
        self.style = style;
        self.layout = None;
        if let Some(editor) = self.editor.as_mut() {
            editor
                .edit_styles()
                .insert(StyleProperty::FontSize(style.size));
            editor
                .edit_styles()
                .insert(StyleProperty::FontWeight(weight(style)));
        }
        true
    }

    /// How big the text wants to be, given what layout knows about the space.
    pub(crate) fn measure(
        &mut self,
        system: &mut TextSystem,
        known: Size<Option<f32>>,
        available: Size<AvailableSpace>,
    ) -> Size<f32> {
        // An input is one line tall whatever it holds, and as wide as it is told.
        if self.editor.is_some() {
            return Size {
                width: known.width.unwrap_or(0.0),
                height: known
                    .height
                    .unwrap_or_else(|| (self.style.size * LINE_HEIGHT).ceil()),
            };
        }
        if self.content.is_empty() {
            return Size::ZERO;
        }
        // Not `known.width`, which counts the padding. When it is set, the room left
        // inside the padding is what is available.
        let limit = match available.width {
            AvailableSpace::Definite(width) => Some(width),
            // Narrowest possible: every line break that is allowed is taken.
            AvailableSpace::MinContent => Some(0.0),
            AvailableSpace::MaxContent => None,
        };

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
        self.width = width;
        if let Some(layout) = self.layout.as_mut() {
            layout.break_all_lines(Some(width));
        }
    }

    /// What the painter needs, once the text has been shaped and fitted.
    pub(crate) fn paint(&self, focused: bool) -> Option<TextPaint<'_>> {
        let Some(editor) = self.editor.as_ref() else {
            return Some(TextPaint {
                layout: self.layout.as_ref()?,
                color: self.style.color,
                origin: self.origin,
                selection: Vec::new(),
                caret: None,
            });
        };
        let origin = (self.origin.0 - self.slide(), self.origin.1);
        let area = |b: parley::BoundingBox| [b.x0 as f32, b.y0 as f32, b.x1 as f32, b.y1 as f32];
        let (selection, caret) = if focused {
            (
                editor
                    .selection_geometry()
                    .into_iter()
                    .map(|(bounds, _)| area(bounds))
                    .collect(),
                editor.cursor_geometry(CARET_WIDTH).map(area),
            )
        } else {
            (Vec::new(), None)
        };
        Some(TextPaint {
            layout: editor.try_layout()?,
            color: self.style.color,
            origin,
            selection,
            caret,
        })
    }

    fn shape(&mut self, system: &mut TextSystem) {
        if self.layout.is_some() {
            return;
        }
        debug_assert!(self.editor.is_none(), "an input shapes its own text");
        let mut builder =
            system
                .layouts
                .ranged_builder(&mut system.fonts, &self.content, 1.0, true);
        builder.push_default(StyleProperty::FontSize(self.style.size));
        builder.push_default(StyleProperty::FontWeight(weight(self.style)));
        builder.push_default(StyleProperty::FontFamily(FontFamily::from(
            DEFAULT_FAMILIES,
        )));
        for (range, style) in &self.spans {
            let mut set = |property| builder.push(property, range.clone());
            if style.bold {
                let heaviest = self.style.weight.max(BOLD);
                set(StyleProperty::FontWeight(FontWeight::new(heaviest.into())));
            }
            if style.italic {
                set(StyleProperty::FontStyle(FontStyle::Italic));
            }
            if style.strike {
                set(StyleProperty::Strikethrough(true));
            }
            if style.mono || style.code {
                set(StyleProperty::FontFamily(FontFamily::from(MONO_FAMILIES)));
            }
            set(StyleProperty::Brush(Ink {
                color: style.color,
                code: style.code,
            }));
        }
        self.layout = Some(builder.build(&self.content));
    }
}

fn weight(style: TextStyle) -> FontWeight {
    FontWeight::new(f32::from(style.weight))
}

/// A node's shaped text, ready to draw.
pub struct TextPaint<'a> {
    /// The shaped, line-broken paragraph.
    pub layout: &'a Layout<Ink>,
    /// Colour of every glyph whose [`Ink`] has none.
    pub color: Rgb,
    /// Where the text starts, relative to the node's top-left corner.
    pub origin: (f32, f32),
    /// Boxes behind selected text, as `[x0, y0, x1, y1]` from `origin`.
    pub selection: Vec<[f32; 4]>,
    /// The caret of the focused input, likewise.
    pub caret: Option<[f32; 4]>,
}

fn snapshot(editor: &PlainEditor<Ink>) -> Snapshot {
    let selection = editor.raw_selection();
    Snapshot {
        text: editor.raw_text().to_owned(),
        anchor: selection.anchor().index(),
        focus: selection.focus().index(),
    }
}

fn apply(driver: &mut PlainEditorDriver<'_, Ink>, edit: Edit) {
    match edit {
        // Inputs are one line, and control characters are not text.
        Edit::Insert(c) if c.is_control() => {}
        Edit::Insert(c) => driver.insert_or_replace_selection(c.encode_utf8(&mut [0; 4])),
        Edit::Backspace { word: false } => driver.backdelete(),
        Edit::Backspace { word: true } => driver.backdelete_word(),
        Edit::Delete { word: false } => driver.delete(),
        Edit::Delete { word: true } => driver.delete_word(),
        Edit::SelectAll => driver.select_all(),
        Edit::DeleteSelection => driver.delete_selection(),
        // Handled before the driver is made.
        Edit::Undo | Edit::Redo => {}
        Edit::Move { to, select: false } => match to {
            Motion::Left => driver.move_left(),
            Motion::Right => driver.move_right(),
            Motion::WordLeft => driver.move_word_left(),
            Motion::WordRight => driver.move_word_right(),
            Motion::Start => driver.move_to_text_start(),
            Motion::End => driver.move_to_text_end(),
        },
        Edit::Move { to, select: true } => match to {
            Motion::Left => driver.select_left(),
            Motion::Right => driver.select_right(),
            Motion::WordLeft => driver.select_word_left(),
            Motion::WordRight => driver.select_word_right(),
            Motion::Start => driver.select_to_text_start(),
            Motion::End => driver.select_to_text_end(),
        },
    }
}
