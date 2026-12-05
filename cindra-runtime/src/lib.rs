//! CPU-first native GUI runtime for Cindra.
//!
//! The runtime is everything that runs inside the finished app. App authors use
//! the friendlier `cindra` crate on top of it; this crate is for the people who
//! work on it, and for anyone embedding Cindra in a loop of their own.
//!
//! # The idea: input in, update out
//!
//! A [`view::View`] is the whole runtime minus the operating system. It is fed
//! plain [`view::Input`] and answers with a [`view::Update`] saying what changed.
//! It never blocks, sleeps or draws to a window, so everything it does can be
//! tested by calling it:
//!
//! ```text
//! window event --platform--> Input --> View::handle --> Update
//! pixels on screen <--platform-- View::paint <----------+
//! ```
//!
//! [`platform`] is a thin translator in both directions. If it is wrong the
//! window misbehaves; if anything else is wrong, `cargo test` shows it.
//!
//! # Modules
//!
//! Each module only uses the ones above it in this list.
//!
//! | Module | Job |
//! | --- | --- |
//! | [`ui`] | The retained tree: nodes, layout, hit-testing, damage |
//! | [`render`] | Draws a tree into a [`render::Surface`] |
//! | [`state`] | How the runtime reads and calls the app's own data |
//! | [`view`] | Mounts a module into a tree and keeps it in step with the state |
//! | [`platform`] | The window and event loop; the only user of `winit` |
//! | [`testing`] | A [`testing::Headless`] host that runs an app with no window |
//!
//! # Where does my change go?
//!
//! | I want to... | Module | Test with |
//! | --- | --- | --- |
//! | add an event and handle it | `platform`, `view` | a [`view::Input`] in `Headless` |
//! | change how a box is drawn | `render` | painted pixels in `Headless` |
//! | add a CSS property | `view::style` | layout in `Headless` |
//! | add a directive (`x-if`, `x-for`) | `view` | `Headless` |
//! | add an expression operator | `view::eval` | a unit test, no window |
//! | change layout or hit-testing | `ui` | a `UiTree` unit test |
//! | add an OS feature | `platform` | by hand |
//!
//! A change that needs edits in more than two of these is a sign the design is
//! wrong, not that the change is big.
//!
//! # What keeps it maintainable
//!
//! 1. `winit` and `softbuffer` appear in [`platform`] and nowhere else.
//! 2. Modules only depend on the ones above them, so there are no cycles.
//! 3. Public means `pub`; everything else is `pub(crate)` or private.
//! 4. Every module has a `//!` comment and tests that run without a window.
//! 5. Nothing waits: no sleep, no blocking read. Time comes in as an argument.
//! 6. Errors are values. Anything that can fail because of input from outside
//!    returns one; the runtime panics only for programmer mistakes.
//!
//! # Not built yet
//!
//! an `x-if` or `x-for` on the root, moving a row instead of making it again, rows of
//! different heights in a scroll container, horizontal scrolling, scrollbars, IME composition, clipboard, mouse selection, a blinking caret,
//! multi-line inputs, choosing a
//! font family, scrolling, `Tracked`, `Ctx`, and a
//! field-to-bindings index in place of the scan in `view::bindings`.

pub mod platform;
pub mod render;
pub mod state;
pub mod testing;
pub mod ui;
pub mod view;

/// Re-exported so users build [`taffy::Style`] values with the same version.
pub use taffy;
