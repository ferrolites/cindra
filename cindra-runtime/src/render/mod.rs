//! Drawing a [`UiTree`](crate::ui::UiTree) into pixels.
//!
//! The painter only reads the tree. It decides nothing about what the tree
//! holds or which part is damaged and it never touches a window.
//! Paint via Vellooo btw.

mod painter;
mod surface;

pub use painter::{BAND_H, Painter, band_range};
pub use surface::Surface;
