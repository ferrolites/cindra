//! Components: files in `components/` used as elements.

use std::fs;
use std::path::PathBuf;

use cindra::prelude::*;
use cindra::runtime::testing::Headless;
use cindra::runtime::view::Input;
use cindra_compiler::compile_file;

#[derive(UiState)]
struct User {
    id: u32,
    name: String,
    role: String,
    tags: Vec<String>,
}

#[derive(UiState)]
struct App {
    users: Vec<User>,
    selected_id: Option<u32>,
    title: String,
    open: bool,
    clicks: u32,
}

#[ui_actions]
impl App {
    fn select_user(&mut self, id: u32) {
        self.selected_id = Some(id);
    }

    fn remove_user(&mut self, id: u32) {
        self.users.retain(|user| user.id != id);
    }

    fn click(&mut self) {
        self.clicks += 1;
    }
}

fn state() -> App {
    let user = |id, name: &str, role: &str, tags: &[&str]| User {
        id,
        name: name.into(),
        role: role.into(),
        tags: tags.iter().map(|tag| tag.to_string()).collect(),
    };
    App {
        users: vec![
            user(1, "Ada", "Compiler", &["a", "b"]),
            user(2, "Grace", "Runtime", &["c"]),
        ],
        selected_id: None,
        title: "Team".into(),
        open: false,
        clicks: 0,
    }
}

/// A folder with `screen.html` and the given files, and the path of the screen.
fn write(name: &str, screen: &str, files: &[(&str, &str)]) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("components")
        .join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(folder.join("components")).unwrap();
    for (file, text) in files {
        fs::write(folder.join(file), text).unwrap();
    }
    let path = folder.join("screen.html");
    fs::write(&path, screen).unwrap();
    path
}

fn app(name: &str, screen: &str, files: &[(&str, &str)]) -> Headless<App> {
    let path = write(name, screen, files);
    let compiled = compile_file(&path, &<App as UiState>::table())
        .unwrap_or_else(|error| panic!("{}", error.located(&path)));
    Headless::new(compiled.module, state()).expect("mounts")
}

/// What the compiler says, with the folder left out and `/` in every path.
fn error(name: &str, screen: &str, files: &[(&str, &str)]) -> String {
    let path = write(name, screen, files);
    let error = compile_file(&path, &<App as UiState>::table())
        .err()
        .expect("does not compile");
    let folder = format!(
        "{}{}",
        path.parent().unwrap().display(),
        std::path::MAIN_SEPARATOR
    );
    error.located(&path).replace(&folder, "").replace('\\', "/")
}

/// Asserts that `error` has `start` at its beginning and mentions `rest`.
fn assert_says(error: &str, start: &str, rest: &str) {
    assert!(error.starts_with(start), "{error}");
    assert!(error.contains(rest), "{error}");
}

const CARD: &str = r#"<ui-props name active="false" note="'none'"></ui-props>
<div class="p-2 bg-zinc-900" :class="{ 'bg-blue-500': active }">
  <p id="name" x-text="name"></p>
  <p id="note" x-text="note"></p>
  <template x-if="!active"><p id="idle">idle</p></template>
  <slot></slot>
</div>"#;

#[test]
fn the_example_of_the_specification_runs_through_the_macro() {
    let module = ui!("examples/team/team.html").module().expect("decodes");
    let mut ui = Headless::new(module, state()).expect("mounts");
    let all = |ui: &Headless<App>| ui.surface().to_rgba();
    let before = all(&ui);
    ui.change(|app| app.select_user(2));
    assert!(ui.last_update().errors.is_empty());
    assert_ne!(all(&ui), before, "the selected card has a blue border");
}

#[test]
fn props_follow_the_state_they_are_made_from() {
    let mut ui = app(
        "props",
        r#"<main>
          <template x-for="user in users" :key="user.id">
            <user-card :name="user.name" :active="selected_id == user.id">
              <button id="select" class="w-16 h-8" @click="select_user(user.id)">Select</button>
            </user-card>
          </template>
        </main>"#,
        &[("components/user-card.html", CARD)],
    );
    assert_eq!(ui.texts("name"), ["Ada", "Grace"]);
    assert_eq!(ui.texts("note"), ["none", "none"]);
    // `!active` is the opposite of the whole comparison, not of its first part.
    assert_eq!(ui.nodes("idle").len(), 2);

    ui.click_nth("select", 1);
    assert_eq!(ui.app().selected_id, Some(2));
    assert_eq!(ui.nodes("idle").len(), 1);

    ui.change(|app| app.users[0].name = "Alan".into());
    assert_eq!(ui.texts("name"), ["Alan", "Grace"]);
    assert!(ui.last_update().errors.is_empty());
}

#[test]
fn a_prop_can_be_a_struct_a_list_or_something_to_type_in() {
    let mut ui = app(
        "paths",
        r#"<main>
          <template x-for="user in users" :key="user.id">
            <user-row :user="user" :tags="user.tags"></user-row>
          </template>
          <text-box :value="title"></text-box>
        </main>"#,
        &[
            (
                "components/user-row.html",
                r#"<ui-props user tags></ui-props>
                <div>
                  <p id="role" x-text="user.role"></p>
                  <p id="first" x-text="tags[0]"></p>
                  <template x-for="(user, i) in tags" :key="i">
                    <p id="tag" x-text="user"></p>
                  </template>
                </div>"#,
            ),
            (
                "components/text-box.html",
                r#"<ui-props value></ui-props>
                <input id="box" class="w-48 h-8" x-model="value">"#,
            ),
        ],
    );
    assert_eq!(ui.texts("role"), ["Compiler", "Runtime"]);
    assert_eq!(ui.texts("first"), ["a", "c"]);
    // The loop's own `user` hides the prop.
    assert_eq!(ui.texts("tag"), ["a", "b", "c"]);

    ui.click("box");
    ui.handle(Input::Char('!'));
    assert!(ui.app().title.contains('!'), "{}", ui.app().title);
}

#[test]
fn slots_are_read_where_they_are_written() {
    // `row` is the name of a loop variable on both sides, and `title` is a field of
    // the app and a prop of the component.
    let ui = app(
        "slots",
        r#"<main>
          <template x-for="row in users" :key="row.id">
            <tag-list :tags="row.tags" title="Tags">
              <p id="given" x-text="row.name + ' ' + title"></p>
              <p slot="foot" id="foot" x-text="row.role"></p>
            </tag-list>
          </template>
        </main>"#,
        &[(
            "components/tag-list.html",
            r#"<ui-props tags title></ui-props>
            <div>
              <p id="own" x-text="title"></p>
              <template x-for="(row, i) in tags" :key="i">
                <div><p id="tag" x-text="row"></p><slot></slot></div>
              </template>
              <slot name="foot"></slot>
              <slot name="extra">Nothing extra</slot>
            </div>"#,
        )],
    );
    assert_eq!(ui.texts("own"), ["Tags", "Tags"]);
    assert_eq!(ui.texts("tag"), ["a", "b", "c"]);
    assert_eq!(ui.texts("given"), ["Ada Team", "Ada Team", "Grace Team"]);
    assert_eq!(ui.texts("foot"), ["Compiler", "Runtime"]);
}

#[test]
fn components_nest_and_pass_their_slot_on() {
    let mut ui = app(
        "nested",
        r#"<main>
          <outer-box id="a" :label="title" @click="click()">
            <outer-box id="b" label="inside"><p id="deep" x-text="title"></p></outer-box>
          </outer-box>
        </main>"#,
        &[
            (
                "components/outer-box.html",
                r#"<ui-props label></ui-props>
                <inner-box :text="label + '!'"><slot></slot></inner-box>"#,
            ),
            (
                "components/inner-box.html",
                r#"<ui-props text></ui-props>
                <div class="p-4"><span x-text="text"></span><slot></slot></div>"#,
            ),
        ],
    );
    assert_eq!(ui.text("deep"), Some("Team"));
    // An `id` and an event go through both roots, to the element at the end.
    let (a, b) = (ui.node("a").unwrap(), ui.node("b").unwrap());
    assert!(a.abs_rect.height() > b.abs_rect.height());
    ui.click("a");
    assert_eq!(ui.app().clicks, 1);
}

#[test]
fn classes_on_the_tag_win_over_those_of_the_root() {
    let ui = app(
        "classes",
        r#"<link rel="stylesheet" href="style.css">
        <main class="items-start">
          <color-box id="plain"></color-box>
          <color-box id="changed" class="w-8 brand"></color-box>
          <color-box id="bound" :class="{ 'bg-black': !open }"></color-box>
        </main>"#,
        &[
            ("style.css", ".brand { background: #ff0000; }"),
            ("components/look.css", ".soft { background: #00ff00; }"),
            (
                "components/color-box.html",
                r#"<link rel="stylesheet" href="look.css">
                <link rel="stylesheet" href="../style.css">
                <div class="w-16 h-8 soft"></div>"#,
            ),
        ],
    );
    let color = |id: &str| {
        let area = ui.node(id).unwrap().abs_rect;
        ui.surface().rgb(area.x0 as u32 + 2, area.y0 as u32 + 2)
    };
    assert_eq!(color("plain"), [0, 0xff, 0]);
    assert_eq!(color("changed"), [0xff, 0, 0]);
    assert_eq!(color("bound"), [0, 0, 0]);
    assert_eq!(ui.node("plain").unwrap().abs_rect.width(), 64);
    assert_eq!(ui.node("changed").unwrap().abs_rect.width(), 32);
}

#[test]
fn text_in_a_tag_fills_the_slot() {
    let ui = app(
        "text",
        r#"<main class="flex">
          <push-button id="given">Save everything</push-button>
          <push-button id="fallback"></push-button>
        </main>"#,
        &[(
            "components/push-button.html",
            r#"<button class="flex"><slot>OK</slot></button>"#,
        )],
    );
    let width = |id: &str| ui.node(id).unwrap().abs_rect.width();
    assert!(width("fallback") > 0);
    assert!(width("given") > 2 * width("fallback"));
}

#[test]
fn every_file_is_reported_so_that_a_change_is_seen() {
    let path = write(
        "files",
        "<main><a-b></a-b><a-b></a-b></main>",
        &[
            ("components/a-b.html", "<div><c-d></c-d></div>"),
            (
                "components/c-d.html",
                r#"<link rel="stylesheet" href="c.css"><p></p>"#,
            ),
            ("components/c.css", ".x { width: 1px; }"),
            // Not used, so its mistakes do not matter.
            ("components/e-f.html", "<nonsense>"),
        ],
    );
    let compiled = compile_file(&path, &<App as UiState>::table()).unwrap();
    let names: Vec<_> = compiled
        .files
        .iter()
        .map(|file| file.file_name().unwrap().to_str().unwrap())
        .collect();
    assert_eq!(names, ["screen.html", "a-b.html", "c-d.html", "c.css"]);
}

#[test]
fn mistakes_in_a_tag_point_at_the_tag() {
    let cases = [
        ("<user-crad></user-crad>", "did you mean <user-card>?"),
        ("<user-card></user-card>", "<user-card> needs `name`"),
        (
            r#"<user-card name="a" nome="b"></user-card>"#,
            "has no prop `nome`; did you mean `name`?",
        ),
        (
            r#"<user-card name="a" :name="title"></user-card>"#,
            "`name` and `:name` are the same prop",
        ),
        (
            r#"<user-card name="a" active="true"></user-card>"#,
            "write `:active=",
        ),
        (
            r#"<user-card :name="titel"></user-card>"#,
            "the app has no field `titel`",
        ),
        (
            r#"<user-card name="a" x-show="open"></user-card>"#,
            "put it on an element around it",
        ),
        (r#"<user-card name="a" class="nope"></user-card>"#, "nope"),
        (
            r#"<user-card name="a" @click="nope()"></user-card>"#,
            "the app has no action `nope`",
        ),
        (
            r#"<user-card name="a"><p slot="foot"></p></user-card>"#,
            "has no slot `foot`",
        ),
        (r#"<div slot="foot"></div>"#, "directly inside a component"),
        ("<div><slot></slot></div>", "belongs in a component"),
    ];
    for (i, (tag, message)) in cases.into_iter().enumerate() {
        let screen = format!("<main>\n  {tag}\n</main>");
        let found = error(
            &format!("tag{i}"),
            &screen,
            &[("components/user-card.html", CARD)],
        );
        assert_says(&found, "screen.html:2:", message);
    }
}

#[test]
fn mistakes_in_a_component_point_at_its_file_and_name_the_tag() {
    let cases = [
        (r#"<p x-text="nmae"></p>"#, "did you mean `name`?"),
        (r#"<p x-text="title"></p>"#, "pass it as a prop"),
        (
            r#"<p @click="click()"></p>"#,
            "a component cannot see the app",
        ),
        (r#"<p x-text="name.first"></p>"#, "with nothing inside it"),
        (r#"<p x-show="name"></p>"#, "needs bool, found text"),
        (r#"<p class="nope"></p>"#, "nope"),
        ("<my-card name=\"x\"></my-card>", "cannot contain itself"),
    ];
    for (i, (inside, message)) in cases.into_iter().enumerate() {
        let card = format!("<ui-props name></ui-props>\n<div>\n  {inside}\n</div>");
        let found = error(
            &format!("inside{i}"),
            "<main>\n  <my-card name=\"Ada\"></my-card>\n</main>",
            &[("components/my-card.html", &card)],
        );
        assert_says(&found, "components/my-card.html:3:3: ", message);
        assert!(
            found.ends_with("\n  in <my-card> at screen.html:2:3"),
            "{found}"
        );
    }
}

#[test]
fn mistakes_in_the_shape_of_a_component_are_found() {
    let cases = [
        (
            "<ui-props @copy></ui-props><p></p>",
            "cannot declare events",
        ),
        ("<ui-props class></ui-props><p></p>", "cannot be a prop"),
        ("<ui-props a-b></ui-props><p></p>", "cannot be a prop"),
        (
            "<ui-props a=\"open\"></ui-props><p></p>",
            "A default is a value",
        ),
        ("<ui-props>x</ui-props><p></p>", "<ui-props> is empty"),
        ("<p></p><ui-props a></ui-props>", "before the root element"),
        ("<slot></slot>", "root cannot be a <slot>"),
        (
            "<div><slot></slot><slot></slot></div>",
            "already in the component",
        ),
        ("<div><slot id=\"a\"></slot></div>", "it takes only `name`"),
    ];
    for (i, (component, message)) in cases.into_iter().enumerate() {
        let found = error(
            &format!("shape{i}"),
            "<main><my-card></my-card></main>",
            &[("components/my-card.html", component)],
        );
        assert_says(&found, "components/my-card.html:1:", message);
    }
}

#[test]
fn what_cannot_work_is_refused() {
    let twice = "<main><my-card></my-card><my-card></my-card></main>";
    let once = "<main>\n<my-card @click=\"click()\"></my-card>\n</main>";
    let cases = [
        (twice, "<p id=\"a\"></p>", "can be used only once"),
        (once, "<p @click=\"x()\"></p>", "already has `@click`"),
        (
            once,
            "<template x-if=\"true\"><p></p></template>",
            "root is a <template>",
        ),
    ];
    for (i, (screen, component, message)) in cases.into_iter().enumerate() {
        let found = error(
            &format!("refused{i}"),
            screen,
            &[("components/my-card.html", component)],
        );
        assert!(found.contains(message), "{found}");
    }
    let found = error(
        "no_dash",
        "<main><card></card></main>",
        &[("components/card.html", "<p></p>")],
    );
    assert!(found.contains("needs a `-`"), "{found}");
    let found = error("props", "<ui-props a></ui-props><main></main>", &[]);
    assert!(found.contains("belongs in a component"), "{found}");
}

#[test]
fn components_that_multiply_stop_at_a_limit() {
    // Each level uses the next one ten times, which would be 10^8 elements.
    let mut files = Vec::new();
    for level in 0..8 {
        let next = format!("<l-{0}></l-{0}>", level + 1);
        files.push((
            format!("components/l-{level}.html"),
            format!("<div>{}</div>", next.repeat(10)),
        ));
    }
    files.push(("components/l-8.html".into(), "<p></p>".into()));
    let files: Vec<_> = files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let found = error("many", "<main><l-0></l-0></main>", &files);
    assert!(found.contains("too many elements"), "{found}");
}
