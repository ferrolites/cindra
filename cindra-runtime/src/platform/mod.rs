//! The operating system: window, events, clipboard and presenting. The only module
//! that uses `winit` and `softbuffer`.

mod clipboard;
mod event_loop;
mod frame;
mod window;

pub use event_loop::{Reloader, run, run_reloadable};
pub use window::{PlatformError, WindowConfig};
