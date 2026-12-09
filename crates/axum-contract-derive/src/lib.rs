//! Derive macros for [axum-contract](https://docs.rs/axum-contract). Use them through that crate.
#![forbid(unsafe_code)]

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::ext::IdentExt;
use syn::{Data, DeriveInput, Error, Fields, LitInt, LitStr, Result, parse_macro_input};

/// Derives `IntoProblem`, `IntoResponse`, `ProblemCatalog`, `ContractOutput` and `JsonSchema`
/// for an error enum.
///
/// Each variant takes `#[problem(type = "...", status = ..., title = "...")]` and optionally
/// `expose`. `Display` becomes `detail`; named fields become extension members unless marked
/// `#[problem(skip)]`, `#[source]` or `#[from]`.
#[proc_macro_derive(Problem, attributes(problem))]
pub fn derive_problem(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(&input)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

struct Variant {
    ident: syn::Ident,
    type_ref: LitStr,
    title: LitStr,
    status: LitInt,
    expose: bool,
    fields: Fields,
    extensions: Vec<(syn::Ident, syn::Type)>,
}

fn parse_enum(input: &DeriveInput) -> Result<Vec<Variant>> {
    let Data::Enum(data) = &input.data else {
        return Err(Error::new_spanned(
            &input.ident,
            "#[derive(Problem)] supports enums only",
        ));
    };
    if !input.generics.params.is_empty() {
        return Err(Error::new_spanned(
            &input.generics,
            "#[derive(Problem)] does not support generic enums",
        ));
    }
    let variants = data
        .variants
        .iter()
        .map(parse_variant)
        .collect::<Result<Vec<_>>>()?;
    if variants.is_empty() {
        return Err(Error::new_spanned(
            &input.ident,
            "#[derive(Problem)] needs at least one variant",
        ));
    }
    Ok(variants)
}

fn expand(input: &DeriveInput) -> Result<TokenStream2> {
    let variants = parse_enum(input)?;
    let name = &input.ident;
    let name_str = name.to_string();
    let types = variants.iter().map(|v| {
        let (type_ref, title, status, expose) = (&v.type_ref, &v.title, &v.status, v.expose);
        quote! {
            ::axum_contract::ProblemType {
                type_ref: #type_ref, title: #title, status: #status, expose: #expose,
            }
        }
    });
    let arms = variants.iter().enumerate().map(|(index, v)| {
        let ident = &v.ident;
        let names: Vec<_> = v.extensions.iter().map(|(name, _)| name).collect();
        let keys = names.iter().map(|name| name.unraw().to_string());
        // Bound to generated names, so a field never shadows the locals below.
        let bindings: Vec<_> = (0..names.len())
            .map(|i| quote::format_ident!("__axum_contract_field_{i}"))
            .collect();
        let pattern = match &v.fields {
            Fields::Named(_) => quote!(Self::#ident { #(#names: #bindings,)* .. }),
            Fields::Unnamed(_) => quote!(Self::#ident(..)),
            Fields::Unit => quote!(Self::#ident),
        };
        quote! {
            #pattern => {
                let problem = ::axum_contract::__private::problem(
                    &<Self as ::axum_contract::ProblemCatalog>::PROBLEM_TYPES[#index],
                    detail,
                );
                #(let problem = problem.with_extension(#keys, #bindings);)*
                problem
            }
        }
    });
    let schemas = variants.iter().enumerate().map(|(index, v)| {
        let keys = v
            .extensions
            .iter()
            .map(|(name, _)| name.unraw().to_string());
        let tys = v.extensions.iter().map(|(_, ty)| ty);
        quote! {
            ::axum_contract::__private::variant_schema(
                &<Self as ::axum_contract::ProblemCatalog>::PROBLEM_TYPES[#index],
                ::std::vec![#((#keys, generator.subschema_for::<#tys>())),*],
            )
        }
    });

    Ok(quote! {
        impl ::axum_contract::ProblemCatalog for #name {
            const PROBLEM_TYPES: &'static [::axum_contract::ProblemType] = &[#(#types),*];
        }

        impl ::axum_contract::IntoProblem for #name {
            fn into_problem(self) -> ::axum_contract::ProblemDetails {
                let detail = ::std::string::ToString::to_string(&self);
                match self {
                    #(#arms)*
                }
            }
        }

        impl ::axum_contract::__private::axum::response::IntoResponse for #name {
            fn into_response(self) -> ::axum_contract::__private::axum::response::Response {
                ::axum_contract::__private::axum::response::IntoResponse::into_response(
                    ::axum_contract::IntoProblem::into_problem(self),
                )
            }
        }

        impl ::axum_contract::ContractOutput for #name {
            fn describe(
                spec: &mut ::axum_contract::OperationSpec,
                generator: &mut ::axum_contract::__private::schemars::SchemaGenerator,
            ) {
                spec.add_problems::<Self>(generator, ::std::option::Option::None);
            }
        }

        impl ::axum_contract::__private::schemars::JsonSchema for #name {
            fn schema_name() -> ::std::borrow::Cow<'static, str> {
                ::std::borrow::Cow::Borrowed(#name_str)
            }

            fn json_schema(
                generator: &mut ::axum_contract::__private::schemars::SchemaGenerator,
            ) -> ::axum_contract::__private::schemars::Schema {
                ::axum_contract::__private::one_of(&[#(#schemas),*])
            }
        }
    })
}

fn parse_variant(variant: &syn::Variant) -> Result<Variant> {
    let mut type_ref = None;
    let mut title = None;
    let mut status = None;
    let mut expose = false;
    let attr = variant
        .attrs
        .iter()
        .find(|attr| attr.path().is_ident("problem"))
        .ok_or_else(|| {
            Error::new_spanned(
                &variant.ident,
                "add #[problem(type = \"...\", status = ..., title = \"...\")]",
            )
        })?;
    attr.parse_nested_meta(|meta| {
        if meta.path.is_ident("type") {
            type_ref = Some(meta.value()?.parse::<LitStr>()?);
        } else if meta.path.is_ident("title") {
            title = Some(meta.value()?.parse::<LitStr>()?);
        } else if meta.path.is_ident("status") {
            let lit = meta.value()?.parse::<LitInt>()?;
            let code = lit.base10_parse::<u16>()?;
            if !(400..=599).contains(&code) {
                return Err(Error::new_spanned(&lit, "status must be 400-599"));
            }
            status = Some(LitInt::new(&code.to_string(), lit.span()));
        } else if meta.path.is_ident("expose") {
            expose = true;
        } else {
            return Err(meta.error("expected `type`, `status`, `title` or `expose`"));
        }
        Ok(())
    })?;
    let missing = |what: &str| Error::new_spanned(attr, format!("#[problem] needs `{what}`"));
    let type_ref = type_ref.ok_or_else(|| missing("type"))?;
    if type_ref.value().is_empty() {
        return Err(Error::new_spanned(&type_ref, "`type` must not be empty"));
    }
    if type_ref.value() == "about:blank" {
        return Err(Error::new_spanned(
            &type_ref,
            "`about:blank` names no problem type (RFC 9457 §4.2.1): give this variant its own `type`",
        ));
    }

    let mut extensions = Vec::new();
    if let Fields::Named(named) = &variant.fields {
        for field in &named.named {
            if let (Some(ident), false) = (&field.ident, is_skipped(field)?) {
                extensions.push((ident.clone(), field.ty.clone()));
            }
        }
    }

    Ok(Variant {
        ident: variant.ident.clone(),
        title: title.ok_or_else(|| missing("title"))?,
        status: status.ok_or_else(|| missing("status"))?,
        type_ref,
        expose,
        fields: variant.fields.clone(),
        extensions,
    })
}

fn is_skipped(field: &syn::Field) -> Result<bool> {
    let mut skipped = false;
    for attr in &field.attrs {
        let path = attr.path();
        if path.is_ident("source") || path.is_ident("from") {
            skipped = true;
        } else if path.is_ident("problem") {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("skip") {
                    skipped = true;
                    Ok(())
                } else {
                    Err(meta.error("expected `skip`"))
                }
            })?;
        }
    }
    Ok(skipped)
}
