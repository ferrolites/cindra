//! Markdown for [Cindra](https://docs.rs/cindra) apps.
//!
//! Keep a [`Markdown`] in the state:
//!
//! ```
//! use cindra::prelude::*;
//! use cindra_markdown::Markdown;
//!
//! #[derive(UiState)]
//! struct App {
//!     reply: Markdown,
//! }
//!
//! let mut app = App {
//!     reply: Markdown::from("# Hello\n\nThis is **mark"),
//! };
//! app.reply.push_str("down**."); // as more of it arrives
//! ```
//!
//! and show it in the screen:
//!
//! ```html
//! <link rel="components" href="cindra-markdown">
//! <main>
//!   <md-view :text="reply"></md-view>
//! </main>
//! ```
//!
//! For a button that copies code, give the tag `:copyable="true"` and an action:
//! `@copy="copy($event)"`. The action gets the code as a `String`.
//!
//! The components are in `ui/components/` and use these variables, which an app can
//! set in its own `:root`: `--md-code`, `--md-line`, `--md-muted` and `--md-button`.
//!
//! Headings, paragraphs, lists, tasks, quotes, code blocks, rules and tables are
//! shown. Links are shown as text with their address, since Cindra has no links in
//! text yet. Images are shown as their description, and HTML as it is written.

#![warn(missing_docs)]

mod parse;

use cindra::prelude::*;

/// A markdown text, ready to be shown by `<md-view :text="...">`.
#[derive(UiState, Clone, Debug, Default)]
pub struct Markdown {
    /// What the text is made of, from top to bottom. For a view of your own, use
    /// these with `<md-block :block="...">` or with other elements.
    pub blocks: Vec<Block>,
    #[ui(skip)]
    source: String,
}

/// One piece of a [`Markdown`] that stands on its own lines.
#[derive(UiState, Clone, Debug, Default, PartialEq)]
pub struct Block {
    /// Its position. A block keeps it while text is added after it, so that only
    /// what is new has to be drawn.
    pub id: u32,
    /// 1 to 6 for a heading, otherwise 0.
    pub heading: u8,
    /// How deep it is in lists, or 0 outside them.
    pub depth: u8,
    /// What is in front of a list item, such as `•` or `2.`. Empty for the later
    /// paragraphs of one.
    pub marker: String,
    /// Whether it is an item right after another one, which belongs close to it.
    pub tight: bool,
    /// How deep it is in quotes, or 0 outside them.
    pub quote: u8,
    /// Whether it is a block of code.
    pub is_code: bool,
    /// The language after the opening fence of code, if there is one.
    pub language: String,
    /// The code as it was written. `text` has it with tabs made spaces.
    pub code: String,
    /// Whether it is a line across, which has no text.
    pub is_rule: bool,
    /// What it says. A table is lined up with spaces.
    pub text: RichText,
}

impl Markdown {
    /// An empty text.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds to the end, which may finish something that was open, such as `**bold`.
    pub fn push_str(&mut self, more: &str) {
        self.source.push_str(more);
        self.blocks = parse::blocks(&self.source);
    }

    /// Replaces the whole text.
    pub fn set(&mut self, source: impl Into<String>) {
        self.source = source.into();
        self.blocks = parse::blocks(&self.source);
    }

    /// Removes everything.
    pub fn clear(&mut self) {
        self.source.clear();
        self.blocks.clear();
    }

    /// The markdown as it was written.
    pub fn source(&self) -> &str {
        &self.source
    }
}

impl From<&str> for Markdown {
    fn from(source: &str) -> Self {
        Self::from(source.to_string())
    }
}

impl From<String> for Markdown {
    fn from(source: String) -> Self {
        Self {
            blocks: parse::blocks(&source),
            source,
        }
    }
}
