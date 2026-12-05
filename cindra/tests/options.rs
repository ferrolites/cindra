//! `Option` fields: compared in markup, and refused where `None` would fail.

use cindra::prelude::*;
use cindra_compiler::{compile, table_from_source};

#[derive(UiState, Default)]
struct App {
    name: Option<String>,
    flag: Option<bool>,
    selected: Option<u32>,
}

#[ui_actions]
impl App {
    fn select(&mut self, id: u32) {
        self.selected = Some(id);
    }
}

#[test]
fn an_option_can_be_compared_and_shown() {
    let markup = r#"<div><p x-show="selected == 1" x-text="name"></p></div>"#;
    compile(markup, &<App as UiState>::table()).expect("compiles");
}

#[test]
fn an_option_is_refused_where_none_would_fail() {
    let cases = [
        r#"<input x-model="name">"#,
        r#"<p x-show="flag"></p>"#,
        r#"<p x-show="!flag"></p>"#,
        r#"<p x-show="selected < 2"></p>"#,
        r#"<p @click="select(selected)"></p>"#,
        r#"<p :class="{ 'p-1': flag }"></p>"#,
    ];
    for markup in cases {
        compile(markup, &<App as UiState>::table()).expect_err(markup);
    }
}

#[test]
fn an_app_that_only_tests_build_is_not_read() {
    let source = r#"
        #[derive(UiState)] struct App {}
        #[ui_actions] impl App {}
        #[cfg(test)]
        mod tests {
            #[derive(UiState)] struct Probe {}
            #[ui_actions] impl Probe {}
        }
        #[cfg(test)] #[ui_actions] impl App {}
    "#;
    let table = table_from_source(&[source]).expect("one app");
    assert_eq!(table.structs[0].name, "App");
}
