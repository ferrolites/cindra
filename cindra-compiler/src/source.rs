//! Reads the app's field table from Rust source.
//!
//! It must match what the derive builds; the schema hash catches a mismatch. Type
//! aliases and macro-made types are not understood.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use cindra_ir::{ActionDef, FieldDef, FieldTable, StructDef, StructIdx, Type};
use syn::{
    Attribute, Fields, FnArg, GenericArgument, ImplItem, Item, ItemImpl, ItemStruct, PathArguments,
};

/// What was found in the source.
#[derive(Default)]
struct Found {
    /// Structs with `derive(UiState)`, by name.
    structs: HashMap<String, ItemStruct>,
    /// `#[ui_actions]` blocks.
    actions: Vec<ItemImpl>,
}

/// The field table of the app in `sources`, one string for each file. The app is
/// the struct that has the `#[ui_actions]` block.
pub fn table_from_source(sources: &[&str]) -> Result<FieldTable, String> {
    let mut found = Found::default();
    for source in sources {
        let file = syn::parse_file(source).map_err(|error| {
            let at = error.span().start();
            format!("{}:{}: {error}", at.line, at.column + 1)
        })?;
        collect(file.items, &mut found)?;
    }

    let [block] = found.actions.as_slice() else {
        return Err(match found.actions.len() {
            0 => "no `#[ui_actions]` block found; the app struct needs one".to_string(),
            _ => "more than one `#[ui_actions]` block found".to_string(),
        });
    };
    let root = last_name(&block.self_ty).ok_or("`#[ui_actions]` goes on a struct")?;

    let mut builder = Builder {
        found: &found,
        structs: Vec::new(),
        known: HashMap::new(),
    };
    builder.structure(&root)?;

    let mut actions = Vec::new();
    for item in &block.items {
        let ImplItem::Fn(method) = item else {
            continue;
        };
        let mut params = Vec::new();
        for input in method.sig.inputs.iter().skip(1) {
            if let FnArg::Typed(typed) = input {
                params.push(builder.ty(&typed.ty)?);
            }
        }
        actions.push(ActionDef {
            name: method.sig.ident.to_string(),
            params,
        });
    }

    Ok(FieldTable {
        structs: builder.structs.into_iter().flatten().collect(),
        actions,
    })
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
    structs: Vec<Option<StructDef>>,
    known: HashMap<String, u32>,
}

impl Builder<'_> {
    fn structure(&mut self, name: &str) -> Result<Type, String> {
        if let Some(&at) = self.known.get(name) {
            return Ok(Type::Struct(StructIdx(at)));
        }
        let Some(item) = self.found.structs.get(name) else {
            return Err(format!(
                "`{name}` is not a type markup knows; derive UiState on it, or mark the field \
                 `#[ui(skip)]`"
            ));
        };
        let Fields::Named(named) = &item.fields else {
            return Err(format!("`{name}` needs named fields"));
        };

        let at = self.structs.len() as u32;
        self.known.insert(name.to_string(), at);
        self.structs.push(None);
        let mut fields = Vec::new();
        for field in &named.named {
            let (Some(ident), false) = (&field.ident, skipped(&field.attrs)) else {
                continue;
            };
            let ident = ident.to_string();
            fields.push(FieldDef {
                name: ident.trim_start_matches("r#").to_string(),
                ty: self.ty(&field.ty)?,
            });
        }
        self.structs[at as usize] = Some(StructDef {
            name: name.to_string(),
            fields,
        });
        Ok(Type::Struct(StructIdx(at)))
    }

    fn ty(&mut self, ty: &syn::Type) -> Result<Type, String> {
        let segment = match ty {
            syn::Type::Path(path) => path.path.segments.last(),
            _ => None,
        };
        let Some(segment) = segment else {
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
            ("Option", Some(inner)) => Ok(Type::Option(Box::new(self.ty(inner)?))),
            ("Vec", Some(inner)) => Ok(Type::List(Box::new(self.ty(inner)?))),
            ("Tracked", Some(inner)) => self.ty(inner),
            (name, None) => self.structure(name),
            (name, Some(_)) => Err(format!("`{name}<..>` is not a type markup knows")),
        }
    }
}

/// The app's field table and the files it came from: the one file `caller` if that
/// holds the whole app, otherwise `caller` and every `.rs` file under
/// `source_folder`.
pub fn table_from_project(
    caller: Option<&Path>,
    source_folder: &Path,
) -> Result<(FieldTable, Vec<PathBuf>), String> {
    // An app in one file, as examples are, is not mixed up with the crate's own.
    if let Some(file) = caller
        && let Ok(text) = fs::read_to_string(file)
        && let Ok(table) = table_from_source(&[&text])
    {
        return Ok((table, vec![file.to_path_buf()]));
    }

    let mut files = Vec::new();
    rust_files(source_folder, &mut files);
    if let Some(file) = caller
        && !files.iter().any(|found| found == file)
    {
        files.push(file.to_path_buf());
    }
    files.sort();

    let texts = files
        .iter()
        .map(|file| {
            fs::read_to_string(file)
                .map_err(|error| format!("cannot read {}: {error}", file.display()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    let table = table_from_source(&texts)?;
    Ok((table, files))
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
