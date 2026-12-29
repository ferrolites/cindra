//! Dev mode: reloads the markup and style sheets on save. Debug builds only. Rust
//! changes need a restart.

use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime};

use cindra_compiler::compile_file;
use cindra_runtime::handle::Jobs;
use cindra_runtime::ir::{FieldTable, IrModule};
use cindra_runtime::platform::{Reloader, WindowConfig, run_reloadable};
use cindra_runtime::state::UiState;
use cindra_runtime::view::View;

use crate::Result;
use crate::app::Canvases;

/// How often the files are looked at. It bounds how long a save waits to be seen.
const POLL: Duration = Duration::from_millis(40);

/// When a file was written and how long it is, which changes with a save.
type Stamp = Option<(SystemTime, u64)>;

/// Files and their stamps.
struct Watched(Vec<(PathBuf, Stamp)>);

impl Watched {
    fn new(files: Vec<PathBuf>) -> Self {
        Self(
            files
                .into_iter()
                .map(|file| (stamp(&file), file))
                .map(|(s, f)| (f, s))
                .collect(),
        )
    }

    /// Whether any file was saved since the last call. A file that is briefly
    /// missing is being replaced by the editor, and counts as not changed.
    fn changed(&mut self) -> bool {
        let mut any = false;
        for (file, seen) in &mut self.0 {
            let now = stamp(file);
            if now.is_some() && now != *seen {
                *seen = now;
                any = true;
            }
        }
        any
    }
}

fn stamp(path: &Path) -> Stamp {
    let data = std::fs::metadata(path).ok()?;
    Some((data.modified().ok()?, data.len()))
}

/// Runs the app, showing `file` as it is on disk. `built_in` is shown instead if
/// the file cannot be read or does not compile, as on another machine.
pub(crate) fn run<S: UiState>(
    state: S,
    jobs: Jobs<S>,
    config: WindowConfig,
    canvases: Canvases<S>,
    file: &'static str,
    built_in: IrModule,
) -> Result {
    let path = PathBuf::from(file);
    let table = S::table();
    let (module, files) = match load(&path, &table) {
        Some((module, files)) => (module, files),
        None => (built_in, vec![path.clone()]),
    };
    let watched = Watched::new(files);
    let mut view = View::new(module, state)?;
    for (id, draw) in canvases {
        view.set_canvas(&id, draw);
    }

    eprintln!("cindra: dev mode, watching {file}");
    run_reloadable(view, config, jobs, move |reloader| {
        thread::spawn(move || watch(&path, watched, &table, &reloader));
    })?;
    Ok(())
}

/// The screen and the files it was made from, or `None` after saying why not.
fn load(path: &Path, table: &FieldTable) -> Option<(IrModule, Vec<PathBuf>)> {
    match compile_file(path, table) {
        Ok(compiled) => Some((compiled.module, compiled.files)),
        Err(error) => {
            eprintln!("{}", error.located(path));
            None
        }
    }
}

fn watch(path: &Path, mut watched: Watched, table: &FieldTable, reloader: &Reloader) {
    loop {
        thread::sleep(POLL);
        if !watched.changed() {
            continue;
        }
        // The list of style sheets can change with the markup, so it is read again.
        if let Some((module, files)) = load(path, table) {
            watched = Watched::new(files);
            if !reloader.reload(module) {
                return;
            }
        }
    }
}
