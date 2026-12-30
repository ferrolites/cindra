//! `<md-view>` in a screen.

use cindra::prelude::*;
use cindra::runtime::testing::Headless;
use cindra::runtime::view::Input;
use cindra_markdown::Markdown;

#[derive(UiState)]
struct App {
    reply: Markdown,
    copyable: bool,
    copied: String,
}

#[ui_actions]
impl App {
    fn copy(&mut self, code: String) {
        self.copied = code;
    }
}

const REPLY: &str = include_str!("../examples/stream/reply.md");

fn app(source: &str, copyable: bool) -> Headless<App> {
    let state = App {
        reply: Markdown::from(source),
        copyable,
        copied: String::new(),
    };
    let module = ui!("tests/view.html").module().expect("decodes");
    let mut ui = Headless::new(module, state).expect("the tables agree");
    ui.resize(500, 1400);
    ui
}

fn height(ui: &Headless<App>) -> i32 {
    ui.node("view").unwrap().abs_rect.height()
}

/// The first pixel of the colour that this screen gives the Copy button.
fn button(ui: &Headless<App>) -> Option<(i32, i32)> {
    let area = ui.node("view").unwrap().abs_rect;
    (area.y0..area.y1)
        .flat_map(|y| (area.x0..area.x1).map(move |x| (x, y)))
        .find(|&(x, y)| ui.surface().rgb(x as u32, y as u32) == [255, 0, 0])
}

#[test]
fn a_text_that_streams_in_ends_up_as_if_it_came_whole() {
    let mut streamed = app("", false);
    assert_eq!(height(&streamed), 0);
    let letters: Vec<char> = REPLY.chars().collect();
    for piece in letters.chunks(7) {
        let piece: String = piece.iter().collect();
        streamed.change(|app| app.reply.push_str(&piece));
        assert!(streamed.last_update().errors.is_empty());
    }
    let whole = app(REPLY, false);
    assert_eq!(streamed.app().reply.source(), REPLY);
    assert_eq!(height(&streamed), height(&whole));
    assert!(streamed.surface().to_rgba() == whole.surface().to_rgba());
}

#[test]
fn only_the_end_is_painted_again() {
    let mut ui = app(&format!("{REPLY}\nThe last paragraph"), false);
    let area = ui.node("view").unwrap().abs_rect;
    ui.change(|app| app.reply.push_str(" goes on"));
    let damage = ui.last_update().damage.expect("something new");
    assert!(area.height() > 700, "{area:?}");
    assert!(damage.y0 > area.y1 - 40, "{damage:?} of {area:?}");
}

#[test]
fn the_button_gives_the_code_as_written() {
    let source = "Text\n\n```\n\tlet x = 1;\n```\n";
    assert_eq!(button(&app(source, false)), None);

    let mut ui = app(source, true);
    let (x, y) = button(&ui).expect("there is a button");
    let (x, y) = (x + 4, y + 4);
    ui.handle(Input::PointerMoved { x, y });
    ui.handle(Input::PointerPressed);
    ui.handle(Input::PointerReleased);
    assert_eq!(ui.app().copied, "\tlet x = 1;");
}

#[test]
fn it_fits_a_narrow_window() {
    let mut ui = app(REPLY, true);
    let wide = height(&ui);
    ui.resize(240, 3000);
    let area = ui.node("view").unwrap().abs_rect;
    assert!(area.x1 <= 240, "{area:?}");
    assert!(area.height() > wide, "it wraps");
}
