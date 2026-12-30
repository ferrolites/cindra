//! `cindra check` on a project that takes components from another crate. Cargo is
//! really asked, but nothing here needs the network.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const MAIN: &str = "mod kinds;\n\
    use kit::Item;\n\
    #[derive(UiState)] struct App { items: Vec<Item>, kind: kinds::Kind }\n\
    #[ui_actions] impl App { fn pick(&mut self, id: u32) {} fn rename(&mut self, name: String) {} }\n";

const SCREEN: &str = r#"<link rel="components" href="kit">
<main>
  <p x-text="kind.name"></p>
  <kit-row :items="items" @pick="pick($event)"></kit-row>
</main>"#;

const ROW: &str = r#"<props items @pick></props>
<div>
  <template x-for="item in items" :key="item.id">
    <p x-text="item.name" @click="pick(item.id)"></p>
  </template>
</div>"#;

fn write(folder: &Path, files: &[(&str, &str)]) {
    for (file, text) in files {
        let path = folder.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

/// An app next to a crate `kit`, on which it depends as `dependency` says.
fn project(name: &str, dependency: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("crates")
        .join(name);
    let _ = fs::remove_dir_all(&folder);
    let app = format!(
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[workspace]\n\
         [dependencies]\nkit = {dependency}\n"
    );
    write(
        &folder,
        &[
            ("app/Cargo.toml", &app),
            ("app/src/main.rs", MAIN),
            (
                "app/src/kinds.rs",
                "#[derive(UiState)] pub struct Kind { name: String }",
            ),
            ("app/ui/index.html", SCREEN),
            (
                "vendor/kit/Cargo.toml",
                "[package]\nname = \"kit\"\nversion = \"1.2.0\"\nedition = \"2024\"\n\
                 [package.metadata.cindra]\nprefix = \"kit\"\ncomponents = \"parts\"\n",
            ),
            (
                "vendor/kit/src/lib.rs",
                "#[derive(UiState)] pub struct Item { pub id: u32, pub name: String }",
            ),
            ("vendor/kit/parts/row.html", ROW),
        ],
    );
    folder
}

fn check(folder: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cindra"))
        .arg("check")
        .current_dir(folder.join("app"))
        // Set for tests by Cargo; the app is a project of its own.
        .env_remove("CARGO_TARGET_DIR")
        .env("CARGO_NET_OFFLINE", "true")
        .output()
        .unwrap()
}

fn assert_ok(output: &Output) {
    assert!(output.status.success(), "{output:?}");
}

/// Asserts that the check fails and says all of `parts`.
fn assert_says(folder: &Path, parts: &[&str]) {
    let output = check(folder);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{output:?}");
    for part in parts {
        assert!(error.contains(part), "no {part:?} in: {error}");
    }
}

#[test]
fn a_crate_in_another_folder_is_found() {
    let folder = project("path", "{ path = \"../vendor/kit\" }");
    assert_ok(&check(&folder));

    // A mistake in the crate names its file, and the tag in the app.
    write(
        &folder,
        &[(
            "vendor/kit/parts/row.html",
            &ROW.replace("item.name", "item.nam"),
        )],
    );
    assert_says(
        &folder,
        &["row.html:4:", "`nam`", "in <kit-row> at", "index.html:4:"],
    );
}

#[test]
fn a_crate_from_a_registry_is_found() {
    let folder = project("registry", "\"1\"");
    // A folder that stands in for crates.io, laid out as Cargo unpacks crates.
    write(
        &folder,
        &[
            (
                "app/.cargo/config.toml",
                "[source.crates-io]\nreplace-with = \"local\"\n\
                 [source.local]\ndirectory = \"../vendor\"\n",
            ),
            (
                "vendor/kit/.cargo-checksum.json",
                "{\"files\":{},\"package\":null}",
            ),
        ],
    );
    assert_ok(&check(&folder));
}

#[test]
fn mistakes_about_crates_say_what_to_do() {
    let folder = project("mistakes", "{ path = \"../vendor/kit\" }");
    let screen = |from: &str, to: &str| {
        assert!(SCREEN.contains(from));
        write(&folder, &[("app/ui/index.html", &SCREEN.replace(from, to))]);
    };

    screen("href=\"kit\"", "href=\"kitt\"");
    assert_says(&folder, &["index.html:1:1", "did you mean `kit`?"]);
    screen("kit-row", "kit-rwo");
    assert_says(
        &folder,
        &["`kit` does not have it", "did you mean <kit-row>?"],
    );
    screen("@pick", "@pikc");
    assert_says(&folder, &["no event `@pikc`; did you mean `@pick`?"]);
    // The crate sends a number.
    screen("pick($event)", "rename($event)");
    assert_says(
        &folder,
        &["index.html:4:", "`rename` is text, found an integer"],
    );

    write(&folder, &[("app/ui/index.html", SCREEN)]);
    write(&folder, &[("app/ui/components/kit-own.html", "<p></p>")]);
    assert_says(&folder, &["kit-own.html", "`kit`", "rename it"]);
    fs::remove_file(folder.join("app/ui/components/kit-own.html")).unwrap();

    // A crate sees neither the app's components nor its own variables unprefixed.
    write(&folder, &[("app/ui/components/my-part.html", "<p></p>")]);
    write(
        &folder,
        &[(
            "vendor/kit/parts/row.html",
            "<div><my-part></my-part></div>",
        )],
    );
    assert_says(&folder, &["row.html:1:", "no component <my-part>"]);
    write(
        &folder,
        &[
            (
                "vendor/kit/parts/row.html",
                "<link rel=\"stylesheet\" href=\"a.css\"><p></p>",
            ),
            ("vendor/kit/parts/a.css", ":root { --accent: #fff; }"),
        ],
    );
    assert_says(&folder, &["a.css:1:9", "start with `--kit-`"]);

    write(&folder, &[("vendor/kit/src/lib.rs", "pub struct Item;")]);
    assert_says(&folder, &["`Item` is not a type markup knows"]);
}
