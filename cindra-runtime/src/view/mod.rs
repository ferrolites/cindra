//! Turning a compiled module into a live [`UiTree`](crate::ui::UiTree), and keeping the two in step
//! with the app's state.
//!
//! A [`View`] is the whole runtime minus the operating system. It is fed plain
//! [`Input`] and answers with an [`Update`] saying what changed. It never blocks,
//! sleeps or draws to a window, so everything it does can be tested by calling
//! it.
//!
//! It is the only part that knows about all three of the IR, the app's state and
//! the tree.
//!
//! | File | Job |
//! | --- | --- |
//! | `mount` | Creates and removes tree nodes, one per place a module node appears |
//! | `style` | Turns the module's styles into layout and paint settings |
//! | `eval` | Works out an expression's value |
//! | `bindings` | Applies values to nodes, re-runs what depends on a change, and keeps `x-if` and `x-for` in step |

mod bindings;
pub mod eval;
mod menu;
mod mount;
pub(crate) mod style;

use std::fmt;

use cindra_ir::{Action, ActionIdx, Event, IrModule, NodeKey, Target, ValidateError};
use vello_cpu::Resources;

pub use eval::EvalError;
use menu::{Command, Menu};
use mount::Live;

use crate::render::{Painter, Surface};
use crate::state::{UiState, Value};
use crate::ui::{Edit, IRect, Node, NodeId};

/// How many times a frame may lay out again because the rows in view changed.
/// It settles after two or three; this only stops a layout that never does.
const MAX_SETTLE: usize = 6;

/// Window size until the platform reports the real one.
const DEFAULT_SIZE: (u32, u32) = (800, 600);

/// Something that happened, in the runtime's own terms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    /// The pointer moved to this pixel.
    PointerMoved {
        /// Pixels from the left edge.
        x: i32,
        /// Pixels from the top edge.
        y: i32,
    },
    /// The pointer left the window.
    PointerLeft,
    /// The main button went down.
    PointerPressed,
    /// The main button went down with Shift held: extend the selection.
    PointerShiftPressed,
    /// The press just made was the second of a double click.
    DoubleClick,
    /// The other button went down: offer a menu.
    ContextMenu,
    /// Escape: put away whatever is open.
    Dismiss,
    /// The main button came up.
    PointerReleased,
    /// A character was typed.
    Char(char),
    /// An editing key, for the focused input.
    Edit(Edit),
    /// Tab: focus the next input.
    FocusNext,
    /// An input method's unfinished text. Empty when it gives up.
    Compose {
        /// What to show at the caret.
        text: String,
        /// The part of it the input method has selected, as byte positions.
        cursor: Option<(usize, usize)>,
    },
    /// An input method's finished text.
    Commit(String),
    /// Text from the clipboard, for the focused input.
    Paste(String),
    /// The wheel or touchpad moved. Positive shows what is further down.
    Wheel {
        /// Pixels to scroll by.
        dy: i32,
    },
    /// The window changed size.
    Resized {
        /// New width in pixels.
        width: u32,
        /// New height in pixels.
        height: u32,
    },
}

/// How much work a change caused. Tests assert on this to check that only what
/// changed was recomputed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// Bindings and `x-if` conditions whose expression was evaluated.
    pub bindings_run: u32,
    /// Times layout ran.
    pub layouts: u32,
}

/// What a call to the view did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Update {
    /// The area to repaint, or `None` if nothing visible changed.
    pub damage: Option<IRect>,
    /// How much work it took.
    pub work: Work,
    /// Something the view needs the platform to do with the clipboard.
    pub clipboard: Option<ClipboardRequest>,
    /// Expressions or actions that failed. The value they would have set is left
    /// as it was.
    pub errors: Vec<EvalError>,
}

/// A clipboard command chosen from the menu. The platform carries it out and
/// answers with the inputs a key press would have sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardRequest {
    /// Put this text on the clipboard.
    Copy(String),
    /// The same, then delete the selection, but only if the copy worked.
    Cut(String),
    /// Send what is on the clipboard as [`Input::Paste`].
    Paste,
}

/// Why a module could not be put on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MountError {
    /// The module does not match the app, or is malformed.
    Invalid(ValidateError),
    /// The module uses something that is not implemented yet.
    Unsupported(&'static str),
    /// A binding failed the first time it ran.
    Eval(EvalError),
}

impl fmt::Display for MountError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(error) => write!(f, "{error}"),
            Self::Unsupported(what) => write!(f, "{what} is not supported yet"),
            Self::Eval(error) => write!(f, "a binding failed: {error}"),
        }
    }
}

impl std::error::Error for MountError {}

/// A module on screen, bound to an app.
pub struct View<S: UiState> {
    live: Live,
    state: S,
    painter: Option<Painter>,
    /// The open right-click menu.
    menu: Option<Menu>,
    resources: Resources,
}

impl<S: UiState> View<S> {
    /// Checks the module against the app's field table, then builds the tree.
    /// A module that fails the check never reaches the tree.
    pub fn new(module: IrModule, state: S) -> Result<Self, MountError> {
        module.validate(&S::table()).map_err(MountError::Invalid)?;
        let mut live = Live::new(module, DEFAULT_SIZE)?;
        let mut update = Update::default();
        live.populate(&state, &mut update);
        if let Some(error) = update.errors.into_iter().next() {
            return Err(MountError::Eval(error));
        }
        let mut view = View {
            live,
            state,
            painter: None,
            menu: None,
            resources: Resources::new(),
        };
        view.finish(Update::default());
        Ok(view)
    }

    /// Feeds one event. Runs the action if it was a click, updates what depends
    /// on the fields that changed, and lays out only if something moved.
    pub fn handle(&mut self, input: Input) -> Update {
        let mut update = Update::default();
        // Most things put the menu away; moving to it and clicking it do not.
        let keeps_menu = match input {
            Input::PointerMoved { .. } | Input::PointerLeft | Input::PointerReleased => true,
            Input::PointerPressed => self.over_menu(),
            _ => false,
        };
        if !keeps_menu {
            self.close_menu();
        }
        let on_menu = self.over_menu();
        let tree = &mut self.live.tree;
        match input {
            Input::PointerMoved { x, y } => {
                tree.cursor_moved(x, y);
                tree.drag_select();
            }
            Input::PointerLeft => tree.cursor_left(),
            Input::PointerPressed => {
                // A press on the menu leaves the input it belongs to focused.
                if !on_menu {
                    tree.focus_under_cursor();
                }
                tree.press();
            }
            Input::PointerShiftPressed => {
                if tree.focus().is_some() && tree.under_cursor() == tree.focus() {
                    tree.extend_selection();
                } else {
                    tree.focus_under_cursor();
                }
                tree.press();
            }
            Input::DoubleClick => tree.select_word(),
            Input::ContextMenu => self.open_menu(),
            // Closing the menu above is all there is to do.
            Input::Dismiss => {}
            Input::Char(c) => self.edit(Edit::Insert(c), &mut update),
            Input::Edit(edit) => self.edit(edit, &mut update),
            Input::FocusNext => tree.focus_next(),
            Input::Compose { text, cursor } => tree.compose(&text, cursor),
            Input::Paste(text) => {
                if let Some(typed) = tree.paste(&text) {
                    self.write_back(typed, &mut update);
                }
            }
            Input::Commit(text) => {
                if let Some(typed) = tree.commit(&text) {
                    self.write_back(typed, &mut update);
                }
            }
            Input::PointerReleased => {
                if let Some(clicked) = tree.release() {
                    match &self.menu {
                        Some(menu) if menu.contains(clicked) => {
                            if let Some(command) = menu.command(clicked) {
                                self.close_menu();
                                self.run_command(command, &mut update);
                            }
                        }
                        _ => self.click(clicked, &mut update),
                    }
                }
            }
            Input::Wheel { dy } => {
                tree.scroll_under_cursor(dy);
            }
            Input::Resized { width, height } => tree.resize(width, height),
        }
        self.finish(update)
    }

    /// Call after the app changed from outside an event, such as an async result
    /// arriving.
    pub fn state_changed(&mut self) -> Update {
        let mut update = Update::default();
        self.react(&mut update);
        self.finish(update)
    }

    /// Draws `damage` onto the surface and presents it. The whole window is drawn
    /// instead when the surface can't be trusted to still hold the last frame.
    pub fn paint(&mut self, surface: &mut dyn Surface, damage: IRect) {
        let (width, height) = surface.size();
        let window = IRect::new(0, 0, width as i32, height as i32);
        if window.is_empty() {
            return;
        }

        let painter_width = width.min(u32::from(u16::MAX)) as u16;
        let fresh = self
            .painter
            .as_ref()
            .is_none_or(|p| p.width() != painter_width);
        if fresh {
            self.painter = Some(Painter::new(painter_width));
        }

        let area = if fresh || surface.age() != 1 {
            Some(window)
        } else {
            damage.clip(&window)
        };
        let (Some(area), Some(painter)) = (area, self.painter.as_mut()) else {
            return;
        };

        let bands = painter.paint(
            &self.live.tree,
            &mut self.resources,
            surface.pixels(),
            width as usize,
            area,
        );
        surface.present(area);

        let stats = &mut self.live.tree.stats;
        stats.paints += 1;
        stats.bands += u64::from(bands);
        stats.damaged_px += area.area();
    }

    /// Swaps in a new module while the app runs. On error the old module stays
    /// and nothing is lost. On success the app's state carries over; hover and
    /// press state do not yet.
    pub fn replace_module(&mut self, module: IrModule) -> Result<Update, MountError> {
        module.validate(&S::table()).map_err(MountError::Invalid)?;
        let size = self.live.tree.size();
        let mut fresh = Live::new(module, size)?;

        // Built beside the old one, so a module that fails changes nothing.
        let mut update = Update::default();
        fresh.populate(&self.state, &mut update);
        if let Some(error) = update.errors.into_iter().next() {
            return Err(MountError::Eval(error));
        }
        self.live = fresh;
        // Its nodes went with the old tree.
        self.menu = None;

        let mut update = self.finish(Update::default());
        update.damage = Some(self.full_damage());
        Ok(update)
    }

    /// The whole window, for the first paint.
    pub fn full_damage(&self) -> IRect {
        let (width, height) = self.live.tree.size();
        IRect::new(0, 0, width as i32, height as i32)
    }

    /// The app.
    pub fn state(&self) -> &S {
        &self.state
    }

    /// The app, to change from outside an event. Call
    /// [`state_changed`](Self::state_changed) afterwards.
    pub fn state_mut(&mut self) -> &mut S {
        &mut self.state
    }

    /// A node, found by the key the module gave it.
    pub fn node(&self, key: NodeKey) -> Option<&Node> {
        let position = self.live.by_key.get(&key)?;
        Some(
            self.live
                .tree
                .node(self.live.first_tree(position.0 as usize)?),
        )
    }

    /// Every place a node appears, top to bottom and then left to right. A node
    /// inside an `x-for` appears once for each row.
    pub fn nodes(&self, key: NodeKey) -> Vec<&Node> {
        let Some(position) = self.live.by_key.get(&key) else {
            return Vec::new();
        };
        let mut found: Vec<&Node> = self
            .live
            .trees(position.0 as usize)
            .into_iter()
            .map(|id| self.live.tree.node(id))
            .collect();
        found.sort_by_key(|node| (node.abs_rect.y0, node.abs_rect.x0));
        found
    }

    /// The text at every place a node appears, in the order of [`nodes`](Self::nodes).
    pub fn texts(&self, key: NodeKey) -> Vec<&str> {
        let Some(position) = self.live.by_key.get(&key) else {
            return Vec::new();
        };
        let mut found: Vec<(IRect, &str)> = self
            .live
            .trees(position.0 as usize)
            .into_iter()
            .map(|id| {
                (
                    self.live.tree.node(id).abs_rect,
                    self.live.tree.text(id).unwrap_or(""),
                )
            })
            .collect();
        found.sort_by_key(|(rect, _)| (rect.y0, rect.x0));
        found.into_iter().map(|(_, text)| text).collect()
    }

    /// The text a node shows, whether it came from the module or a binding.
    pub fn text(&self, key: NodeKey) -> Option<&str> {
        let position = self.live.by_key.get(&key)?;
        self.live
            .tree
            .text(self.live.first_tree(position.0 as usize)?)
    }

    fn over_menu(&self) -> bool {
        let under = self.live.tree.under_cursor();
        self.menu
            .as_ref()
            .zip(under)
            .is_some_and(|(menu, under)| menu.contains(under))
    }

    /// Opens the menu at the pointer if it is on a text input.
    fn open_menu(&mut self) {
        // The input is focused first, keeping any selection if it already was.
        let tree = &mut self.live.tree;
        if tree.under_cursor() != tree.focus() {
            tree.focus_under_cursor();
        }
        if let (Some(_), Some((x, y))) = (tree.focus(), tree.cursor()) {
            self.menu = Some(Menu::open(tree, x, y));
        }
    }

    fn close_menu(&mut self) {
        if let Some(menu) = self.menu.take() {
            menu.close(&mut self.live.tree);
        }
    }

    fn run_command(&mut self, command: Command, update: &mut Update) {
        let selected = self
            .live
            .tree
            .selected_text()
            .filter(|text| !text.is_empty())
            .map(str::to_string);
        match command {
            Command::Undo => self.edit(Edit::Undo, update),
            Command::SelectAll => self.edit(Edit::SelectAll, update),
            Command::Copy => update.clipboard = selected.map(ClipboardRequest::Copy),
            Command::Cut => update.clipboard = selected.map(ClipboardRequest::Cut),
            Command::Paste => update.clipboard = Some(ClipboardRequest::Paste),
        }
    }

    /// Where the right-click menu is, while it is open.
    pub fn menu_area(&self) -> Option<IRect> {
        let menu = self.menu.as_ref()?;
        Some(self.live.tree.node(menu.panel()).abs_rect)
    }

    /// The text selected in the focused input, for copying.
    pub fn selected_text(&self) -> Option<&str> {
        self.live.tree.selected_text()
    }

    /// The focused input's caret, or `None` when no input has the keys.
    pub fn caret_area(&self) -> Option<IRect> {
        self.live.tree.caret_area()
    }

    /// Edits the focused input.
    fn edit(&mut self, edit: Edit, update: &mut Update) {
        if let Some(typed) = self.live.tree.edit(edit) {
            self.write_back(typed, update);
        }
    }

    /// Writes an input's new string where its `x-model` says.
    fn write_back(&mut self, (id, content): (NodeId, String), update: &mut Update) {
        let occ = self.live.tree.node(id).payload as usize;
        let node = self.live.occ(occ).node;
        let model = self.live.node_bindings[node]
            .iter()
            .map(|&binding| self.live.module.bindings[binding])
            .find(|binding| binding.target == Target::Model);
        let Some(model) = model else {
            return;
        };

        let scope = self.live.scope(Some(occ));
        let written = eval::place_of(&self.live.module.exprs, &self.state, &scope, model.expr)
            .and_then(|(field, steps)| {
                self.state
                    .set(field, &steps, Value::Str(content.into()))
                    .map_err(EvalError::State)
            });
        if let Err(error) = written {
            update.errors.push(error);
        }
        self.react(update);
    }

    /// Runs what depends on the fields the app says have changed.
    fn react(&mut self, update: &mut Update) {
        let changed = self.state.take_changed();
        self.live.react(&self.state, &changed, update);
    }

    /// Runs the actions bound to a click on `clicked`, then what they changed.
    fn click(&mut self, clicked: NodeId, update: &mut Update) {
        // The tree node says which occurrence of which module node it is, so a
        // click on a row works out its arguments from that row.
        let occ = self.live.tree.node(clicked).payload as usize;
        let node = self.live.occ(occ).node as u32;

        // Arguments are worked out first and owned, so the app can then change.
        let mut calls: Vec<(ActionIdx, Vec<Value<'static>>)> = Vec::new();
        'events: for event in &self.live.module.events {
            let Event::Click = event.event;
            if event.node.0 != node {
                continue;
            }
            let Action::Call(action, arguments) = &event.action;
            let mut values = Vec::with_capacity(arguments.len());
            let scope = self.live.scope(Some(occ));
            for argument in arguments {
                match eval::eval(&self.live.module.exprs, &self.state, &scope, *argument) {
                    Ok(value) => values.push(value.into_owned()),
                    Err(error) => {
                        update.errors.push(error);
                        continue 'events;
                    }
                }
            }
            calls.push((*action, values));
        }

        for (action, arguments) in calls {
            if let Err(error) = self.state.call(action, &arguments) {
                update.errors.push(EvalError::State(error));
            }
        }
        self.react(update);
    }

    /// Lays out if anything moved and collects what needs repainting.
    fn finish(&mut self, mut update: Update) -> Update {
        let before = self.live.tree.stats.layouts;
        // Rows of a long list only exist near the viewport, and where that is
        // is only known once the container has been laid out. Moving the window
        // can change the layout, so go round until it settles.
        for _ in 0..MAX_SETTLE {
            self.live.tree.run_layout();
            if !self.live.virtual_sync(&self.state, &mut update) {
                break;
            }
        }
        let tree = &mut self.live.tree;
        update.work.layouts = (tree.stats.layouts - before) as u32;
        update.damage = tree.damage.take(tree.size());
        update
    }
}
