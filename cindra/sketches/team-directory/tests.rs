//! API sketch: testing an app without a window. Not compiled; see main.rs.

use cindra::prelude::*;
use cindra::testing::Headless;

fn app() -> App {
    let mut app = App::default();
    app.users.push(User { id: 1, name: "Ada".into(), role: "Engineer".into() });
    app.users.push(User { id: 2, name: "Grace".into(), role: "Admiral".into() });
    app
}

#[test]
fn clicking_select_chooses_the_user() {
    let mut ui = Headless::new(app(), ui!("ui/index.html")).size(800, 600);

    // Nodes are found by their `id` attribute. Rows made by `x-for` build theirs
    // from the row, as `select-2` does here.
    ui.click("select-2");

    assert_eq!(ui.app().selected, Some(2));
    assert!(ui.node("user-2").has_class("border-blue-500"));
    assert!(!ui.node("user-1").has_class("border-blue-500"));
}

#[test]
fn menu_panel_toggles() {
    let mut ui = Headless::new(app(), ui!("ui/index.html"));

    assert!(!ui.node("menu-panel").is_visible());
    ui.click("menu");
    assert!(ui.node("menu-panel").is_visible());
    ui.click("menu");
    assert!(!ui.node("menu-panel").is_visible());
}

#[test]
fn typing_in_search_filters_rows() {
    let mut ui = Headless::new(app(), ui!("ui/index.html"));

    ui.type_into("search", "gra");
    ui.advance_time(Duration::from_millis(300)); // past the debounce

    assert_eq!(ui.app().search, "gra");
    assert_eq!(ui.nodes("user-*").len(), 1);
}

#[test]
fn only_what_changed_is_recomputed() {
    let mut ui = Headless::new(app(), ui!("ui/index.html"));
    ui.click("select-1");

    // The tree tells you how much work the last change caused.
    let work = ui.last_update();
    assert_eq!(work.bindings_run, 2); // the two cards' `:active`
    assert_eq!(work.layouts, 0); // a colour change moves nothing
}
