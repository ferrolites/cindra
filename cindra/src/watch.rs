//! Dev mode: reloads the markup, components and style sheets on save. Debug builds only. Rust
//! changes need a restart.

use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime};

use cindra_compiler::{CompileError, Crates, UiCrate, compile_file_with, components_folder};
use cindra_runtime::handle::Jobs;
use cindra_runtime::ir::{FieldTable, IrModule};
use cindra_runtime::platform::{Reloader, WindowConfig, run_reloadable};
use cindra_runtime::state::UiState;
use cindra_runtime::view::View;

use crate::app::{Canvases, UiSource};

/// How often the files are looked at. It bounds how long a save waits to be seen.
const POLL: Duration = Duration::from_millis(40);

/// When a file was written and how long it is, which changes with a save.
type Stamp = Option<(SystemTime, u64)>;

/// A screen on disk, and what it can be made from.
struct Screen {
    path: PathBuf,
    table: FieldTable,
    crates: Crates,
}

impl Screen {
    /// The module and the files it was made from. An error has been printed.
    fn load(&self) -> Result<(IrModule, Vec<PathBuf>), CompileError> {
        compile_file_with(&self.path, &self.table, &self.crates)
            .map(|compiled| (compiled.module, compiled.files))
            .inspect_err(|error| eprintln!("{}", error.located(&self.path)))
    }

    /// The folders that components can be added to.
    fn folders(&self) -> impl Iterator<Item = PathBuf> {
        let others = self.crates.looked_up().iter();
        std::iter::once(components_folder(&self.path))
            .chain(others.map(|other| other.components.clone()))
    }
}

/// Files and their stamps.
struct Watched(Vec<(PathBuf, Stamp)>);

impl Watched {
    /// Watches `files` and the folders with components. The stamp of a folder
    /// changes when a file is added to it, so a component that was missing is seen
    /// when it is made.
    fn new(screen: &Screen, files: Vec<PathBuf>) -> Self {
        let mut watched = Self(Vec::new());
        let all = files.into_iter().chain(screen.folders());
        all.for_each(|file| watched.add(file));
        watched
    }

    /// Watches the file that `error` is in, as well as everything so far. It may be
    /// new to the screen.
    fn failed(&mut self, error: CompileError) {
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

/// Runs the app, showing `source` as it is on disk. `built_in` is shown instead if
/// the file cannot be read or does not compile, as on another machine.
pub(crate) fn run<S: UiState>(
    state: S,
    jobs: Jobs<S>,
    config: WindowConfig,
    canvases: Canvases<S>,
    source: UiSource,
    built_in: IrModule,
) -> crate::Result {
    let known = source
        .crates
        .iter()
        .map(|&(name, prefix, components)| UiCrate {
            name: name.into(),
            prefix: prefix.into(),
            components: components.into(),
            // Only for reading state types, which the program has already.
            ident: String::new(),
            source: PathBuf::new(),
        });
    let screen = Screen {
        path: PathBuf::from(source.file),
        table: S::table(),
        crates: Crates::known(known.collect()),
    };
    let (module, watched) = match screen.load() {
        Ok((module, files)) => (module, Watched::new(&screen, files)),
        Err(error) => {
            let mut watched = Watched::new(&screen, vec![screen.path.clone()]);
            watched.failed(error);
            (built_in, watched)
        }
    };
    let mut view = View::new(module, state)?;
    for (id, draw) in canvases {
        view.set_canvas(&id, draw);
    }

    eprintln!("cindra: dev mode, watching {}", source.file);
    run_reloadable(view, config, jobs, move |reloader| {
        thread::spawn(move || watch(&screen, watched, &reloader));
    })?;
    Ok(())
}

fn watch(screen: &Screen, mut watched: Watched, reloader: &Reloader) {
    loop {
        thread::sleep(POLL);
        if !watched.changed() {
            continue;
        }
        // The list of files can change with the markup, so it is read again.
        match screen.load() {
            Ok((module, files)) => {
                watched = Watched::new(screen, files);
                if !reloader.reload(module) {
                    return;
                }
            }
            Err(error) => watched.failed(error),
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
        let page = folder.join("index.html");
        let card = folder.join("components").join("my-card.html");
        let kit = folder.join("kit");
        let screen = Screen {
            path: page.clone(),
            table: FieldTable {
                structs: Vec::new(),
                actions: Vec::new(),
            },
            crates: Crates::known(vec![UiCrate {
                name: "kit".into(),
                ident: "kit".into(),
                prefix: "kit".into(),
                components: kit.clone(),
                source: folder.join("src"),
            }]),
        };
        fs::create_dir_all(&kit).unwrap();
        fs::create_dir_all(folder.join("components")).unwrap();
        fs::write(&page, "<div></div>").unwrap();

        let (_, files) = screen.load().unwrap();
        let mut watched = Watched::new(&screen, files);
        assert!(!watched.changed());

        // The screen uses a component that does not exist yet.
        save(&page, "<div><my-card></my-card></div>");
        assert!(watched.changed());
        watched.failed(screen.load().unwrap_err());
        assert!(!watched.changed());

        // It is made, with a mistake in it.
        save(&card, "<dvi></dvi>");
        assert!(watched.changed());
        watched.failed(screen.load().unwrap_err());

        // The mistake is fixed.
        save(&card, "<div></div>");
        assert!(watched.changed());
        let (_, files) = screen.load().unwrap();
        assert!(files.contains(&card));

        // From here a change to it alone is enough.
        let mut watched = Watched::new(&screen, files);
        save(&card, "<div><p></p></div>");
        assert!(watched.changed());

        // The same goes for a component of a linked crate.
        let link = r#"<link rel="components" href="kit"><div><kit-tag></kit-tag></div>"#;
        save(&page, link);
        assert!(watched.changed());
        watched.failed(screen.load().unwrap_err());
        save(&kit.join("tag.html"), "<p></p>");
        assert!(watched.changed());
        let (_, files) = screen.load().unwrap();
        assert!(files.contains(&kit.join("tag.html")));

        fs::remove_dir_all(&folder).unwrap();
    }
}
