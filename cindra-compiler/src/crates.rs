//! Finds the crates that bring components, by asking Cargo.
//!
//! Such a crate says so in its `Cargo.toml`:
//!
//! ```toml
//! [package.metadata.cindra]
//! prefix = "rich"
//! components = "ui/components"   # this is the default
//! ```

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use serde_json::Value;

/// A crate with components, state types or both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiCrate {
    /// The name of its package, which is what a screen links.
    pub name: String,
    /// What the project's Rust code calls it.
    pub ident: String,
    /// What its tags start with, without the `-`.
    pub prefix: String,
    /// The folder with its component files.
    pub components: PathBuf,
    /// The folder with its Rust source.
    pub source: PathBuf,
}

/// The crates that a project can take components and state types from. Cargo is
/// asked only when something needs one, as that takes a moment.
#[derive(Default)]
pub struct Crates {
    /// A folder of the project, if Cargo is to be asked.
    project: Option<PathBuf>,
    found: OnceLock<Result<Vec<UiCrate>, String>>,
}

impl Crates {
    /// No crates at all.
    pub fn none() -> Self {
        Self::default()
    }

    /// The crates that the package whose `Cargo.toml` is in `folder`, or in the
    /// nearest folder above it, depends on. The package itself is one of them if it
    /// has components, so that a library's examples can use it.
    pub fn of_project(folder: &Path) -> Self {
        Self {
            project: Some(folder.to_path_buf()),
            found: OnceLock::new(),
        }
    }

    /// Crates that were found earlier.
    pub fn known(crates: Vec<UiCrate>) -> Self {
        Self {
            project: None,
            found: OnceLock::from(Ok(crates)),
        }
    }

    /// Every one of them.
    pub(crate) fn all(&self) -> Result<&[UiCrate], String> {
        let found = self.found.get_or_init(|| match &self.project {
            Some(folder) => find(folder),
            None => Ok(Vec::new()),
        });
        found.as_deref().map_err(Clone::clone)
    }

    /// Those that have been looked up, which is none if nothing needed them.
    pub fn looked_up(&self) -> &[UiCrate] {
        match self.found.get() {
            Some(Ok(crates)) => crates,
            _ => &[],
        }
    }
}

/// What was found for a project, and the files it depends on with their times. An
/// app with several screens, each with its own `ui!`, asks Cargo once.
type Remembered = (Vec<(PathBuf, Option<SystemTime>)>, Vec<UiCrate>);
static REMEMBERED: Mutex<Option<HashMap<PathBuf, Remembered>>> = Mutex::new(None);

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

fn find(folder: &Path) -> Result<Vec<UiCrate>, String> {
    let folder = std::path::absolute(folder).map_err(|error| error.to_string())?;
    let manifest = folder
        .ancestors()
        .map(|folder| folder.join("Cargo.toml"))
        .find(|path| path.is_file())
        .ok_or_else(|| format!("there is no Cargo.toml in or above {}", folder.display()))?;

    let mut remembered = REMEMBERED.lock().unwrap_or_else(|error| error.into_inner());
    let remembered = remembered.get_or_insert_default();
    if let Some((files, crates)) = remembered.get(&manifest)
        && files.iter().all(|(file, time)| modified(file) == *time)
    {
        return Ok(crates.clone());
    }

    let metadata = ask_cargo(&manifest)?;
    let crates = ui_crates(&metadata, &manifest)?;
    let mut files = vec![manifest.clone()];
    if let Some(root) = metadata["workspace_root"].as_str() {
        files.push(Path::new(root).join("Cargo.toml"));
        files.push(Path::new(root).join("Cargo.lock"));
    }
    let manifests = metadata["packages"].as_array().into_iter().flatten();
    files.extend(
        manifests
            .filter(|package| package["source"].is_null())
            .filter_map(|package| Some(PathBuf::from(package["manifest_path"].as_str()?))),
    );
    let files = files
        .into_iter()
        .map(|file| (modified(&file), file))
        .map(|(time, file)| (file, time))
        .collect();
    remembered.insert(manifest, (files, crates.clone()));
    Ok(crates)
}

/// The output of `cargo metadata`.
fn ask_cargo(manifest: &Path) -> Result<Value, String> {
    // Cargo tells what it runs where it is itself.
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    // The first asks for nothing that a build has not already fetched. The others
    // are for an older Cargo, and for a project that was never built.
    let attempts: [&[&str]; 3] = [
        &["--frozen", "--filter-platform", "host-tuple"],
        &["--frozen"],
        &[],
    ];
    let mut problem = String::new();
    for extra in attempts {
        let output = Command::new(&cargo)
            .args(["metadata", "--format-version", "1", "--manifest-path"])
            .arg(manifest)
            .args(extra)
            .output()
            .map_err(|error| format!("cannot run `cargo metadata`: {error}"))?;
        if output.status.success() {
            return serde_json::from_slice(&output.stdout)
                .map_err(|error| format!("cannot read what `cargo metadata` said: {error}"));
        }
        problem = String::from_utf8_lossy(&output.stderr).trim().to_string();
    }
    Err(format!("`cargo metadata` failed: {problem}"))
}

/// Picks out the package at `manifest` and what it depends on directly.
fn ui_crates(metadata: &Value, manifest: &Path) -> Result<Vec<UiCrate>, String> {
    let packages: HashMap<&str, &Value> = metadata["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|package| Some((package["id"].as_str()?, package)))
        .collect();
    let real = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let manifest = real(manifest);
    let Some((&root, package)) = packages.iter().find(|(_, package)| {
        let path = package["manifest_path"].as_str();
        path.is_some_and(|path| real(Path::new(path)) == manifest)
    }) else {
        return Ok(Vec::new());
    };

    let mut found = Vec::new();
    let is_library = |target: &&Value| {
        let kinds = target["kind"].as_array().into_iter().flatten();
        kinds
            .into_iter()
            .any(|kind| kind == "lib" || kind == "rlib")
    };
    let targets = package["targets"].as_array().into_iter().flatten();
    let own_name = targets.into_iter().find(is_library);
    let own_name = own_name.and_then(|target| target["name"].as_str());
    found.extend(ui_crate(
        package,
        &own_name.unwrap_or("").replace('-', "_"),
    )?);

    let nodes = metadata["resolve"]["nodes"].as_array();
    let node = nodes.into_iter().flatten().find(|node| node["id"] == root);
    let dependencies = node.and_then(|node| node["deps"].as_array());
    for dependency in dependencies.into_iter().flatten() {
        let package = dependency["pkg"].as_str().and_then(|id| packages.get(id));
        if let (Some(package), Some(ident)) = (package, dependency["name"].as_str()) {
            found.extend(ui_crate(package, ident)?);
        }
    }
    Ok(found)
}

/// What `package` says about itself, if it is one for Cindra.
fn ui_crate(package: &Value, ident: &str) -> Result<Option<UiCrate>, String> {
    let about = &package["metadata"]["cindra"];
    let (Some(name), Some(manifest)) = (
        package["name"].as_str(),
        package["manifest_path"].as_str().map(Path::new),
    ) else {
        return Ok(None);
    };
    if about.is_null() {
        return Ok(None);
    }
    let wrong = |what: &str| format!("{name}: `[package.metadata.cindra]` {what}");
    let prefix = about["prefix"]
        .as_str()
        .ok_or_else(|| wrong("needs a `prefix`, such as `prefix = \"rich\"`"))?;
    let is_plain = prefix.starts_with(|c: char| c.is_ascii_lowercase())
        && prefix
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    if !is_plain || prefix == "ui" {
        return Err(wrong(
            "has a `prefix` that is not lowercase letters and digits, or is `ui`",
        ));
    }
    let components = match &about["components"] {
        Value::Null => "ui/components",
        Value::String(folder) => folder,
        _ => return Err(wrong("has a `components` that is not the path of a folder")),
    };
    let folder = manifest.parent().unwrap_or(Path::new(""));
    // Joined piece by piece, so the path has one kind of separator on Windows.
    let components = components
        .split('/')
        .fold(folder.to_path_buf(), |at, name| at.join(name));
    Ok(Some(UiCrate {
        name: name.to_string(),
        ident: ident.to_string(),
        prefix: prefix.to_string(),
        components,
        source: folder.join("src"),
    }))
}
