//! The `cindra` command, run as a program.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

/// A project folder in the build directory with a small app and one screen.
fn project(name: &str, markup: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(folder.join("src")).unwrap();
    fs::create_dir_all(folder.join("ui")).unwrap();
    fs::write(
        folder.join("src/main.rs"),
        "#[derive(UiState)] struct App { count: u32 }\n\
         #[ui_actions] impl App { fn add(&mut self) {} }\n",
    )
    .unwrap();
    fs::write(folder.join("ui/index.html"), markup).unwrap();
    folder
}

fn cindra(folder: &PathBuf, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cindra"))
        .args(arguments)
        .current_dir(folder)
        .output()
        .unwrap()
}

#[test]
fn check_passes_a_good_screen() {
    let folder = project("check_ok", r#"<main><p x-text="count"></p></main>"#);
    let output = cindra(&folder, &["check"]);
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("ok"));
}

#[test]
fn check_looks_at_every_file_and_counts_the_failures() {
    let folder = project("check_many", r#"<main><p x-text="count"></p></main>"#);
    fs::write(
        folder.join("ui/a.html"),
        r#"<main><p x-text="nope"></p></main>"#,
    )
    .unwrap();
    fs::write(folder.join("ui/b.html"), r#"<main><blink></blink></main>"#).unwrap();

    let output = cindra(
        &folder,
        &["check", "ui/index.html", "ui/a.html", "ui/b.html"],
    );
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("a.html") && error.contains("b.html"),
        "{error}"
    );
    assert!(error.contains("2 screens failed"), "{error}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("index.html: ok"));
}

#[test]
fn check_says_where_a_screen_is_wrong() {
    let folder = project("check_bad", r#"<main><p x-text="cuont"></p></main>"#);
    let output = cindra(&folder, &["check"]);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("index.html:1:7"), "{error}");
    assert!(error.contains("no field `cuont`"), "{error}");
}

#[test]
fn check_reads_components_and_says_which_file_is_wrong() {
    let folder = project(
        "check_components",
        r#"<main><my-card :n="count"></my-card></main>"#,
    );
    let card = folder.join("ui/components/my-card.html");
    fs::create_dir_all(card.parent().unwrap()).unwrap();
    fs::write(&card, r#"<ui-props n></ui-props><p x-text="n"></p>"#).unwrap();
    let output = cindra(&folder, &["check"]);
    assert!(output.status.success(), "{output:?}");

    fs::write(&card, r#"<ui-props n></ui-props><p x-text="m"></p>"#).unwrap();
    let output = cindra(&folder, &["check"]);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("my-card.html:1:"), "{error}");
}
