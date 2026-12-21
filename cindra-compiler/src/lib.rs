//! Compiles Cindra's HTML subset into an [`IrModule`]. Apps use the `cindra` crate,
//! which runs this for them.
//!
//! | File | Job |
//! | --- | --- |
//! | `markup` | HTML into an element tree |
//! | `classes` | Utility classes into styles |
//! | `css` | Style sheets: your own class names |
//! | `expr` | Parses and type-checks expressions |
//! | `emit` | Element tree into IR |
//! | `source` | Reads the field table from Rust source |
//! | `reference` | Lists what the compiler accepts |
//! | `error` | Errors with line and column |
//!
//! Anything outside the subset is an error. Components and computed methods are
//! not supported yet.

mod classes;
mod css;
mod emit;
mod error;
mod expr;
mod markup;
mod reference;
mod source;

use std::fs;
use std::path::{Path, PathBuf};

use cindra_ir::{FieldTable, IrModule};

use crate::css::Sheet;

pub use error::CompileError;
pub use reference::{reference, reference_file};
pub use source::{table_from_project, table_from_source};

/// A compiled screen and every file it was made from.
pub struct Compiled {
    /// The module.
    pub module: IrModule,
    /// The markup file, then the style sheets it links.
    pub files: Vec<PathBuf>,
}

/// Compiles markup that links no style sheets, for an app described by `table`.
pub fn compile(source: &str, table: &FieldTable) -> Result<IrModule, CompileError> {
    let document = markup::parse(source)?;
    if let Some(link) = document.links.first() {
        let message = "this screen links a style sheet, so it must be compiled from its file";
        return Err(CompileError::at(source, link.offset, message));
    }
    finish(source, &document.root, table, &Sheet::default())
}

/// Compiles the markup file at `path` and the style sheets it links.
pub fn compile_file(path: &Path, table: &FieldTable) -> Result<Compiled, CompileError> {
    let source =
        fs::read_to_string(path).map_err(|error| CompileError::unreadable(path, &error))?;
    let document = markup::parse(&source).map_err(|error| error.in_file(path))?;

    let folder = path.parent().unwrap_or(Path::new(""));
    let mut sheet = Sheet::default();
    let mut sheets = Vec::new();
    let mut files = vec![path.to_path_buf()];
    for link in &document.links {
        let problem = |message: &str| CompileError::at(&source, link.offset, message).in_file(path);
        if link.attribute("rel") != Some("stylesheet") || link.attributes.len() != 2 {
            return Err(problem(
                "write a link as <link rel=\"stylesheet\" href=\"file.css\">",
            ));
        }
        let Some(href) = link.attribute("href") else {
            return Err(problem("this link needs an href"));
        };
        let css_path = folder.join(href);
        let css = fs::read_to_string(&css_path)
            .map_err(|error| CompileError::unreadable(&css_path, &error))?;
        sheet
            .declare_variables(&css)
            .map_err(|error| error.in_file(&css_path))?;
        sheets.push(css);
        files.push(css_path);
    }
    // The first file is the markup.
    for (css, css_path) in sheets.iter().zip(&files[1..]) {
        sheet.add(css).map_err(|error| error.in_file(css_path))?;
    }

    let module =
        finish(&source, &document.root, table, &sheet).map_err(|error| error.in_file(path))?;
    Ok(Compiled { module, files })
}

fn finish(
    source: &str,
    root: &markup::Element,
    table: &FieldTable,
    sheet: &Sheet,
) -> Result<IrModule, CompileError> {
    let module = emit::emit(source, root, table, sheet)?;
    // Checking our own output means a compiler bug shows up here, with a name,
    // instead of as a module the app refuses to load.
    module
        .validate(table)
        .map_err(|error| CompileError::at(source, 0, format!("internal error: {error}")))?;
    Ok(module)
}
