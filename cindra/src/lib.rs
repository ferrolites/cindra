//! Native apps from HTML and a plain Rust struct. This is the crate apps depend on.
//! See `examples/todo/`.
//!
//! ```
//! use cindra::prelude::*;
//!
//! #[derive(UiState, Default)]
//! struct App {
//!     count: u32,
//! }
//!
//! #[ui_actions]
//! impl App {
//!     fn add(&mut self) {
//!         self.count += 1;
//!     }
//! }
//!
//! let table = <App as UiState>::table();
//! assert_eq!(table.actions[0].name, "add");
//! ```

mod app;
#[cfg(debug_assertions)]
mod watch;

pub use app::{UiSource, Window, window};
pub use cindra_macros::{ui, ui_actions};
pub use cindra_runtime as runtime;

/// What running an app can fail with.
pub type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

/// What an app's source file usually needs.
pub mod prelude {
    /// The derive and the trait it provides share a name.
    pub use cindra_macros::UiState;
    pub use cindra_macros::{ui, ui_actions};
    pub use cindra_runtime::reflect::Tracked;
    pub use cindra_runtime::state::UiState;
}
