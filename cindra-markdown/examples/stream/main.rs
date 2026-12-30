//! A long reply in markdown that arrives a few letters at a time, as from a language
//! model.
//!
//!   cargo run -p cindra-markdown --example stream

use std::thread;
use std::time::Duration;

use cindra::prelude::*;
use cindra_markdown::Markdown;

const REPLY: &str = include_str!("reply.md");

#[derive(UiState)]
struct App {
    reply: Markdown,
    busy: bool,
    note: String,
    #[ui(skip)]
    handle: Handle<App>,
    /// Kept open, since on Linux what was copied is gone once it closes.
    #[ui(skip)]
    clipboard: Option<arboard::Clipboard>,
}

#[ui_actions]
impl App {
    fn start(&mut self) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.note.clear();
        self.reply.clear();
        let handle = self.handle.clone();
        thread::spawn(move || {
            let letters: Vec<char> = REPLY.chars().collect();
            for piece in letters.chunks(4) {
                thread::sleep(Duration::from_millis(12));
                let piece: String = piece.iter().collect();
                if !handle.update(move |app| app.reply.push_str(&piece)) {
                    return; // the window has closed
                }
            }
            handle.update(|app| app.busy = false);
        });
    }

    fn copy(&mut self, code: String) {
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        let copied = self
            .clipboard
            .as_mut()
            .is_some_and(|clipboard| clipboard.set_text(code).is_ok());
        self.note = if copied { "Copied" } else { "Could not copy" }.into();
    }
}

fn main() -> cindra::Result {
    cindra::window("Cindra: markdown")
        .size(560, 720)
        .min_size(320, 300)
        .run_with(
            |handle| App {
                reply: Markdown::from(REPLY),
                busy: false,
                note: String::new(),
                handle,
                clipboard: None,
            },
            ui!("examples/stream/stream.html"),
        )
}
