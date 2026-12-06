//! `#[derive(UiState)]`, `#[ui_actions]` and `ui!`.
//!
//! The generated code names `::cindra`. The behaviour lives in
//! `cindra_runtime::reflect`.

mod ui;

use proc_macro::TokenStream;
use proc_macro2::TokenStream as Tokens;
use quote::{format_ident, quote};
use syn::spanned::Spanned;
use syn::{
    Attribute, Data, DeriveInput, Error, Fields, FnArg, ImplItem, ItemImpl, ReturnType, Type,
    parse_macro_input,
};

/// The screen in an HTML file, compiled while the app is built:
/// `ui!("ui/index.html")`. The path is relative to the folder with `Cargo.toml`.
/// See `cindra::window`.
#[proc_macro]
pub fn ui(input: TokenStream) -> TokenStream {
    let markup = parse_macro_input!(input as syn::LitStr);
    let caller = proc_macro::Span::call_site().local_file();
    ui::expand(&markup, caller)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

/// Makes a struct readable from markup. `#[ui(skip)]` hides a field.
/// The app struct also needs an [`macro@ui_actions`] block, even an empty one.
#[proc_macro_derive(UiState, attributes(ui))]
pub fn derive_ui_state(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand_state(&input)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

/// Makes the methods of an `impl` block callable from markup. Each takes
/// `&mut self` and owned numbers, booleans or `String`s, and returns nothing.
#[proc_macro_attribute]
pub fn ui_actions(arguments: TokenStream, input: TokenStream) -> TokenStream {
    if !arguments.is_empty() {
        let error = Error::new(Tokens::from(arguments).span(), "ui_actions takes nothing");
        return error.into_compile_error().into();
    }
    let block = parse_macro_input!(input as ItemImpl);
    match expand_actions(&block) {
        Ok(extra) => quote!(#block #extra).into(),
        Err(error) => {
            let error = error.into_compile_error();
            quote!(#block #error).into()
        }
    }
}

/// Whether the field is marked `#[ui(skip)]`. `#[ui(view)]` is accepted, and
/// means nothing until there are snapshots to leave it out of.
fn skipped(attributes: &[Attribute]) -> syn::Result<bool> {
    let mut skip = false;
    for attribute in attributes.iter().filter(|a| a.path().is_ident("ui")) {
        attribute.parse_nested_meta(|meta| {
            if meta.path.is_ident("skip") {
                skip = true;
                Ok(())
            } else if meta.path.is_ident("view") {
                Ok(())
            } else {
                Err(meta.error("expected `skip` or `view`"))
            }
        })?;
    }
    Ok(skip)
}

fn expand_state(input: &DeriveInput) -> syn::Result<Tokens> {
    let name = &input.ident;
    if !input.generics.params.is_empty() {
        return Err(Error::new(
            input.generics.span(),
            "UiState cannot be derived for a generic type",
        ));
    }
    let Data::Struct(data) = &input.data else {
        return Err(Error::new(name.span(), "UiState is for structs so far"));
    };
    let Fields::Named(named) = &data.fields else {
        return Err(Error::new(name.span(), "UiState needs named fields"));
    };

    let mut idents = Vec::new();
    let mut types = Vec::new();
    for field in &named.named {
        if !skipped(&field.attrs)? {
            idents.push(field.ident.clone().expect("a named field"));
            types.push(field.ty.clone());
        }
    }
    let names = idents
        .iter()
        .map(|i| i.to_string().trim_start_matches("r#").to_string());
    let numbers: Vec<u32> = (0..idents.len() as u32).collect();
    let text = name.to_string();
    let runtime = quote!(::cindra::runtime);
    let reflect = quote!(#runtime::reflect);
    let state = quote!(#runtime::state);

    Ok(quote! {
        impl #reflect::UiStruct for #name {
            const NAME: &'static str = #text;

            fn fields(table: &mut #reflect::TableBuilder) -> ::std::vec::Vec<#runtime::ir::FieldDef> {
                ::std::vec![#(
                    #runtime::ir::FieldDef {
                        name: ::std::string::String::from(#names),
                        ty: <#types as #reflect::UiField>::ty(table),
                    }
                ),*]
            }

            fn read_field(
                &self,
                field: u32,
                steps: &[#state::StateStep],
            ) -> ::std::result::Result<#state::Value<'_>, #state::StateError> {
                match field {
                    #(#numbers => #reflect::UiField::read(&self.#idents, steps),)*
                    _ => ::std::result::Result::Err(#state::StateError::NoSuchField),
                }
            }

            fn field_len(
                &self,
                field: u32,
                steps: &[#state::StateStep],
            ) -> ::std::result::Result<usize, #state::StateError> {
                match field {
                    #(#numbers => #reflect::UiField::len(&self.#idents, steps),)*
                    _ => ::std::result::Result::Err(#state::StateError::NoSuchField),
                }
            }

            fn set_field(
                &mut self,
                field: u32,
                steps: &[#state::StateStep],
                value: #state::Value<'static>,
            ) -> ::std::result::Result<(), #state::StateError> {
                match field {
                    #(#numbers => #reflect::UiField::set(&mut self.#idents, steps, value),)*
                    _ => ::std::result::Result::Err(#state::StateError::NoSuchField),
                }
            }

            fn field_fingerprint(
                &self,
                field: u32,
                hasher: &mut ::std::collections::hash_map::DefaultHasher,
            ) -> bool {
                match field {
                    #(#numbers => #reflect::UiField::fingerprint(&self.#idents, hasher),)*
                    _ => return false,
                }
                true
            }
        }

        // The same struct as a field of another one.
        impl #reflect::UiField for #name {
            fn ty(table: &mut #reflect::TableBuilder) -> #runtime::ir::Type {
                table.structure::<Self>()
            }

            fn read(
                &self,
                steps: &[#state::StateStep],
            ) -> ::std::result::Result<#state::Value<'_>, #state::StateError> {
                match steps {
                    [#state::StateStep::Field(field), rest @ ..] => {
                        #reflect::UiStruct::read_field(self, field.0, rest)
                    }
                    _ => ::std::result::Result::Err(#state::StateError::NoSuchField),
                }
            }

            fn len(
                &self,
                steps: &[#state::StateStep],
            ) -> ::std::result::Result<usize, #state::StateError> {
                match steps {
                    [#state::StateStep::Field(field), rest @ ..] => {
                        #reflect::UiStruct::field_len(self, field.0, rest)
                    }
                    _ => ::std::result::Result::Err(#state::StateError::NoSuchField),
                }
            }

            fn set(
                &mut self,
                steps: &[#state::StateStep],
                value: #state::Value<'static>,
            ) -> ::std::result::Result<(), #state::StateError> {
                match steps {
                    [#state::StateStep::Field(field), rest @ ..] => {
                        #reflect::UiStruct::set_field(self, field.0, rest, value)
                    }
                    _ => ::std::result::Result::Err(#state::StateError::NoSuchField),
                }
            }

            fn fingerprint(&self, hasher: &mut ::std::collections::hash_map::DefaultHasher) {
                let mut field = 0;
                while #reflect::UiStruct::field_fingerprint(self, field, hasher) {
                    field += 1;
                }
            }
        }
    })
}

fn expand_actions(block: &ItemImpl) -> syn::Result<Tokens> {
    if block.trait_.is_some() || !block.generics.params.is_empty() {
        return Err(Error::new(
            block.span(),
            "ui_actions goes on a plain `impl App` block",
        ));
    }
    let target = &block.self_ty;
    let runtime = quote!(::cindra::runtime);
    let reflect = quote!(#runtime::reflect);
    let state = quote!(#runtime::state);

    let mut definitions = Vec::new();
    let mut calls = Vec::new();
    for item in &block.items {
        let ImplItem::Fn(method) = item else {
            continue;
        };
        let signature = &method.sig;
        let fail = |message| Err(Error::new(signature.span(), message));
        if method
            .attrs
            .iter()
            .any(|a| a.path().is_ident("ui_computed"))
        {
            return fail("ui_computed is not supported yet");
        }
        let mutable_self = matches!(
            signature.inputs.first(),
            Some(FnArg::Receiver(r)) if r.reference.is_some() && r.mutability.is_some()
        );
        if !mutable_self {
            return fail("an action takes `&mut self`; move other methods to another impl block");
        }
        if signature.asyncness.is_some() || !signature.generics.params.is_empty() {
            return fail("an action cannot be async or generic");
        }
        if !matches!(signature.output, ReturnType::Default) {
            return fail("an action returns nothing");
        }
        let mut types = Vec::new();
        for input in signature.inputs.iter().skip(1) {
            let FnArg::Typed(typed) = input else {
                return fail("unexpected `self`");
            };
            if matches!(*typed.ty, Type::Reference(_)) {
                return fail("an action takes owned values, such as `String`");
            }
            types.push(typed.ty.clone());
        }

        let method_name = &signature.ident;
        let text = method_name.to_string();
        let number = definitions.len() as u32;
        let count = types.len();
        let locals: Vec<_> = (0..count).map(|i| format_ident!("argument{i}")).collect();
        let positions: Vec<usize> = (0..count).collect();

        definitions.push(quote! {
            #runtime::ir::ActionDef {
                name: ::std::string::String::from(#text),
                params: ::std::vec![#(<#types as #reflect::UiField>::ty(table)),*],
            }
        });
        calls.push(quote! {
            #number => {
                if args.len() != #count {
                    return ::std::result::Result::Err(#state::StateError::BadArguments);
                }
                #(let #locals = <#types as #reflect::FromValue>::from_value(&args[#positions])?;)*
                self.#method_name(#(#locals),*);
            }
        });
    }

    Ok(quote! {
        impl #reflect::UiActions for #target {
            fn actions(
                table: &mut #reflect::TableBuilder,
            ) -> ::std::vec::Vec<#runtime::ir::ActionDef> {
                let _ = table;
                ::std::vec![#(#definitions),*]
            }

            fn call_action(
                &mut self,
                action: u32,
                args: &[#state::Value<'static>],
            ) -> ::std::result::Result<(), #state::StateError> {
                let _ = args;
                match action {
                    #(#calls)*
                    _ => return ::std::result::Result::Err(#state::StateError::NoSuchAction),
                }
                ::std::result::Result::Ok(())
            }
        }
    })
}
