//! A scrolling list of people in a window, built from a compiled module.
//!
//!   cargo run --release -p cindra-runtime --example ir_roster
//!   cargo run --release -p cindra-runtime --example ir_roster -- 1000000
//!
//! The optional number is how many people the list holds (100,000 by default).
//!
//! What to try:
//! - Turn the wheel over the list. Only the rows near the top and bottom of what
//!   is showing exist, however long the list is.
//! - Click a row to select it: it turns blue and gets a star.
//! - Click the red x on a row to remove it, or "Add person" to add one.
//!
//! About a second after opening, it prints the process's private working set.

use std::error::Error;
use std::thread;
use std::time::Duration;

use cindra_runtime::platform::{WindowConfig, run};
use cindra_runtime::testing::roster::{self, Roster};
use cindra_runtime::view::View;

#[path = "common/probe.rs"]
mod probe;

fn main() -> Result<(), Box<dyn Error>> {
    let people: u64 = std::env::args()
        .nth(1)
        .and_then(|n| n.parse().ok())
        .unwrap_or(100_000);
    let view = View::new(roster::scrolling_module(480.0), Roster::with_people(people))?;

    thread::spawn(|| {
        thread::sleep(Duration::from_millis(1200));
        if let Some(sample) = probe::sample() {
            println!("[ir_roster] {}", sample.describe());
        }
    });

    run(view, WindowConfig::new("Cindra: roster").size(480, 600))?;
    Ok(())
}
