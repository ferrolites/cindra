//! Compiles Cindra's HTML subset into an [`IrModule`].
//!
//! | File | Job |
//! | --- | --- |
//! | `markup` | HTML into an element tree |
//! | `classes` | Utility classes into styles |
//! | `expr` | Parses and type-checks expressions |
//! | `emit` | Element tree into IR |
//! | `source` | Reads the field table from Rust source |
//! | `reference` | Lists what the compiler accepts |
//! | `error` | Errors with line and column |
//!
//! Anything outside the subset is an error. Components, computed methods and CSS
//! files are not supported yet.

mod classes;
mod emit;
mod error;
mod expr;
mod markup;
mod reference;
mod source;

use cindra_ir::{FieldTable, IrModule};

pub use error::CompileError;
pub use reference::{reference, reference_file};
pub use source::{table_from_project, table_from_source};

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
