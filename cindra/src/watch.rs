//! Dev mode: reloads the markup, components and style sheets on save. Debug builds only. Rust
//! changes need a restart.

use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime};

use cindra_compiler::{CompileError, compile_file, components_folder};
use cindra_runtime::handle::Jobs;
use cindra_runtime::ir::{FieldTable, IrModule};
use cindra_runtime::platform::{Reloader, WindowConfig, run_reloadable};
use cindra_runtime::state::UiState;
use cindra_runtime::view::View;

use crate::app::Canvases;

/// How often the files are looked at. It bounds how long a save waits to be seen.
const POLL: Duration = Duration::from_millis(40);

/// When a file was written and how long it is, which changes with a save.
type Stamp = Option<(SystemTime, u64)>;

/// Files and their stamps.
struct Watched(Vec<(PathBuf, Stamp)>);

impl Watched {
    /// Watches `files` and the folder with the components of `screen`. The stamp of
    /// a folder changes when a file is added to it, so a component that was missing
    /// is seen when it is made.
    fn new(screen: &Path, files: Vec<PathBuf>) -> Self {
        let mut watched = Self(Vec::new());
        files.into_iter().for_each(|file| watched.add(file));
        watched.add(components_folder(screen));
        watched
    }

    /// Watches what fixing `error` may change, as well as everything so far. The
    /// file it is in may be new to the screen.
    fn failed(&mut self, screen: &Path, error: CompileError) {
        self.add(components_folder(screen));
        if let Some(file) = error.file {
            self.add(file);
        }
    }

    fn add(&mut self, file: PathBuf) {
        if !self.0.iter().any(|(known, _)| *known == file) {
            let stamp = stamp(&file);
            self.0.push((file, stamp));
        }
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
) -> crate::Result {
    let path = PathBuf::from(file);
    let table = S::table();
    let (module, watched) = match load(&path, &table) {
        Ok((module, files)) => (module, Watched::new(&path, files)),
        Err(error) => {
            let mut watched = Watched::new(&path, vec![path.clone()]);
            watched.failed(&path, error);
            (built_in, watched)
        }
    };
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

/// The screen and the files it was made from. An error has been printed.
fn load(path: &Path, table: &FieldTable) -> Result<(IrModule, Vec<PathBuf>), CompileError> {
    compile_file(path, table)
        .map(|compiled| (compiled.module, compiled.files))
        .inspect_err(|error| eprintln!("{}", error.located(path)))
}

fn watch(path: &Path, mut watched: Watched, table: &FieldTable, reloader: &Reloader) {
    loop {
        thread::sleep(POLL);
        if !watched.changed() {
            continue;
        }
        // The list of files can change with the markup, so it is read again.
        match load(path, table) {
            Ok((module, files)) => {
                watched = Watched::new(path, files);
                if !reloader.reload(module) {
                    return;
                }
            }
            Err(error) => watched.failed(path, error),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// Saves `text`, with a time that no earlier save can have.
    fn save(path: &Path, text: &str) {
        thread::sleep(Duration::from_millis(20));
        fs::write(path, text).unwrap();
    }

    #[test]
    fn a_component_is_watched_even_while_the_screen_does_not_compile() {
        let name = format!("cindra-watch-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let screen = folder.join("index.html");
        let card = folder.join("components").join("my-card.html");
        let table = FieldTable {
            structs: Vec::new(),
            actions: Vec::new(),
        };
        fs::create_dir_all(folder.join("components")).unwrap();
        fs::write(&screen, "<div></div>").unwrap();

        let (_, files) = load(&screen, &table).unwrap();
        let mut watched = Watched::new(&screen, files);
        assert!(!watched.changed());

        // The screen uses a component that does not exist yet.
        save(&screen, "<div><my-card></my-card></div>");
        assert!(watched.changed());
        watched.failed(&screen, load(&screen, &table).unwrap_err());
        assert!(!watched.changed());

        // It is made, with a mistake in it.
        save(&card, "<dvi></dvi>");
        assert!(watched.changed());
        watched.failed(&screen, load(&screen, &table).unwrap_err());

        // The mistake is fixed.
        save(&card, "<div></div>");
        assert!(watched.changed());
        let (_, files) = load(&screen, &table).unwrap();
        assert!(files.contains(&card));

        // From here a change to it alone is enough.
        let mut watched = Watched::new(&screen, files);
        save(&card, "<div><p></p></div>");
        assert!(watched.changed());

        fs::remove_dir_all(&folder).unwrap();
    }
}
