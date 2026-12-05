//! Dev mode: reloads the markup file on save. Debug builds only. Rust changes need a
//! restart.

use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, SystemTime};

use cindra_compiler::compile;
use cindra_runtime::ir::{FieldTable, IrModule};
use cindra_runtime::platform::{Reloader, WindowConfig, run_reloadable};
use cindra_runtime::state::UiState;
use cindra_runtime::view::View;

use crate::Result;

/// How often the file is looked at. It bounds how long a save waits to be seen.
const POLL: Duration = Duration::from_millis(40);

/// Runs the app, showing `file` as it is on disk. `built_in` is shown instead if
/// the file cannot be read or does not compile, as on another machine.
pub(crate) fn run<S: UiState>(
    state: S,
    config: WindowConfig,
    file: &'static str,
    built_in: IrModule,
) -> Result {
    let path = Path::new(file);
    let table = S::table();
    let seen = stamp(path);
    let module = load(path, &table).unwrap_or(built_in);
    let view = View::new(module, state)?;

    eprintln!("cindra: dev mode, watching {file}");
    run_reloadable(view, config, move |reloader| {
        thread::spawn(move || watch(path, seen, &table, &reloader));
    })?;
    Ok(())
}

/// The file compiled, or `None` after saying why not.
fn load(path: &Path, table: &FieldTable) -> Option<IrModule> {
    let source = fs::read_to_string(path)
        .map_err(|error| eprintln!("cindra: cannot read {}: {error}", path.display()))
        .ok()?;
    compile(&source, table)
        .map_err(|error| eprintln!("{}:{error}", path.display()))
        .ok()
}

/// When the file was written and how long it is, which changes with a save.
fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let data = fs::metadata(path).ok()?;
    Some((data.modified().ok()?, data.len()))
}

fn watch(
    path: &Path,
    mut seen: Option<(SystemTime, u64)>,
    table: &FieldTable,
    reloader: &Reloader,
) {
    loop {
        thread::sleep(POLL);
        let now = stamp(path);
        // A file that is briefly missing is being replaced by the editor.
        if now.is_none() || now == seen {
            continue;
        }
        seen = now;
        if let Some(module) = load(path, table)
            && !reloader.reload(module)
        {
            return;
        }
    }
}
