//! Compiles Cindra's HTML subset into an [`IrModule`]. Used while developing and
//! building an app, never inside the finished one.
//!
//! ```text
//! .html --markup--> element tree --emit (+ classes)--> IrModule --validate-->
//! ```
//!
//! | File | Job |
//! | --- | --- |
//! | `markup` | Reads HTML into a strict element tree |
//! | `classes` | Turns utility classes into style declarations |
//! | `emit` | Turns the element tree into IR |
//! | `error` | Errors with a line and column |
//!
//! Anything outside the subset is an error that says so. Silently ignoring an
//! element, attribute or class would teach authors the wrong subset.
//!
//! This is milestone 1 of `COMPILER_PLAN.md`: static markup and utility classes.
//! Directives, components and CSS files are not read yet.

mod classes;
mod emit;
mod error;
mod markup;

use cindra_ir::{FieldTable, IrModule};

pub use error::CompileError;

/// Compiles one file of markup for an app described by `table`.
pub fn compile(source: &str, table: &FieldTable) -> Result<IrModule, CompileError> {
    let root = markup::parse(source)?;
    let module = emit::emit(source, &root, table)?;
    // Checking our own output means a compiler bug shows up here, with a name,
    // instead of as a module the app refuses to load.
    module
        .validate(table)
        .map_err(|error| CompileError::at(source, 0, format!("internal error: {error}")))?;
    Ok(module)
}
