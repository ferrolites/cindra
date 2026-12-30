//! CPU-first native GUI runtime for Cindra. Apps use it through the `cindra` crate.
//!
//! A [`view::View`] takes [`view::Input`] and returns [`view::Update`]. It does not
//! touch the operating system, so it can be tested without a window.
//!
//! | Module | Job |
//! | --- | --- |
//! | [`ui`] | Node tree: layout, hit-testing, text, damage |
//! | [`render`] | Draws the tree into a [`render::Surface`] |
//! | [`state`] | How the runtime reads and calls app data |
//! | [`rich`] | Text with more than one style in it |
//! | [`reflect`] | Traits behind `#[derive(UiState)]` |
//! | [`view`] | Mounts a module and keeps it in step with the state |
//! | [`handle`] | Changes the app from other threads |
//! | [`platform`] | Window and event loop; the only user of `winit` |
//! | [`testing`] | [`testing::Headless`], a host with no window |
//!
//! Not built yet: accessibility, scrollbars, horizontal scrolling, rows of different
//! heights in a virtual list, moving a row, `x-if` or `x-for` on the root, triple
//! click, a blinking caret, multi-line inputs, font families and `Ctx`.

pub mod handle;
pub mod platform;
pub mod reflect;
pub mod render;
pub mod rich;
pub mod state;
pub mod testing;
pub mod ui;
pub mod view;

/// Re-exported so generated code names the IR types of this version.
pub use cindra_ir as ir;

/// Re-exported so users build [`taffy::Style`] values with the same version.
pub use taffy;
