//! `x-stick="bottom"`: a list that stays at its newest item.

use cindra::prelude::*;
use cindra::runtime::testing::Headless;
use cindra::runtime::view::Input;
use cindra_compiler::compile;

#[derive(UiState)]
struct Message {
    id: u32,
    text: String,
}

#[derive(UiState, Default)]
struct App {
    messages: Tracked<Vec<Message>>,
}

#[ui_actions]
impl App {
    fn clear(&mut self) {
        self.messages.clear();
    }
}

const MARKUP: &str = r#"
<main class="flex flex-col h-full">
  <div id="list" class="grow overflow-y-auto flex flex-col gap-2 p-2" x-stick="bottom">
    <template x-for="message in messages" :key="message.id">
      <p id="message" x-text="message.text"></p>
    </template>
  </div>
  <div class="h-12 shrink-0"></div>
</main>
"#;

/// Messages of one to seven lines.
fn message(id: u32) -> Message {
    Message {
        id,
        text: format!(
            "message {id} {}",
            "some words ".repeat(id as usize * 13 % 60)
        ),
    }
}

fn app(count: u32) -> Headless<App> {
    let module = compile(MARKUP, &<App as UiState>::table()).unwrap_or_else(|e| panic!("{e}"));
    let messages = (0..count).map(message).collect::<Vec<_>>().into();
    let mut ui = Headless::new(module, App { messages }).expect("mounts");
    ui.resize(400, 300);
    ui
}

fn push(ui: &mut Headless<App>) {
    ui.change(|app| {
        let id = app.messages.len() as u32;
        app.messages.push(message(id));
    });
}

/// Pixels between the end of the last message and the end of the list, which is the
/// list's padding when it is at its end.
fn below(ui: &Headless<App>) -> i32 {
    let last = ui.nodes("message").last().expect("a message").abs_rect;
    ui.node("list").expect("list").abs_rect.y1 - last.y1
}

fn scroll(ui: &Headless<App>) -> i32 {
    ui.node("list").expect("list").scroll
}

fn wheel(ui: &mut Headless<App>, dy: i32) {
    ui.handle(Input::PointerMoved { x: 100, y: 100 });
    ui.handle(Input::Wheel { dy });
}

#[test]
fn it_opens_at_the_end_and_follows_new_messages() {
    let mut ui = app(40);
    assert_eq!(below(&ui), 8);
    for _ in 0..20 {
        push(&mut ui);
        assert_eq!(below(&ui), 8);
    }
}

#[test]
fn a_short_list_starts_at_the_top_and_follows_once_it_is_full() {
    let mut ui = app(1);
    assert_eq!(scroll(&ui), 0);
    assert_eq!(ui.nodes("message")[0].abs_rect.y0, 8);
    for _ in 0..30 {
        push(&mut ui);
    }
    assert!(scroll(&ui) > 0);
    assert_eq!(below(&ui), 8);
}

#[test]
fn it_follows_a_message_that_grows() {
    let mut ui = app(40);
    for _ in 0..50 {
        ui.change(|app| app.messages.last_mut().expect("one").text.push_str("word "));
        assert_eq!(below(&ui), 8);
    }
}

#[test]
fn reading_further_up_is_left_alone_until_the_end_is_reached_again() {
    let mut ui = app(40);
    wheel(&mut ui, -200);
    let reading = scroll(&ui);
    push(&mut ui);
    ui.change(|app| app.messages.last_mut().expect("one").text.push_str("more "));
    assert_eq!(scroll(&ui), reading);

    wheel(&mut ui, 100_000);
    assert_eq!(below(&ui), 8);
    push(&mut ui);
    assert_eq!(below(&ui), 8);
}

#[test]
fn it_stays_at_the_end_when_resized_or_emptied() {
    let mut ui = app(40);
    for (width, height) in [(400, 200), (250, 200), (700, 500)] {
        ui.resize(width, height);
        assert_eq!(below(&ui), 8, "{width} by {height}");
    }
    ui.change(App::clear);
    assert_eq!(scroll(&ui), 0);
    for _ in 0..40 {
        push(&mut ui);
    }
    assert_eq!(below(&ui), 8);
}

#[test]
fn a_reload_keeps_following_or_keeps_the_place() {
    let table = <App as UiState>::table();
    let taller = compile(&MARKUP.replace("gap-2", "gap-8"), &table).expect("compiles");
    let mut ui = app(40);
    ui.reload(taller.clone()).expect("reloads");
    assert_eq!(below(&ui), 8);

    for up in [-200, -100_000] {
        let mut ui = app(40);
        wheel(&mut ui, up);
        let reading = scroll(&ui);
        ui.reload(taller.clone()).expect("reloads");
        assert_eq!(scroll(&ui), reading);
    }
}
