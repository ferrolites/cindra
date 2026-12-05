//! Expands `ui!("screen.html")`: compiles the markup and embeds the module. Debug
//! builds also record the file's path.
//!
//! The field table is read from the calling file, or else from it and all of `src/`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use cindra_compiler::{compile, table_from_source};
use cindra_ir::FieldTable;
use proc_macro2::{Literal, Span, TokenStream};
use quote::quote;
use syn::{Error, LitStr};

pub(crate) fn expand(markup: &LitStr, caller: Option<PathBuf>) -> syn::Result<TokenStream> {
    let fail = |why: String| Error::new(markup.span(), why);
    let manifest = env::var("CARGO_MANIFEST_DIR")
        .map_err(|_| fail("ui! needs to be built by Cargo".into()))?;
    let source_folder = Path::new(&manifest).join("src");
    let caller = caller.and_then(|file| std::path::absolute(file).ok());

    // As `include_str!` does, a path is taken from the folder of the calling file.
    let folder = caller
        .as_deref()
        .and_then(Path::parent)
        .unwrap_or(&source_folder);
    let path = folder.join(markup.value());
    let text = fs::read_to_string(&path)
        .map_err(|error| fail(format!("cannot read {}: {error}", path.display())))?;

    let (table, sources) = field_table(caller.as_deref(), &source_folder).map_err(fail)?;
    let module =
        compile(&text, &table).map_err(|error| fail(format!("{}:{error}", path.display())))?;

    let bytes = Literal::byte_string(&module.encode());
    let path = literal(&path)?;
    // Including the files is how Cargo learns to build again when they change.
    let tracked = sources
        .iter()
        .map(|source| literal(source))
        .collect::<syn::Result<Vec<_>>>()?;

    Ok(quote! {{
        #(const _: &str = ::core::include_str!(#tracked);)*
        const _: &str = ::core::include_str!(#path);
        #[cfg(debug_assertions)]
        let source = ::cindra::UiSource::watched(#bytes, #path);
        #[cfg(not(debug_assertions))]
        let source = ::cindra::UiSource::embedded(#bytes);
        source
    }})
}

fn literal(path: &Path) -> syn::Result<LitStr> {
    let text = path
        .to_str()
        .ok_or_else(|| Error::new(Span::call_site(), "the project's path is not valid Unicode"))?;
    Ok(LitStr::new(text, Span::call_site()))
}

/// The app's field table, and the files it was read from.
fn field_table(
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
