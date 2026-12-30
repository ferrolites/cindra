//! The kit's own components, shown by an example of the kit itself.
//!
//!   cargo run -p cindra-test-kit --example gallery

use cindra::prelude::*;
use cindra_test_kit::Note;

#[derive(UiState)]
struct App {
    notes: Vec<Note>,
    picked: u32,
}

#[ui_actions]
impl App {
    fn pick(&mut self, id: u32) {
        self.picked = id;
    }

    fn clear(&mut self) {
        self.notes.clear();
    }
}

fn main() -> cindra::Result {
    let app = App {
        notes: cindra_test_kit::notes(&["One", "Two", "Three"]),
        picked: 0,
    };
    cindra::window("Cindra: kit")
        .size(420, 420)
        .run(app, ui!("examples/gallery.html"))
}
