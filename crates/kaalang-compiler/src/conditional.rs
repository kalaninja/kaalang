//! A parameter under `cfg` is read as present unless the flow holds only
//! without it, and what the expansion emits for it stands under the same
//! `cfg`: rustc decides which parameters remain, and the procedural macro,
//! which runs for the host, never has to.

use std::{borrow::Cow, collections::HashMap};

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Attribute, FnArg, Ident, ItemFn, Result};

use crate::{
    configure::cfg_attributes,
    model::{Analysis, Flow},
    parse,
};

/// The `cfg` guards of a function parameter.
pub(crate) fn guards(argument: &FnArg) -> Vec<Attribute> {
    cfg_attributes(match argument {
        FnArg::Receiver(receiver) => &receiver.attrs,
        FnArg::Typed(parameter) => &parameter.attrs,
    })
}

/// Expands to `chosen` where the guards of one of `guards` hold, otherwise to
/// `fallback`. A macro is defined for the fallback and redefined under each
/// guard list, so rustc evaluates the guards as written, however nested, and
/// expands only one of the two. Both reach the macro as arguments, which keep
/// their spans: a diagnostic in them names no macro of ours.
pub(crate) fn select(
    name: &Ident,
    fallback: &TokenStream,
    chosen: &TokenStream,
    guards: impl IntoIterator<Item = Vec<Attribute>>,
) -> TokenStream {
    let pattern = quote!(({ $($fallback:tt)* } { $($chosen:tt)* }));
    let overrides = guards
        .into_iter()
        .map(|guards| quote!(#(#guards)* macro_rules! #name { #pattern => { $($chosen)* }; }));
    quote! {
        macro_rules! #name { #pattern => { $($fallback)* }; }
        #(#overrides)*
        #name!({ #fallback } { #chosen });
    }
}

/// The analysis of `function`, read without the parameters under `cfg` the
/// flow holds only without, and their errors, each under its parameter's
/// guards: a pattern a flow does not accept, a name a block produces, and a
/// name no block captures. A flow that fails with every parameter is read again
/// without all such names, and each name's error is the one the flow fails with
/// when only that name returns.
pub(crate) fn analyze(function: &ItemFn) -> Result<(Analysis, TokenStream)> {
    let guarded = |argument: &FnArg| {
        let guards = guards(argument);
        (!guards.is_empty() && parse::is_flow_input(argument))
            .then(|| (guards, parse::flow_input(argument)))
    };
    let mut errors = TokenStream::new();
    for argument in &function.sig.inputs {
        if let Some((guards, Err(error))) = guarded(argument) {
            let error = error.into_compile_error();
            errors.extend(quote!(#(#guards)* #error));
        }
    }
    let read = if errors.is_empty() {
        Cow::Borrowed(function)
    } else {
        Cow::Owned(without(function, |argument| {
            matches!(guarded(argument), Some((_, Err(_))))
        }))
    };
    let error = match crate::analyze(&read) {
        Ok(analysis) => return Ok((analysis, errors)),
        Err(error) => error,
    };
    // A body may name a parameter under `cfg` it does not capture, which
    // fails the parse with that parameter; the receiver stays for `self`.
    let (produced, captured) = wires(&without(&read, |argument| {
        matches!(argument, FnArg::Typed(_)) && guarded(argument).is_some()
    }));
    let left_out = |argument: &FnArg| match guarded(argument) {
        Some((_, Ok(name))) if produced.contains(&name) || !captured.contains(&name) => Some(name),
        _ => None,
    };
    let mut names: Vec<Ident> = Vec::new();
    for name in read.sig.inputs.iter().filter_map(left_out) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if names.is_empty() {
        return Err(error);
    }
    // Failing without them too, the flow's error is not theirs.
    let analysis = crate::analyze(&without(&read, |argument| left_out(argument).is_some()))?;
    for name in &names {
        let returned = without(&read, |argument| {
            left_out(argument).is_some_and(|other| other != *name)
        });
        // The flow holds with a name no block captures that begins with `_`.
        let Err(error) = crate::analyze(&returned) else {
            continue;
        };
        let error = error.into_compile_error();
        for argument in &read.sig.inputs {
            if left_out(argument).as_ref() == Some(name) {
                let guards = guards(argument);
                errors.extend(quote!(#(#guards)* #error));
            }
        }
    }
    Ok((analysis, errors))
}

/// `function` without the parameters it `leaves`.
fn without(function: &ItemFn, leaves: impl Fn(&FnArg) -> bool) -> ItemFn {
    let mut read = function.clone();
    read.sig.inputs = std::mem::take(&mut read.sig.inputs)
        .into_iter()
        .filter(|argument| !leaves(argument))
        .collect();
    read
}

/// The names the blocks of `function` produce and those they capture, none
/// when it does not parse. A stage captures its entry.
fn wires(function: &ItemFn) -> (Vec<Ident>, Vec<Ident>) {
    let mut captured = Vec::new();
    let flows: Vec<Flow> = match parse::staged(function) {
        Ok(Some(staged)) => {
            captured.extend(staged.stages.iter().map(|stage| stage.entry.clone()));
            std::iter::once(staged.preparation)
                .chain(staged.stages.into_iter().map(|stage| stage.flow))
                .collect()
        }
        Ok(None) => parse::flow(function).into_iter().collect(),
        Err(_) => return (Vec::new(), Vec::new()),
    };
    let blocks = flows.iter().flat_map(|flow| &flow.blocks);
    captured.extend(
        blocks
            .clone()
            .flat_map(|block| &block.inputs)
            .map(|input| input.ident.clone()),
    );
    (
        blocks.flat_map(|block| &block.outputs).cloned().collect(),
        captured,
    )
}

/// Where a block of the flow or of its stages first captures each wire.
pub(crate) fn first_captures(analysis: &Analysis) -> HashMap<Ident, Span> {
    fn visit(analysis: &Analysis, captures: &mut HashMap<Ident, Span>) {
        for input in analysis
            .flow
            .blocks
            .iter()
            .flat_map(|block| &block.inputs)
            .filter(|input| !input.derived)
        {
            captures
                .entry(input.ident.clone())
                .or_insert_with(|| input.ident.span());
        }
        for stage in &analysis.stages {
            visit(&stage.analysis, captures);
        }
    }
    let mut captures = HashMap::new();
    visit(analysis, &mut captures);
    captures
}
