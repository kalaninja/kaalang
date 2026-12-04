//! Runs the body in a native loop against the outer storage and captures its
//! result. A loop cycle's gate binds nothing; a for cycle's header captures
//! bind only while its iterator is built.

use proc_macro2::TokenStream;
use quote::{ToTokens, quote_spanned};

use super::{Bindings, input_bindings};
use crate::{Branch, ExecutionPlan, Flow, Join, names};

pub(super) fn emit(
    flow: &Flow,
    bindings: &Bindings,
    index: usize,
    body: &ExecutionPlan,
    branches: &[Branch],
    joins: &[Join],
) -> TokenStream {
    let block = &flow.blocks[index];
    let body = super::flow(flow, body, bindings);
    let loop_label = names::cycle_loop(index, block.span);
    let body_label = names::cycle_body(index, block.span);
    let mut looped = quote_spanned! {block.span=>
        #loop_label: loop { #body_label: { #body } }
    };
    if let Some(iteration) = &block.iteration {
        let iterator = names::iterator();
        let captures = input_bindings(&block.inputs, bindings);
        let mut items = iteration.items.to_token_stream();
        if !captures.is_empty() {
            items = quote_spanned!(block.span=> { #captures #items });
        }
        // A match preserves the scrutinee's temporaries throughout the loop.
        looped = quote_spanned! {block.span=>
            match ::core::iter::IntoIterator::into_iter(#items) {
                mut #iterator => { #looped },
            }
        };
    }
    if block.branch_count() > 0 {
        // Several outputs each leave through their own labeled result block,
        // like the cases of a choice.
        let labels = (0..block.outputs.len())
            .map(|output| names::cycle_exit(index, output))
            .collect::<Vec<_>>();
        let dispatch = super::exits(flow, bindings, index, &labels, branches, looped);
        return super::join::emit(flow, bindings, index, joins, dispatch);
    }
    // A declared output binds the whole value; `(found,)` is `found`.
    let pattern = bindings.pattern(block.output_span, &block.outputs);
    let gates = block.outputs.iter().map(|output| bindings.gate(output));
    let next = branches
        .first()
        .map(|branch| super::flow(flow, branch, bindings));
    quote_spanned! {block.span=>
        let #pattern = { #looped };
        #(#gates)*
        #next
    }
}
