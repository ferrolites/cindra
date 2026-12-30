//! Text with more than one style in it, shown by the normal `x-text`.
//!
//!   cargo run -p cindra --example rich

use cindra::prelude::*;
use cindra::text::SpanStyle;

#[derive(UiState)]
struct Line {
    id: u32,
    text: RichText,
}

#[derive(UiState)]
struct App {
    title: RichText,
    lines: Vec<Line>,
    light: bool,
}

#[ui_actions]
impl App {
    fn switch(&mut self) {
        self.light = !self.light;
    }
}

fn main() -> cindra::Result {
    let red = Color::hex(0xef4444);
    let green = Color::hex(0x22c55e);
    let blue = Color::hex(0x3b82f6);
    let texts = [
        RichText::new()
            .push("Plain, ")
            .bold("bold")
            .push(", ")
            .italic("italic")
            .push(", ")
            .strike("struck through")
            .push(" and ")
            .code("code")
            .push(" sit in one paragraph, which wraps like any other: ")
            .code("cargo run -p cindra --example rich")
            .push(" can break in the middle of the code."),
        RichText::new()
            .push("Styles add up: ")
            .styled("bold italic", SpanStyle::new().bold().italic())
            .push(", ")
            .styled("struck code", SpanStyle::new().code().strike())
            .push(", ")
            .styled("bold red", SpanStyle::new().bold().color(red))
            .push("."),
        RichText::new()
            .colored("ok", green)
            .push("  A log with ")
            .colored("levels", blue)
            .push(" and an ")
            .colored("error", red)
            .push("."),
    ];
    let lines = (1..).zip(texts).map(|(id, text)| Line { id, text });
    let app = App {
        title: RichText::new().push("Rich ").colored("text", blue),
        lines: lines.collect(),
        light: false,
    };
    cindra::window("Cindra: rich text")
        .size(460, 420)
        .run(app, ui!("examples/rich/rich.html"))
}
