//! Every name kaalang generates: labels and identifiers in the expansion,
//! logical names for wires, and the marker on an expanded item. Each but the
//! marker starts with `__kaalang_`, which no authored name needs, and its
//! leading `_` keeps rustc from reporting it unused. Hygiene hides bindings and
//! labels from authored code, but items and `macro_rules!` names resolve at the
//! call site: a helper or selector stays apart only by its prefix and where it
//! is declared. Labels that can nest carry their blocks' indices: a jump names
//! its own target, and rustc warns when one label shadows another.

use std::{collections::BTreeSet, fmt::Display};

use proc_macro2::{Ident, Span};
use syn::Lifetime;

use crate::JoinTarget;

const PREFIX: &str = "__kaalang_";

/// The attribute a `kaa` adds to the item it expands when another attribute
/// may be a second `kaa`, which then finds it. `kaalang-macros` exports a
/// macro of this name.
pub(crate) fn applied() -> Ident {
    Ident::new("__kaa_applied", Span::call_site())
}

/// The loop of the cycle at `index`, which its continues target, and its
/// exports when it has one output.
pub(crate) fn cycle_loop(index: usize, at: Span) -> Lifetime {
    label(format_args!("loop_{index}"), at)
}

/// The block around the body of the cycle at `index`. Nothing targets it:
/// inside a labeled block Rust rejects an unlabeled `break` or `continue`, so
/// one that a macro in the body expands to cannot leave the cycle.
pub(crate) fn cycle_body(index: usize, at: Span) -> Lifetime {
    label(format_args!("cycle_body_{index}"), at)
}

/// The result block that output `output` of the cycle at `index` leaves by,
/// when the cycle has several outputs.
pub(crate) fn cycle_exit(index: usize, output: usize) -> Lifetime {
    label(format_args!("exit_{index}_{output}"), Span::call_site())
}

/// The block that case `case` of the choice at `index` hands its value out of.
pub(crate) fn choice_case(index: usize, case: usize) -> Lifetime {
    label(format_args!("case_{index}_{case}"), Span::call_site())
}

/// The block of join `target`. A verified yield names its destination
/// directly, including enclosing joins.
pub(crate) fn join(target: JoinTarget) -> Lifetime {
    label(
        format_args!("join_{}_{}", target.block, target.join),
        Span::call_site(),
    )
}

/// The block the preparation leaves with the state of the stage that runs
/// first.
pub(crate) fn preparation() -> Lifetime {
    label("prepare", Span::call_site())
}

/// The loop that dispatches the stages.
pub(crate) fn dispatch() -> Lifetime {
    label("dispatch", Span::call_site())
}

/// The block around a stage's body, which nothing targets, so that, as with
/// `cycle_body`, a macro's `break` or `continue` cannot leave the dispatcher.
pub(crate) fn stage_body() -> Lifetime {
    label("stage_body", Span::call_site())
}

/// The storage of wire `index`, placed at `at`. Parameters bind under the same
/// hygiene before they move into wire storage, so it skips each spelling
/// `taken` holds.
pub(crate) fn wire(index: usize, at: Span, taken: impl Fn(&str) -> bool) -> Ident {
    let mut name = format!("{PREFIX}wire_{index}");
    while taken(&name) {
        name.push('_');
    }
    Ident::new(&name, Span::mixed_site().located_at(at))
}

/// The storage that replaces `storage` inside the stage at `index`, placed at
/// `at`.
pub(crate) fn stage_wire(index: usize, storage: &Ident, at: Span) -> Ident {
    ident(format_args!("stage_{index}_{storage}"), at)
}

/// The type gate of the gated wire `index`.
pub(crate) fn gate(index: usize) -> Ident {
    ident(format_args!("gate_{index}"), Span::call_site())
}

/// The helper that gives a gated wire's value the type of its gate.
pub(crate) fn same_type() -> Ident {
    ident("same_type", Span::call_site())
}

/// The selector that binds `storage` to an error unless a parameter providing
/// it remains.
pub(crate) fn missing(storage: &Ident) -> Ident {
    Ident::new(&format!("{storage}_missing"), Span::mixed_site())
}

/// The binding that carries the selected case value out of its arm.
pub(crate) fn case_value() -> Ident {
    ident("case_value", Span::call_site())
}

/// The helper whose call stands beside an arm that diverges, so the arm's
/// value keeps a type.
pub(crate) fn unreached() -> Ident {
    ident("unreached", Span::call_site())
}

/// The state the stage dispatcher matches.
pub(crate) fn state() -> Ident {
    ident("state", Span::call_site())
}

/// The value a transition of a `const` stage flow copies, placed at `at`.
pub(crate) fn entry_value(at: Span) -> Ident {
    ident("entry_value", at)
}

/// The helper that requires a transition value of a `const` stage flow to be
/// `Copy`.
pub(crate) fn copy_entry() -> Ident {
    ident("copy_entry", Span::call_site())
}

/// The selector that keeps a relationship's import unless a type parameter
/// shadows its target.
pub(crate) fn relationship() -> Ident {
    ident("relationship", Span::call_site())
}

/// The iterator a for cycle takes its items from.
pub(crate) fn iterator() -> Ident {
    ident("items", Span::call_site())
}

/// The binding that takes a for cycle's next item.
pub(crate) fn item() -> Ident {
    ident("item", Span::call_site())
}

/// A logical wire name from `stem` that no authored or synthetic wire in
/// `taken_names` has, placed at `span` and added to `taken_names`.
pub(crate) fn unnamed(stem: &str, span: Span, taken_names: &mut BTreeSet<Ident>) -> Ident {
    let mut name = format!("{PREFIX}unnamed_{stem}");
    loop {
        let ident = Ident::new(&name, span);
        if taken_names.insert(ident.clone()) {
            return ident;
        }
        name.push('_');
    }
}

/// A logical name for an output local to a cycle, or one that re-declares a
/// stage's entry, that no wire in `taken_names` has, placed at `at` and added
/// to `taken_names`; `serial` is the next number to try.
pub(crate) fn scoped(serial: &mut usize, at: Span, taken_names: &mut BTreeSet<Ident>) -> Ident {
    loop {
        let name = Ident::new(&format!("{PREFIX}scoped_{serial}"), at);
        *serial += 1;
        if taken_names.insert(name.clone()) {
            return name;
        }
    }
}

/// `'__kaalang_{name}` under the expansion's hygiene, placed at `at` for
/// diagnostics; `Span::call_site()` leaves it at the macro call.
fn label(name: impl Display, at: Span) -> Lifetime {
    Lifetime::new(
        &format!("'{PREFIX}{name}"),
        Span::mixed_site().located_at(at),
    )
}

/// `__kaalang_{name}` under the expansion's hygiene, placed as `label` places
/// a label.
fn ident(name: impl Display, at: Span) -> Ident {
    Ident::new(
        &format!("{PREFIX}{name}"),
        Span::mixed_site().located_at(at),
    )
}
