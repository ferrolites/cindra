//! `@keydown.enter`: runs an action from a text input.

use cindra::prelude::*;
use cindra::runtime::testing::Headless;
use cindra::runtime::view::Input;
use cindra_compiler::compile;

#[derive(UiState)]
struct Note {
    id: u32,
    text: String,
}

#[derive(UiState, Default)]
struct App {
    draft: String,
    other: String,
    sent: Vec<String>,
    notes: Vec<Note>,
    saved: u32,
    clicks: u32,
}

#[ui_actions]
impl App {
    fn send(&mut self) {
        self.sent.push(std::mem::take(&mut self.draft));
    }

    fn save(&mut self, id: u32) {
        self.saved = id;
    }

    fn click(&mut self) {
        self.clicks += 1;
    }
}

const MARKUP: &str = r#"
<main class="flex flex-col items-start">
  <input id="draft" class="w-48 h-8" x-model="draft" @click="click()" @keydown.enter="send()">
  <input id="other" class="w-48 h-8" x-model="other">
  <template x-for="note in notes" :key="note.id">
    <input id="note" class="w-48 h-8" x-model="note.text" @keydown.enter="save(note.id)">
  </template>
</main>
"#;

fn app() -> Headless<App> {
    let module = compile(MARKUP, &<App as UiState>::table()).unwrap_or_else(|e| panic!("{e}"));
    let note = |id| Note {
        id,
        text: String::new(),
    };
    let state = App {
        notes: vec![note(7), note(8)],
        ..App::default()
    };
    Headless::new(module, state).expect("mounts")
}

fn type_in(ui: &mut Headless<App>, text: &str) {
    for c in text.chars() {
        ui.handle(Input::Char(c));
    }
}

#[test]
fn enter_sends_and_the_next_message_can_be_typed_at_once() {
    let mut ui = app();
    ui.click("draft");
    type_in(&mut ui, "one");
    ui.handle(Input::Enter);
    assert_eq!(ui.app().sent, ["one"]);
    assert_eq!(ui.text("draft"), Some(""), "the action cleared it");

    type_in(&mut ui, "two");
    ui.handle(Input::Enter);
    assert_eq!(ui.app().sent, ["one", "two"]);
}

#[test]
fn a_click_and_enter_run_their_own_actions() {
    let mut ui = app();
    ui.click("draft");
    assert_eq!(ui.app().clicks, 1);
    assert!(ui.app().sent.is_empty());
    ui.handle(Input::Enter);
    assert_eq!((ui.app().clicks, ui.app().sent.len()), (1, 1));
}

#[test]
fn only_the_focused_input_hears_it() {
    let mut ui = app();
    ui.handle(Input::Enter);
    ui.click("other");
    ui.handle(Input::Enter);
    assert!(ui.app().sent.is_empty());

    ui.click_nth("note", 1);
    ui.handle(Input::Enter);
    assert_eq!(ui.app().saved, 8, "arguments come from its row");
}

#[test]
fn enter_that_ends_a_composition_does_not_send() {
    let mut ui = app();
    ui.click("draft");
    ui.handle(Input::Compose {
        text: "ni".into(),
        cursor: None,
    });
    ui.handle(Input::Enter);
    assert!(ui.app().sent.is_empty());

    ui.handle(Input::Commit("\u{4f60}".into()));
    ui.handle(Input::Enter);
    assert_eq!(ui.app().sent, ["\u{4f60}"]);
}
