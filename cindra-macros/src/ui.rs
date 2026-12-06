//! Expands `ui!("ui/index.html")`: compiles the markup and embeds the module. Debug
//! builds also record the file's path.
//!
//! The field table is read from the calling file, or else from it and all of `src/`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use cindra_compiler::{compile, table_from_project};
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
    let text = fs::read_to_string(&path)
        .map_err(|error| fail(format!("cannot read {}: {error}", path.display())))?;

    let (table, sources) = table_from_project(caller.as_deref(), &source_folder).map_err(fail)?;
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
