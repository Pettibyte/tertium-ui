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
    // Ask each field type for its descriptor so nested models use the same contract.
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

/// Declare a page's access policy, optional model, load hook, and actions.
/// Apply this to an inherent impl in the page's own module.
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
    route: Option<Type>,
    sign_in: bool,
    rust_seed: bool,
}

impl Parse for PageArgs {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let (mut access, mut model, mut route, mut sign_in) = (None, None, None, None);
        let mut rust_seed = false;
        while !input.is_empty() {
            let key: Ident = input.parse()?;
            input.parse::<Token![=]>()?;
            match key.to_string().as_str() {
                "access" if access.is_none() => access = Some(input.parse()?),
                "model" if model.is_none() => model = Some(input.parse()?),
                "route" if route.is_none() => route = Some(input.parse()?),
                "sign_in" if sign_in.is_none() => {
                    sign_in = Some(input.parse::<syn::LitBool>()?.value)
                }
                "seed" if !rust_seed => {
                    let source: Ident = input.parse()?;
                    if source != "rust" {
                        return Err(Error::new(source.span(), "expected `seed = rust`"));
                    }
                    rust_seed = true;
                }
                "access" | "model" | "seed" | "route" | "sign_in" => {
                    return Err(Error::new(key.span(), "duplicate page argument"));
                }
                _ => {
                    return Err(Error::new(
                        key.span(),
                        "expected `access`, `model`, `seed`, `route`, or `sign_in`",
                    ));
                }
            }
            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }
        // Require an explicit access policy. A model alone does not opt in to a Rust seed.
        let access =
            access.ok_or_else(|| Error::new(Span::call_site(), "page requires `access = ...`"))?;
        if rust_seed && model.is_none() {
            return Err(Error::new(
                Span::call_site(),
                "`seed = rust` requires `model = ...`",
            ));
        }
        Ok(Self {
            access,
            model,
            route,
            sign_in: sign_in.unwrap_or(false),
            rust_seed,
        })
    }
}

fn wire_name(name: &Ident) -> LitStr {
    LitStr::new(&name.unraw().to_string(), name.span())
}

struct Parameter<'a> {
    ident: &'a Ident,
    ty: &'a Type,
}

// Generated wrappers call associated functions and decode arguments by name.
// A receiver or a destructuring pattern does not fit this contract.
fn action_params(method: &ImplItemFn) -> Result<Vec<Parameter<'_>>> {
    let sig = &method.sig;
    if sig.unsafety.is_some() || sig.abi.is_some() || sig.variadic.is_some() {
        return Err(Error::new_spanned(
            sig,
            "page handlers must be safe Rust functions",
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
    let PageArgs {
        access,
        model,
        route,
        sign_in,
        rust_seed,
    } = args;
    let model_descriptor = match &model {
        Some(ty) => quote!(<#ty as ::tertium::PageModel>::descriptor()),
        None => quote!(::tertium::json!({})),
    };
    // Use the same seed helper for the compiler check and runtime startup.
    // The compiler reports seed errors against the source. Startup rejects an invalid seed.
    let (seed_contract, seed_session) = if rust_seed {
        let ty = model.as_ref().expect("seed argument checked");
        let seed = quote!(::tertium::__private::rust_seed::<#ty>());
        (
            quote! {
                match #seed {
                    Ok(value) => contract["seed"] = value,
                    Err(error) => contract["seedError"] = ::tertium::Value::String(error.to_string()),
                }
            },
            quote! {
                let seed = #seed.map_err(|_| ::tertium::SessionError::InvalidSeed)?;
                _session.set_seed(seed)?;
            },
        )
    } else {
        (Tokens::new(), Tokens::new())
    };
    let self_ty = &input.self_ty;
    // One pass keeps the compiler metadata and runtime wrappers in sync.
    // Load hooks go into startup code, not the list of screen actions.
    let mut actions = Vec::new();
    let mut handlers = Vec::new();
    let mut load_hooks = Vec::new();
    let mut access_hook = None;
    for item in &input.items {
        let ImplItem::Fn(method) = item else { continue };
        let params = action_params(method)?;
        let method_name = &method.sig.ident;
        let action = wire_name(method_name);
        // Copy the method's cfg gates to each generated use. A gated method must not
        // leave metadata or a wrapper behind in a build that omits it.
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
        let is_async = method.sig.asyncness.is_some();
        if method_name.unraw() == "access" {
            if is_async
                || !cfg.is_empty()
                || access_hook.is_some()
                || params.len() != usize::from(route.is_some())
            {
                return Err(Error::new_spanned(
                    &method.sig,
                    "access must be an unconditional synchronous function taking the declared route type, if any",
                ));
            }
            let arg = route.as_ref().map(|ty| quote!(<#ty as ::core::convert::TryFrom<&::tertium::Route>>::try_from(_route)?));
            access_hook = Some(quote!(<#self_ty>::#method_name(#arg)));
            continue;
        }
        // A synchronous JSON-seeded declaration named `load` remains an action.
        let is_load = method_name.unraw() == "load" && (is_async || rust_seed);
        if is_load && (!is_async || !(params.len() == 1 || params.len() == 2 && route.is_some())) {
            return Err(Error::new_spanned(
                &method.sig,
                "load must take an owned ActionContext and may also take the declared route type",
            ));
        }
        // The runtime supplies the context. Only the remaining arguments come from A2UI.
        // The generated call lets Rust check that the context uses the declared model.
        let (params, context) = if is_async {
            let model = model.as_ref().ok_or_else(|| {
                Error::new_spanned(&method.sig, "async page handlers require `model = ...`")
            })?;
            let (ctx, payload) = params.split_first().ok_or_else(|| {
                Error::new_spanned(
                    &method.sig,
                    "async page actions need an owned ActionContext<Model> first",
                )
            })?;
            if matches!(ctx.ty, Type::Reference(_) | Type::ImplTrait(_)) {
                return Err(Error::new_spanned(
                    ctx.ty,
                    "expected an owned ActionContext<Model>",
                ));
            }
            (payload, Some(quote!(::tertium::ActionContext::<#model>)))
        } else {
            (params.as_slice(), None)
        };
        // Skip action generation so a screen cannot dispatch the load hook.
        if is_load {
            let (capture, arg) = if params.is_empty() {
                (None, None)
            } else {
                let ty = route
                    .as_ref()
                    .expect("typed load requires a route declaration");
                (
                    Some(quote! {
                        let args = <#ty as ::core::convert::TryFrom<&::tertium::Route>>::try_from(
                            _route.ok_or(::tertium::SessionError::InvalidRoute)?
                        )?;
                    }),
                    Some(quote!(, args.clone())),
                )
            };
            load_hooks.push(quote! {
                #(#cfg)*
                {
                    #capture
                    _session.register_load(move |ctx| {
                        ::std::boxed::Box::pin(<#self_ty>::#method_name(#context::__from_page(ctx) #arg))
                    })?;
                }
            });
            continue;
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
        // Both wrapper paths decode the same payload. Only the async path gets a
        // page context and returns a future for the runtime to poll.
        let register = if let Some(context) = context {
            quote! {
                _session.register_async::<::tertium::__private::NamedPayload<__TertiumPayload>>(
                    _action,
                    _source,
                    |ctx, ::tertium::__private::NamedPayload(_payload)| {
                        ::std::boxed::Box::pin(<#self_ty>::#method_name(#context::__from_page(ctx), #(#call_args),*))
                    },
                )
            }
        } else {
            quote! {
                _session.register::<::tertium::__private::NamedPayload<__TertiumPayload>>(
                    _action,
                    _source,
                    |::tertium::__private::NamedPayload(_payload)| -> ::tertium::Updates {
                        <#self_ty>::#method_name(#(#call_args),*)
                    },
                )
            }
        };
        // Keep descriptors, named fields, and call order tied to one parameter list.
        handlers.push(quote! {
            #(#cfg)*
            #action => {
                #[derive(::tertium::serde::Deserialize)]
                #[serde(crate = "::tertium::serde", deny_unknown_fields)]
                struct __TertiumPayload { #(#fields),* }
                #register
            }
        });
    }
    let has_access_hook = access_hook.is_some();
    let access_hook = access_hook.unwrap_or_else(|| quote!(::tertium::AccessDecision::Allow));
    Ok(quote! {
        #input

        pub(crate) const __TERTIUM_SIGN_IN: bool = #sign_in;
        pub(crate) const __TERTIUM_ACCESS: ::tertium::PageAccess = #access;
        const _: () = {
            match __TERTIUM_ACCESS {
                ::tertium::PageAccess::Authenticated => {
                    assert!(!__TERTIUM_SIGN_IN, "a sign-in page must be public");
                    assert!(#has_access_hook, "an authenticated page needs an access hook");
                }
                ::tertium::PageAccess::Public => {
                    assert!(!#has_access_hook, "a public page cannot declare an access hook");
                }
            }
        };

        /// Check this destination without creating its page model.
        pub(crate) fn __tertium_access(_route: &::tertium::Route)
            -> ::core::result::Result<::tertium::AccessDecision, ::tertium::SessionError>
        {
            ::core::result::Result::Ok(#access_hook)
        }

        /// Return the page contract for the Tertium compiler.
        pub(crate) fn __tertium_contract() -> ::tertium::Value {
            let access = match __TERTIUM_ACCESS {
                ::tertium::PageAccess::Public => "public",
                ::tertium::PageAccess::Authenticated => "authenticated",
            };
            let model = #model_descriptor;
            #[allow(unused_mut)]
            let mut actions = ::tertium::Map::new();
            #(#actions)*
            #[allow(unused_mut)]
            let mut contract = ::tertium::json!({
                "access": access, "signIn": __TERTIUM_SIGN_IN, "accessHook": #has_access_hook,
                "model": model, "actions": ::tertium::Value::Object(actions)
            });
            #seed_contract
            contract
        }

        /// Configure the page seed and load hook before the initial view attaches.
        pub(crate) fn __tertium_configure(
            _session: &mut ::tertium::TertiumAppSession,
        ) -> ::core::result::Result<(), ::tertium::SessionError> {
            __tertium_configure_page(_session, ::core::option::Option::None)
        }

        /// Configure the page seed, load hook, and checked action sources for a destination.
        pub(crate) fn __tertium_configure_route(
            _session: &mut ::tertium::TertiumAppSession,
            _sources: &[(&'static str, &'static str)],
            _route: &::tertium::Route,
        ) -> ::core::result::Result<(), ::tertium::SessionError> {
            __tertium_configure_page(_session, ::core::option::Option::Some(_route))?;
            for &(_action, _source) in _sources {
                __tertium_register(_session, _action, _source)?;
            }
            ::core::result::Result::Ok(())
        }

        fn __tertium_configure_page(
            _session: &mut ::tertium::TertiumAppSession,
            _route: ::core::option::Option<&::tertium::Route>,
        ) -> ::core::result::Result<(), ::tertium::SessionError> {
            #seed_session
            #(#load_hooks)*
            ::core::result::Result::Ok(())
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
