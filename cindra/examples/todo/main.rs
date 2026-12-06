//! A to-do list: plain Rust for the app, HTML for the screen.
//!
//!   cargo run -p cindra --example todo
//!
//! This is a debug build, so it is in dev mode: edit `todo.html` next to this
//! file and save, and the window updates and keeps your to-dos. A change to this
//! file needs the program started again.
//!
//!   cargo run -p cindra --example todo --release
//!
//! A release build shows the screen compiled into it and watches nothing.

use cindra::prelude::*;

#[derive(UiState)]
struct Todo {
    id: u32,
    title: String,
    done: bool,
}

#[derive(UiState, Default)]
struct App {
    draft: String,
    todos: Tracked<Vec<Todo>>,
    next_id: u32,
}

#[ui_actions]
impl App {
    fn add(&mut self) {
        let title = self.draft.trim().to_string();
        if title.is_empty() {
            return;
        }
        self.next_id += 1;
        self.todos.push(Todo {
            id: self.next_id,
            title,
            done: false,
        });
        self.draft.clear();
    }

    fn toggle_done(&mut self, id: u32) {
        if let Some(todo) = self.todos.iter_mut().find(|todo| todo.id == id) {
            todo.done = !todo.done;
        }
    }

    fn remove(&mut self, id: u32) {
        self.todos.retain(|todo| todo.id != id);
    }
}

fn main() -> cindra::Result {
    cindra::window("Cindra: to-do")
        .size(420, 520)
        .run(App::default(), ui!("examples/todo/todo.html"))
}
