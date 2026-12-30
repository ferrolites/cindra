//! A team list built from one component, `components/user-card.html`.
//!
//!   cargo run -p cindra --example team
//!
//! Edit the component while this runs and save: every card changes.

use cindra::prelude::*;

#[derive(UiState)]
struct User {
    id: u32,
    name: String,
    role: String,
}

#[derive(UiState)]
struct App {
    users: Tracked<Vec<User>>,
    selected_id: Option<u32>,
}

#[ui_actions]
impl App {
    fn select_user(&mut self, id: u32) {
        self.selected_id = Some(id);
    }

    fn remove_user(&mut self, id: u32) {
        self.users.retain(|user| user.id != id);
    }
}

fn main() -> cindra::Result {
    let user = |id, name: &str, role: &str| User {
        id,
        name: name.into(),
        role: role.into(),
    };
    let app = App {
        users: Tracked::new(vec![
            user(1, "Ada", "Compiler"),
            user(2, "Grace", "Runtime"),
            user(3, "Linus", "Rendering"),
        ]),
        selected_id: None,
    };
    cindra::window("Cindra: team")
        .size(480, 420)
        .run(app, ui!("examples/team/team.html"))
}
