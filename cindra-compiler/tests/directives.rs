//! The runtime's fixtures written as markup: compiled, mounted and used.

use cindra_compiler::compile;
use cindra_runtime::state::UiState;
use cindra_runtime::testing::Headless;
use cindra_runtime::testing::counter::Counter;
use cindra_runtime::testing::form::Form;
use cindra_runtime::testing::roster::Roster;
use cindra_runtime::view::Input;

fn app<S: UiState>(source: &str, state: S) -> Headless<S> {
    let module = compile(source, &S::table()).unwrap_or_else(|error| panic!("{error}"));
    Headless::new(module, state).expect("mounts")
}

#[test]
fn the_counter_counts_and_opens_its_panel() {
    let mut ui = app(include_str!("../examples/counter.html"), Counter::default());
    assert!(ui.node("note").is_none());

    ui.click("add");
    assert_eq!(ui.app().count, 1);
    assert_eq!(ui.text("label"), Some("1"));

    ui.click("open");
    assert!(ui.node("panel").expect("panel").visible);
    assert_eq!(ui.text("note"), Some("1"));
    assert!(ui.last_update().errors.is_empty());
}

#[test]
fn the_roster_lists_selects_and_removes() {
    let mut ui = app(
        include_str!("../examples/roster.html"),
        Roster::with_people(1000),
    );
    assert!(ui.nodes("row").len() < 30, "only the rows in view");
    assert_eq!(ui.texts("name")[1], "Person 2");
    assert_eq!(ui.texts("number")[1], "2");

    ui.click_nth("row", 2);
    assert_eq!(ui.app().selected, 3);
    assert_eq!(ui.nodes("star").len(), 1);

    ui.click_nth("remove", 0);
    assert_eq!(ui.texts("name")[0], "Person 2");
    assert!(ui.last_update().errors.is_empty());
}

#[test]
fn the_form_writes_what_is_typed() {
    let mut ui = app(
        include_str!("../examples/form.html"),
        Form::with_tags(&["a", "b"]),
    );
    ui.click("name");
    ui.handle(Input::Char('x'));
    assert_eq!(ui.app().name, "x");
    assert_eq!(ui.text("echo"), Some("x"));

    ui.click_nth("tag", 1);
    ui.handle(Input::Char('!'));
    assert!(ui.app().tags[1].contains('!'), "{:?}", ui.app().tags);
    assert_eq!(ui.app().tags[0], "a");
}

#[test]
fn a_canvas_goes_in_an_if_but_not_in_a_for() {
    let table = Roster::table();
    let canvas = r#"<canvas id="c"></canvas>"#;
    let inside_if = format!(r#"<div><template x-if="selected == 1">{canvas}</template></div>"#);
    compile(&inside_if, &table).unwrap_or_else(|error| panic!("{error}"));

    // An `x-if` inside the loop does not hide the loop.
    let inside_for = format!(
        r#"<div><template x-for="p in people" :key="p.id"><div><template x-if="selected == 1">{canvas}</template></div></template></div>"#
    );
    let error = compile(&inside_for, &table).expect_err("refused");
    assert!(error.to_string().contains("inside an `x-for`"), "{error}");
}

#[test]
fn mistakes_in_directives_are_compile_errors() {
    let cases = [
        ("<p x-text=\"nmae\"></p>", "no field `nmae`"),
        ("<p x-text=\"people\"></p>", "cannot be shown as text"),
        (
            "<p x-show=\"selected\"></p>",
            "needs bool, found an integer",
        ),
        (
            "<p x-show=\"selected == 'a'\"></p>",
            "cannot compare an integer with text",
        ),
        (
            "<p x-show=\"selected = 1\"></p>",
            "assignment is not allowed",
        ),
        ("<p x-text=\"selected - 1\"></p>", "`-` is not supported"),
        (
            "<p x-text=\"people.length\"></p>",
            "`.length` is not supported yet",
        ),
        ("<p @click=\"select()\"></p>", "takes 1 arguments, found 0"),
        (
            "<p @click=\"select('a')\"></p>",
            "argument 1 of `select` is an integer",
        ),
        ("<p @click=\"toggle(selected)\"></p>", "built-in actions"),
        (
            "<p @click.stop=\"add()\"></p>",
            "modifiers are not supported",
        ),
        ("<p @keydown.enter=\"add()\"></p>", "goes on a text <input>"),
        (
            "<input type=\"checkbox\" @keydown.enter=\"add()\">",
            "goes on a text <input>",
        ),
        (
            "<input @keydown.escape=\"add()\">",
            "the only key is `@keydown.enter`",
        ),
        ("<input @keydown.enter=\"select()\">", "takes 1 arguments"),
        (
            "<div x-stick=\"bottom\"></div>",
            "goes on an element that scrolls",
        ),
        (
            "<input class=\"overflow-y-auto\" x-stick=\"bottom\">",
            "goes on an element that scrolls",
        ),
        (
            "<div class=\"overflow-y-auto\" x-stick=\"top\"></div>",
            "write `x-stick=\"bottom\"`",
        ),
        ("<p x-text=\"selected\">and text</p>", "must be empty"),
        ("<input x-model=\"selected\">", "`x-model` needs text"),
        ("<p x-model=\"selected\"></p>", "goes on an <input>"),
        ("<p x-if=\"true\"></p>", "goes on a <template>"),
        (
            "<div><template x-for=\"p in people\"><p></p></template></div>",
            "needs a `:key`",
        ),
        (
            "<div><template x-for=\"p in selected\" :key=\"p\"><p></p></template></div>",
            "x-for needs a list",
        ),
        (
            "<div><template x-for=\"p in people\" :key=\"p.id\"><p></p></template><p x-text=\"p.id\"></p></div>",
            "no field `p`",
        ),
        ("<p :class=\"selected\"></p>", "write `:class` as"),
        (
            "<div :class=\"{ 'text-white': true }\"><p></p></div>",
            "on the element with the text",
        ),
    ];
    for (source, expected) in cases {
        let found = compile(source, &Roster::table()).expect_err(source).message;
        assert!(
            found.contains(expected),
            "{source:?} gave {found:?}, not {expected:?}"
        );
    }
}

#[test]
fn no_expression_makes_the_compiler_panic() {
    let deep = "(".repeat(10_000);
    let nots = "!".repeat(10_000);
    for expression in [&deep, &nots, "a[", "'", "x.", "&", "é", "1 +", ")"] {
        let source = format!("<p x-show=\"{expression}\"></p>");
        assert!(compile(&source, &Roster::table()).is_err());
    }
}
