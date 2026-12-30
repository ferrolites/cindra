//! Native desktop apps in Rust, with the UI written in HTML.
//!
//! The screen is an HTML file:
//!
//! ```html
//! <main class="flex flex-col gap-3 p-4">
//!   <span x-text="count"></span>
//!   <button class="h-8 rounded bg-blue-600" @click="add(1)">Add</button>
//! </main>
//! ```
//!
//! The state is a struct, and `main` opens a window on both:
//!
//! ```ignore
//! use cindra::prelude::*;
//!
//! #[derive(UiState, Default)]
//! struct App {
//!     count: u32,
//! }
//!
//! #[ui_actions]
//! impl App {
//!     fn add(&mut self, by: u32) {
//!         self.count += by;
//!     }
//! }
//!
//! fn main() -> cindra::Result {
//!     cindra::window("Counter").run(App::default(), ui!("ui/index.html"))
//! }
//! ```
//!
//! | To | Use |
//! | --- | --- |
//! | Show a struct's fields in HTML | [`derive@UiState`] |
//! | Call methods from HTML | [`macro@ui_actions`] |
//! | Load a screen | [`ui!`] |
//! | Open a window | [`window`] |
//! | Keep long lists fast | [`Tracked`] |
//! | Do slow work on another thread | [`Window::run_with`] and [`Handle`] |
//! | Mix bold, code and colours in one text | [`text::RichText`] |
//! | Draw charts and pictures | [`Window::canvas`] and [`canvas`] |
//!
//! What can be written in the HTML and CSS is listed in the
//! [markup reference](https://github.com/ferrolites/cindra/blob/main/skills/cindra/references/markup.md).

#![warn(missing_docs)]

mod app;
#[cfg(debug_assertions)]
mod watch;

pub use app::{UiSource, Window, window};

/// Makes a struct's fields readable from HTML.
///
/// Fields can be numbers, `bool`, `String`, [`RichText`](text::RichText), `Option`,
/// `Vec`, [`Tracked`] and other structs that derive `UiState`. Hide anything else with `#[ui(skip)]`.
///
/// ```
/// use cindra::prelude::*;
///
/// #[derive(UiState)]
/// struct User {
///     name: String,
/// }
///
/// #[derive(UiState)]
/// struct App {
///     users: Vec<User>,
///     selected: Option<u32>,
///     #[ui(skip)]
///     started: std::time::Instant,
/// }
///
/// // The app struct, the one given to `run`, also needs this, even if empty.
/// #[ui_actions]
/// impl App {}
/// ```
///
/// ```html
/// <template x-for="(user, i) in users" :key="i">
///   <span x-text="user.name"></span>
/// </template>
/// ```
#[doc(inline)]
pub use cindra_macros::UiState;

/// Makes the methods of an `impl` block callable from HTML.
///
/// Each method takes `&mut self` and owned numbers, `bool`s or `String`s, and
/// returns nothing. Put other methods in a separate `impl` block.
///
/// ```
/// use cindra::prelude::*;
///
/// #[derive(UiState)]
/// struct App {
///     names: Vec<String>,
/// }
///
/// #[ui_actions]
/// impl App {
///     fn remove(&mut self, index: u32) {
///         self.names.remove(index as usize);
///     }
/// }
/// ```
///
/// ```html
/// <template x-for="(name, i) in names" :key="i">
///   <button @click="remove(i)">Remove</button>
/// </template>
/// ```
#[doc(inline)]
pub use cindra_macros::ui_actions;

/// A screen from an HTML file, to give to [`Window::run`].
///
/// The path starts from the folder with `Cargo.toml`. The file and its style sheets
/// are checked against your state while the app is built, and a mistake is a build
/// error. The state is read from the crate's source files, so declare it there.
///
/// Debug builds reload the HTML and CSS when you save them. Changes to Rust code
/// need a restart. Release builds only contain the compiled screen.
///
/// ```ignore
/// cindra::window("Notes").run(App::default(), ui!("ui/index.html"))
/// ```
#[doc(inline)]
pub use cindra_macros::ui;

#[doc(inline)]
pub use cindra_runtime::handle::Handle;
#[doc(inline)]
pub use cindra_runtime::reflect::Tracked;
/// The trait that [`derive@UiState`] implements. You do not need to write it by hand.
pub use cindra_runtime::state::UiState;

/// Drawing in a `<canvas>`. See [`Window::canvas`].
pub mod canvas {
    pub use cindra_runtime::ui::{Anchor, Canvas, Color, Path};
}

/// Text with more than one style in it.
///
/// Keep a [`RichText`](text::RichText) in a field and show it with `x-text`:
///
/// ```
/// use cindra::prelude::*;
///
/// #[derive(UiState)]
/// struct App {
///     hint: RichText,
/// }
///
/// let app = App {
///     hint: RichText::new().push("Press ").code("Enter").push(" to ").bold("send"),
/// };
/// ```
///
/// ```html
/// <p x-text="hint"></p>
/// ```
///
/// Size, base colour and base weight come from the element's classes, as for any text.
pub mod text {
    pub use cindra_runtime::rich::{RichText, SpanStyle};
}

/// The runtime underneath. Apps rarely need it.
pub use cindra_runtime as runtime;

/// What running an app can fail with.
pub type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

/// What an app's source file usually needs.
pub mod prelude {
    pub use crate::canvas::{Canvas, Color};
    pub use crate::text::RichText;
    pub use crate::{Handle, Tracked, UiState, ui, ui_actions};
}
