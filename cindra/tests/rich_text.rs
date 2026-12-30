//! `RichText` in a field, shown by `x-text`.

use cindra::prelude::*;
use cindra::runtime::testing::Headless;
use cindra::text::SpanStyle;
use cindra_compiler::compile;

#[derive(UiState)]
struct Line {
    id: u32,
    text: RichText,
}

#[derive(UiState)]
struct App {
    text: RichText,
    plain: String,
    maybe: Option<RichText>,
    lines: Tracked<Vec<Line>>,
    red: bool,
}

#[ui_actions]
impl App {
    fn take(&mut self, what: String) {
        self.plain = what;
    }
}

fn state(text: RichText) -> App {
    App {
        text,
        plain: "plain".into(),
        maybe: None,
        lines: Tracked::new(Vec::new()),
        red: false,
    }
}

fn app(markup: &str, state: App) -> Headless<App> {
    let module = compile(markup, &<App as UiState>::table()).unwrap_or_else(|e| panic!("{e}"));
    Headless::new(module, state).expect("mounts")
}

/// The text alone, no wider than it needs to be.
fn show(text: RichText) -> Headless<App> {
    let markup =
        r#"<main class="flex items-start"><p id="t" class="text-2xl" x-text="text"></p></main>"#;
    app(markup, state(text))
}

fn width(text: RichText) -> i32 {
    show(text).node("t").unwrap().abs_rect.width()
}

/// How many pixels of `id` are mostly red, green or blue, and how many are not black.
fn count(ui: &Headless<App>, id: &str) -> ([usize; 3], usize) {
    let area = ui.node(id).unwrap().abs_rect;
    let (mut hues, mut lit) = ([0; 3], 0);
    for y in area.y0..area.y1 {
        for x in area.x0..area.x1 {
            let rgb = ui.surface().rgb(x as u32, y as u32);
            lit += usize::from(rgb != [0, 0, 0]);
            for (hue, count) in hues.iter_mut().enumerate() {
                let others = rgb[(hue + 1) % 3].max(rgb[(hue + 2) % 3]);
                *count += usize::from(rgb[hue] > 100 && others < rgb[hue] / 2);
            }
        }
    }
    (hues, lit)
}

const RED: Color = Color::hex(0xff0000);
const GREEN: Color = Color::hex(0x00ff00);

#[test]
fn each_part_has_its_own_look() {
    let words = "several words here";
    let plain = width(RichText::from(words));
    assert!(width(RichText::new().bold(words)) > plain, "bold is wider");
    // In code, a narrow letter takes as much room as a wide one.
    let code = |text: &str| width(RichText::new().code(text));
    assert_eq!(code("iiii"), code("WWWW"));
    assert!(width("iiii".into()) < width("WWWW".into()));

    let lit = |text| count(&show(text), "t").1;
    let normal = lit(RichText::from(words));
    assert!(
        lit(RichText::new().strike(words)) > normal,
        "the line shows"
    );
    let slanted = show(RichText::new().italic(words)).surface().to_rgba();
    assert_ne!(slanted, show(words.into()).surface().to_rgba());
}

#[test]
fn code_has_a_background_and_nothing_else_does() {
    // Spaces have no glyphs to draw, so what is lit there is the background.
    let lit = |text| count(&show(text), "t").1;
    assert_eq!(
        lit(RichText::new().push("|").bold("     ").push("|")),
        lit("||".into())
    );
    assert!(lit(RichText::new().push("|").code("     ").push("|")) > lit("||".into()) + 200);
}

#[test]
fn a_colour_stays_and_the_rest_follows_the_element() {
    let markup = r#"<main class="flex items-start">
      <p id="t" class="text-2xl text-blue-600" :class="{ 'text-red-600': red }" x-text="text"></p>
    </main>"#;
    let text = RichText::new().push("base ").colored("green", GREEN);
    let mut ui = app(markup, state(text));
    let ([red, green, blue], _) = count(&ui, "t");
    assert!(red == 0 && green > 50 && blue > 50, "{red} {green} {blue}");

    ui.change(|app| app.red = true);
    let ([red, still_green, blue], _) = count(&ui, "t");
    assert!(red > 50 && blue == 0, "{red} {blue}");
    assert_eq!(still_green, green);
}

#[test]
fn a_change_of_style_alone_is_seen() {
    let mut ui = show(RichText::new().push("same"));
    assert_eq!(count(&ui, "t").0[0], 0);
    ui.change(|app| app.text = RichText::new().colored("same", RED));
    assert_eq!(ui.text("t"), Some("same"));
    assert!(count(&ui, "t").0[0] > 20);

    // Nothing changed, so nothing is painted.
    ui.change(|app| app.text = RichText::new().colored("same", RED));
    assert!(ui.last_update().damage.is_none(), "{:?}", ui.last_update());
}

#[test]
fn it_wraps_and_grows_as_it_streams() {
    let markup = r#"<main><p id="t" class="w-64" x-text="text"></p><p id="after">x</p></main>"#;
    let mut ui = app(markup, state(RichText::new()));
    let mut heights = Vec::new();
    for word in 0..40 {
        ui.change(|app| {
            app.text.add("word ", SpanStyle::new());
            match word % 3 {
                0 => app.text.add("bold ", SpanStyle::new().bold()),
                1 => app.text.add("some_code", SpanStyle::new().code()),
                _ => app.text.add(" ", SpanStyle::new()),
            }
        });
        let (text, after) = (ui.node("t").unwrap(), ui.node("after").unwrap());
        assert_eq!(
            text.abs_rect.y1, after.abs_rect.y0,
            "what follows moves down"
        );
        heights.push(text.abs_rect.height());
    }
    assert!(heights.is_sorted());
    assert!(heights[39] > 5 * heights[0], "{heights:?}");
    assert!(ui.last_update().errors.is_empty());
}

#[test]
fn it_goes_in_lists_and_options() {
    let markup = r#"<main>
      <p id="maybe" x-text="maybe"></p>
      <template x-for="line in lines" :key="line.id"><p id="line" x-text="line.text"></p></template>
    </main>"#;
    let mut ui = app(markup, state(RichText::new()));
    assert_eq!(ui.text("maybe"), Some(""));
    ui.change(|app| {
        app.maybe = Some(RichText::new().bold("here"));
        for id in 0..3 {
            let text = RichText::new().push("line ").bold(&id.to_string());
            app.lines.push(Line { id, text });
        }
    });
    assert_eq!(ui.text("maybe"), Some("here"));
    assert_eq!(ui.texts("line"), ["line 0", "line 1", "line 2"]);
}

#[test]
fn markup_can_only_show_it() {
    let cases = [
        (
            r#"<p x-text="text + '!'"></p>"#,
            "cannot add rich text and text",
        ),
        (
            r#"<p x-show="text == plain"></p>"#,
            "cannot compare rich text with text",
        ),
        (r#"<p x-show="text"></p>"#, "needs bool, found rich text"),
        (r#"<input x-model="text">"#, "needs text, found rich text"),
        (r#"<p @click="take(text)"></p>"#, "is text, found rich text"),
        (
            r#"<p x-text="text.spans"></p>"#,
            "rich text has no `.spans`",
        ),
    ];
    for (inside, message) in cases {
        let error = compile(
            &format!("<main>{inside}</main>"),
            &<App as UiState>::table(),
        )
        .expect_err(inside)
        .to_string();
        assert!(error.contains(message), "{inside}: {error}");
    }
}

#[test]
fn the_macro_reads_the_same_type() {
    let module = ui!("tests/screens/rich.html").module().expect("decodes");
    let text = RichText::new().push("from ").bold("the macro");
    let ui = Headless::new(module, state(text)).expect("the tables agree");
    assert_eq!(ui.text("t"), Some("from the macro"));
}
