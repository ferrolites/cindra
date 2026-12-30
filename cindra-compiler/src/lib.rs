//! Compiles Cindra's HTML subset into an [`IrModule`]. Apps use the `cindra` crate,
//! which runs this for them.
//!
//! | File | Job |
//! | --- | --- |
//! | `markup` | HTML into an element tree |
//! | `classes` | Utility classes into styles |
//! | `css` | Style sheets: your own class names |
//! | `expr` | Parses and type-checks expressions |
//! | `component` | Finds and reads component files |
//! | `emit` | Element tree into IR |
//! | `source` | Reads the field table from Rust source |
//! | `reference` | Lists what the compiler accepts |
//! | `error` | Errors with line and column |
//!
//! Anything outside the subset is an error. Computed methods are not supported yet.

mod classes;
mod component;
mod css;
mod emit;
mod error;
mod expr;
mod markup;
mod reference;
mod source;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use cindra_ir::{FieldTable, IrModule, ValidateError};

use crate::component::{File, Library};
use crate::css::Sheet;

pub use component::components_folder;
pub use error::CompileError;
pub use reference::{reference, reference_file};
pub use source::{table_from_project, table_from_source};

/// A compiled screen and every file it was made from.
pub struct Compiled {
    /// The module.
    pub module: IrModule,
    /// The markup file, then its components, then the style sheets that any of
    /// them links.
    pub files: Vec<PathBuf>,
}

/// Compiles markup that links no style sheets and uses no components, for an app
/// described by `table`.
pub fn compile(source: &str, table: &FieldTable) -> Result<IrModule, CompileError> {
    let screen = File::parse(None, source.to_string())?;
    if let Some(link) = screen.document.links.first() {
        let message = "this screen links a style sheet, so it must be compiled from its file";
        return Err(screen.error(link.offset, message));
    }
    finish(&screen, table, &Sheet::default(), None)
}

/// Compiles the markup file at `path`, with the components it uses and the style
/// sheets that they and it link.
pub fn compile_file(path: &Path, table: &FieldTable) -> Result<Compiled, CompileError> {
    let screen = File::read(path)?;
    let library = Library::load(&components_folder(path), &screen)?;
    let markup = || {
        std::iter::once(&screen).chain(library.components.values().map(|component| &component.file))
    };
    let mut files: Vec<PathBuf> = markup().filter_map(|file| file.path.clone()).collect();

    // One sheet for the whole screen, as on a web page. The screen's own comes
    // first, and a file that several link is read once.
    let mut sheet = Sheet::default();
    let mut sheets = Vec::new();
    let mut seen = HashSet::new();
    for file in markup() {
        for css_path in linked_sheets(file)? {
            let real = fs::canonicalize(&css_path).unwrap_or_else(|_| css_path.clone());
            if !seen.insert(real) {
                continue;
            }
            let css = fs::read_to_string(&css_path)
                .map_err(|error| CompileError::unreadable(&css_path, &error))?;
            sheet
                .declare_variables(&css)
                .map_err(|error| error.in_file(&css_path))?;
            files.push(css_path.clone());
            sheets.push((css, css_path));
        }
    }
    for (css, css_path) in &sheets {
        sheet.add(css).map_err(|error| error.in_file(css_path))?;
    }

    let module = finish(&screen, table, &sheet, Some(&library))?;
    Ok(Compiled { module, files })
}

/// The style sheets `file` links, whose paths are relative to it.
fn linked_sheets(file: &File) -> Result<Vec<PathBuf>, CompileError> {
    let folder = file.path.as_deref().and_then(Path::parent);
    let mut found = Vec::new();
    for link in &file.document.links {
        if link.attribute("rel") != Some("stylesheet") || link.attributes.len() != 2 {
            let message = "write a link as <link rel=\"stylesheet\" href=\"file.css\">";
            return Err(file.error(link.offset, message));
        }
        let Some(href) = link.attribute("href") else {
            return Err(file.error(link.offset, "this link needs an href"));
        };
        found.push(folder.unwrap_or(Path::new("")).join(href));
    }
    Ok(found)
}

fn finish(
    screen: &File,
    table: &FieldTable,
    sheet: &Sheet,
    library: Option<&Library>,
) -> Result<IrModule, CompileError> {
    if let Some(props) = &screen.document.props {
        let message = "<ui-props> belongs in a component; a screen reads the app's fields";
        return Err(screen.error(props.offset, message));
    }
    let module = emit::emit(screen, table, sheet, library)?;
    // Checking our own output means a compiler bug shows up here, with a name,
    // instead of as a module the app refuses to load.
    module.validate(table).map_err(|error| {
        let message = match error {
            // Props are written out in full wherever they are used, so short
            // expressions can add up.
            ValidateError::ExprTooComplex(_) => {
                "an expression is too long once its props are filled in; move it into a \
                 method of the app"
                    .to_string()
            }
            error => format!("internal error: {error}"),
        };
        screen.error(0, message)
    })?;
    Ok(module)
}
