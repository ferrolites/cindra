//! Your own class names, from style sheets.

use std::fs;
use std::path::{Path, PathBuf};

use cindra_compiler::{compile, compile_file};
use cindra_ir::{ActionIdx, Decl, FieldIdx, FieldTable, Length, Side, State};
use cindra_runtime::state::{StateError, StateStep, UiState, Value};
use cindra_runtime::testing::Headless;

struct NoState;

impl UiState for NoState {
    fn table() -> FieldTable {
        FieldTable {
            structs: Vec::new(),
            actions: Vec::new(),
        }
    }

    fn read(&self, _: FieldIdx, _: &[StateStep]) -> Result<Value<'_>, StateError> {
        Err(StateError::NoSuchField)
    }

    fn call(&mut self, _: ActionIdx, _: &[Value<'static>]) -> Result<(), StateError> {
        Err(StateError::NoSuchAction)
    }

    fn take_changed(&mut self) -> Vec<FieldIdx> {
        Vec::new()
    }
}

/// A folder holding `page.html` and `style.css`, and the path of the page.
fn screen(name: &str, html: &str, css: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("style.css"), css).unwrap();
    fs::write(folder.join("page.html"), html).unwrap();
    folder.join("page.html")
}

const LINK: &str = r#"<link rel="stylesheet" href="style.css">"#;

fn error(page: &Path) -> String {
    let error = compile_file(page, &NoState::table())
        .err()
        .expect("does not compile");
    error
        .located(page)
        .replace(&page.parent().unwrap().display().to_string(), "")
}

#[test]
fn a_class_stands_for_its_declarations() {
    let page = screen(
        "plain",
        &format!(r#"{LINK}<div><div id="box" class="card"></div></div>"#),
        ".card { width: 64px; height: 2rem; padding: 4px 8px; background: #2563eb; border-radius: 6px; }",
    );
    let compiled = compile_file(&page, &NoState::table()).expect("compiles");
    assert_eq!(compiled.files.len(), 2);

    let ui = Headless::new(compiled.module, NoState).unwrap();
    let area = ui.node("box").unwrap().abs_rect;
    assert_eq!((area.width(), area.height()), (64, 32));
    assert_eq!(ui.surface().rgb(30, 10), [0x25, 0x63, 0xeb]);
}

#[test]
fn apply_reuses_utility_classes_and_hover_becomes_a_variant() {
    let page = screen(
        "apply",
        &format!(r#"{LINK}<div><div id="b" class="btn"></div></div>"#),
        ".btn { @apply w-8 h-8 bg-blue-600; }
.btn:hover { @apply bg-blue-500; }",
    );
    let module = compile_file(&page, &NoState::table()).unwrap().module;
    let style = &module.styles[module.nodes[1].style.0 as usize];
    assert_eq!(style.variants.len(), 1);
    assert_eq!(style.variants[0].0, State::Hover);

    let ui = Headless::new(module, NoState).unwrap();
    assert_eq!(ui.surface().rgb(4, 4), [0x25, 0x63, 0xeb]);
}

#[test]
fn classes_apply_in_the_order_written_whatever_their_source() {
    let css = ".roomy { padding: 20px; }";
    let padding_left = |classes: &str, name: &str| {
        let page = screen(
            name,
            &format!(r#"{LINK}<div class="{classes}"></div>"#),
            css,
        );
        let module = compile_file(&page, &NoState::table()).unwrap().module;
        let style = &module.styles[module.nodes[0].style.0 as usize];
        style.base.iter().rev().find_map(|decl| match decl {
            Decl::Padding(Side::Left, px) => Some(*px),
            _ => None,
        })
    };
    assert_eq!(padding_left("roomy p-1", "order_a"), Some(4.0));
    assert_eq!(padding_left("p-1 roomy", "order_b"), Some(20.0));
}

#[test]
fn custom_classes_work_in_class_objects_and_several_sheets_add_up() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("two");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("a.css"), ".one { width: 10px; }").unwrap();
    fs::write(folder.join("b.css"), ".two { height: 12px; }").unwrap();
    let page = folder.join("page.html");
    fs::write(
        &page,
        r#"<link rel="stylesheet" href="a.css"><link rel="stylesheet" href="b.css">
           <div class="one"></div>"#,
    )
    .unwrap();

    let compiled = compile_file(&page, &NoState::table()).unwrap();
    assert_eq!(compiled.files.len(), 3);
    let style = &compiled.module.styles[0];
    assert!(style.base.contains(&Decl::Width(Length::Px(10.0))));
}

#[test]
fn mistakes_in_a_sheet_name_the_sheet_and_the_place() {
    let cases = [
        (
            ".a { float: left; }",
            "style.css:1:6: unsupported property `float`",
        ),
        (".a { border: 1px solid red; }", "not a colour"),
        (".a { border-top: 1px; }", "same on every side"),
        (".a { width: var(--no); }", "not defined in `:root`"),
        (
            ":root { --a: var(--a); } .a { width: var(--a); }",
            "without end",
        ),
        (":root { width: 1px; }", "only variables"),
        (".a { --x: 1px; }", "declare variables in `:root`"),
        (".a { width: 10em; }", "not a length"),
        (".a { background: red; }", "not a colour"),
        ("div { width: 1px; }", "a selector is one class"),
        (".a .b { width: 1px; }", "a selector is one class"),
        (".a:focus { width: 1px; }", "a selector is one class"),
        (".a:hover { width: 1px; }", "only a background can change"),
        (".p-4 { width: 1px; }", "built-in class"),
        (".a { @apply nonsense; }", "unsupported class `nonsense`"),
        (".a { width: 1px !important; }", "!important"),
        ("@media print { }", "at-rules are not supported"),
        (".a { width: 1px", "never closed"),
        (".a { .b { } }", "cannot be nested"),
        (".a { width }", "needs a `:`"),
    ];
    for (css, expected) in cases {
        let page = screen("errors", &format!("{LINK}<div class=\"a\"></div>"), css);
        let found = error(&page);
        assert!(
            found.contains(expected),
            "{css:?} gave {found:?}, not {expected:?}"
        );
        assert!(found.contains("style.css"), "{found:?}");
    }
}

#[test]
fn a_bad_link_or_a_misplaced_one_is_an_error() {
    let cases = [
        (
            r#"<link rel="icon" href="style.css"><div></div>"#,
            "write a link as",
        ),
        (r#"<link rel="stylesheet"><div></div>"#, "write a link as"),
        (
            r#"<link rel="stylesheet" href="nope.css"><div></div>"#,
            "cannot read",
        ),
        (
            r#"<div><link rel="stylesheet" href="style.css"></div>"#,
            "before the root",
        ),
        (
            "<style>.a{}</style><div></div>",
            "write rules in a .css file",
        ),
        (r#"<link rel="stylesheet" href="style.css">"#, "no element"),
    ];
    for (html, expected) in cases {
        let page = screen("links", html, "");
        let found = error(&page);
        assert!(found.contains(expected), "{html:?} gave {found:?}");
    }
    let linked = r#"<link rel="stylesheet" href="style.css"><div></div>"#;
    let found = compile(linked, &NoState::table()).unwrap_err().message;
    assert!(found.contains("from its file"), "{found}");
}

#[test]
fn an_unknown_class_in_the_page_is_still_an_error() {
    let page = screen(
        "unknown",
        &format!(r#"{LINK}<div class="cardd"></div>"#),
        ".card { width: 1px; }",
    );
    assert!(error(&page).contains("unsupported class `cardd`"));
}

#[test]
fn braces_in_comments_do_not_end_a_rule() {
    let page = screen(
        "comments",
        &format!(r#"{LINK}<div class="a"></div>"#),
        "/* } */ .a /* { */ { /* } */ width: 10px /* ; */; @apply h-8 /* } */; }",
    );
    let module = compile_file(&page, &NoState::table()).unwrap().module;
    let base = &module.styles[0].base;
    assert!(base.contains(&Decl::Width(Length::Px(10.0))));
    assert!(base.contains(&Decl::Height(Length::Px(32.0))));
}

#[test]
fn variables_borders_and_weights() {
    let page = screen(
        "variables",
        &format!(r#"{LINK}<div><div id="b" class="card"></div></div>"#),
        ".card { width: var(--size); height: var(--missing, 40px); border: 4px solid var(--line);
                 font-weight: bold; }
         :root { --size: 40px; --red: #ff0000; --line: var(--red); }",
    );
    let module = compile_file(&page, &NoState::table()).unwrap().module;
    let ui = Headless::new(module, NoState).unwrap();
    let area = ui.node("b").unwrap().abs_rect;
    assert_eq!((area.width(), area.height()), (40, 40));
    assert_eq!(ui.surface().rgb(1, 20), [255, 0, 0]);
    assert_eq!(ui.surface().rgb(20, 20), [0, 0, 0]);
}

#[test]
fn half_written_sheets_never_panic() {
    let whole = ".card { width: 64px; padding: 4px 8px; @apply bg-blue-600; }\n.card:hover { background: #fff; }";
    for end in (0..whole.len()).filter(|&end| whole.is_char_boundary(end)) {
        let page = screen(
            "partial",
            &format!("{LINK}<div class=\"card\"></div>"),
            &whole[..end],
        );
        let _ = compile_file(&page, &NoState::table());
    }
}
