//! Finds and reads component files: `components/user-card.html` next to a screen is
//! `<user-card>` in it, and `markdown.html` of a linked crate whose prefix is `rich`
//! is `<rich-markdown>`. `emit` puts them in place of their tags.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::CompileError;
use crate::crates::UiCrate;
use crate::markup::{self, Document, Element};

/// Attributes that mean the same on every element, so no prop can have the name.
const RESERVED: [&str; 5] = ["class", "id", "slot", "true", "false"];

/// Whether an event, without its `@`, is one that elements have. No component can
/// declare one of those.
pub(crate) fn is_element_event(name: &str) -> bool {
    matches!(name.split('.').next(), Some("click" | "keydown"))
}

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
    /// Whose file it is: 0 is the app's, and `n` that of linked crate `n - 1`. It
    /// decides which components and class names the file can use.
    pub owner: usize,
    pub is_component: bool,
    pub source: String,
    pub document: Document,
}

impl File {
    pub fn parse(path: Option<&Path>, owner: usize, source: String) -> Result<Self, CompileError> {
        let path = path.map(Path::to_path_buf);
        let parsed = markup::parse(&source).and_then(|mut document| {
            wrap_text(&mut document.root);
            check_slot_attributes(&source, &document.root, false)?;
            Ok(document)
        });
        match parsed {
            Ok(document) => Ok(Self {
                path,
                owner,
                is_component: false,
                source,
                document,
            }),
            Err(error) => Err(match &path {
                Some(path) => error.in_file(path),
                None => error,
            }),
        }
    }

    pub fn read(path: &Path, owner: usize) -> Result<Self, CompileError> {
        let source =
            fs::read_to_string(path).map_err(|error| CompileError::unreadable(path, &error))?;
        Self::parse(Some(path), owner, source)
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

/// A prop as declared in `<props>`.
pub(crate) struct PropDecl {
    pub name: String,
    /// An expression of literals. A prop without one must be given.
    pub default: Option<String>,
}

/// A component file, checked but not compiled: that needs what a tag gives it.
pub(crate) struct Component {
    pub file: File,
    /// Where `<props>` is, for errors in a default.
    pub props_offset: usize,
    pub props: Vec<PropDecl>,
    /// The events it may send, without the `@`.
    pub events: Vec<String>,
    /// The names of its slots. The one without a name is `""`.
    pub slots: Vec<String>,
}

impl Component {
    fn new(file: File) -> Result<Self, CompileError> {
        let mut props = Vec::new();
        let mut events = Vec::new();
        let mut props_offset = 0;
        if let Some(list) = &file.document.props {
            props_offset = list.offset;
            for (name, default) in &list.attributes {
                let fail = |why: String| file.error(list.offset, why);
                if let Some(event) = name.strip_prefix('@') {
                    check_event(event, default).map_err(fail)?;
                    events.push(event.to_string());
                    continue;
                }
                check_prop_name(name).map_err(fail)?;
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
            events,
            slots,
        })
    }
}

/// Whether an expression can use `name`. HTML makes every letter lowercase.
fn is_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn check_event(name: &str, value: &str) -> Result<(), String> {
    if is_element_event(name) {
        return Err(format!(
            "`@{name}` is an event of every element; on the component's tag it goes to the \
             root, so give yours another name"
        ));
    }
    if !is_name(name) {
        return Err(format!(
            "`@{name}` cannot be an event; use lowercase letters, digits and `_`"
        ));
    }
    if !value.is_empty() {
        return Err(format!(
            "`@{name}` is only declared here, so it takes no value"
        ));
    }
    Ok(())
}

fn check_prop_name(name: &str) -> Result<(), String> {
    if !is_name(name) {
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

/// A component file that a tag can stand for.
struct Available {
    path: PathBuf,
    owner: usize,
}

/// The components a screen uses, directly or through another.
pub(crate) struct Library {
    pub components: BTreeMap<String, Component>,
    /// Every file in the app's folder and in the linked crates, used or not, by tag.
    available: BTreeMap<String, Available>,
}

impl Library {
    /// Reads what `screen` uses from `folder` and from the crates it links, which
    /// have been checked to have different prefixes.
    pub fn load(folder: &Path, screen: &File, linked: &[&UiCrate]) -> Result<Self, CompileError> {
        let mut available = BTreeMap::new();
        for (tag, path) in component_files(folder) {
            if let Some(owner) = owner_of(&tag, linked) {
                let message = format!(
                    "the name of {} starts like those of `{}`, which this screen links; \
                     rename it",
                    path.display(),
                    linked[owner - 1].name
                );
                return Err(screen.error(0, message));
            }
            available.insert(tag, Available { path, owner: 0 });
        }
        for (at, from) in linked.iter().enumerate() {
            for (name, path) in component_files(&from.components) {
                let owner = at + 1;
                available.insert(format!("{}-{name}", from.prefix), Available { path, owner });
            }
        }

        let mut library = Self {
            components: BTreeMap::new(),
            available,
        };
        let mut wanted = library.unread(screen, folder, linked)?;
        while let Some(name) = wanted.pop() {
            if library.components.contains_key(&name) {
                continue;
            }
            let found = &library.available[&name];
            let mut file = File::read(&found.path, found.owner)?;
            file.is_component = true;
            wanted.extend(library.unread(&file, folder, linked)?);
            let component = Component::new(file)?;
            library.components.insert(name, component);
        }
        Ok(library)
    }

    /// The components `file` uses that have not been read yet. All of them exist.
    fn unread(
        &self,
        file: &File,
        folder: &Path,
        linked: &[&UiCrate],
    ) -> Result<Vec<String>, CompileError> {
        // The app sees every component, and a crate only its own.
        let sees = |available: &Available| file.owner == 0 || file.owner == available.owner;
        let mut found = Vec::new();
        let mut rest = vec![&file.document.root];
        while let Some(element) = rest.pop() {
            rest.extend(&element.children);
            let name = &element.name;
            if !is_component(name) {
                continue;
            }
            if self.available.get(name).is_some_and(sees) {
                found.push(name.clone());
                continue;
            }
            let seen = self
                .available
                .iter()
                .filter(|(_, available)| sees(available));
            let hint = closest(name, seen.map(|(name, _)| name))
                .map(|other| format!("; did you mean <{other}>?"))
                .unwrap_or_default();
            let whose = match file.owner {
                0 => owner_of(name, linked).unwrap_or(0),
                owner => owner,
            };
            let why = if whose == 0 {
                let path = folder.join(format!("{name}.html"));
                format!("{} does not exist", path.display())
            } else {
                format!("`{}` does not have it", linked[whose - 1].name)
            };
            let message = format!("there is no component <{name}>: {why}{hint}");
            return Err(file.error(element.offset, message));
        }
        Ok(found)
    }

    /// Whether a file of the app has the name of `tag`, which is not a component's.
    pub fn has_file(&self, tag: &str) -> bool {
        self.available.contains_key(tag)
    }
}

/// The owner whose prefix `tag` starts with.
fn owner_of(tag: &str, linked: &[&UiCrate]) -> Option<usize> {
    let (prefix, _) = tag.split_once('-')?;
    let at = linked.iter().position(|from| from.prefix == prefix)?;
    Some(at + 1)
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
