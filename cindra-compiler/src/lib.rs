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
//! | `crates` | Finds the crates that bring components |
//! | `emit` | Element tree into IR |
//! | `source` | Reads the field table from Rust source |
//! | `reference` | Lists what the compiler accepts |
//! | `error` | Errors with line and column |
//!
//! Anything outside the subset is an error. Computed methods are not supported yet.

mod classes;
mod component;
mod crates;
mod css;
mod emit;
mod error;
mod expr;
mod markup;
mod reference;
mod source;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use cindra_ir::{FieldTable, IrModule, ValidateError};

use crate::component::{File, Library};
use crate::crates::UiCrate as Linked;
use crate::css::Sheet;

pub use component::components_folder;
pub use crates::{Crates, UiCrate};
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
    let screen = File::parse(None, 0, source.to_string())?;
    if let Some(link) = screen.document.links.first() {
        let message = "this screen links another file, so it must be compiled from its file";
        return Err(screen.error(link.offset, message));
    }
    finish(&screen, table, &[Sheet::default()], None)
}

/// Compiles the markup file at `path`, with the components it uses and the style
/// sheets that they and it link. It can link no crates.
pub fn compile_file(path: &Path, table: &FieldTable) -> Result<Compiled, CompileError> {
    compile_file_with(path, table, &Crates::none())
}

/// [`compile_file`] for a screen that may link some of `crates`.
pub fn compile_file_with(
    path: &Path,
    table: &FieldTable,
    crates: &Crates,
) -> Result<Compiled, CompileError> {
    let screen = File::read(path, 0)?;
    let linked = linked_crates(&screen, crates)?;
    let library = Library::load(&components_folder(path), &screen, &linked)?;
    let mut files = vec![path.to_path_buf()];
    let components = library.components.values().map(|component| &component.file);
    files.extend(components.clone().filter_map(|file| file.path.clone()));

    // The screen and the app's components share one set of class names, as on a web
    // page, and each crate has its own. The screen's sheets come first.
    let mut sheets = Vec::new();
    for owner in 0..=linked.len() {
        let mut found = Styles::default();
        for file in std::iter::once(&screen).chain(components.clone()) {
            if file.owner == owner {
                found.read(file, owner.checked_sub(1).map(|at| linked[at]))?;
            }
        }
        files.extend(found.texts.iter().map(|(path, _)| path.clone()));
        sheets.push(found);
    }
    // Variables are shared, so that an app can change the look of a crate's
    // components. The app comes last, as what it says counts.
    let mut variables = HashMap::new();
    for found in sheets.iter().skip(1).chain(&sheets[..1]) {
        let declared = found.sheet.variables().iter();
        variables.extend(declared.map(|(name, value)| (name.clone(), value.clone())));
    }
    let sheets = sheets
        .into_iter()
        .map(|found| found.finish(&variables))
        .collect::<Result<Vec<_>, _>>()?;

    let module = finish(&screen, table, &sheets, Some(&library))?;
    Ok(Compiled { module, files })
}

/// The crates that `screen` links with `<link rel="components" href="name">`.
fn linked_crates<'a>(screen: &File, crates: &'a Crates) -> Result<Vec<&'a Linked>, CompileError> {
    let mut linked: Vec<&Linked> = Vec::new();
    for link in &screen.document.links {
        if link.attribute("rel") != Some("components") {
            continue;
        }
        let fail = |message: String| Err(screen.error(link.offset, message));
        let (Some(name), 2) = (link.attribute("href"), link.attributes.len()) else {
            return fail("write this link as <link rel=\"components\" href=\"crate-name\">".into());
        };
        let all = crates.all().map_err(|why| screen.error(link.offset, why))?;
        let Some(found) = all.iter().find(|known| known.name == name) else {
            let names: Vec<_> = all.iter().map(|known| known.name.clone()).collect();
            let hint = component::closest(name, &names)
                .map(|other| format!("; did you mean `{other}`?"))
                .unwrap_or_default();
            return fail(format!(
                "`{name}` is not a crate with components that this project depends on{hint}. If \
                 you have just added it, build the app again"
            ));
        };
        if linked.iter().any(|other| other.name == found.name) {
            return fail(format!("`{name}` is linked twice"));
        }
        if let Some(other) = linked.iter().find(|other| other.prefix == found.prefix) {
            return fail(format!(
                "`{name}` and `{}` both use the prefix `{}`, so a screen can link only one of \
                 them",
                other.name, found.prefix
            ));
        }
        linked.push(found);
    }
    Ok(linked)
}

/// The style sheets of one owner of files.
#[derive(Default)]
struct Styles {
    /// Their variables. The rules wait until every variable is known.
    sheet: Sheet,
    texts: Vec<(PathBuf, String)>,
    seen: HashSet<PathBuf>,
}

impl Styles {
    /// Adds the sheets that `file` links and that are not here yet. `from` is the
    /// crate it is in, if it is not the app's.
    fn read(&mut self, file: &File, from: Option<&Linked>) -> Result<(), CompileError> {
        for path in linked_sheets(file)? {
            let real = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if !self.seen.insert(real) {
                continue;
            }
            let css = fs::read_to_string(&path)
                .map_err(|error| CompileError::unreadable(&path, &error))?;
            self.sheet
                .declare_variables(&css)
                .map_err(|error| error.in_file(&path))?;
            if let Some(from) = from {
                let start = format!("--{}-", from.prefix);
                let other = self
                    .sheet
                    .variables()
                    .keys()
                    .find(|name| !name.starts_with(&start));
                if let Some(name) = other {
                    let message = format!(
                        "variables are shared with the app, so the name of `{name}` has to start \
                         with `{start}`"
                    );
                    let at = css.find(name.as_str()).unwrap_or(0);
                    return Err(CompileError::at(&css, at, message).in_file(&path));
                }
            }
            self.texts.push((path, css));
        }
        Ok(())
    }

    /// The rules, with the variables of everyone.
    fn finish(mut self, variables: &HashMap<String, String>) -> Result<Sheet, CompileError> {
        self.sheet.set_variables(variables.clone());
        for (path, css) in &self.texts {
            self.sheet.add(css).map_err(|error| error.in_file(path))?;
        }
        Ok(self.sheet)
    }
}

/// The style sheets `file` links, whose paths are relative to it.
fn linked_sheets(file: &File) -> Result<Vec<PathBuf>, CompileError> {
    let folder = file.path.as_deref().and_then(Path::parent);
    let mut found = Vec::new();
    for link in &file.document.links {
        let fail = |message: &str| Err(file.error(link.offset, message));
        match (link.attribute("rel"), link.attribute("href")) {
            (Some("stylesheet"), Some(href)) if link.attributes.len() == 2 => {
                found.push(folder.unwrap_or(Path::new("")).join(href));
            }
            // The caller has read those of the screen.
            (Some("components"), _) if !file.is_component => {}
            (Some("components"), _) => {
                return fail("only a screen links crates; put this <link> in the screen");
            }
            _ => return fail("write a link as <link rel=\"stylesheet\" href=\"file.css\">"),
        }
    }
    Ok(found)
}

fn finish(
    screen: &File,
    table: &FieldTable,
    sheets: &[Sheet],
    library: Option<&Library>,
) -> Result<IrModule, CompileError> {
    if let Some(props) = &screen.document.props {
        let message = "<props> belongs in a component; a screen reads the app's fields";
        return Err(screen.error(props.offset, message));
    }
    let module = emit::emit(screen, table, sheets, library)?;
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
