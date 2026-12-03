//! Generate a compiler contract and typed session registration from the same
//! Rust declarations. The macros do not read screen files or run app code.

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as Tokens};
use quote::quote;
use syn::{
    Data, DeriveInput, Error, Expr, Fields, FnArg, Ident, ImplItem, ImplItemFn, ItemImpl, LitStr,
    Pat, Result, Token, Type, ext::IdentExt, parse::Parse, parse::ParseStream, parse_macro_input,
};

/// Describe a struct with named fields without constructing a model instance.
#[proc_macro_derive(PageModel)]
pub fn derive_page_model(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand_model(input)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

fn expand_model(input: DeriveInput) -> Result<Tokens> {
    let Data::Struct(data) = input.data else {
        return Err(Error::new_spanned(
            input.ident,
            "PageModel needs a struct with named fields",
        ));
    };
    let Fields::Named(fields) = data.fields else {
        return Err(Error::new_spanned(
            input.ident,
            "PageModel needs a struct with named fields",
        ));
    };
    let name = input.ident;
    let mut generics = input.generics;
    let descriptors = fields.named.iter().map(|field| {
        let key = wire_name(field.ident.as_ref().expect("named field"));
        let ty = &field.ty;
        quote!(#key: <#ty as ::tertium::PageModel>::descriptor())
    });
    // Only generic input needs generated bounds. Concrete types get a direct
    // diagnostic at the descriptor call when they lack a PageModel impl.
    if !generics.params.is_empty() {
        for field in &fields.named {
            let ty = &field.ty;
            generics
                .make_where_clause()
                .predicates
                .push(syn::parse_quote!(#ty: ::tertium::PageModel));
        }
    }
    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();
    Ok(quote! {
        impl #impl_generics ::tertium::PageModel for #name #ty_generics #where_clause {
            fn descriptor() -> ::tertium::Value {
                ::tertium::json!({ #(#descriptors),* })
            }
        }
    })
}

/// Declare the access policy, optional model, and synchronous actions of one
/// page. Apply this to an inherent impl in the page's own module.
#[proc_macro_attribute]
pub fn page(args: TokenStream, input: TokenStream) -> TokenStream {
    let args = parse_macro_input!(args as PageArgs);
    let input = parse_macro_input!(input as ItemImpl);
    expand_page(args, input)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

struct PageArgs {
    access: Expr,
    model: Option<Type>,
}

impl Parse for PageArgs {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let (mut access, mut model) = (None, None);
        while !input.is_empty() {
            let key: Ident = input.parse()?;
            input.parse::<Token![=]>()?;
            match key.to_string().as_str() {
                "access" if access.is_none() => access = Some(input.parse()?),
                "model" if model.is_none() => model = Some(input.parse()?),
                "access" | "model" => {
                    return Err(Error::new(key.span(), "duplicate page argument"));
                }
                _ => return Err(Error::new(key.span(), "expected `access` or `model`")),
            }
            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }
        let access =
            access.ok_or_else(|| Error::new(Span::call_site(), "page requires `access = ...`"))?;
        Ok(Self { access, model })
    }
}

fn wire_name(name: &Ident) -> LitStr {
    LitStr::new(&name.unraw().to_string(), name.span())
}

struct Parameter<'a> {
    ident: &'a Ident,
    ty: &'a Type,
}

fn action_params(method: &ImplItemFn) -> Result<Vec<Parameter<'_>>> {
    let sig = &method.sig;
    if sig.asyncness.is_some()
        || sig.unsafety.is_some()
        || sig.abi.is_some()
        || sig.variadic.is_some()
    {
        return Err(Error::new_spanned(
            sig,
            "page actions must be safe, synchronous Rust functions",
        ));
    }
    if !sig.generics.params.is_empty() {
        return Err(Error::new_spanned(
            sig,
            "page actions cannot declare generic parameters",
        ));
    }
    sig.inputs
        .iter()
        .map(|arg| {
            let FnArg::Typed(arg) = arg else {
                return Err(Error::new_spanned(
                    arg,
                    "page actions cannot take a `self` receiver",
                ));
            };
            if !arg.attrs.is_empty() {
                return Err(Error::new_spanned(
                    arg,
                    "page action parameters cannot have attributes",
                ));
            }
            match arg.pat.as_ref() {
                Pat::Ident(pat) if pat.by_ref.is_none() && pat.subpat.is_none() => Ok(Parameter {
                    ident: &pat.ident,
                    ty: &arg.ty,
                }),
                _ => Err(Error::new_spanned(
                    &arg.pat,
                    "page actions need a name for each parameter",
                )),
            }
        })
        .collect()
}

fn expand_page(args: PageArgs, input: ItemImpl) -> Result<Tokens> {
    if input.trait_.is_some() || !input.generics.params.is_empty() {
        return Err(Error::new_spanned(
            &input.self_ty,
            "page requires a non-generic inherent impl",
        ));
    }
    let PageArgs { access, model } = args;
    let model = match model {
        Some(ty) => quote!(<#ty as ::tertium::PageModel>::descriptor()),
        None => quote!(::tertium::json!({})),
    };
    let self_ty = &input.self_ty;
    let mut actions = Vec::new();
    let mut handlers = Vec::new();
    for item in &input.items {
        let ImplItem::Fn(method) = item else { continue };
        let params = action_params(method)?;
        let method_name = &method.sig.ident;
        let action = wire_name(method_name);
        let cfg: Vec<_> = method
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident("cfg"))
            .collect();
        if let Some(attr) = method
            .attrs
            .iter()
            .find(|attr| attr.path().is_ident("cfg_attr"))
        {
            return Err(Error::new_spanned(
                attr,
                "page actions support `cfg`, not `cfg_attr`",
            ));
        }
        let descriptors = params.iter().map(|Parameter { ident, ty }| {
            let name = wire_name(ident);
            quote!(#name: <#ty as ::tertium::PageModel>::descriptor())
        });
        actions.push(quote! {
            #(#cfg)*
            actions.insert(#action.into(), ::tertium::json!({ #(#descriptors),* }));
        });
        let fields = params
            .iter()
            .map(|Parameter { ident, ty }| quote!(#ident: #ty));
        let call_args = params
            .iter()
            .map(|Parameter { ident, .. }| quote!(_payload.#ident));
        // A single ordered parameter list defines the descriptor, named fields,
        // and positional Rust call. JSON object order has no effect on the call.
        handlers.push(quote! {
            #(#cfg)*
            #action => {
                let handle = <#self_ty>::#method_name;
                {
                    #[derive(::tertium::serde::Deserialize)]
                    #[serde(crate = "::tertium::serde", deny_unknown_fields)]
                    struct __TertiumPayload { #(#fields),* }
                    _session.register::<::tertium::__private::NamedPayload<__TertiumPayload>>(
                        _action,
                        _source,
                        move |::tertium::__private::NamedPayload(_payload)| -> ::tertium::Updates {
                            handle(#(#call_args),*)
                        },
                    )
                }
            }
        });
    }
    Ok(quote! {
        #input

        /// Return the page contract for the Tertium compiler.
        pub(crate) fn __tertium_contract() -> ::tertium::Value {
            let access: ::tertium::PageAccess = #access;
            let access = match access {
                ::tertium::PageAccess::Public => "public",
                ::tertium::PageAccess::Authenticated => "authenticated",
            };
            let model = #model;
            #[allow(unused_mut)]
            let mut actions = ::tertium::Map::new();
            #(#actions)*
            ::tertium::json!({ "access": access, "model": model, "actions": ::tertium::Value::Object(actions) })
        }

        /// Register one action for a compiler-checked source component.
        pub(crate) fn __tertium_register(
            _session: &mut ::tertium::TertiumAppSession,
            _action: &'static str,
            _source: &'static str,
        ) -> ::core::result::Result<(), ::tertium::SessionError> {
            match _action {
                #(#handlers)*
                _ => ::core::result::Result::Err(::tertium::SessionError::UnknownAction),
            }
        }
    })
}
