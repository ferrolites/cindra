//! Opens a window on an app.
//!
//! ```text
//! cindra::window("To-do").size(420, 520).run(App::default(), ui!("ui/index.html"))
//! ```
//!
//! Debug builds are in dev mode and reload the markup file on save. Release builds
//! show the screen compiled into them.

use cindra_runtime::handle::{Handle, Jobs};
use cindra_runtime::ir::IrModule;
use cindra_runtime::platform::{self, WindowConfig};
use cindra_runtime::state::UiState;
use cindra_runtime::ui::Canvas;
use cindra_runtime::view::{DrawFn, View};

use crate::Result;

/// A screen, made by [`ui!`](macro@crate::ui).
pub struct UiSource {
    /// The module compiled while the app was built.
    module: &'static [u8],
    /// The markup file it came from.
    #[cfg(debug_assertions)]
    pub(crate) file: &'static str,
    /// The crates its components can come from: name, prefix and folder.
    #[cfg(debug_assertions)]
    pub(crate) crates: &'static [KnownCrate],
}

#[cfg(debug_assertions)]
pub(crate) type KnownCrate = (&'static str, &'static str, &'static str);

impl UiSource {
    /// What `ui!` expands to in a debug build.
    #[doc(hidden)]
    #[cfg(debug_assertions)]
    pub fn watched(
        module: &'static [u8],
        file: &'static str,
        crates: &'static [(&'static str, &'static str, &'static str)],
    ) -> Self {
        Self {
            module,
            file,
            crates,
        }
    }

    /// What `ui!` expands to in a release build.
    #[doc(hidden)]
    #[cfg(not(debug_assertions))]
    pub fn embedded(module: &'static [u8]) -> Self {
        Self { module }
    }

    /// The module built into the program.
    pub fn module(&self) -> Result<IrModule> {
        Ok(IrModule::decode(self.module)?)
    }
}

/// A window yet to be opened, for an app whose state is `S`. Made by [`window`].
#[must_use = "nothing opens until `run` is called"]
pub struct Window<S: UiState> {
    config: WindowConfig,
    canvases: Canvases<S>,
    dev_mode: bool,
}

/// Canvas ids, and what draws each.
pub(crate) type Canvases<S> = Vec<(String, DrawFn<S>)>;

/// A window with this title. Nothing opens until [`Window::run`].
///
/// ```ignore
/// cindra::window("To-do")
///     .size(420, 520)
///     .min_size(320, 400)
///     .run(App::default(), ui!("ui/index.html"))
/// ```
pub fn window<S: UiState>(title: impl Into<String>) -> Window<S> {
    Window {
        config: WindowConfig::new(title),
        canvases: Vec::new(),
        dev_mode: true,
    }
}

impl<S: UiState> Window<S> {
    /// Sets the starting size, inside the window frame. These are logical pixels,
    /// which the display's scale multiplies. The default is 960 by 640.
    pub fn size(mut self, width: u32, height: u32) -> Self {
        self.config = self.config.size(width, height);
        self
    }

    /// Sets the smallest inner size the user may resize to.
    pub fn min_size(mut self, width: u32, height: u32) -> Self {
        self.config = self.config.min_size(width, height);
        self
    }

    /// Has `draw` draw the `<canvas>` whose `id` is `id`. A method of the app that
    /// takes `&self` and a [`Canvas`] can be named directly.
    ///
    /// It is called again after each action and when the canvas changes size, and
    /// repaints only if the drawing came out different. So draw from the state
    /// alone, and do not do slow work in it.
    ///
    /// ```ignore
    /// impl App {
    ///     fn draw_level(&self, canvas: &mut Canvas) {
    ///         let width = canvas.width() * self.level;
    ///         canvas.fill_rect(0.0, 0.0, width, canvas.height(), Color::hex(0x2563eb));
    ///     }
    /// }
    ///
    /// cindra::window("Level")
    ///     .canvas("level", App::draw_level)
    ///     .run(App::default(), ui!("ui/index.html"))
    /// ```
    pub fn canvas(
        mut self,
        id: impl Into<String>,
        draw: impl Fn(&S, &mut Canvas) + 'static,
    ) -> Self {
        self.canvases.push((id.into(), Box::new(draw)));
        self
    }

    /// `false` turns dev mode off in a debug build, so it shows the screen built
    /// into it and watches nothing. A release build has no dev mode either way.
    pub fn dev_mode(mut self, on: bool) -> Self {
        self.dev_mode = on;
        self
    }

    /// Opens the window and runs the app until it is closed.
    pub fn run(self, state: S, ui: UiSource) -> Result {
        self.run_with(|_| state, ui)
    }

    /// [`run`](Self::run), for an app that does work on other threads. `start` is
    /// given a [`Handle`] to the app and makes the app, which would keep it.
    /// To start a thread in `start` itself, write its type: `|handle: Handle<App>|`.
    ///
    /// ```no_run
    /// use std::thread;
    /// use std::time::Duration;
    ///
    /// use cindra::prelude::*;
    ///
    /// #[derive(UiState)]
    /// struct App {
    ///     reply: String,
    ///     #[ui(skip)]
    ///     handle: Handle<App>,
    /// }
    ///
    /// #[ui_actions]
    /// impl App {
    ///     fn ask(&mut self) {
    ///         self.reply.clear();
    ///         let handle = self.handle.clone();
    ///         thread::spawn(move || {
    ///             for word in ["Hello ", "from ", "a ", "thread"] {
    ///                 thread::sleep(Duration::from_millis(200)); // the slow part
    ///                 if !handle.update(|app| app.reply.push_str(word)) {
    ///                     return; // the window has closed
    ///                 }
    ///             }
    ///         });
    ///     }
    /// }
    ///
    /// # fn open(ui: cindra::UiSource) -> cindra::Result {
    /// cindra::window("Chat").run_with(
    ///     |handle| App {
    ///         reply: String::new(),
    ///         handle,
    ///     },
    ///     ui, // ui!("ui/index.html")
    /// )
    /// # }
    /// ```
    pub fn run_with(self, start: impl FnOnce(Handle<S>) -> S, ui: UiSource) -> Result {
        let built_in = ui.module()?;
        let (handle, jobs) = Jobs::new();
        let state = start(handle);

        #[cfg(debug_assertions)]
        if self.dev_mode {
            return crate::watch::run(state, jobs, self.config, self.canvases, ui, built_in);
        }
        #[cfg(not(debug_assertions))]
        let _ = self.dev_mode;

        let mut view = View::new(built_in, state)?;
        for (id, draw) in self.canvases {
            view.set_canvas(&id, draw);
        }
        platform::run_reloadable(view, self.config, jobs, |_| {})?;
        Ok(())
    }
}
