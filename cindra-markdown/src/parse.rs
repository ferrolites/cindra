//! Markdown into a flat list of [`Block`]s. A list in a list becomes blocks with a
//! depth, as a component cannot contain itself.

use cindra::prelude::*;
use cindra::text::SpanStyle;
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::Block;

pub(crate) fn blocks(source: &str) -> Vec<Block> {
    let options =
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_TABLES;
    let mut reader = Reader::default();
    for event in Parser::new_ext(source, options) {
        reader.event(event);
    }
    reader.finish();
    reader.blocks
}

/// Where the walk through the text is.
#[derive(Default)]
struct Reader {
    blocks: Vec<Block>,
    /// The block being read.
    text: RichText,
    heading: u8,
    /// How many of each are open around the text.
    bold: u32,
    italic: u32,
    strike: u32,
    quote: u8,
    /// The lists that are open, with the number of the next item if they have them.
    lists: Vec<Option<u64>>,
    /// For the next block, which is the first of its item.
    marker: Option<String>,
    /// Addresses of open links and images, and where their text starts.
    links: Vec<(String, usize)>,
    code: Option<Code>,
    /// The rows of a table, the header first.
    table: Vec<Vec<String>>,
}

struct Code {
    language: String,
    text: String,
}

impl Reader {
    fn event(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => match &mut self.code {
                Some(code) => code.text.push_str(&text),
                None => self.text.add(&text, self.style()),
            },
            Event::Code(text) => self.text.add(&text, self.style().code()),
            Event::InlineHtml(tag) if is_line_break(&tag) => self.text.add("\n", self.style()),
            Event::Html(html) | Event::InlineHtml(html) => self.text.add(&html, self.style()),
            Event::SoftBreak => self.text.add(" ", self.style()),
            Event::HardBreak => self.text.add("\n", self.style()),
            Event::Rule => {
                self.flush();
                self.push(Block {
                    is_rule: true,
                    ..Block::default()
                });
            }
            Event::TaskListMarker(done) => {
                self.marker = Some(if done { "☑" } else { "☐" }.to_string());
            }
            // Of extensions that are not turned on.
            _ => {}
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Strong => self.bold += 1,
            Tag::Emphasis => self.italic += 1,
            Tag::Strikethrough => self.strike += 1,
            Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => {
                let start = self.text.as_str().len();
                self.links.push((dest_url.into_string(), start));
            }
            Tag::TableHead | Tag::TableRow => self.table.push(Vec::new()),
            Tag::TableCell => {}
            // Everything else begins a block. An item's own text has no paragraph
            // around it if the list has no empty lines, so it may still be open.
            Tag::Heading { level, .. } => {
                self.flush();
                self.heading = number(level);
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.quote = self.quote.saturating_add(1);
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                let language = match &kind {
                    // The rest of the line is for tools.
                    CodeBlockKind::Fenced(info) => info.split([' ', ',']).next().unwrap_or(""),
                    CodeBlockKind::Indented => "",
                };
                self.code = Some(Code {
                    language: language.to_string(),
                    text: String::new(),
                });
            }
            Tag::List(first) => {
                self.flush();
                self.lists.push(first);
            }
            Tag::Item => {
                self.flush();
                self.marker = Some(match self.lists.last_mut() {
                    Some(Some(number)) => {
                        let marker = format!("{number}.");
                        *number += 1;
                        marker
                    }
                    _ => "•".to_string(),
                });
            }
            _ => self.flush(),
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Strong => self.bold -= 1,
            TagEnd::Emphasis => self.italic -= 1,
            TagEnd::Strikethrough => self.strike -= 1,
            TagEnd::Link | TagEnd::Image => self.end_link(),
            TagEnd::TableCell => {
                let cell = std::mem::take(&mut self.text);
                if let Some(row) = self.table.last_mut() {
                    row.push(cell.as_str().replace('\n', " "));
                }
            }
            TagEnd::TableHead | TagEnd::TableRow => {}
            TagEnd::Table => {
                self.text = lined_up(&std::mem::take(&mut self.table));
                self.flush();
            }
            TagEnd::Heading(_) => {
                self.flush();
                self.heading = 0;
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.quote = self.quote.saturating_sub(1);
            }
            TagEnd::CodeBlock => self.end_code(),
            TagEnd::Item => {
                self.flush();
                // An item with nothing in it yet still shows.
                if self.marker.is_some() {
                    self.push(Block::default());
                }
            }
            TagEnd::List(_) => {
                self.lists.pop();
            }
            _ => self.flush(),
        }
    }

    /// Shows the address after the text, unless it is the text.
    fn end_link(&mut self) {
        let Some((address, start)) = self.links.pop() else {
            return;
        };
        let text = &self.text.as_str()[start..];
        if address.is_empty() || address.trim_start_matches("mailto:") == text {
            return;
        }
        let space = if text.is_empty() { "" } else { " " };
        let shown = format!("{space}({address})");
        self.text.add(&shown, self.style());
    }

    fn end_code(&mut self) {
        let Some(mut code) = self.code.take() else {
            return;
        };
        if code.text.ends_with('\n') {
            code.text.pop();
        }
        let shown = code.text.replace('\t', "    ");
        self.push(Block {
            is_code: true,
            language: code.language,
            text: RichText::new().styled(&shown, SpanStyle::new().mono()),
            code: code.text,
            ..Block::default()
        });
    }

    fn style(&self) -> SpanStyle {
        let mut style = SpanStyle::new();
        if self.bold > 0 {
            style = style.bold();
        }
        if self.italic > 0 {
            style = style.italic();
        }
        if self.strike > 0 {
            style = style.strike();
        }
        style
    }

    /// Ends the block being read, if there is one.
    fn flush(&mut self) {
        if self.text.is_empty() {
            return;
        }
        let text = std::mem::take(&mut self.text);
        self.push(Block {
            heading: self.heading,
            text,
            ..Block::default()
        });
    }

    /// Adds `block`, with what it is inside of.
    fn push(&mut self, block: Block) {
        let after_item = self.blocks.last().is_some_and(|last| last.depth > 0);
        let is_item = !self.lists.is_empty() && self.marker.is_some();
        self.blocks.push(Block {
            id: self.blocks.len() as u32,
            depth: u8::try_from(self.lists.len()).unwrap_or(u8::MAX),
            tight: is_item && after_item,
            quote: self.quote,
            marker: self.marker.take().unwrap_or_default(),
            ..block
        });
    }

    fn finish(&mut self) {
        self.flush();
    }
}

fn number(level: HeadingLevel) -> u8 {
    level as u8
}

fn is_line_break(tag: &str) -> bool {
    let name = tag.trim_start_matches('<').trim_end_matches('>');
    name.trim_end_matches('/').trim().eq_ignore_ascii_case("br")
}

/// A table as lines of text in letters of one width, with a bold header.
fn lined_up(rows: &[Vec<String>]) -> RichText {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let width = |column: usize| {
        let cells = rows.iter().filter_map(|row| row.get(column));
        cells.map(|cell| cell.chars().count()).max().unwrap_or(0)
    };
    let widths: Vec<usize> = (0..columns).map(width).collect();
    let mut text = RichText::new();
    for (at, row) in rows.iter().enumerate() {
        let mut line = String::new();
        for (cell, width) in row.iter().zip(&widths) {
            line += &format!("{cell:<width$}   ");
        }
        let style = SpanStyle::new().mono();
        let style = if at == 0 { style.bold() } else { style };
        text.add(line.trim_end(), style);
        if at + 1 < rows.len() {
            text.add("\n", SpanStyle::new().mono());
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each block as one line, such as `h1 Title` or `- 1. Item`.
    fn outline(source: &str) -> Vec<String> {
        let line = |block: &Block| {
            let mut line = "> ".repeat(block.quote.into());
            line += &"- ".repeat(block.depth.into());
            if !block.marker.is_empty() {
                line += &format!("{} ", block.marker);
            }
            match block {
                _ if block.heading > 0 => line += &format!("h{} ", block.heading),
                _ if block.is_code => line += &format!("code({}) ", block.language),
                _ if block.is_rule => line += "rule",
                _ => {}
            }
            line + block.text.as_str()
        };
        blocks(source).iter().map(line).collect()
    }

    #[test]
    fn every_kind_of_block_is_found() {
        let source = "# One\n\nSome *text*\nthat goes on.\n\n---\n\n> A quote\n>\n> of two\n\n\
                      ```rust ignore\nfn main() {\n\tx\n}\n```\n\n###### Six";
        assert_eq!(
            outline(source),
            [
                "h1 One",
                "Some text that goes on.",
                "rule",
                "> A quote",
                "> of two",
                "code(rust) fn main() {\n    x\n}",
                "h6 Six",
            ]
        );
        assert_eq!(blocks(source)[5].code, "fn main() {\n\tx\n}");
        let ids: Vec<u32> = blocks(source).iter().map(|block| block.id).collect();
        assert_eq!(ids, [0, 1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn lists_become_blocks_with_a_depth() {
        let source =
            "- a\n  - b\n  - c\n- d\n\n  more of d\n\n3. x\n4. y\n   ```\n   z\n   ```\n\nend";
        assert_eq!(
            outline(source),
            [
                "- • a",
                "- - • b",
                "- - • c",
                "- • d",
                "- more of d",
                "- 3. x",
                "- 4. y",
                "- code() z",
                "end",
            ]
        );
        let tight: Vec<bool> = blocks(source).iter().map(|block| block.tight).collect();
        assert_eq!(
            tight,
            [false, true, true, true, false, true, true, false, false]
        );
        assert_eq!(outline("- [ ] a\n- [x] b"), ["- ☐ a", "- ☑ b"]);
        // What is there right after typing the marker.
        assert_eq!(outline("- a\n-"), ["- • a", "- • "]);
    }

    #[test]
    fn styles_inside_a_text_are_kept() {
        let text = |source| blocks(source)[0].text.clone();
        let (bold, italic) = (SpanStyle::new().bold(), SpanStyle::new().italic());
        assert_eq!(
            text("a **b *c*** `d` ~~e~~"),
            RichText::new()
                .push("a ")
                .styled("b ", bold)
                .styled("c", bold.italic())
                .push(" ")
                .code("d")
                .push(" ")
                .strike("e")
        );
        assert_eq!(text("*a*\n*b*").as_str(), "a b");
        assert_eq!(text("*a*"), RichText::new().styled("a", italic));
        assert_eq!(text("a  \nb<br>c").as_str(), "a\nb\nc");
        assert_eq!(text("1 < 2 &amp; <b>x</b>").as_str(), "1 < 2 & <b>x</b>");
    }

    #[test]
    fn a_link_shows_where_it_goes_once() {
        let text = |source| blocks(source)[0].text.as_str().to_string();
        assert_eq!(text("[docs](https://a.b)"), "docs (https://a.b)");
        assert_eq!(text("<https://a.b> <me@a.b>"), "https://a.b me@a.b");
        assert_eq!(text("![a cat](cat.png)"), "a cat (cat.png)");
    }

    #[test]
    fn a_table_is_lined_up() {
        let source = "| Name | Size |\n| --- | --- |\n| a **b** | 1 |\n| long name | 20 |";
        assert_eq!(
            outline(source),
            ["Name        Size\na b         1\nlong name   20"]
        );
    }

    /// Any part of a text can be what has arrived so far.
    #[test]
    fn a_text_that_is_cut_anywhere_is_read() {
        let source = "# T\n\n- a **b** [c](d)\n  1. `e`\n\n> q\n\n| a | b |\n|---|---|\n| ü | ~~x~~ |\n\n```rs\nf\n```\n![i](j)";
        let mut last = 0;
        for end in (0..=source.len()).filter(|&end| source.is_char_boundary(end)) {
            let count = blocks(&source[..end]).len();
            // A paragraph can turn out to be part of a table, so it can shrink by one.
            assert!(count + 1 >= last, "{:?}", &source[..end]);
            last = count;
        }
        assert_eq!(last, 7);
        assert!(blocks("").is_empty());
    }
}
