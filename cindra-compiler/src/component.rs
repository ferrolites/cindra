//! Finds and reads component files: `components/user-card.html` next to a screen is
//! `<user-card>` in it. `emit` puts them in place of their tags.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::CompileError;
use crate::markup::{self, Document, Element};

/// Attributes that mean the same on every element, so no prop can have the name.
const RESERVED: [&str; 5] = ["class", "id", "slot", "true", "false"];

/// Where the components of the screen at `screen` are: the folder `components` next
/// to it.
pub fn components_folder(screen: &Path) -> PathBuf {
    screen.parent().unwrap_or(Path::new("")).join("components")
}

/// Whether a tag stands for a component. HTML's own elements never have a `-`.
pub(crate) fn is_component(tag: &str) -> bool {
    tag.contains('-')
}

/// One markup file.
pub(crate) struct File {
    /// `None` for markup that was given as text.
    pub path: Option<PathBuf>,
    pub source: String,
    pub document: Document,
}

impl File {
    pub fn parse(path: Option<&Path>, source: String) -> Result<Self, CompileError> {
        let path = path.map(Path::to_path_buf);
        let parsed = markup::parse(&source).and_then(|mut document| {
            wrap_text(&mut document.root);
            check_slot_attributes(&source, &document.root, false)?;
            Ok(document)
        });
        match parsed {
            Ok(document) => Ok(Self {
                path,
                source,
                document,
            }),
            Err(error) => Err(match &path {
                Some(path) => error.in_file(path),
                None => error,
            }),
        }
    }

    pub fn read(path: &Path) -> Result<Self, CompileError> {
        let source =
            fs::read_to_string(path).map_err(|error| CompileError::unreadable(path, &error))?;
        Self::parse(Some(path), source)
    }

    /// An error at byte `offset` of this file.
    pub fn error(&self, offset: usize, message: impl Into<String>) -> CompileError {
        let error = CompileError::at(&self.source, offset, message);
        match &self.path {
            Some(path) => error.in_file(path),
            None => error,
        }
    }

    /// `file:line:column` of byte `offset`.
    pub fn place(&self, offset: usize) -> String {
        let at = CompileError::at(&self.source, offset, "");
        match &self.path {
            Some(path) => format!("{}:{}:{}", path.display(), at.line, at.column),
            None => format!("{}:{}", at.line, at.column),
        }
    }
}

/// A slot puts what it is given among other elements, where bare text cannot go.
fn wrap_text(element: &mut Element) {
    let is_filled = is_component(&element.name) || element.name == "slot";
    if is_filled && element.children.is_empty() && !element.text.is_empty() {
        element.children.push(Element {
            name: "span".into(),
            attributes: Vec::new(),
            children: Vec::new(),
            text: std::mem::take(&mut element.text),
            offset: element.offset,
        });
    }
    element.children.iter_mut().for_each(wrap_text);
}

/// `slot="name"` says which slot takes an element, so it means something only
/// directly inside a component's tag.
fn check_slot_attributes(
    source: &str,
    element: &Element,
    in_component: bool,
) -> Result<(), CompileError> {
    if element.attribute("slot").is_some() && !in_component {
        let message = "`slot` goes on an element directly inside a component's tag";
        return Err(CompileError::at(source, element.offset, message));
    }
    let holds_slots = is_component(&element.name);
    element
        .children
        .iter()
        .try_for_each(|child| check_slot_attributes(source, child, holds_slots))
}

/// A prop as declared in `<ui-props>`.
pub(crate) struct PropDecl {
    pub name: String,
    /// An expression of literals. A prop without one must be given.
    pub default: Option<String>,
}

/// A component file, checked but not compiled: that needs what a tag gives it.
pub(crate) struct Component {
    pub file: File,
    /// Where `<ui-props>` is, for errors in a default.
    pub props_offset: usize,
    pub props: Vec<PropDecl>,
    /// The names of its slots. The one without a name is `""`.
    pub slots: Vec<String>,
}

impl Component {
    fn new(file: File) -> Result<Self, CompileError> {
        let mut props = Vec::new();
        let mut props_offset = 0;
        if let Some(list) = &file.document.props {
            props_offset = list.offset;
            for (name, default) in &list.attributes {
                check_prop_name(name).map_err(|why| file.error(list.offset, why))?;
                props.push(PropDecl {
                    name: name.clone(),
                    default: (!default.trim().is_empty()).then(|| default.clone()),
                });
            }
        }
        let root = &file.document.root;
        if root.name == "slot" {
            let message = "a component's root cannot be a <slot>; put it in a <div>";
            return Err(file.error(root.offset, message));
        }
        let mut slots = Vec::new();
        find_slots(&file, root, &mut slots)?;
        Ok(Self {
            file,
            props_offset,
            props,
            slots,
        })
    }
}

fn check_prop_name(name: &str) -> Result<(), String> {
    if name.starts_with('@') {
        return Err(format!(
            "`{name}`: components cannot declare events yet; put `@click` on the \
             component's tag, or pass the button in a <slot>"
        ));
    }
    let is_name = name.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !is_name {
        return Err(format!(
            "`{name}` cannot be a prop; use lowercase letters, digits and `_`"
        ));
    }
    if RESERVED.contains(&name) {
        return Err(format!("`{name}` has its own meaning and cannot be a prop"));
    }
    Ok(())
}

fn find_slots(file: &File, element: &Element, found: &mut Vec<String>) -> Result<(), CompileError> {
    if element.name == "slot" {
        if let Some((name, _)) = element.attributes.iter().find(|(name, _)| name != "name") {
            let message = format!("`{name}` cannot go on a <slot>; it takes only `name`");
            return Err(file.error(element.offset, message));
        }
        let name = element.attribute("name").unwrap_or("").to_string();
        if found.contains(&name) {
            let message = "this slot is already in the component; give one of them a `name`";
            return Err(file.error(element.offset, message));
        }
        found.push(name);
    }
    element
        .children
        .iter()
        .try_for_each(|child| find_slots(file, child, found))
}

/// The components a screen uses, directly or through another.
#[derive(Default)]
pub(crate) struct Library {
    pub components: BTreeMap<String, Component>,
    /// Every file in the components folder, used or not, by tag.
    available: BTreeMap<String, PathBuf>,
}

impl Library {
    /// Reads what `screen` uses from `folder`.
    pub fn load(folder: &Path, screen: &File) -> Result<Self, CompileError> {
        let mut library = Self {
            components: BTreeMap::new(),
            available: component_files(folder),
        };
        let mut wanted = library.unread(screen, folder)?;
        while let Some(name) = wanted.pop() {
            if library.components.contains_key(&name) {
                continue;
            }
            let file = File::read(&library.available[&name])?;
            wanted.extend(library.unread(&file, folder)?);
            let component = Component::new(file)?;
            library.components.insert(name, component);
        }
        Ok(library)
    }

    /// The components `file` uses that have not been read yet. All of them exist.
    fn unread(&self, file: &File, folder: &Path) -> Result<Vec<String>, CompileError> {
        let mut found = Vec::new();
        let mut rest = vec![&file.document.root];
        while let Some(element) = rest.pop() {
            rest.extend(&element.children);
            let name = &element.name;
            if !is_component(name) || self.components.contains_key(name) {
                continue;
            }
            if !self.available.contains_key(name) {
                let hint = closest(name, self.available.keys())
                    .map(|other| format!("; did you mean <{other}>?"))
                    .unwrap_or_default();
                let message = format!(
                    "there is no component <{name}>: {} does not exist{hint}",
                    folder.join(format!("{name}.html")).display()
                );
                return Err(file.error(element.offset, message));
            }
            found.push(name.clone());
        }
        Ok(found)
    }

    /// Whether a file has the name of `tag`, which is not a component's.
    pub fn has_file(&self, tag: &str) -> bool {
        self.available.contains_key(tag)
    }
}

/// Every `.html` file directly in `folder`, by name without the extension. The
/// names are compared as written, so that a project behaves the same on Windows,
/// which ignores case, and elsewhere.
fn component_files(folder: &Path) -> BTreeMap<String, PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return BTreeMap::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "html"))
        .filter_map(|path| Some((path.file_stem()?.to_str()?.to_string(), path)))
        .collect()
}

/// The candidate that `name` is most likely a misspelling of.
pub(crate) fn closest<'a>(
    name: &str,
    candidates: impl IntoIterator<Item = &'a String>,
) -> Option<&'a str> {
    candidates
        .into_iter()
        .map(|candidate| (distance(name, candidate), candidate.as_str()))
        .filter(|&(distance, _)| distance <= 1 + name.len() / 5)
        .min()
        .map(|(_, candidate)| candidate)
}

/// How many letters to add, remove, change or swap with the next to turn `a` into
/// `b`.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    // `rows[i][j]` is the distance between the first `i` and the first `j` letters.
    let mut rows = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            rows[i][j] = if i == 0 || j == 0 {
                i + j
            } else {
                let changed = rows[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]);
                let best = changed.min(rows[i - 1][j] + 1).min(rows[i][j - 1] + 1);
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    best.min(rows[i - 2][j - 2] + 1)
                } else {
                    best
                }
            };
        }
    }
    rows[a.len()][b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_misspelling_finds_the_nearest_name() {
        let names = ["user-card".to_string(), "chat-bubble".to_string()];
        assert_eq!(closest("user-crad", &names), Some("user-card"));
        assert_eq!(closest("usercard", &names), Some("user-card"));
        assert_eq!(closest("side-bar", &names), None);
        assert_eq!(closest("nmae", &["name".to_string()]), Some("name"));
    }
}
