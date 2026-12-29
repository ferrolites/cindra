//! Mounts a module into a [`UiTree`](crate::ui::UiTree) and keeps it in step with
//! the app's state.
//!
//! | File | Job |
//! | --- | --- |
//! | `mount` | Creates and removes tree nodes |
//! | `bindings` | Applies bindings, `x-if` and `x-for` |
//! | `eval` | Evaluates expressions |
//! | `style` | Resolves styles |
//! | `menu` | The right-click menu of inputs |
//! | `retain` | Keeps UI state across a reload |

mod bindings;
pub mod eval;
mod menu;
mod mount;
mod retain;
pub(crate) mod style;

use std::collections::HashMap;

use cindra_ir::{
    Action, ActionIdx, Content, Event, FieldIdx, IrModule, NodeKey, Target, ValidateError,
};
use vello_cpu::Resources;

pub use eval::EvalError;
use menu::{Command, Menu};
use mount::Live;
use retain::Retained;

use crate::handle::Jobs;
use crate::render::{Painter, Surface};
use crate::state::{UiState, Value};
use crate::ui::{Canvas, Edit, IRect, Node, NodeId, NodeKind};

/// How many times a frame may lay out again because the rows in view changed.
/// It settles after two or three; this only stops a layout that never does.
const MAX_SETTLE: usize = 6;

/// Window size until the platform reports the real one.
const DEFAULT_SIZE: (u32, u32) = (800, 600);

/// Something that happened, in the runtime's own terms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    PointerMoved {
        x: i32,
        y: i32,
    },
    PointerLeft,
    PointerPressed,
    PointerShiftPressed,
    DoubleClick,
    ContextMenu,
    Dismiss,
    PointerReleased,
    Char(char),
    Edit(Edit),
    /// The Enter key, once however long it is held.
    Enter,
    FocusNext,
    Compose {
        text: String,
        /// The part of it the input method has selected, as byte positions.
        cursor: Option<(usize, usize)>,
    },
    Commit(String),
    Paste(String),
    /// The wheel or touchpad moved. Positive shows what is further down.
    Wheel {
        dy: i32,
    },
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
    /// Times the app was asked to draw a canvas.
    pub canvases: u32,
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
    Copy(String),
    /// The same, then delete the selection, but only if the copy worked.
    Cut(String),
    Paste,
}

/// Why a module could not be put on screen.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MountError {
    #[error("{0}")]
    Invalid(ValidateError),
    #[error("{0} is not supported yet")]
    Unsupported(&'static str),
    #[error("a binding failed: {0}")]
    Eval(EvalError),
}

/// Every top-level field's fingerprint, in order.
fn fingerprints<S: UiState>(state: &S, count: usize) -> Vec<Option<u64>> {
    (0..count)
        .map(|at| state.fingerprint(FieldIdx(at as u32)))
        .collect()
}

/// Draws one `<canvas>` from the app's state. See [`View::set_canvas`].
pub type DrawFn<S> = Box<dyn Fn(&S, &mut Canvas)>;

/// A module on screen, bound to an app.
pub struct View<S: UiState> {
    live: Live,
    state: S,
    painter: Option<Painter>,
    /// Surface pixels to one pixel of the tree.
    scale: f32,
    /// The last fingerprint of each top-level field.
    prints: Vec<Option<u64>>,
    /// The open right-click menu.
    menu: Option<Menu>,
    resources: Resources,
    /// What draws each canvas. They stay when the module is replaced.
    canvases: HashMap<NodeKey, DrawFn<S>>,
    /// Goes up whenever the app may have changed, which makes drawings stale.
    revision: u64,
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
        let count = S::table().structs.first().map_or(0, |app| app.fields.len());
        let prints = fingerprints(&state, count);
        let mut view = View {
            prints,
            live,
            state,
            painter: None,
            scale: 1.0,
            menu: None,
            resources: Resources::new(),
            canvases: HashMap::new(),
            revision: 0,
        };
        view.finish(Update::default());
        Ok(view)
    }

    /// Has `draw` draw the `<canvas>` whose `id` is `id`. It is called when the
    /// canvas appears or changes size and after anything that may have changed the
    /// app, but not while the canvas is hidden. Only a drawing that comes out
    /// different is painted.
    pub fn set_canvas(&mut self, id: &str, draw: DrawFn<S>) -> Update {
        self.canvases.insert(NodeKey::from_id(id), draw);
        self.revision += 1;
        self.finish(Update::default())
    }

    /// How many `<canvas>` elements of the module have nothing to draw them.
    pub fn undrawn_canvases(&self) -> usize {
        let nodes = &self.live.module.nodes;
        nodes
            .iter()
            .filter(|node| {
                let is_canvas = matches!(
                    node.content,
                    Content::Element {
                        kind: NodeKind::Canvas,
                        ..
                    }
                );
                is_canvas && !self.canvases.contains_key(&node.key)
            })
            .count()
    }

    /// Whether the module has a `<canvas gpu>`. Those cannot be drawn yet, so they
    /// stay empty.
    pub fn has_gpu_canvas(&self) -> bool {
        self.live.module.nodes.iter().any(|node| {
            matches!(
                node.content,
                Content::Element {
                    kind: NodeKind::GpuCanvas,
                    ..
                }
            )
        })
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
            Input::Enter => self.enter(&mut update),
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

    /// Runs the jobs other threads have queued, then updates once for all of them.
    pub fn run_jobs(&mut self, jobs: &Jobs<S>) -> Update {
        let waiting = jobs.take();
        if waiting.is_empty() {
            return Update::default();
        }
        for job in waiting {
            job(&mut self.state);
        }
        self.state_changed()
    }

    /// Sets the display's scale factor. Layout, events and damage stay in logical
    /// pixels; only painting is scaled, so the surface is `scale` times larger.
    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale;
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
            .is_none_or(|p| p.width() != painter_width || p.scale() != self.scale);
        if fresh {
            let mut painter = Painter::new(painter_width);
            painter.set_scale(self.scale);
            self.painter = Some(painter);
        }

        let area = if fresh || surface.age() != 1 {
            Some(window)
        } else {
            damage.scaled(self.scale).clip(&window)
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
        // Its nodes go with the old tree.
        self.close_menu();
        let old = std::mem::replace(&mut self.live, fresh);
        // The new tree already shows the app as it is now.
        self.state.take_changed();
        self.prints = fingerprints(&self.state, self.prints.len());

        let mut old = old;
        let modelled = old.model_inputs();
        let retained = Retained::take(&mut old.tree, &modelled);

        // Scrolling needs to know how long the contents are, so lay out first,
        // and again for the rows the restored position shows.
        self.finish(Update::default());
        retained.restore(&mut self.live.tree);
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
        self.revision += 1;
        let mut changed = self.state.take_changed();
        for (at, now) in fingerprints(&self.state, self.prints.len())
            .into_iter()
            .enumerate()
        {
            let field = FieldIdx(at as u32);
            if now != self.prints[at] {
                self.prints[at] = now;
                if !changed.contains(&field) {
                    changed.push(field);
                }
            }
        }
        self.live.react(&self.state, &changed, update);
    }

    /// Flips the `bool` a checkbox's `x-model` names.
    fn toggle(&mut self, clicked: NodeId, update: &mut Update) {
        let occ = self.live.tree.node(clicked).payload as usize;
        let node = self.live.occ(occ).node;
        let model = self.live.node_bindings[node]
            .iter()
            .map(|&binding| self.live.module.bindings[binding])
            .find(|binding| binding.target == Target::Model);
        let Some(model) = model else {
            return;
        };
        let scope = self.live.scope(Some(occ));
        let exprs = &self.live.module.exprs;
        let written = eval::eval(exprs, &self.state, &scope, model.expr)
            .and_then(|value| bindings::as_bool(&value).map(|on| !on))
            .and_then(|flipped| {
                let (field, steps) = eval::place_of(exprs, &self.state, &scope, model.expr)?;
                self.state
                    .set(field, &steps, Value::Bool(flipped))
                    .map_err(EvalError::State)
            });
        if let Err(error) = written {
            update.errors.push(error);
        }
    }

    /// Runs the actions of a click on `clicked`.
    /// A checkbox flips its field first, so its actions see the new value.
    fn click(&mut self, clicked: NodeId, update: &mut Update) {
        if self.live.tree.node(clicked).kind == NodeKind::Checkbox {
            self.toggle(clicked, update);
        }
        self.run_actions(clicked, Event::Click, update);
    }

    /// Runs the focused input's Enter actions. It keeps the keys, so the next
    /// thing can be typed at once.
    fn enter(&mut self, update: &mut Update) {
        let tree = &self.live.tree;
        // Enter then chooses what is being composed, and is not the app's.
        if let Some(focused) = tree.focus()
            && !tree.is_composing()
        {
            self.run_actions(focused, Event::Enter, update);
        }
    }

    /// Runs the actions bound to `happened` on `target`, then what they changed.
    fn run_actions(&mut self, target: NodeId, happened: Event, update: &mut Update) {
        // The tree node says which occurrence of which module node it is, so an
        // event in a row works out its arguments from that row.
        let occ = self.live.tree.node(target).payload as usize;
        let node = self.live.occ(occ).node as u32;

        // Arguments are worked out first and owned, so the app can then change.
        let mut calls: Vec<(ActionIdx, Vec<Value<'static>>)> = Vec::new();
        'events: for event in &self.live.module.events {
            if event.node.0 != node || event.event != happened {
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

    /// Asks the app to draw the canvases whose size or state has changed.
    fn draw_canvases(&mut self, update: &mut Update) {
        for (key, draw) in &self.canvases {
            let Some(position) = self.live.by_key.get(key) else {
                continue; // not on this screen
            };
            for id in self.live.trees(position.0 as usize) {
                let tree = &mut self.live.tree;
                let node = tree.node(id);
                // A hidden node has no size.
                if node.kind != NodeKind::Canvas || node.abs_rect.is_empty() {
                    continue;
                }
                let width = node.abs_rect.width() as f32;
                let height = node.abs_rect.height() as f32;
                let current = tree.drawing(id).is_some_and(|drawing| {
                    let canvas = drawing.canvas();
                    drawing.revision == self.revision
                        && (canvas.width(), canvas.height()) == (width, height)
                });
                if current {
                    continue;
                }
                let mut canvas = Canvas::new(width, height);
                draw(&self.state, &mut canvas);
                tree.set_drawing(id, canvas, self.revision);
                update.work.canvases += 1;
            }
        }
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
        self.draw_canvases(&mut update);
        let tree = &mut self.live.tree;
        update.work.layouts = (tree.stats.layouts - before) as u32;
        update.damage = tree.damage.take(tree.size());
        update
    }
}
