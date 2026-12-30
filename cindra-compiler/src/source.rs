//! Reads the app's field table from Rust source.
//!
//! It must match what the derive builds; the schema hash catches a mismatch. Type
//! aliases, renamed imports and macro-made types are not understood.
//!
//! A type may come from one of the project's [`Crates`], whose source is then read
//! as well.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use cindra_ir::{ActionDef, FieldDef, FieldTable, StructDef, StructIdx, Type};
use syn::{
    Attribute, Fields, FnArg, GenericArgument, ImplItem, Item, ItemImpl, ItemStruct, PathArguments,
};

use crate::crates::{Crates, UiCrate};

/// What was found in the source of one crate.
#[derive(Default)]
struct Found {
    /// Structs with `derive(UiState)`, by name.
    structs: HashMap<String, ItemStruct>,
    /// `#[ui_actions]` blocks.
    actions: Vec<ItemImpl>,
    /// Modules, which a path may start with.
    modules: HashSet<String>,
}

/// Which crate a struct is in: `None` for the app, or a position in the project's
/// crates.
type Owner = Option<usize>;

/// The field table of the app in `sources`, one string for each file. The app is
/// the struct that has the `#[ui_actions]` block.
pub fn table_from_source(sources: &[&str]) -> Result<FieldTable, String> {
    table_with(sources, Some(&Crates::none())).map(|(table, _)| table)
}

fn read(sources: &[&str]) -> Result<Found, String> {
    let mut found = Found::default();
    for source in sources {
        let file = syn::parse_file(source).map_err(|error| {
            let at = error.span().start();
            format!("{}:{}: {error}", at.line, at.column + 1)
        })?;
        collect(file.items, &mut found)?;
    }
    Ok(found)
}

/// The table, and the files of other crates that were read for it. Without `crates`,
/// a type that may be from one is an error.
fn table_with(
    sources: &[&str],
    crates: Option<&Crates>,
) -> Result<(FieldTable, Vec<PathBuf>), String> {
    let found = read(sources)?;
    let [block] = found.actions.as_slice() else {
        return Err(match found.actions.len() {
            0 => "no `#[ui_actions]` block found; the app struct needs one".to_string(),
            _ => "more than one `#[ui_actions]` block found".to_string(),
        });
    };
    let root = last_name(&block.self_ty).ok_or("`#[ui_actions]` goes on a struct")?;

    let mut builder = Builder {
        found: &found,
        crates,
        others: HashMap::new(),
        files: Vec::new(),
        structs: Vec::new(),
        known: HashMap::new(),
    };
    builder.structure(&root, None)?;

    let mut actions = Vec::new();
    for item in &block.items {
        let ImplItem::Fn(method) = item else {
            continue;
        };
        let mut params = Vec::new();
        for input in method.sig.inputs.iter().skip(1) {
            if let FnArg::Typed(typed) = input {
                params.push(builder.ty(&typed.ty, None)?);
            }
        }
        actions.push(ActionDef {
            name: method.sig.ident.to_string(),
            params,
        });
    }

    let table = FieldTable {
        structs: builder.structs.into_iter().flatten().collect(),
        actions,
    };
    Ok((table, builder.files))
}

/// Gathers the structs and action blocks, looking into inline modules.
fn collect(items: Vec<Item>, found: &mut Found) -> Result<(), String> {
    for item in items {
        // What only tests build is not part of the app.
        let attributes = match &item {
            Item::Struct(item) => &item.attrs,
            Item::Impl(block) => &block.attrs,
            Item::Mod(module) => &module.attrs,
            _ => continue,
        };
        if attributes.iter().any(is_cfg_test) {
            continue;
        }
        match item {
            Item::Struct(item) if derives_ui_state(&item.attrs) => {
                let name = item.ident.to_string();
                if found.structs.insert(name.clone(), item).is_some() {
                    return Err(format!("two structs deriving UiState are named `{name}`"));
                }
            }
            Item::Impl(block) if block.attrs.iter().any(|a| ends_with(a, "ui_actions")) => {
                found.actions.push(block);
            }
            Item::Mod(module) => {
                found.modules.insert(module.ident.to_string());
                if let Some((_, items)) = module.content {
                    collect(items, found)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn is_cfg_test(attribute: &Attribute) -> bool {
    attribute.path().is_ident("cfg")
        && attribute
            .parse_args::<syn::Ident>()
            .is_ok_and(|condition| condition == "test")
}

fn ends_with(attribute: &Attribute, name: &str) -> bool {
    attribute
        .path()
        .segments
        .last()
        .is_some_and(|segment| segment.ident == name)
}

fn derives_ui_state(attributes: &[Attribute]) -> bool {
    attributes
        .iter()
        .filter(|a| a.path().is_ident("derive"))
        .any(|attribute| {
            let mut found = false;
            // A derive list that does not parse is the Rust compiler's to report.
            let _ = attribute.parse_nested_meta(|meta| {
                found |= meta
                    .path
                    .segments
                    .last()
                    .is_some_and(|s| s.ident == "UiState");
                Ok(())
            });
            found
        })
}

fn skipped(attributes: &[Attribute]) -> bool {
    attributes
        .iter()
        .filter(|a| a.path().is_ident("ui"))
        .any(|attribute| {
            let mut skip = false;
            let _ = attribute.parse_nested_meta(|meta| {
                skip |= meta.path.is_ident("skip");
                Ok(())
            });
            skip
        })
}

fn last_name(ty: &syn::Type) -> Option<String> {
    match ty {
        syn::Type::Path(path) => Some(path.path.segments.last()?.ident.to_string()),
        _ => None,
    }
}

struct Builder<'a> {
    found: &'a Found,
    crates: Option<&'a Crates>,
    /// The crates read so far.
    others: HashMap<usize, Rc<Found>>,
    /// Their files.
    files: Vec<PathBuf>,
    structs: Vec<Option<StructDef>>,
    known: HashMap<(Owner, String), u32>,
}

impl<'a> Builder<'a> {
    /// Where the struct that `path` names in the source of `within` is.
    fn owner(&mut self, path: &syn::Path, name: &str, within: Owner) -> Result<Owner, String> {
        // A crate's types are its own or the basic ones. Those it takes from further
        // crates are not followed.
        if within.is_some() {
            return Ok(within);
        }
        let first = path
            .segments
            .first()
            .map(|segment| segment.ident.to_string());
        let first = first.filter(|_| path.segments.len() > 1);
        let is_here = first
            .as_ref()
            .is_none_or(|first| first == "crate" || first == "self" || first == "super")
            || first
                .as_ref()
                .is_some_and(|first| self.found.modules.contains(first));
        if is_here && self.found.structs.contains_key(name) {
            return Ok(None);
        }

        let Some(crates) = self.crates else {
            return Err(format!("`{name}` may be a type of another crate"));
        };
        let all = match crates.all() {
            Ok(all) => all,
            // It was only the path that looked like one of a crate.
            Err(_) if self.found.structs.contains_key(name) => return Ok(None),
            Err(why) => {
                return Err(format!(
                    "`{name}` is not a type of the app, and its crates cannot be read: {why}"
                ));
            }
        };
        if let Some(at) = all
            .iter()
            .position(|known| Some(&known.ident) == first.as_ref())
        {
            return Ok(Some(at));
        }
        if self.found.structs.contains_key(name) {
            return Ok(None);
        }
        // It was brought in with `use`, or is not known at all.
        let mut having = Vec::new();
        for at in 0..all.len() {
            if self.source_of(at)?.structs.contains_key(name) {
                having.push(at);
            }
        }
        match having.as_slice() {
            [] => Ok(None),
            [at] => Ok(Some(*at)),
            [one, ..] => Err(format!(
                "more than one crate has a type `{name}`; write which, as in `{}::{name}`",
                all[*one].ident
            )),
        }
    }

    /// Whether the source of `within` has a struct `name`.
    fn has_own(&mut self, name: &str, within: Owner) -> Result<bool, String> {
        Ok(match within {
            Some(at) => self.source_of(at)?.structs.contains_key(name),
            None => self.found.structs.contains_key(name),
        })
    }

    fn crate_at(&self, at: usize) -> Result<&'a UiCrate, String> {
        let crates = self.crates.ok_or("no crates were given")?;
        Ok(&crates.all()?[at])
    }

    /// What is in the source of crate number `at`.
    fn source_of(&mut self, at: usize) -> Result<Rc<Found>, String> {
        if let Some(found) = self.others.get(&at) {
            return Ok(Rc::clone(found));
        }
        let from = self.crate_at(at)?;
        let mut files = Vec::new();
        rust_files(&from.source, &mut files);
        files.sort();
        let texts = read_all(&files)?;
        let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
        let found = read(&texts).map_err(|why| format!("in the crate `{}`: {why}", from.name))?;
        self.files.extend(files);
        let found = Rc::new(found);
        self.others.insert(at, Rc::clone(&found));
        Ok(found)
    }

    fn structure(&mut self, name: &str, owner: Owner) -> Result<Type, String> {
        let id = (owner, name.to_string());
        if let Some(&at) = self.known.get(&id) {
            return Ok(Type::Struct(StructIdx(at)));
        }
        let other = owner.map(|at| self.source_of(at)).transpose()?;
        let found = other.as_deref().unwrap_or(self.found);
        let Some(item) = found.structs.get(name) else {
            let whose = match owner {
                Some(at) => format!("in the crate `{}`: ", self.crate_at(at)?.name),
                None => String::new(),
            };
            return Err(format!(
                "{whose}`{name}` is not a type markup knows; derive UiState on it, or mark the \
                 field `#[ui(skip)]`"
            ));
        };
        let Fields::Named(named) = &item.fields else {
            return Err(format!("`{name}` needs named fields"));
        };

        let at = self.structs.len() as u32;
        self.known.insert(id, at);
        self.structs.push(None);
        let mut fields = Vec::new();
        for field in &named.named {
            let (Some(ident), false) = (&field.ident, skipped(&field.attrs)) else {
                continue;
            };
            let ident = ident.to_string();
            fields.push(FieldDef {
                name: ident.trim_start_matches("r#").to_string(),
                ty: self.ty(&field.ty, owner)?,
            });
        }
        self.structs[at as usize] = Some(StructDef {
            name: name.to_string(),
            fields,
        });
        Ok(Type::Struct(StructIdx(at)))
    }

    /// The type written as `ty` in the source of `within`.
    fn ty(&mut self, ty: &syn::Type, within: Owner) -> Result<Type, String> {
        let path = match ty {
            syn::Type::Path(path) => Some(&path.path),
            _ => None,
        };
        let Some((path, segment)) = path.and_then(|path| Some((path, path.segments.last()?)))
        else {
            return Err("only named types can be used in state and actions".to_string());
        };
        let name = segment.ident.to_string();
        let inner = match &segment.arguments {
            PathArguments::AngleBracketed(arguments) => {
                arguments.args.iter().find_map(|argument| match argument {
                    GenericArgument::Type(ty) => Some(ty),
                    _ => None,
                })
            }
            _ => None,
        };
        let int = |signed, bits| Ok(Type::Int { signed, bits });
        match (name.as_str(), inner) {
            ("bool", None) => Ok(Type::Bool),
            ("u8", None) => int(false, 8),
            ("u16", None) => int(false, 16),
            ("u32", None) => int(false, 32),
            ("u64" | "usize", None) => int(false, 64),
            ("i8", None) => int(true, 8),
            ("i16", None) => int(true, 16),
            ("i32", None) => int(true, 32),
            ("i64" | "isize", None) => int(true, 64),
            ("f32" | "f64", None) => Ok(Type::Float),
            ("String", None) => Ok(Type::Str),
            // Unless it is a struct of that name in the same source.
            ("RichText", None) if !self.has_own(name.as_str(), within)? => Ok(Type::RichText),
            ("Option", Some(inner)) => Ok(Type::Option(Box::new(self.ty(inner, within)?))),
            ("Vec", Some(inner)) => Ok(Type::List(Box::new(self.ty(inner, within)?))),
            ("Tracked", Some(inner)) => self.ty(inner, within),
            (name, None) => {
                let owner = self.owner(path, name, within)?;
                self.structure(name, owner)
            }
            (name, Some(_)) => Err(format!("`{name}<..>` is not a type markup knows")),
        }
    }
}

/// The app's field table and the files it came from: the one file `caller` if that
/// holds the whole app, otherwise `caller` and every `.rs` file under
/// `source_folder`. Types that are in neither are looked for in `crates`.
pub fn table_from_project(
    caller: Option<&Path>,
    source_folder: &Path,
    crates: &Crates,
) -> Result<(FieldTable, Vec<PathBuf>), String> {
    let mut files = Vec::new();
    rust_files(source_folder, &mut files);
    if let Some(file) = caller
        && !files.iter().any(|found| found == file)
    {
        files.push(file.to_path_buf());
    }
    files.sort();

    // An app in one file, as examples are, is not mixed up with the crate's own.
    let alone = caller
        .filter(|file| file.is_file())
        .map(|file| vec![file.to_path_buf()]);
    let table = |files: &[PathBuf], crates: Option<&Crates>| {
        let texts = read_all(files)?;
        let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
        let (table, others) = table_with(&texts, crates)?;
        Ok((table, [files, &others].concat()))
    };
    let first = |files: &Option<Vec<PathBuf>>, crates: Option<&Crates>| {
        files.as_ref().and_then(|files| table(files, crates).ok())
    };

    // Other crates come last, since Cargo has to be asked for them. The file alone
    // comes after the project then: a type it takes from another module could be
    // mistaken for one of theirs.
    if let Some(found) = first(&alone, None) {
        return Ok(found);
    }
    table(&files, None)
        .or_else(|_| table(&files, Some(crates)))
        .or_else(|why: String| first(&alone, Some(crates)).ok_or(why))
}

fn read_all(files: &[PathBuf]) -> Result<Vec<String>, String> {
    let read = |file: &PathBuf| {
        fs::read_to_string(file).map_err(|error| format!("cannot read {}: {error}", file.display()))
    };
    files.iter().map(read).collect()
}

fn rust_files(folder: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}
