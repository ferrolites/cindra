//! Running an app without a window, for tests.
//!
//! [`Headless`] is a [`View`] plus an in-memory [`Surface`]. A test clicks a
//! node, resizes the window or hovers, then looks at the app's state, the tree's
//! layout or the painted pixels: everything the window would do, minus the
//! window.
//!
//! [`counter`] is a small app and module written by hand, for tests and
//! examples until the derive and the compiler exist.

pub mod counter;

use cindra_ir::{IrModule, NodeKey};

use crate::render::Surface;
use crate::state::UiState;
use crate::ui::{IRect, Node};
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

    /// Resizes the window.
    pub fn resize(&mut self, width: u32, height: u32) -> &Update {
        self.surface.resize(width, height);
        self.last = self.view.handle(Input::Resized { width, height });
        self.view.paint(&mut self.surface, self.view.full_damage());
        &self.last
    }

    /// Moves the pointer onto the middle of a node.
    pub fn hover(&mut self, key: NodeKey) -> &Update {
        let (x, y) = self.centre_of(key);
        self.handle(Input::PointerMoved { x, y })
    }

    /// Presses and releases the main button on the middle of a node. The update
    /// returned is the release, which is where the action runs.
    pub fn click(&mut self, key: NodeKey) -> &Update {
        self.hover(key);
        self.handle(Input::PointerPressed);
        self.handle(Input::PointerReleased)
    }

    /// The app.
    pub fn app(&self) -> &S {
        self.view.state()
    }

    /// A node, found by its key.
    pub fn node(&self, key: NodeKey) -> Option<&Node> {
        self.view.node(key)
    }

    /// The text a `Text` binding last gave a node.
    pub fn text(&self, key: NodeKey) -> Option<&str> {
        self.view.text(key)
    }

    /// What the last event did.
    pub fn last_update(&self) -> &Update {
        &self.last
    }

    /// The painted window.
    pub fn surface(&self) -> &MemorySurface {
        &self.surface
    }

    fn centre_of(&self, key: NodeKey) -> (i32, i32) {
        let rect = self
            .view
            .node(key)
            .unwrap_or_else(|| panic!("no node with key {key:?}"))
            .abs_rect;
        ((rect.x0 + rect.x1) / 2, (rect.y0 + rect.y1) / 2)
    }
}

#[cfg(test)]
mod tests {
    use cindra_ir::{Content, ExprIdx, SchemaHash, ValidateError};

    use super::counter::*;
    use super::*;
    use crate::view::EvalError;

    fn app() -> Headless<Counter> {
        Headless::new(module(), Counter::default()).expect("the counter module mounts")
    }

    fn rect(ui: &Headless<Counter>, key: NodeKey) -> IRect {
        ui.node(key).expect("node").abs_rect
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

        assert_eq!(update.work.bindings_run, 2);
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
        assert_eq!(rect(&ui, NodeKey(1)).x1, 1000, "the root fills the window");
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
    fn x_if_is_refused_for_now() {
        let mut template = module();
        template.nodes[4].content = Content::If { cond: ExprIdx(0) };
        template.bindings.remove(1); // the label's text binding
        let result = Headless::new(template, Counter::default());
        assert_eq!(result.err(), Some(MountError::Unsupported("x-if")));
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
    fn new_text_repaints_the_label() {
        let mut ui = app();
        let area = rect(&ui, LABEL);
        let zero = pixels_in(&ui, area);

        let update = ui.click(ADD_BUTTON).clone();
        assert_ne!(pixels_in(&ui, area), zero, "the 1 looks unlike the 0");
        assert!(update.damage.expect("damage").intersects(&area));
    }
}
