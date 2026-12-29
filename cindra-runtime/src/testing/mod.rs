//! Runs an app with no window. [`counter`], [`form`] and [`roster`] are sample apps.

pub mod counter;
pub mod form;
pub mod roster;

use cindra_ir::{IrModule, NodeKey};

use crate::handle::Jobs;
use crate::render::Surface;
use crate::state::UiState;
use crate::ui::{Canvas, IRect, Node};
use crate::view::{Input, MountError, Update, View};

/// Window size a [`Headless`] host starts with.
const START_SIZE: (u32, u32) = (800, 600);

/// A [`Surface`] that is just a block of memory...
pub struct MemorySurface {
    width: u32,
    height: u32,
    pixels: Vec<u32>,
    age: u8,
}

impl MemorySurface {
    /// A black surface whose contents are unknown, as a fresh window's are.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width as usize * height as usize],
            age: 0,
        }
    }

    /// Changes the size. The contents become unknown.
    pub fn resize(&mut self, width: u32, height: u32) {
        *self = Self::new(width, height);
    }

    /// The picture as `r, g, b, a` bytes, row after row, for writing an image.
    pub fn to_rgba(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.pixels.len() * 4);
        for pixel in &self.pixels {
            bytes.extend([(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8, 255]);
        }
        bytes
    }

    /// The colour at a pixel as `[r, g, b]`.
    pub fn rgb(&self, x: u32, y: u32) -> [u8; 3] {
        let pixel = self.pixels[(y * self.width + x) as usize];
        [(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8]
    }
}

impl Surface for MemorySurface {
    fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn age(&self) -> u8 {
        self.age
    }

    fn pixels(&mut self) -> &mut [u32] {
        &mut self.pixels
    }

    fn present(&mut self, _damage: IRect) {
        self.age = 1;
    }
}

/// An app and its module, running with no window.
pub struct Headless<S: UiState> {
    view: View<S>,
    surface: MemorySurface,
    last: Update,
}

impl<S: UiState> Headless<S> {
    /// Mounts the module against the app and paints the first frame.
    pub fn new(module: IrModule, state: S) -> Result<Self, MountError> {
        let mut view = View::new(module, state)?;
        let mut surface = MemorySurface::new(START_SIZE.0, START_SIZE.1);
        view.handle(Input::Resized {
            width: START_SIZE.0,
            height: START_SIZE.1,
        });
        view.paint(&mut surface, view.full_damage());
        Ok(Self {
            view,
            surface,
            last: Update::default(),
        })
    }

    /// Gives one event to the view and paints what it says changed.
    pub fn handle(&mut self, input: Input) -> &Update {
        self.last = self.view.handle(input);
        if let Some(damage) = self.last.damage {
            self.view.paint(&mut self.surface, damage);
        }
        &self.last
    }

    /// Has `draw` draw the `<canvas>` with this `id`, and paints it.
    pub fn canvas(&mut self, id: &str, draw: impl Fn(&S, &mut Canvas) + 'static) -> &Update {
        self.last = self.view.set_canvas(id, Box::new(draw));
        if let Some(damage) = self.last.damage {
            self.view.paint(&mut self.surface, damage);
        }
        &self.last
    }

    /// Swaps in a new module, as a reload does.
    pub fn reload(&mut self, module: IrModule) -> Result<&Update, MountError> {
        self.last = self.view.replace_module(module)?;
        if let Some(damage) = self.last.damage {
            self.view.paint(&mut self.surface, damage);
        }
        Ok(&self.last)
    }

    /// Resizes the window.
    pub fn resize(&mut self, width: u32, height: u32) -> &Update {
        self.surface.resize(width, height);
        self.last = self.view.handle(Input::Resized { width, height });
        self.view.paint(&mut self.surface, self.view.full_damage());
        &self.last
    }

    /// Acts as a display with this scale factor: the surface grows by it, while
    /// layout and events stay as they were.
    pub fn set_scale(&mut self, scale: f32) {
        let area = self.view.full_damage();
        let pixels = area.scaled(scale);
        self.view.set_scale(scale);
        self.surface.resize(pixels.x1 as u32, pixels.y1 as u32);
        self.view.paint(&mut self.surface, area);
    }

    /// Moves the pointer onto the middle of the node with this `id`.
    pub fn hover(&mut self, id: &str) -> &Update {
        let (x, y) = self.centre_of(id);
        self.handle(Input::PointerMoved { x, y })
    }

    /// Presses and releases the main button on the middle of a node. The update
    /// returned is the release, which is where the action runs.
    pub fn click(&mut self, id: &str) -> &Update {
        self.hover(id);
        self.handle(Input::PointerPressed);
        self.handle(Input::PointerReleased)
    }

    /// Changes the app from outside an event, as an async result would, then
    /// updates and paints what that changed.
    pub fn change(&mut self, change: impl FnOnce(&mut S)) -> &Update {
        change(self.view.state_mut());
        self.last = self.view.state_changed();
        if let Some(damage) = self.last.damage {
            self.view.paint(&mut self.surface, damage);
        }
        &self.last
    }

    /// Runs the jobs queued so far, as a window does when it is woken.
    pub fn run_jobs(&mut self, jobs: &Jobs<S>) -> &Update {
        self.last = self.view.run_jobs(jobs);
        if let Some(damage) = self.last.damage {
            self.view.paint(&mut self.surface, damage);
        }
        &self.last
    }

    /// Every place the node with this `id` appears, top to bottom. More than one
    /// for a node inside an `x-for`.
    pub fn nodes(&self, id: &str) -> Vec<&Node> {
        self.view.nodes(NodeKey::from_id(id))
    }

    /// Presses and releases on the middle of the `n`th place (counting from 0, top
    /// to bottom) a node appears.
    pub fn click_nth(&mut self, id: &str, n: usize) -> &Update {
        let rect = self
            .nodes(id)
            .get(n)
            .unwrap_or_else(|| panic!("no node {id:?} number {n}"))
            .abs_rect;
        let (x, y) = ((rect.x0 + rect.x1) / 2, (rect.y0 + rect.y1) / 2);
        self.handle(Input::PointerMoved { x, y });
        self.handle(Input::PointerPressed);
        self.handle(Input::PointerReleased)
    }

    /// The text of every place the node appears, top to bottom.
    pub fn texts(&self, id: &str) -> Vec<String> {
        self.view
            .texts(NodeKey::from_id(id))
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    /// The app.
    pub fn app(&self) -> &S {
        self.view.state()
    }

    /// A node, found by its `id`.
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.view.node(NodeKey::from_id(id))
    }

    /// The text a `Text` binding last gave a node.
    pub fn text(&self, id: &str) -> Option<&str> {
        self.view.text(NodeKey::from_id(id))
    }

    /// What the last event did.
    pub fn last_update(&self) -> &Update {
        &self.last
    }

    /// The painted window.
    pub fn surface(&self) -> &MemorySurface {
        &self.surface
    }

    fn centre_of(&self, id: &str) -> (i32, i32) {
        let rect = self
            .node(id)
            .unwrap_or_else(|| panic!("no node with id {id:?}"))
            .abs_rect;
        ((rect.x0 + rect.x1) / 2, (rect.y0 + rect.y1) / 2)
    }
}

#[cfg(test)]
mod tests {
    use crate::state::UiState;
    use cindra_ir::{Content, ExprIdx, SchemaHash, ValidateError};

    use super::counter::*;
    use super::*;
    use crate::view::EvalError;

    fn app() -> Headless<Counter> {
        Headless::new(module(), Counter::default()).expect("the counter module mounts")
    }

    fn rect(ui: &Headless<Counter>, id: &str) -> IRect {
        ui.node(id).expect("node").abs_rect
    }

    #[test]
    fn mounts_with_the_layout_the_module_describes() {
        let ui = app();
        assert_eq!(rect(&ui, ADD_BUTTON), IRect::new(20, 20, 140, 60));
        assert_eq!(rect(&ui, OPEN_BUTTON), IRect::new(20, 70, 140, 110));
        // The panel starts hidden, so the label sits right below the buttons.
        assert!(!ui.node(PANEL).unwrap().visible);
        assert_eq!(rect(&ui, LABEL).y0, 120);
        assert_eq!(ui.text(LABEL), Some("0"));
    }

    #[test]
    fn paints_the_module() {
        let ui = app();
        assert_eq!(ui.surface().rgb(80, 40), ADD_BASE);
        assert_eq!(ui.surface().rgb(700, 500), [0x0b, 0x0f, 0x14]);
    }

    #[test]
    fn a_click_runs_the_action_and_only_what_reads_the_field() {
        let mut ui = app();
        let update = ui.click(ADD_BUTTON).clone();

        assert_eq!(ui.app().count, 1);
        assert_eq!(ui.text(LABEL), Some("1"));
        assert!(update.errors.is_empty());
        // Only the label reads `count`. New text can change its size, so layout
        // runs once.
        assert_eq!(update.work.bindings_run, 1);
        assert_eq!(update.work.layouts, 1);
    }

    #[test]
    fn opening_the_panel_shows_it_restyles_the_button_and_lays_out_once() {
        let mut ui = app();
        let update = ui.click(OPEN_BUTTON).clone();

        assert!(ui.node(PANEL).unwrap().visible);
        assert_eq!(rect(&ui, PANEL).y0, 120);
        assert_eq!(rect(&ui, LABEL).y0, 230);
        assert_eq!(ui.surface().rgb(80, 40), ADD_OPEN);

        // The panel's `show`, the add button's class, the `x-if`'s condition and
        // the text of the note it mounted.
        assert_eq!(update.work.bindings_run, 4);
        assert_eq!(update.work.layouts, 1);

        ui.click(OPEN_BUTTON);
        assert!(!ui.node(PANEL).unwrap().visible);
        assert_eq!(ui.surface().rgb(80, 40), ADD_BASE);
    }

    #[test]
    fn hovering_paints_the_hover_colour_without_layout() {
        let mut ui = app();
        let update = ui.hover(ADD_BUTTON).clone();

        assert_eq!(ui.surface().rgb(80, 40), ADD_HOVER);
        assert!(update.damage.is_some());
        assert_eq!(update.work.layouts, 0);
        assert_eq!(update.work.bindings_run, 0);

        ui.handle(Input::PointerLeft);
        assert_eq!(ui.surface().rgb(80, 40), ADD_BASE);
    }

    #[test]
    fn resizing_lays_out_again() {
        let mut ui = app();
        let update = ui.resize(1000, 700).clone();

        assert_eq!(update.work.layouts, 1);
        assert_eq!(rect(&ui, ROOT).x1, 1000, "the root fills the window");
        assert_eq!(ui.surface().rgb(900, 650), [0x0b, 0x0f, 0x14]);
    }

    #[test]
    fn a_click_on_nothing_does_nothing() {
        let mut ui = app();
        ui.handle(Input::PointerMoved { x: 700, y: 500 });
        ui.handle(Input::PointerPressed);
        let update = ui.handle(Input::PointerReleased).clone();

        assert_eq!(ui.app().count, 0);
        assert_eq!(update.work.bindings_run, 0);
    }

    #[test]
    fn a_module_for_a_different_app_is_refused() {
        let mut other = module();
        other.schema = SchemaHash(1);
        let result = Headless::new(other, Counter::default());
        assert_eq!(
            result.err(),
            Some(MountError::Invalid(ValidateError::Schema))
        );
    }

    #[test]
    fn x_if_starts_off_and_mounts_when_its_field_turns_true() {
        let mut ui = app();
        assert!(ui.node(NOTE).is_none(), "off at the start");
        assert_eq!(ui.last_update().work.layouts, 0);

        let update = ui.click(OPEN_BUTTON).clone();
        assert_eq!(ui.text(NOTE), Some("0"), "its binding ran as it mounted");
        // The note goes after the label, as the module orders them.
        assert!(rect(&ui, NOTE).y0 >= rect(&ui, LABEL).y1);
        assert_eq!(update.work.layouts, 1);
        assert!(update.errors.is_empty());
        assert!(
            light_pixels(&ui, rect(&ui, NOTE)) > 3,
            "and it was painted, so the damage covered it"
        );
    }

    #[test]
    fn x_if_going_false_removes_the_nodes_and_their_pixels() {
        let mut ui = app();
        ui.click(OPEN_BUTTON);
        let note = rect(&ui, NOTE);
        ui.click(OPEN_BUTTON);

        assert!(ui.node(NOTE).is_none());
        assert_eq!(light_pixels(&ui, note), 0, "nothing left where it was");
    }

    #[test]
    fn a_binding_inside_an_x_if_runs_only_while_it_is_on() {
        let mut ui = app();
        // Off: `count` is read by the label only.
        let update = ui.click(ADD_BUTTON).clone();
        assert_eq!(update.work.bindings_run, 1);

        ui.click(OPEN_BUTTON);
        assert_eq!(ui.text(NOTE), Some("1"), "starts with the current count");
        // On: the label and the note both read `count`.
        let update = ui.click(ADD_BUTTON).clone();
        assert_eq!(update.work.bindings_run, 2);
        assert_eq!(ui.text(NOTE), Some("2"));

        ui.click(OPEN_BUTTON);
        let update = ui.click(ADD_BUTTON).clone();
        assert_eq!(update.work.bindings_run, 1, "the note no longer runs");

        ui.click(OPEN_BUTTON);
        assert_eq!(ui.text(NOTE), Some("3"), "a new note, up to date");
    }

    #[test]
    fn removing_the_hovered_node_clears_the_hover() {
        let mut ui = app();
        ui.click(OPEN_BUTTON);
        ui.hover(NOTE);
        ui.handle(Input::PointerPressed);

        // Close the panel from outside, with the pointer still down on the note.
        ui.view
            .state_mut()
            .call(cindra_ir::ActionIdx(1), &[])
            .expect("toggle");
        let update = ui.view.state_changed();
        assert!(update.errors.is_empty());
        assert!(ui.node(NOTE).is_none());

        // Releasing must not reach the removed node, which would panic.
        let update = ui.handle(Input::PointerReleased).clone();
        assert_eq!(update.work.bindings_run, 0);
        assert_eq!(ui.app().count, 0);
    }

    #[test]
    fn an_x_if_on_the_root_is_refused() {
        let mut template = module();
        template.nodes[0].content = Content::If { cond: ExprIdx(0) };
        let result = Headless::new(template, Counter::default());
        assert_eq!(
            result.err(),
            Some(MountError::Unsupported("x-if on the root"))
        );
    }

    #[test]
    fn a_binding_that_fails_the_first_time_refuses_the_module() {
        let mut wrong = module();
        wrong.bindings[0].expr = ExprIdx(1); // `show` reading an integer
        let result = Headless::new(wrong, Counter::default());
        assert!(matches!(
            result.err(),
            Some(MountError::Eval(EvalError::Type { .. }))
        ));
    }

    #[test]
    fn replacing_the_module_keeps_the_app() {
        let mut ui = app();
        ui.click(ADD_BUTTON);
        ui.click(ADD_BUTTON);

        let mut changed = module();
        changed.styles[1].base[0] = cindra_ir::Decl::Width(cindra_ir::Length::Px(200.0));
        let update = ui.view.replace_module(changed).expect("replace");
        ui.view
            .paint(&mut ui.surface, update.damage.expect("full repaint"));

        assert_eq!(ui.app().count, 2);
        assert_eq!(
            ui.text(LABEL),
            Some("2"),
            "bindings ran against the new tree"
        );
        assert_eq!(rect(&ui, ADD_BUTTON).x1, 220);
    }

    #[test]
    fn a_bad_replacement_changes_nothing() {
        let mut ui = app();
        ui.click(ADD_BUTTON);

        let mut bad = module();
        bad.schema = SchemaHash(1);
        assert!(ui.view.replace_module(bad).is_err());

        assert_eq!(ui.text(LABEL), Some("1"));
        assert_eq!(rect(&ui, ADD_BUTTON), IRect::new(20, 20, 140, 60));
        ui.click(ADD_BUTTON);
        assert_eq!(ui.app().count, 2, "still wired to the app");
    }
    /// How many pixels in `area` are light, as white text is on these dark boxes.
    fn light_pixels(ui: &Headless<Counter>, area: IRect) -> usize {
        let mut count = 0;
        for y in area.y0..area.y1 {
            for x in area.x0..area.x1 {
                if ui
                    .surface()
                    .rgb(x as u32, y as u32)
                    .iter()
                    .all(|c| *c > 160)
                {
                    count += 1;
                }
            }
        }
        count
    }

    /// Every pixel in `area`, to compare before and after a change.
    fn pixels_in(ui: &Headless<Counter>, area: IRect) -> Vec<[u8; 3]> {
        let mut out = Vec::new();
        for y in area.y0..area.y1 {
            for x in area.x0..area.x1 {
                out.push(ui.surface().rgb(x as u32, y as u32));
            }
        }
        out
    }

    #[test]
    fn text_is_drawn_where_the_module_says() {
        let ui = app();
        // Fixed text on both buttons, and the count in the label.
        assert!(light_pixels(&ui, rect(&ui, ADD_BUTTON)) > 20);
        assert!(light_pixels(&ui, rect(&ui, OPEN_BUTTON)) > 20);
        assert!(light_pixels(&ui, rect(&ui, LABEL)) > 5);
        // And nowhere else.
        assert_eq!(light_pixels(&ui, IRect::new(500, 300, 780, 580)), 0);
        assert_eq!(ui.text(ADD_BUTTON), Some("Add one"));
    }

    #[test]
    fn a_label_is_as_big_as_its_text() {
        let mut ui = app();
        let before = rect(&ui, LABEL);
        // 28 pixel text: a line is taller than the font size and shorter than
        // twice it.
        assert!((28..56).contains(&before.height()), "{before:?}");
        assert!(before.width() > 0 && before.width() < 60, "{before:?}");

        for _ in 0..12 {
            ui.click(ADD_BUTTON);
        }
        assert_eq!(ui.text(LABEL), Some("12"));
        assert!(rect(&ui, LABEL).width() > before.width());
    }

    #[test]
    fn text_is_clipped_to_its_box() {
        let mut ui = app();
        // Make the add button too narrow for "Add one", then look right of it.
        let mut narrow = module();
        narrow.styles[1].base[0] = cindra_ir::Decl::Width(cindra_ir::Length::Px(30.0));
        let update = ui.view.replace_module(narrow).expect("replace");
        ui.view
            .paint(&mut ui.surface, update.damage.expect("full repaint"));

        let button = rect(&ui, ADD_BUTTON);
        assert_eq!(button.width(), 30);
        let beside = IRect::new(button.x1, button.y0, button.x1 + 100, button.y1);
        assert_eq!(light_pixels(&ui, beside), 0, "no text outside the button");
    }

    #[test]
    fn new_text_repaints_the_label() {
        let mut ui = app();
        let area = rect(&ui, LABEL);
        let zero = pixels_in(&ui, area);

        let update = ui.click(ADD_BUTTON).clone();
        assert_ne!(pixels_in(&ui, area), zero, "the 1 looks unlike the 0");
        assert!(update.damage.expect("damage").intersects(&area));
    }

    mod lists {
        use super::super::roster::*;
        use super::*;

        fn app(count: u64) -> Headless<Roster> {
            Headless::new(super::super::roster::module(), Roster::with_people(count))
                .expect("the roster mounts")
        }

        fn inside(outer: &IRect, inner: &IRect) -> bool {
            outer.x0 <= inner.x0
                && outer.y0 <= inner.y0
                && inner.x1 <= outer.x1
                && inner.y1 <= outer.y1
        }

        fn names(ui: &Headless<Roster>) -> Vec<String> {
            ui.texts(NAME)
        }

        #[test]
        fn a_row_appears_for_each_item_in_order() {
            let ui = app(3);
            assert_eq!(names(&ui), ["Person 1", "Person 2", "Person 3"]);
            assert_eq!(
                ui.texts(NUMBER),
                ["1", "2", "3"],
                "the row number is the index + 1"
            );

            let rows = ui.nodes(ROW);
            assert_eq!(rows.len(), 3);
            // Each row is 28 tall with a 4 gap, one below the other.
            assert_eq!(rows[1].abs_rect.y0 - rows[0].abs_rect.y0, 32);
            assert_eq!(rows[2].abs_rect.y0 - rows[1].abs_rect.y0, 32);
            assert!(ui.last_update().errors.is_empty());
        }

        #[test]
        fn an_empty_list_makes_no_rows_and_a_new_item_makes_one() {
            let mut ui = app(0);
            assert!(ui.nodes(ROW).is_empty());

            let update = ui.click(ADD).clone();
            assert!(update.errors.is_empty());
            assert_eq!(names(&ui), ["Person 1"]);
            assert_eq!(update.work.layouts, 1);
        }

        #[test]
        fn adding_keeps_the_rows_that_were_there() {
            let mut ui = app(3);
            let before: Vec<_> = ui.nodes(ROW).iter().map(|n| n.abs_rect).collect();
            ui.click(ADD);
            assert_eq!(names(&ui).len(), 4);
            assert_eq!(names(&ui)[3], "Person 4");
            let after: Vec<_> = ui.nodes(ROW).iter().map(|n| n.abs_rect).collect();
            assert_eq!(before[..], after[..3], "the old rows did not move");
        }

        #[test]
        fn removing_a_middle_row_renumbers_the_ones_after_it() {
            let mut ui = app(4);
            // The remove button of the second row.
            let update = ui.click_nth(REMOVE, 1).clone();
            assert!(update.errors.is_empty());
            assert_eq!(names(&ui), ["Person 1", "Person 3", "Person 4"]);
            assert_eq!(ui.texts(NUMBER), ["1", "2", "3"]);
            assert_eq!(ui.app().people.len(), 3);
        }

        #[test]
        fn a_click_runs_with_the_arguments_of_its_own_row() {
            let mut ui = app(3);
            ui.click_nth(ROW, 2);
            assert_eq!(ui.app().selected, 3);
            ui.click_nth(ROW, 0);
            assert_eq!(ui.app().selected, 1);
        }

        #[test]
        fn a_class_and_an_x_if_inside_a_row_follow_the_row() {
            let mut ui = app(3);
            assert!(ui.nodes(STAR).is_empty());

            ui.click_nth(ROW, 1);
            let rows = ui.nodes(ROW);
            let middle = rows[1].abs_rect;
            let other = rows[0].abs_rect;
            assert_eq!(
                ui.surface()
                    .rgb((middle.x1 - 4) as u32, middle.y0 as u32 + 2),
                ROW_SELECTED
            );
            assert_eq!(
                ui.surface().rgb((other.x1 - 4) as u32, other.y0 as u32 + 2),
                ROW_BASE
            );
            // The star is in the selected row only, after its remove button.
            let stars = ui.nodes(STAR);
            assert_eq!(stars.len(), 1);
            assert!(inside(&middle, &stars[0].abs_rect));
            let remove = ui.nodes(REMOVE)[1].abs_rect;
            assert!(stars[0].abs_rect.x0 >= remove.x1);

            // Selecting another row moves both.
            ui.click_nth(ROW, 2);
            assert_eq!(ui.nodes(STAR).len(), 1);
            let last = ui.nodes(ROW)[2].abs_rect;
            assert!(inside(&last, &ui.nodes(STAR)[0].abs_rect));
        }

        #[test]
        fn selecting_runs_the_class_bindings_and_conditions_of_every_row_only() {
            let mut ui = app(5);
            let update = ui.click_nth(ROW, 3).clone();
            // `selected` is read by each row's class binding and each row's
            // `x-if`. Names and numbers read the list, which did not change.
            assert_eq!(update.work.bindings_run, 5 + 5);
        }

        #[test]
        fn reversing_the_list_reorders_the_rows() {
            let mut ui = app(3);
            ui.view
                .state_mut()
                .call(cindra_ir::ActionIdx(3), &[])
                .expect("reverse");
            let update = ui.view.state_changed();
            assert!(update.errors.is_empty());
            let damage = update.damage.expect("repaint");
            ui.view.paint(&mut ui.surface, damage);
            assert_eq!(names(&ui), ["Person 3", "Person 2", "Person 1"]);
            assert_eq!(ui.texts(NUMBER), ["1", "2", "3"]);
        }

        #[test]
        fn two_rows_with_the_same_key_change_nothing() {
            let mut ui = app(2);
            ui.view.state_mut().set_id(1, 1);
            let update = ui.view.state_changed();
            assert_eq!(update.errors, vec![crate::view::EvalError::DuplicateKey]);
            assert_eq!(names(&ui).len(), 2);
        }

        #[test]
        fn removing_every_row_leaves_the_tree_empty() {
            let mut ui = app(3);
            for _ in 0..3 {
                ui.click_nth(REMOVE, 0);
            }
            assert!(ui.nodes(ROW).is_empty());
            assert!(ui.last_update().errors.is_empty());
            ui.click(ADD);
            assert_eq!(names(&ui), ["Person 4"]);
        }
    }

    mod scrolling {
        use super::super::roster::*;
        use super::*;

        const VIEWPORT: f32 = 160.0;

        fn app(count: u64) -> Headless<Roster> {
            Headless::new(scrolling_module(VIEWPORT), Roster::with_people(count))
                .expect("the scrolling roster mounts")
        }

        fn list(ui: &Headless<Roster>) -> IRect {
            ui.node(LIST).expect("the list").abs_rect
        }

        fn point_in_list(ui: &mut Headless<Roster>) {
            let rect = list(ui);
            ui.handle(Input::PointerMoved {
                x: rect.x0 + 100,
                y: rect.y0 + 40,
            });
        }

        #[test]
        fn only_the_rows_near_the_viewport_exist() {
            let ui = app(1000);
            let rows = ui.nodes(ROW).len();
            // 160 pixels shows 5 rows; a few more are kept either side.
            assert!((5..=14).contains(&rows), "{rows} rows mounted");
            assert_eq!(ui.texts(NAME)[0], "Person 1");
            assert_eq!(ui.app().people.len(), 1000);
        }

        #[test]
        fn fifty_thousand_rows_cost_no_more_than_a_thousand() {
            let big = app(50_000);
            let small = app(1000);
            assert_eq!(big.nodes(ROW).len(), small.nodes(ROW).len());
        }

        #[test]
        fn the_wheel_moves_the_window() {
            let mut ui = app(1000);
            point_in_list(&mut ui);
            ui.handle(Input::Wheel { dy: 320 });

            let names = ui.texts(NAME);
            assert!(names.contains(&"Person 11".to_string()), "{names:?}");
            assert!(names.contains(&"Person 14".to_string()), "{names:?}");
            assert!(!names.contains(&"Person 1".to_string()));
            assert!(ui.nodes(ROW).len() <= 14);
        }

        #[test]
        fn it_stops_at_the_end_of_the_list() {
            let mut ui = app(1000);
            point_in_list(&mut ui);
            ui.handle(Input::Wheel { dy: 10_000_000 });

            let list = ui.node(LIST).unwrap();
            // 1000 rows of 28 with 999 gaps of 4, in a box 160 tall.
            let content = 1000 * 28 + 999 * 4;
            assert_eq!(list.scroll_max, content - 160);
            assert_eq!(list.scroll, list.scroll_max);
            assert_eq!(ui.texts(NAME).last().unwrap(), "Person 1000");

            ui.handle(Input::Wheel { dy: -10_000_000 });
            assert_eq!(ui.node(LIST).unwrap().scroll, 0);
            assert_eq!(ui.texts(NAME)[0], "Person 1");
        }

        #[test]
        fn a_click_after_scrolling_reaches_the_row_under_it() {
            let mut ui = app(1000);
            point_in_list(&mut ui);
            ui.handle(Input::Wheel { dy: 3200 });

            let rect = list(&ui);
            let (x, y) = (rect.x0 + 100, rect.y0 + 20);
            ui.handle(Input::PointerMoved { x, y });
            ui.handle(Input::PointerPressed);
            let update = ui.handle(Input::PointerReleased).clone();
            assert!(update.errors.is_empty());

            // Row 100 starts at 100 * 32 = 3200, so the pointer, 20 down, is on it.
            assert_eq!(ui.app().selected, 101);
        }

        #[test]
        fn rows_are_cut_at_the_edge_of_the_list() {
            let mut ui = app(1000);
            point_in_list(&mut ui);
            // Half a row up: the top row is partly above the list.
            ui.handle(Input::Wheel { dy: 16 });

            let rect = list(&ui);
            // In the remove button's left padding: its "x" starts 7 pixels in, and
            // how wide that is depends on the system's font.
            let x = (rect.x0 + 8 + 160 + 8 + 30 + 8 + 3) as u32;
            let remove = [0xdc, 0x26, 0x26];
            assert_eq!(ui.surface().rgb(x, rect.y0 as u32 + 3), remove);
            // Just above the list is the page, not the row that was scrolled past.
            assert_eq!(
                ui.surface().rgb(x, (rect.y0 - 1) as u32),
                [0x0b, 0x0f, 0x14]
            );
        }

        #[test]
        fn a_new_module_keeps_the_scroll_position() {
            let mut ui = app(1000);
            point_in_list(&mut ui);
            ui.handle(Input::Wheel { dy: 3200 });
            let before = ui.texts(NAME);

            let update = ui
                .view
                .replace_module(scrolling_module(VIEWPORT))
                .expect("replace");
            assert!(update.damage.is_some());
            assert_eq!(ui.node(LIST).unwrap().scroll, 3200);
            assert_eq!(ui.texts(NAME), before);
        }

        #[test]
        fn adding_while_scrolled_keeps_the_window() {
            let mut ui = app(1000);
            point_in_list(&mut ui);
            ui.handle(Input::Wheel { dy: 3200 });
            let before = ui.texts(NAME);

            ui.change(|app| app.add());
            assert_eq!(ui.texts(NAME), before, "the same rows are showing");
            assert_eq!(ui.app().people.len(), 1001);
            assert!(ui.last_update().errors.is_empty());
        }

        #[test]
        fn removing_a_row_inside_the_window_closes_the_gap() {
            let mut ui = app(1000);
            ui.change(|app| app.remove(3));
            let names = ui.texts(NAME);
            assert_eq!(
                &names[..4],
                ["Person 1", "Person 2", "Person 4", "Person 5"]
            );
            assert_eq!(ui.node(LIST).unwrap().scroll_max, 999 * 28 + 998 * 4 - 160);
        }
    }

    mod inputs {
        use cindra_ir::{ExprIdx, NodeIdx, ValidateError};

        use super::super::form::*;
        use super::*;
        use crate::ui::{Edit, Motion};
        use crate::view::ClipboardRequest;

        fn app(tags: &[&str]) -> Headless<Form> {
            Headless::new(super::super::form::module(), Form::with_tags(tags))
                .expect("the form mounts")
        }

        fn type_in(ui: &mut Headless<Form>, text: &str) {
            for c in text.chars() {
                ui.handle(Input::Char(c));
            }
        }

        fn key(ui: &mut Headless<Form>, edit: Edit) {
            ui.handle(Input::Edit(edit));
        }

        #[test]
        fn typing_writes_to_the_app_and_what_reads_it_follows() {
            let mut ui = app(&[]);
            ui.click(NAME);
            type_in(&mut ui, "Ada");

            assert_eq!(ui.app().name, "Ada");
            assert_eq!(ui.text(NAME), Some("Ada"));
            assert_eq!(ui.text(ECHO), Some("Ada"));
            assert!(ui.last_update().errors.is_empty());
        }

        #[test]
        fn keys_do_nothing_until_an_input_is_clicked() {
            let mut ui = app(&[]);
            type_in(&mut ui, "lost");
            assert_eq!(ui.app().name, "");

            ui.click(NAME);
            type_in(&mut ui, "a");
            // Clicking elsewhere takes the focus away again.
            ui.handle(Input::PointerMoved { x: 700, y: 500 });
            ui.handle(Input::PointerPressed);
            ui.handle(Input::PointerReleased);
            type_in(&mut ui, "b");
            assert_eq!(ui.app().name, "a");
        }

        #[test]
        fn the_caret_moves_and_text_can_be_deleted_and_replaced() {
            let mut ui = app(&[]);
            ui.click(NAME);
            type_in(&mut ui, "cat");
            key(&mut ui, Edit::Backspace { word: false });
            assert_eq!(ui.app().name, "ca");

            key(
                &mut ui,
                Edit::Move {
                    to: Motion::Start,
                    select: false,
                },
            );
            type_in(&mut ui, "o");
            assert_eq!(ui.app().name, "oca", "typed where the caret is");

            key(&mut ui, Edit::Delete { word: false });
            assert_eq!(ui.app().name, "oa");

            key(&mut ui, Edit::SelectAll);
            type_in(&mut ui, "new");
            assert_eq!(ui.app().name, "new");
        }

        #[test]
        fn a_change_from_the_app_shows_in_the_input() {
            let mut ui = app(&[]);
            ui.change(|form| form.rename("Grace"));
            assert_eq!(ui.text(NAME), Some("Grace"));

            ui.click(NAME);
            key(
                &mut ui,
                Edit::Move {
                    to: Motion::End,
                    select: false,
                },
            );
            type_in(&mut ui, "!");
            assert_eq!(ui.app().name, "Grace!");
        }

        #[test]
        fn an_input_in_a_row_writes_its_own_item_and_tab_moves_on() {
            let mut ui = app(&["one", "two"]);
            ui.click_nth(TAG, 1);
            key(
                &mut ui,
                Edit::Move {
                    to: Motion::End,
                    select: false,
                },
            );
            type_in(&mut ui, "!");
            assert_eq!(ui.app().tags, ["one", "two!"]);

            // Round from the last input to the first, the name.
            ui.handle(Input::FocusNext);
            type_in(&mut ui, "n");
            assert_eq!(ui.app().name, "n");

            ui.handle(Input::FocusNext);
            key(&mut ui, Edit::SelectAll);
            type_in(&mut ui, "1");
            assert_eq!(ui.app().tags, ["1", "two!"]);
        }

        #[test]
        fn only_the_focused_input_shows_a_caret() {
            let mut ui = app(&[]);
            let area = ui.node(NAME).unwrap().abs_rect;
            assert_eq!(light_in(&ui, area), 0);

            ui.click(NAME);
            assert!(light_in(&ui, area) > 5, "the caret of an empty input");

            ui.handle(Input::PointerMoved { x: 700, y: 500 });
            ui.handle(Input::PointerPressed);
            assert_eq!(light_in(&ui, area), 0);
        }

        #[test]
        fn long_text_stays_inside_the_input() {
            let mut ui = app(&[]);
            ui.click(NAME);
            type_in(&mut ui, &"wide ".repeat(30));
            let area = ui.node(NAME).unwrap().abs_rect;
            let beside = IRect::new(area.x1, area.y0, area.x1 + 60, area.y1);
            assert_eq!(light_in(&ui, beside), 0);
            assert!(light_in(&ui, area) > 20);
        }

        #[test]
        fn composed_text_is_written_only_once_committed() {
            let mut ui = app(&[]);
            ui.click(NAME);
            type_in(&mut ui, "a");

            ui.handle(Input::Compose {
                text: "ni".into(),
                cursor: Some((2, 2)),
            });
            assert_eq!(ui.app().name, "a", "not written while composing");
            // Keys belong to the input method meanwhile, and the app cannot pull
            // the text away.
            key(&mut ui, Edit::Backspace { word: false });
            ui.change(|form| form.rename("other"));
            assert_eq!(ui.text(NAME), Some("a"));

            ui.handle(Input::Compose {
                text: String::new(),
                cursor: None,
            });
            ui.handle(Input::Commit("\u{4f60}".into()));
            assert_eq!(ui.app().name, "a\u{4f60}");
        }

        #[test]
        fn leaving_an_input_drops_what_was_being_composed() {
            let mut ui = app(&["x"]);
            ui.click(NAME);
            ui.handle(Input::Compose {
                text: "half".into(),
                cursor: None,
            });
            ui.handle(Input::FocusNext);
            ui.handle(Input::FocusNext);
            type_in(&mut ui, "ok");
            assert_eq!(ui.app().name, "ok");
        }

        #[test]
        fn dragging_selects_and_typing_replaces_the_selection() {
            let mut ui = app(&[]);
            ui.click(NAME);
            type_in(&mut ui, "hello");

            let area = ui.node(NAME).unwrap().abs_rect;
            let y = (area.y0 + area.y1) / 2;
            ui.handle(Input::PointerMoved { x: area.x0 + 2, y });
            ui.handle(Input::PointerPressed);
            // Past the end of the text, and even outside the input.
            ui.handle(Input::PointerMoved { x: area.x1 + 40, y });
            ui.handle(Input::PointerReleased);

            type_in(&mut ui, "bye");
            assert_eq!(ui.app().name, "bye");
        }

        #[test]
        fn paste_replaces_the_selection_and_stays_on_one_line() {
            let mut ui = app(&[]);
            ui.click(NAME);
            type_in(&mut ui, "old");
            key(&mut ui, Edit::SelectAll);
            assert_eq!(ui.view.selected_text(), Some("old"), "what a copy takes");

            ui.handle(Input::Paste("two\r\nlines\there".into()));
            assert_eq!(ui.app().name, "twolines here");
            assert_eq!(ui.text(ECHO), Some("twolines here"));
        }

        #[test]
        fn a_cut_deletes_only_the_selection() {
            let mut ui = app(&[]);
            ui.click(NAME);
            type_in(&mut ui, "abc");
            // With nothing selected there is nothing to delete.
            key(&mut ui, Edit::DeleteSelection);
            assert_eq!(ui.app().name, "abc");

            key(
                &mut ui,
                Edit::Move {
                    to: Motion::Left,
                    select: true,
                },
            );
            assert_eq!(ui.view.selected_text(), Some("c"));
            key(&mut ui, Edit::DeleteSelection);
            assert_eq!(ui.app().name, "ab");
        }

        #[test]
        fn pasting_with_no_input_focused_does_nothing() {
            let mut ui = app(&[]);
            ui.handle(Input::Paste("stray".into()));
            assert_eq!(ui.app().name, "");
            assert_eq!(ui.view.selected_text(), None);
        }

        #[test]
        fn undo_takes_back_a_word_at_a_time_and_redo_returns_it() {
            let mut ui = app(&[]);
            ui.click(NAME);
            type_in(&mut ui, "one two");
            key(&mut ui, Edit::Undo);
            assert_eq!(ui.app().name, "one ", "the second word");
            key(&mut ui, Edit::Undo);
            assert_eq!(ui.app().name, "one", "the space");
            key(&mut ui, Edit::Undo);
            assert_eq!(ui.app().name, "");
            key(&mut ui, Edit::Undo);
            assert_eq!(ui.app().name, "", "nothing left to undo");

            key(&mut ui, Edit::Redo);
            key(&mut ui, Edit::Redo);
            key(&mut ui, Edit::Redo);
            assert_eq!(ui.app().name, "one two");
        }

        #[test]
        fn undo_restores_what_a_paste_replaced_and_forgets_app_changes() {
            let mut ui = app(&[]);
            ui.click(NAME);
            type_in(&mut ui, "keep");
            key(&mut ui, Edit::SelectAll);
            ui.handle(Input::Paste("gone".into()));
            key(&mut ui, Edit::Undo);
            assert_eq!(ui.app().name, "keep");
            assert_eq!(ui.view.selected_text(), Some("keep"), "selected again");

            ui.change(|form| form.rename("theirs"));
            key(&mut ui, Edit::Undo);
            assert_eq!(ui.app().name, "theirs");
        }

        /// A point `dx` pixels into the name input.
        fn point(ui: &mut Headless<Form>, dx: i32) {
            let area = ui.node(NAME).unwrap().abs_rect;
            ui.handle(Input::PointerMoved {
                x: area.x0 + dx,
                y: (area.y0 + area.y1) / 2,
            });
        }

        #[test]
        fn a_double_click_selects_a_word_and_shift_click_extends() {
            let mut ui = app(&[]);
            ui.click(NAME);
            type_in(&mut ui, "alpha beta");

            point(&mut ui, 14);
            ui.handle(Input::PointerPressed);
            ui.handle(Input::DoubleClick);
            ui.handle(Input::PointerReleased);
            assert_eq!(ui.view.selected_text(), Some("alpha"));

            point(&mut ui, 9);
            ui.handle(Input::PointerPressed);
            ui.handle(Input::PointerReleased);
            point(&mut ui, 200);
            ui.handle(Input::PointerShiftPressed);
            ui.handle(Input::PointerReleased);
            assert_eq!(ui.view.selected_text(), Some("alpha beta"));
        }

        /// Opens the menu on the name input and clicks its `row`th command.
        fn choose(ui: &mut Headless<Form>, row: i32) -> Option<ClipboardRequest> {
            point(ui, 20);
            ui.handle(Input::ContextMenu);
            let menu = ui.view.menu_area().expect("a menu");
            ui.handle(Input::PointerMoved {
                x: menu.x0 + 20,
                y: menu.y0 + 4 + row * 26 + 13,
            });
            ui.handle(Input::PointerPressed);
            ui.handle(Input::PointerReleased).clipboard.clone()
        }

        #[test]
        fn the_menu_runs_its_commands_and_closes() {
            let mut ui = app(&[]);
            ui.click(NAME);
            type_in(&mut ui, "text");

            assert_eq!(choose(&mut ui, 4), None, "select all");
            assert_eq!(ui.view.selected_text(), Some("text"));
            assert!(ui.view.menu_area().is_none());

            assert_eq!(
                choose(&mut ui, 2),
                Some(ClipboardRequest::Copy("text".into()))
            );
            assert_eq!(
                choose(&mut ui, 1),
                Some(ClipboardRequest::Cut("text".into()))
            );
            assert_eq!(choose(&mut ui, 3), Some(ClipboardRequest::Paste));
            choose(&mut ui, 0);
            assert_eq!(ui.app().name, "", "undo");
        }

        #[test]
        fn the_menu_is_put_away_by_other_input_and_only_opens_on_inputs() {
            let mut ui = app(&[]);
            point(&mut ui, 20);
            ui.handle(Input::ContextMenu);
            assert!(ui.view.menu_area().is_some());
            ui.handle(Input::Dismiss);
            assert!(ui.view.menu_area().is_none());

            ui.handle(Input::ContextMenu);
            ui.handle(Input::PointerMoved { x: 700, y: 500 });
            ui.handle(Input::PointerPressed);
            assert!(ui.view.menu_area().is_none(), "a press elsewhere");

            ui.handle(Input::ContextMenu);
            assert!(ui.view.menu_area().is_none(), "not on an input");
        }

        #[test]
        fn a_new_module_keeps_focus_caret_and_undo() {
            let mut ui = app(&[]);
            ui.click(NAME);
            type_in(&mut ui, "ab cd");
            key(
                &mut ui,
                Edit::Move {
                    to: Motion::Left,
                    select: false,
                },
            );

            ui.view
                .replace_module(super::super::form::module())
                .expect("replace");

            type_in(&mut ui, "X");
            assert_eq!(ui.app().name, "ab cXd", "still focused, caret where it was");
            key(&mut ui, Edit::Undo);
            key(&mut ui, Edit::Undo);
            assert_eq!(ui.app().name, "ab ", "history survived too");
        }

        fn light_in(ui: &Headless<Form>, area: IRect) -> usize {
            (area.y0..area.y1)
                .flat_map(|y| (area.x0..area.x1).map(move |x| (x as u32, y as u32)))
                .filter(|&(x, y)| ui.surface().rgb(x, y).iter().all(|c| *c > 160))
                .count()
        }

        #[test]
        fn x_model_needs_an_input_and_a_place_to_write() {
            let table = <Form as crate::state::UiState>::table();

            let mut on_a_label = super::super::form::module();
            on_a_label.bindings[0].node = NodeIdx(2);
            assert_eq!(
                on_a_label.validate(&table),
                Err(ValidateError::NotAnInput(NodeIdx(2)))
            );

            let mut literal = super::super::form::module();
            literal.exprs[0] = cindra_ir::Expr::Literal(cindra_ir::Literal::Bool(true));
            assert_eq!(
                literal.validate(&table),
                Err(ValidateError::NotAssignable(ExprIdx(0)))
            );
        }
    }
}
