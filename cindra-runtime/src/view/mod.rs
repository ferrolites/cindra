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
//! | `mount` | Creates tree nodes from the module's nodes |
//! | `style` | Turns the module's styles into layout and paint settings |
//! | `eval` | Works out an expression's value |
//! | `bindings` | Applies values to nodes and re-runs what depends on a change |

mod bindings;
pub mod eval;
mod mount;
pub(crate) mod style;

use std::fmt;

use cindra_ir::{Action, ActionIdx, Event, IrModule, NodeKey, ValidateError};
use vello_cpu::Resources;

pub use eval::EvalError;
use mount::{Live, mount};

use crate::render::{Painter, Surface};
use crate::state::{UiState, Value};
use crate::ui::{IRect, Node, NodeId};

/// Window size until the platform reports the real one.
const DEFAULT_SIZE: (u32, u32) = (800, 600);

/// Something that happened, in the runtime's own terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    /// The main button came up.
    PointerReleased,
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
    /// Bindings whose expression was evaluated.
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
    /// Expressions or actions that failed. The value they would have set is left
    /// as it was.
    pub errors: Vec<EvalError>,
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
    resources: Resources,
}

impl<S: UiState> View<S> {
    /// Checks the module against the app's field table, then builds the tree.
    /// A module that fails the check never reaches the tree.
    pub fn new(module: IrModule, state: S) -> Result<Self, MountError> {
        module.validate(&S::table()).map_err(MountError::Invalid)?;
        let live = mount(module, DEFAULT_SIZE)?;
        let mut view = View {
            live,
            state,
            painter: None,
            resources: Resources::new(),
        };

        let mut update = Update::default();
        view.run_all_bindings(&mut update);
        if let Some(error) = update.errors.into_iter().next() {
            return Err(MountError::Eval(error));
        }
        view.finish(Update::default());
        Ok(view)
    }

    /// Feeds one event. Runs the action if it was a click, updates what depends
    /// on the fields that changed, and lays out only if something moved.
    pub fn handle(&mut self, input: Input) -> Update {
        let mut update = Update::default();
        let tree = &mut self.live.tree;
        match input {
            Input::PointerMoved { x, y } => tree.cursor_moved(x, y),
            Input::PointerLeft => tree.cursor_left(),
            Input::PointerPressed => tree.press(),
            Input::PointerReleased => {
                if let Some(clicked) = tree.release() {
                    self.click(clicked, &mut update);
                }
            }
            Input::Resized { width, height } => tree.resize(width, height),
        }
        self.finish(update)
    }

    /// Call after the app changed from outside an event, such as an async result
    /// arriving.
    pub fn state_changed(&mut self) -> Update {
        let mut update = Update::default();
        self.run_changed_bindings(&mut update);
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
        let fresh = mount(module, size)?;
        let old = std::mem::replace(&mut self.live, fresh);

        let mut update = Update::default();
        self.run_all_bindings(&mut update);
        if let Some(error) = update.errors.into_iter().next() {
            self.live = old;
            return Err(MountError::Eval(error));
        }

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
        Some(self.live.tree.node(self.live.ids[position.0 as usize]))
    }

    /// The text a node shows, whether it came from the module or a binding.
    pub fn text(&self, key: NodeKey) -> Option<&str> {
        let position = self.live.by_key.get(&key)?;
        self.live.tree.text(self.live.ids[position.0 as usize])
    }

    /// Runs the actions bound to a click on `clicked`, then what they changed.
    fn click(&mut self, clicked: NodeId, update: &mut Update) {
        let node = self.live.tree.node(clicked).payload;

        // Arguments are worked out first and owned, so the app can then change.
        let mut calls: Vec<(ActionIdx, Vec<Value<'static>>)> = Vec::new();
        'events: for event in &self.live.module.events {
            let Event::Click = event.event;
            if event.node.0 != node {
                continue;
            }
            let Action::Call(action, arguments) = &event.action;
            let mut values = Vec::with_capacity(arguments.len());
            for argument in arguments {
                match eval::eval(&self.live.module.exprs, &self.state, *argument) {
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
        self.run_changed_bindings(update);
    }

    /// Lays out if anything moved and collects what needs repainting.
    fn finish(&mut self, mut update: Update) -> Update {
        let tree = &mut self.live.tree;
        let before = tree.stats.layouts;
        tree.run_layout();
        update.work.layouts = (tree.stats.layouts - before) as u32;
        update.damage = tree.damage.take(tree.size());
        update
    }
}
