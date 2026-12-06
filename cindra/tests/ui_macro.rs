//! `ui!`: a screen compiled while this test was built.

use cindra::prelude::*;
use cindra::runtime::testing::Headless;

#[derive(UiState)]
struct App {
    greeting: String,
}

#[ui_actions]
impl App {
    fn shout(&mut self) {
        self.greeting.push('!');
    }
}

#[test]
fn the_embedded_module_runs_the_app() {
    let screen = ui!("tests/screens/greeting.html");
    let module = screen.module().expect("decodes");
    let app = App {
        greeting: "hello".into(),
    };
    let mut ui = Headless::new(module, app).expect("mounts");

    ui.click("shout");
    assert_eq!(ui.text("greeting"), Some("hello!"));
}
