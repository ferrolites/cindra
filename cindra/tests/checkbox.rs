//! `<input type="checkbox" x-model="...">`: shows a `bool` and flips it on click.

use cindra::prelude::*;
use cindra::runtime::testing::Headless;
use cindra_compiler::compile;

#[derive(UiState)]
struct Task {
    id: u32,
    done: bool,
}

#[derive(UiState, Default)]
struct App {
    agreed: bool,
    #[ui(view)]
    clicks: u32,
    tasks: Vec<Task>,
}

#[ui_actions]
impl App {
    fn count(&mut self) {
        self.clicks += 1;
    }
}

const MARKUP: &str = r#"
<main class="flex flex-col items-start gap-2 p-2">
  <input id="agree" type="checkbox" x-model="agreed" @click="count()">
  <template x-if="agreed"><span id="thanks">Thanks</span></template>
  <template x-for="task in tasks" :key="task.id">
    <input id="done" type="checkbox" class="bg-zinc-800 border-zinc-600" x-model="task.done">
  </template>
</main>
"#;

fn app() -> Headless<App> {
    let module = compile(MARKUP, &<App as UiState>::table()).unwrap_or_else(|e| panic!("{e}"));
    let state = App {
        tasks: vec![Task { id: 1, done: false }, Task { id: 2, done: true }],
        ..App::default()
    };
    Headless::new(module, state).expect("mounts")
}

#[test]
fn a_click_flips_the_field_and_the_mark() {
    let mut ui = app();
    assert_eq!(ui.text("agree"), Some(""));
    assert!(ui.node("thanks").is_none());

    ui.click("agree");
    assert!(ui.app().agreed);
    assert_eq!(ui.text("agree"), Some("\u{2713}"));
    assert!(ui.node("thanks").is_some());
    // The click's own action still runs, after the field has flipped.
    assert_eq!(ui.app().clicks, 1);

    ui.click("agree");
    assert!(!ui.app().agreed);
    assert_eq!(ui.text("agree"), Some(""));
    assert!(ui.last_update().errors.is_empty());
}

#[test]
fn each_row_flips_its_own_item() {
    let mut ui = app();
    assert_eq!(ui.texts("done"), ["", "\u{2713}"]);

    ui.click_nth("done", 0);
    assert!(ui.app().tasks[0].done);
    assert!(ui.app().tasks[1].done);
    assert_eq!(ui.texts("done"), ["\u{2713}", "\u{2713}"]);
    assert!(ui.last_update().errors.is_empty());
}

#[test]
fn a_checkbox_needs_a_bool() {
    let markup = r#"<main><input type="checkbox" x-model="clicks"></main>"#;
    let error = compile(markup, &<App as UiState>::table()).unwrap_err();
    assert!(error.to_string().contains("x-model"), "{error}");
}

#[test]
fn a_text_input_still_needs_text() {
    let markup = r#"<main><input x-model="agreed"></main>"#;
    assert!(compile(markup, &<App as UiState>::table()).is_err());
}
