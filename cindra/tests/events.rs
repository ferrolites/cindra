//! Events that a component declares.

use std::fs;
use std::path::PathBuf;

use cindra::prelude::*;
use cindra::runtime::testing::Headless;
use cindra::runtime::view::Input;
use cindra_compiler::compile_file;

#[derive(UiState)]
struct Row {
    id: u32,
    name: String,
}

#[derive(UiState)]
struct App {
    rows: Vec<Row>,
    draft: String,
    log: String,
}

#[ui_actions]
impl App {
    fn note(&mut self, what: String, id: u32) {
        self.log += &format!("{what}{id} ");
    }

    fn sent(&mut self) {
        self.log += "sent ";
    }
}

fn compile(name: &str, screen: &str, files: &[(&str, &str)]) -> Result<Headless<App>, String> {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("events")
        .join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(folder.join("components")).unwrap();
    for (file, text) in files {
        fs::write(folder.join("components").join(file), text).unwrap();
    }
    let path = folder.join("screen.html");
    fs::write(&path, screen).unwrap();
    let compiled = compile_file(&path, &<App as UiState>::table())
        .map_err(|error| error.located(&path).replace('\\', "/"))?;
    let row = |id, name: &str| Row {
        id,
        name: name.into(),
    };
    let state = App {
        rows: vec![row(1, "a"), row(2, "b")],
        draft: String::new(),
        log: String::new(),
    };
    Ok(Headless::new(compiled.module, state).expect("mounts"))
}

#[test]
fn a_handler_reads_the_tag_s_scope_and_the_value() {
    let mut ui = compile(
        "values",
        r#"<main>
          <template x-for="row in rows" :key="row.id">
            <row-view :row="row" @chosen="note($event.name, row.id)" @named="note($event + '!', row.id)"></row-view>
          </template>
        </main>"#,
        &[(
            "row-view.html",
            r#"<props row @chosen @named @unused></props>
            <div>
              <p id="whole" class="h-8" @click="chosen(row)"></p>
              <p id="name" class="h-8" @click="named(row.name)"></p>
              <p id="unused" class="h-8" @click="unused()"></p>
            </div>"#,
        )],
    )
    .unwrap();
    ui.click_nth("whole", 0);
    ui.click_nth("name", 1);
    // Nobody listens to this one.
    ui.click_nth("unused", 0);
    assert_eq!(ui.app().log, "a1 b!2 ");
    assert!(ui.last_update().errors.is_empty());
}

#[test]
fn enter_can_send_an_event_and_click_still_goes_to_the_root() {
    let mut ui = compile(
        "enter",
        r#"<main><send-box :text="draft" @send="sent()" @click="note('click', 0)"></send-box></main>"#,
        &[(
            "send-box.html",
            r#"<props text @send></props>
            <div class="p-4"><input id="box" class="w-48 h-8" x-model="text" @keydown.enter="send()"></div>"#,
        )],
    )
    .unwrap();
    ui.click("box");
    let clicks = ui.app().log.clone();
    ui.handle(Input::Enter);
    assert_eq!(ui.app().log, format!("{clicks}sent "));
}

#[test]
fn mistakes_with_events_are_explained() {
    let component =
        |events: &str, call: &str| format!("<props {events}></props>\n<p @click=\"{call}\"></p>");
    let cases = [
        // The component is wrong.
        ("@go", "og()", "", "my-tag.html:2:1", "did you mean `go`?"),
        (
            "",
            "sent()",
            "",
            "my-tag.html:2:1",
            "declare `@sent` in <props>",
        ),
        (
            "@go",
            "go(1, 2)",
            "",
            "my-tag.html:2:1",
            "an event carries one value",
        ),
        ("@go", "go", "", "my-tag.html:2:1", "write `go()`"),
        (
            "@click",
            "x()",
            "",
            "my-tag.html:1:1",
            "an event of every element",
        ),
        ("@a-b", "x()", "", "my-tag.html:1:1", "cannot be an event"),
        ("@go='x'", "go()", "", "my-tag.html:1:1", "takes no value"),
        // Its tag is.
        (
            "@go",
            "go()",
            "@og=\"sent()\"",
            "screen.html:1:7",
            "did you mean `@go`?",
        ),
        (
            "@go",
            "go()",
            "@go=\"note($event, 1)\"",
            "screen.html:1:7",
            "without a value",
        ),
        (
            "@go",
            "go(1)",
            "@go=\"note($event, 1)\"",
            "screen.html:1:7",
            "is text, found an integer",
        ),
        (
            "@go",
            "go(1)",
            "@go=\"nope()\"",
            "screen.html:1:7",
            "no action `nope`",
        ),
        (
            "@go",
            "go(1)",
            "@click=\"note('a', $event)\"",
            "screen.html:1:7",
            "works only on a component's tag",
        ),
    ];
    for (i, (events, call, tag, place, message)) in cases.into_iter().enumerate() {
        // The root has a click of its own unless the tag brings one.
        let mut file = component(events, call);
        if tag.starts_with("@click") {
            file = file.replace(" @click=\"go(1)\"", "");
        }
        let error = compile(
            &format!("wrong{i}"),
            &format!("<main><my-tag {tag}></my-tag></main>"),
            &[("my-tag.html", &file)],
        )
        .err()
        .unwrap_or_else(|| panic!("case {i} compiles"));
        assert!(error.contains(place), "case {i}: {error}");
        assert!(error.contains(message), "case {i}: {error}");
    }
}
