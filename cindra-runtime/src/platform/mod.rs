//! Everything that touches the operating system.
//!
//! This is the only module that uses `winit` and `softbuffer`. It turns their
//! events into the runtime's own [`Input`](crate::view::Input), keeps the event
//! loop at `ControlFlow::Wait` so an idle app uses no CPU, and presents the
//! damaged rectangle. Apps never see either crate.
//!
//! | File | Job |
//! | --- | --- |
//! | `window` | Describing a window, and the errors opening one can give |
//! | `event_loop` | The `winit` loop: input in, redraw requests out |
//! | `frame` | A `softbuffer` buffer as a [`Surface`](crate::render::Surface) |

mod clipboard;
mod event_loop;
mod frame;
mod window;

pub use event_loop::run;
pub use window::{PlatformError, WindowConfig};
