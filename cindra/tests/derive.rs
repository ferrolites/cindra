//! An app with no hand-written `UiState`: derived, its table read from this very
//! file by the compiler, and its markup run on a headless screen.

use cindra::prelude::*;
use cindra::runtime::testing::Headless;
use cindra::runtime::view::Input;
use cindra_compiler::{compile, table_from_source};

#[derive(UiState)]
struct User {
    id: u32,
    name: String,
    // Not a type markup knows, and not shown to it.
    #[ui(skip)]
    #[allow(dead_code)]
    secret: std::time::Duration,
}

#[derive(UiState, Default)]
struct App {
    users: Tracked<Vec<User>>,
    selected: Option<u32>,
    search: String,
    #[ui(view)]
    clicks: i64,
    tags: Vec<String>,
}

#[ui_actions]
impl App {
    fn select(&mut self, id: u32) {
        self.selected = Some(id);
        self.clicks += 1;
    }

    fn add(&mut self, name: String) {
        let id = self.users.len() as u32 + 1;
        self.users.push(User {
            id,
            name,
            secret: Default::default(),
        });
    }

    fn rename_first(&mut self) {
        self.users[0].name.push('!');
    }

    fn nothing(&mut self) {}
}

const MARKUP: &str = r#"
<main class="flex flex-col items-start gap-2 p-2">
  <input id="search" class="w-64 h-8 bg-gray-800" x-model="search">
  <button id="add" class="w-24 h-6 bg-blue-600" @click="add(search)">Add</button>
  <button id="rename" class="w-24 h-6 bg-blue-600" @click="rename_first()">Rename</button>
  <button id="nothing" class="w-24 h-6 bg-blue-600" @click="nothing()">Nothing</button>
  <p id="clicks" x-text="clicks"></p>
  <template x-for="user in users" :key="user.id">
    <div id="row" class="w-64 h-6 bg-gray-800" @click="select(user.id)">
      <span id="name" x-text="user.name"></span>
      <template x-if="selected == user.id"><span id="mark">*</span></template>
    </div>
  </template>
</main>
"#;

fn app() -> Headless<App> {
    let module = compile(MARKUP, &<App as UiState>::table()).expect("compiles");
    let mut app = App::default();
    app.add("Ada".into());
    app.tags.push("x".into());
    Headless::new(module, app).expect("mounts")
}

#[test]
fn the_compiler_reads_the_same_table_the_derive_builds() {
    let read = table_from_source(&[include_str!("derive.rs")]).expect("reads");
    let derived = <App as UiState>::table();
    assert_eq!(read, derived);
    assert_eq!(read.schema_hash(), derived.schema_hash());
}

#[test]
fn actions_get_their_arguments_and_the_screen_follows() {
    let mut ui = app();
    assert_eq!(ui.texts("name"), ["Ada"]);

    ui.click("search");
    for c in "Grace".chars() {
        ui.handle(Input::Char(c));
    }
    assert_eq!(ui.app().search, "Grace");

    ui.click("add");
    assert_eq!(ui.texts("name"), ["Ada", "Grace"]);

    ui.click_nth("row", 1);
    assert_eq!(ui.app().selected, Some(2));
    assert_eq!(ui.nodes("mark").len(), 1);
    assert_eq!(ui.text("clicks"), Some("1"));

    // A change deep inside a tracked list.
    ui.click("rename");
    assert_eq!(ui.texts("name"), ["Ada!", "Grace"]);
    assert!(ui.last_update().errors.is_empty());
}

#[test]
fn nothing_runs_when_nothing_changed() {
    let mut ui = app();
    let update = ui.click("nothing");
    assert_eq!(update.work.bindings_run, 0);
}

#[test]
fn a_change_from_outside_is_noticed() {
    let mut ui = app();
    ui.change(|app| app.add("Alan".into()));
    assert_eq!(ui.texts("name"), ["Ada", "Alan"]);
}

#[test]
fn a_source_the_compiler_cannot_follow_says_why() {
    let cases = [
        ("struct App;", "no `#[ui_actions]` block"),
        (
            "#[derive(UiState)] struct App { at: Instant } #[ui_actions] impl App {}",
            "`Instant` is not a type markup knows",
        ),
        ("struct {", "1:"),
    ];
    for (source, expected) in cases {
        let found = table_from_source(&[source]).expect_err(source);
        assert!(found.contains(expected), "{found:?}");
    }
}
