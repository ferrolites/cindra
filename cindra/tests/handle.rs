//! `Handle`: other threads change the app and the screen follows.

use std::thread;

use cindra::prelude::*;
use cindra::runtime::handle::Jobs;
use cindra::runtime::testing::Headless;
use cindra::runtime::view::Input;
use cindra_compiler::compile;

#[derive(UiState)]
struct Message {
    id: u32,
    text: String,
}

#[derive(UiState)]
struct App {
    draft: String,
    messages: Tracked<Vec<Message>>,
    busy: bool,
    #[ui(skip)]
    handle: Handle<App>,
    #[ui(skip)]
    worker: Option<thread::JoinHandle<()>>,
}

#[ui_actions]
impl App {
    fn send(&mut self) {
        let id = self.messages.len() as u32;
        self.messages.push(Message {
            id,
            text: String::new(),
        });
        self.busy = true;
        let handle = self.handle.clone();
        self.worker = Some(thread::spawn(move || {
            for word in ["one ", "two ", "three"] {
                handle.update(move |app| {
                    if let Some(message) = app.messages.iter_mut().find(|m| m.id == id) {
                        message.text.push_str(word);
                    }
                });
            }
            handle.update(|app| app.busy = false);
        }));
    }
}

const MARKUP: &str = r#"
<main class="flex flex-col items-start">
  <input id="draft" class="w-48 h-8" x-model="draft">
  <button id="send" class="w-8 h-8" @click="send()"></button>
  <template x-if="busy"><button id="busy" class="w-8 h-8" @click="send()"></button></template>
  <div>
    <template x-for="message in messages" :key="message.id">
      <span id="message" x-text="message.text"></span>
    </template>
  </div>
</main>
"#;

fn app() -> (Headless<App>, Jobs<App>, Handle<App>) {
    let module = compile(MARKUP, &<App as UiState>::table()).unwrap_or_else(|e| panic!("{e}"));
    let (handle, jobs) = Jobs::new();
    let state = App {
        draft: String::new(),
        messages: Tracked::default(),
        busy: false,
        handle: handle.clone(),
        worker: None,
    };
    let ui = Headless::new(module, state).expect("mounts");
    (ui, jobs, handle)
}

#[test]
fn what_a_thread_sends_is_shown_in_one_update() {
    let (mut ui, jobs, _) = app();
    ui.click("send");
    assert_eq!(ui.texts("message"), [""]);
    assert!(ui.node("busy").is_some());

    // The worker is done, but nothing changes until the window runs its jobs.
    ui.change(|app| app.worker.take().expect("started").join().expect("joins"));
    assert_eq!(ui.texts("message"), [""]);
    assert!(ui.run_jobs(&jobs).damage.is_some());
    assert_eq!(ui.texts("message"), ["one two three"]);
    assert!(ui.node("busy").is_none());
}

#[test]
fn a_burst_is_laid_out_once_and_an_empty_wake_does_nothing() {
    let (mut ui, jobs, handle) = app();
    for id in 0..50 {
        handle.update(move |app| {
            app.messages.push(Message {
                id,
                text: format!("message {id}"),
            });
        });
    }
    let update = ui.run_jobs(&jobs).clone();
    assert_eq!(update.work.layouts, 1);
    assert_eq!(ui.texts("message").len(), 50);

    let update = ui.run_jobs(&jobs).clone();
    assert_eq!(update, Default::default());
}

#[test]
fn a_button_that_goes_away_while_pressed_is_not_clicked() {
    let (mut ui, jobs, handle) = app();
    ui.change(|app| app.busy = true);
    ui.hover("busy");
    ui.handle(Input::PointerPressed);
    handle.update(|app| app.busy = false);
    ui.run_jobs(&jobs);
    ui.handle(Input::PointerReleased);
    assert!(ui.app().messages.is_empty());
}

#[test]
fn typing_goes_on_while_results_arrive() {
    let (mut ui, jobs, handle) = app();
    ui.click("draft");
    ui.handle(Input::Char('a'));
    handle.update(|app| {
        app.messages.push(Message {
            id: 0,
            text: "hi".into(),
        });
    });
    ui.run_jobs(&jobs);
    ui.handle(Input::Char('b'));
    assert_eq!(ui.app().draft, "ab");
    assert_eq!(ui.texts("message"), ["hi"]);
}
