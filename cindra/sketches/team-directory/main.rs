//! API sketch: what writing a Cindra app should feel like.
//!
//! This file is NOT compiled. It lives outside `src/` and `examples/` on
//! purpose, and uses types that do not exist yet. It is the target the runtime's
//! public API is designed against. See README.md next to it.

use cindra::prelude::*;

// ---------------------------------------------------------------------------
// State: plain structs. The derive describes them to the runtime.
// ---------------------------------------------------------------------------

#[derive(UiState, Clone)]
struct User {
    id: u32,
    name: String,
    role: String,
}

#[derive(UiState, Default)]
struct App {
    search: String,
    selected: Option<u32>,

    // `Tracked` lets the runtime notice `.push()` without comparing the list.
    users: Tracked<Vec<User>>,

    // Bindable, but left out of undo and restart-restore.
    #[ui(view)]
    menu_open: bool,

    // Invisible to markup and to snapshots.
    #[ui(skip)]
    db: Option<Database>,
}

// ---------------------------------------------------------------------------
// Behaviour: ordinary methods. Markup can call the ones in this block.
// ---------------------------------------------------------------------------

#[ui_actions]
impl App {
    /// `@click="select_user(user.id)"`
    fn select_user(&mut self, id: u32) {
        self.selected = Some(id);
    }

    /// An action may take `ctx` as its last argument to reach the runtime.
    /// Markup does not pass it: `@click="reload()"`.
    fn reload(&mut self, ctx: &mut Ctx) {
        let db = self.db.clone();
        // Runs off the UI thread. The callback comes back on it, with `&mut self`.
        ctx.spawn(
            async move { db.load_users().await },
            |app: &mut App, users| match users {
                Ok(users) => *app.users = users,
                Err(error) => app.show_error(error),
            },
        );
    }

    /// Readable from markup like a field: `x-for="i in visible_users"`.
    /// Dependencies (`search`, `users`) are found by the macro.
    #[ui_computed]
    fn visible_users(&self) -> Vec<usize> {
        let query = self.search.to_lowercase();
        self.users
            .iter()
            .enumerate()
            .filter(|(_, user)| user.name.to_lowercase().contains(&query))
            .map(|(index, _)| index)
            .collect()
    }
}

// Not an action: markup cannot call this.
impl App {
    fn show_error(&mut self, _error: DbError) {}
}

// ---------------------------------------------------------------------------
// Starting it.
// ---------------------------------------------------------------------------

fn main() -> cindra::Result {
    // The shortest form: the window gets default title and size.
    //
    //     App::default().run(ui!("ui/index.html"))
    //
    // With options:
    cindra::window("Team directory")
        .size(960, 640)
        .min_size(480, 320)
        .run(App::default(), ui!("ui/index.html"))
}

// `ui!` picks the source for you, so there is nothing to switch between dev and
// release:
//
//   debug builds    read `ui/index.html` from disk and reload it when it changes
//   release builds  use the module the build script compiled into the binary
//
// It expands to a `cindra::UiSource` and is documented as a macro in the
// `cindra` crate, as DESIGN.md requires.
