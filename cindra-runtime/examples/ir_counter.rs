//! A window built from a compiled module, with no demo code in between.
//!
//! The module and the app are written by hand in `testing::counter`, standing in
//! for what the HTML compiler and `#[derive(UiState)]` will produce.
//! What to try:
//! - Hover the blue button: it lightens.
//! - Click the red button: a panel opens below, and the blue button turns green
//!   because the module says so while the panel is open. Click again to close it.
//! - Click the blue button: the count goes up. Nothing draws text yet, so you
//!   can't see it; `testing::counter`'s tests check it instead.

use std::error::Error;

use cindra_runtime::platform::{WindowConfig, run};
use cindra_runtime::testing::counter::{self, Counter};
use cindra_runtime::view::View;

fn main() -> Result<(), Box<dyn Error>> {
    let view = View::new(counter::module(), Counter::default())?;
    run(view, WindowConfig::new("Cindra: IR counter").size(480, 360))?;
    Ok(())
}
