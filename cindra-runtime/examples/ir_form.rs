//! Text inputs in a window, built from a compiled module.
//!
//!   cargo run --release -p cindra-runtime --example ir_form
//!
//! What to try:
//! - Click the top box and type: the line under it follows.
//! - Arrows, Home, End, Backspace and Delete work. Hold Shift to select, Control
//!   to move by word, and press Control+A to select everything.
//! - Press Tab to go to the next box.

use std::error::Error;

use cindra_runtime::platform::{WindowConfig, run};
use cindra_runtime::testing::form::{self, Form};
use cindra_runtime::view::View;

fn main() -> Result<(), Box<dyn Error>> {
    let view = View::new(form::module(), Form::with_tags(&["rust", "gui"]))?;
    run(view, WindowConfig::new("Cindra: form").size(420, 320))?;
    Ok(())
}
