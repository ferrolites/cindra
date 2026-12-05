//! The runtime's three fixture apps, with their screens compiled from HTML.
//!
//!   cargo run -p cindra-compiler --example app -- counter
//!   cargo run -p cindra-compiler --example app -- roster
//!   cargo run -p cindra-compiler --example app -- form
//!
//! The markup is `counter.html`, `roster.html` and `form.html` next to this file,
//! read when the program starts: edit one and run again, with nothing in Rust to
//! change.

use std::error::Error;

use cindra_runtime::platform::{WindowConfig, run};
use cindra_runtime::state::UiState;
use cindra_runtime::testing::counter::Counter;
use cindra_runtime::testing::form::Form;
use cindra_runtime::testing::roster::Roster;
use cindra_runtime::view::View;

fn show<S: UiState>(name: &str, state: S) -> Result<(), Box<dyn Error>> {
    let path = format!("{}/examples/{name}.html", env!("CARGO_MANIFEST_DIR"));
    let source = std::fs::read_to_string(&path)?;
    let module = cindra_compiler::compile(&source, &S::table())
        .map_err(|error| format!("{path}:{error}"))?;
    let view = View::new(module, state)?;
    run(
        view,
        WindowConfig::new(format!("Cindra: {name}")).size(480, 520),
    )?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    match std::env::args().nth(1).as_deref() {
        Some("counter") | None => show("counter", Counter::default()),
        Some("roster") => show("roster", Roster::with_people(100_000)),
        Some("form") => show("form", Form::with_tags(&["rust", "gui"])),
        Some(other) => Err(format!("no app `{other}`; try counter, roster or form").into()),
    }
}
