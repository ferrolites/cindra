//! Compiles a file of static markup and shows it in a window.
//!
//!   cargo run -p cindra-compiler --example show
//!   cargo run -p cindra-compiler --example show -- path/to/file.html
//!
//! With no argument it shows `hello.html`, next to this file. The app behind it
//! has no fields and no actions, since the compiler reads no directives yet.

use std::error::Error;

use cindra_ir::{ActionIdx, FieldIdx, FieldTable};
use cindra_runtime::platform::{WindowConfig, run};
use cindra_runtime::state::{StateError, StateStep, UiState, Value};
use cindra_runtime::view::View;

struct NoState;

impl UiState for NoState {
    fn table() -> FieldTable {
        FieldTable {
            structs: Vec::new(),
            actions: Vec::new(),
        }
    }

    fn read(&self, _: FieldIdx, _: &[StateStep]) -> Result<Value<'_>, StateError> {
        Err(StateError::NoSuchField)
    }

    fn call(&mut self, _: ActionIdx, _: &[Value<'static>]) -> Result<(), StateError> {
        Err(StateError::NoSuchAction)
    }

    fn take_changed(&mut self) -> Vec<FieldIdx> {
        Vec::new()
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/examples/hello.html").into());
    let source = std::fs::read_to_string(&path)?;
    // `file:line:column: message`, which editors and terminals can jump to.
    let module = cindra_compiler::compile(&source, &NoState::table())
        .map_err(|error| format!("{path}:{error}"))?;

    let view = View::new(module, NoState)?;
    run(view, WindowConfig::new("Cindra: show").size(480, 520))?;
    Ok(())
}
