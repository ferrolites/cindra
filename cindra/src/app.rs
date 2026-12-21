//! Opens a window on an app.
//!
//! ```text
//! cindra::window("To-do").size(420, 520).run(App::default(), ui!("ui/index.html"))
//! ```
//!
//! Debug builds are in dev mode and reload the markup file on save. Release builds
//! show the screen compiled into them.

use cindra_runtime::ir::IrModule;
use cindra_runtime::platform::{self, WindowConfig};
use cindra_runtime::state::UiState;
use cindra_runtime::view::View;

use crate::Result;

/// A screen, made by [`ui!`](macro@crate::ui).
pub struct UiSource {
    /// The module compiled while the app was built.
    module: &'static [u8],
    /// The markup file it came from.
    #[cfg(debug_assertions)]
    file: &'static str,
}

impl UiSource {
    /// What `ui!` expands to in a debug build.
    #[doc(hidden)]
    #[cfg(debug_assertions)]
    pub fn watched(module: &'static [u8], file: &'static str) -> Self {
        Self { module, file }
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

/// A window yet to be opened. Made by [`window`].
#[must_use = "nothing opens until `run` is called"]
pub struct Window {
    config: WindowConfig,
    dev_mode: bool,
}

/// A window with this title. Nothing opens until [`Window::run`].
///
/// ```ignore
/// cindra::window("To-do")
///     .size(420, 520)
///     .min_size(320, 400)
///     .run(App::default(), ui!("ui/index.html"))
/// ```
pub fn window(title: impl Into<String>) -> Window {
    Window {
        config: WindowConfig::new(title),
        dev_mode: true,
    }
}

impl Window {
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

    /// `false` turns dev mode off in a debug build, so it shows the screen built
    /// into it and watches nothing. A release build has no dev mode either way.
    pub fn dev_mode(mut self, on: bool) -> Self {
        self.dev_mode = on;
        self
    }

    /// Opens the window and runs the app until it is closed.
    pub fn run<S: UiState>(self, state: S, ui: UiSource) -> Result {
        let built_in = ui.module()?;

        #[cfg(debug_assertions)]
        if self.dev_mode {
            return crate::watch::run(state, self.config, ui.file, built_in);
        }
        #[cfg(not(debug_assertions))]
        let _ = self.dev_mode;

        let view = View::new(built_in, state)?;
        platform::run(view, self.config)?;
        Ok(())
    }
}
