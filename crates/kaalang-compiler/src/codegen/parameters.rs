//! The parameter bindings a lowered flow opens with: every named parameter the
//! flow reads moved into its hygienic wire, with authored parameter bindings
//! hidden.

use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::quote;
use syn::{Attribute, Error, FnArg, Ident, ItemFn, Pat, PatIdent, ext::IdentExt};

use super::Bindings;
use crate::{Analysis, conditional, parse, resolve::UNKNOWN_INPUT};

/// A wildcard parameter provides no wire. The receiver is its own wire: Rust
/// forbids rebinding `self`, and no other spelling can reach it. A binding
/// stands under its parameter's `cfg`, and a captured wire that every
/// parameter providing it may leave out is an error where none remains.
pub(crate) fn emit(
    function: &mut ItemFn,
    analysis: &Analysis,
    bindings: &Bindings,
    scope: Span,
) -> TokenStream2 {
    let mut wires = TokenStream2::new();
    // Each wire with the guards of the parameters providing it, or none once
    // one of them is unconditional.
    let mut provided: Vec<(Ident, Option<Vec<Vec<Attribute>>>)> = Vec::new();
    for argument in &mut function.sig.inputs {
        if !parse::is_flow_input(argument) {
            continue;
        }
        // A parameter the flow is read without was rejected under its own `cfg`.
        let Ok(name) = parse::flow_input(argument) else {
            continue;
        };
        let guards = conditional::guards(argument);
        let FnArg::Typed(argument) = argument else {
            continue;
        };
        let Pat::Ident(parameter) = argument.pat.as_mut() else {
            unreachable!("a flow input is a simple binding")
        };
        // Preserve signature spelling and source lints while keeping
        // the binding out of authored computational bodies.
        parameter
            .ident
            .set_span(scope.located_at(parameter.ident.span()));
        // A parameter the flow is read without stays hidden, and provides no wire.
        if !analysis.flow.flow_inputs.contains(&name) {
            continue;
        }
        let binding = wire(parameter, bindings);
        wires.extend(quote!(#(#guards)* #binding));
        let guarded = (!guards.is_empty()).then_some(guards);
        match provided.iter_mut().find(|(wire, _)| *wire == name) {
            Some((_, providers)) => match (providers.as_mut(), guarded) {
                (Some(providers), Some(guards)) => providers.push(guards),
                _ => *providers = None,
            },
            None => provided.push((name, guarded.map(|guards| vec![guards]))),
        }
    }
    if provided.iter().all(|(_, providers)| providers.is_none()) {
        return wires;
    }
    let captures = conditional::first_captures(analysis);
    let missing = provided.iter().filter_map(|(name, providers)| {
        let (providers, capture) = (providers.as_ref()?, captures.get(name)?);
        let wire = bindings.wire(name);
        let error = Error::new(*capture, UNKNOWN_INPUT).into_compile_error();
        let selector = Ident::new(&format!("{wire}_missing"), Span::mixed_site());
        // The wire is an error unless a parameter providing it remains. It
        // binds ahead of the parameters' own bindings, which shadow it.
        Some(conditional::select(
            &selector,
            &quote!(let #wire = #error;),
            &TokenStream2::new(),
            providers.iter().cloned(),
        ))
    });
    quote!(#(#missing)* #wires)
}

fn wire(parameter: &PatIdent, bindings: &Bindings) -> TokenStream2 {
    let ident = &parameter.ident;
    let name = ident.unraw();
    let wire = bindings.wire(&name);
    let mutable = parameter
        .mutability
        .as_ref()
        .and(bindings.mutability(&name));
    // An authored `mut` a later block spends on a mutable capture is never
    // exercised on the parameter itself, so touch it where the author wrote it.
    let value = if parameter.mutability.is_some() && bindings.mutability(&name).is_some() {
        quote!({ let _ = &mut #ident; #ident })
    } else {
        quote!(#ident)
    };

    quote!(let #mutable #wire = #value;)
}
