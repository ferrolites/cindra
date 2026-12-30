//! Components and state types that come from another crate, `tests/kit`.

use cindra::prelude::*;
use cindra::runtime::testing::Headless;

/// Not the `Note` of the crate.
#[derive(UiState)]
struct Note {
    title: String,
}

#[derive(UiState)]
struct App {
    draft: Note,
    notes: Vec<cindra_test_kit::Note>,
    picked: u32,
    label: String,
}

#[ui_actions]
impl App {
    fn pick(&mut self, id: u32) {
        self.picked = id;
    }

    fn clear(&mut self) {
        self.notes.clear();
    }
}

fn app() -> Headless<App> {
    let state = App {
        draft: Note {
            title: "Draft".into(),
        },
        notes: cindra_test_kit::notes(&["One", "Two"]),
        picked: 0,
        label: "from the app".into(),
    };
    let module = ui!("tests/screens/library.html").module().expect("decodes");
    Headless::new(module, state).expect("the tables agree")
}

#[test]
fn a_linked_crate_brings_components_and_types() {
    let ui = app();
    assert_eq!(ui.text("draft"), Some("Draft"));
    assert_eq!(ui.texts("text"), ["One", "Two"]);
    assert_eq!(ui.texts("author"), ["Author 1", "Author 2"]);
    assert_eq!(ui.texts("inside"), ["from the app", "from the app"]);
    assert!(ui.last_update().errors.is_empty());
}

#[test]
fn events_travel_out_through_every_component() {
    let mut ui = app();
    // The card says `open`, the list says `pick`, and the app has the action.
    ui.click_nth("card", 1);
    assert_eq!(ui.app().picked, 2);

    ui.click("clear");
    assert!(ui.nodes("card").is_empty());
}

#[test]
fn class_names_stay_apart_and_variables_are_shared() {
    let ui = app();
    let color = |id: &str| {
        let area = ui.nodes(id)[0].abs_rect;
        ui.surface().rgb(area.x0 as u32 + 1, area.y0 as u32 + 1)
    };
    // Both sides have a class `box`. The app sets the crate's variable.
    assert_eq!(color("card"), [0, 0, 0xff]);
    assert_eq!(color("inside"), [0xff, 0, 0]);
}
