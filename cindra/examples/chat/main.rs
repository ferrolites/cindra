//! A chat whose replies stream in from another thread. The replies are made up; put
//! a request to a language model in `stream_reply` to make it real.
//!
//!   cargo run -p cindra --example chat

use std::thread;
use std::time::Duration;

use cindra::prelude::*;

#[derive(UiState)]
struct Message {
    id: u32,
    mine: bool,
    text: String,
}

#[derive(UiState)]
struct App {
    draft: String,
    messages: Tracked<Vec<Message>>,
    /// A reply is being written.
    busy: bool,
    next_id: u32,
    #[ui(skip)]
    handle: Handle<App>,
}

#[ui_actions]
impl App {
    fn send(&mut self) {
        let prompt = self.draft.trim().to_string();
        if prompt.is_empty() || self.busy {
            return;
        }
        self.draft.clear();
        self.busy = true;
        self.push(true, prompt.clone());

        // The thread owns what it needs, and changes the app only through the handle.
        let handle = self.handle.clone();
        thread::spawn(move || {
            for (i, part) in stream_reply(&prompt).enumerate() {
                // The bubble appears with the first words, and later ones join it.
                let open = handle.update(move |app| {
                    if i == 0 {
                        app.push(false, part);
                    } else if let Some(message) = app.messages.last_mut() {
                        message.text.push_str(&part);
                    }
                });
                if !open {
                    return; // the window has closed
                }
            }
            handle.update(|app| app.busy = false);
        });
    }
}

impl App {
    fn new(handle: Handle<App>) -> Self {
        let mut app = Self {
            draft: String::new(),
            messages: Tracked::default(),
            busy: false,
            next_id: 0,
            handle,
        };
        app.push(false, "Hi! Ask me anything.".to_string());
        app
    }

    fn push(&mut self, mine: bool, text: String) {
        self.messages.push(Message {
            id: self.next_id,
            mine,
            text,
        });
        self.next_id += 1;
    }
}

/// The parts of a reply, each as slow to arrive as a language model's.
fn stream_reply(prompt: &str) -> impl Iterator<Item = String> {
    let reply = format!(
        "You said \"{prompt}\". I am only an example, so that is all I know about it. \
         These words come one at a time from another thread, while the window stays \
         free: you can type, scroll up to read, or resize it. Scroll back to the end \
         and the list follows the reply again."
    );
    let words: Vec<String> = reply.split_inclusive(' ').map(str::to_string).collect();
    thread::sleep(Duration::from_millis(400));
    words.into_iter().inspect(|_| {
        thread::sleep(Duration::from_millis(40));
    })
}

fn main() -> cindra::Result {
    cindra::window("Cindra: chat")
        .size(460, 560)
        .min_size(300, 300)
        .run_with(App::new, ui!("examples/chat/chat.html"))
}
