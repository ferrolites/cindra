//! Expands `ui!("ui/index.html")`: compiles the markup and embeds the module. Debug
//! builds also record the file's path.
//!
//! The field table is read from the calling file, or else from it and all of `src/`.

use std::env;
use std::path::{Path, PathBuf};

use cindra_compiler::{Crates, compile_file_with, table_from_project};
use proc_macro2::{Literal, Span, TokenStream};
use quote::quote;
use syn::{Error, LitStr};

pub(crate) fn expand(markup: &LitStr, caller: Option<PathBuf>) -> syn::Result<TokenStream> {
    let fail = |why: String| Error::new(markup.span(), why);
    let manifest = env::var("CARGO_MANIFEST_DIR")
        .map_err(|_| fail("ui! needs to be built by Cargo".into()))?;
    let source_folder = Path::new(&manifest).join("src");
    let caller = caller.and_then(|file| std::path::absolute(file).ok());

    // Relative to the crate's own folder, the one with `Cargo.toml`.
    let path = Path::new(&manifest).join(markup.value());

    let crates = Crates::of_project(Path::new(&manifest));
    let (table, sources) =
        table_from_project(caller.as_deref(), &source_folder, &crates).map_err(fail)?;
    let compiled =
        compile_file_with(&path, &table, &crates).map_err(|error| fail(error.located(&path)))?;

    let bytes = Literal::byte_string(&compiled.module.encode());
    let path = literal(&path)?;
    // Including the files is how Cargo learns to build again when they change.
    let tracked = sources
        .iter()
        .chain(&compiled.files)
        .map(|file| literal(file))
        .collect::<syn::Result<Vec<_>>>()?;

    // Dev mode has no Cargo to ask, so it is told what was found here.
    let known = crates
        .looked_up()
        .iter()
        .map(|known| {
            let (name, prefix) = (&known.name, &known.prefix);
            let components = literal(&known.components)?;
            Ok(quote!((#name, #prefix, #components)))
        })
        .collect::<syn::Result<Vec<_>>>()?;

    Ok(quote! {{
        #(const _: &str = ::core::include_str!(#tracked);)*
        #[cfg(debug_assertions)]
        let source = ::cindra::UiSource::watched(#bytes, #path, &[#(#known),*]);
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
