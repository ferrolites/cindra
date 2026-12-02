//! A window built from a compiled module, with no demo code in between.
//!
//! The module and the app are written by hand in `testing::counter`, standing in
//! for what the HTML compiler and `#[derive(UiState)]` will produce.
//!
//!   cargo run --release -p cindra-runtime --example ir_counter
//!   cargo run --release -p cindra-runtime --example ir_counter -- 1080p
//!
//! The second form opens a 1920x1080 window, which is the size the memory
//! targets in the spec are stated for.
//!
//! What to try:
//! - Hover the blue "Add one" button: it lightens.
//! - Click it: the number below goes up.
//! - Click the red "Toggle panel" button: a panel opens, and the blue button turns
//!   green because the module says so while the panel is open. Click again to
//!   close it.
//!
//! About a second after opening, it prints the process's private working set.

use std::error::Error;
use std::thread;
use std::time::Duration;

use cindra_runtime::platform::{WindowConfig, run};
use cindra_runtime::testing::counter::{self, Counter};
use cindra_runtime::view::View;

#[path = "common/probe.rs"]
mod probe;

fn main() -> Result<(), Box<dyn Error>> {
    let view = View::new(counter::module(), Counter::default())?;

    // The window loop owns this thread, so the reading comes from another.
    thread::spawn(|| {
        thread::sleep(Duration::from_millis(1200));
        if let Some(sample) = probe::sample() {
            println!("[ir_counter] {}", sample.describe());
        }
    });

    let (width, height) = match std::env::args().nth(1).as_deref() {
        Some("1080p") => (1920, 1080),
        _ => (480, 360),
    };
    run(
        view,
        WindowConfig::new("Cindra: IR counter").size(width, height),
    )?;
    Ok(())
}
