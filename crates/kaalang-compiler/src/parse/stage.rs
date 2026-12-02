//! Parses preparation and root stage declarations without unfolding their visits.

use std::collections::{BTreeMap, BTreeSet};

use proc_macro2::{Ident, Span};
use syn::{Error, Expr, FnArg, ItemFn, Pat, Result, Stmt, ext::IdentExt, spanned::Spanned};

use super::{
    block_closure, block_outputs, block_statement, body_captures, description, end, flow_inputs,
    forward, statements, ungrouped,
};
use crate::{
    BlockKind,
    model::{Block, Flow, FlowKind},
};

pub(crate) struct ParsedStaged {
    pub(crate) preparation: Flow,
    pub(crate) stages: Vec<ParsedStage>,
}

pub(crate) struct ParsedStage {
    pub(crate) description: String,
    pub(crate) entry: Ident,
    pub(crate) entry_alias: Ident,
    pub(crate) outputs: Vec<Ident>,
    pub(crate) flow: Flow,
    pub(crate) span: Span,
}

pub(super) fn is_stage(statement: &Stmt) -> bool {
    attributes(statement)
        .is_some_and(|attrs| attrs.iter().any(|attr| super::is_annotation(attr, "stage")))
}

fn attributes(statement: &Stmt) -> Option<&[syn::Attribute]> {
    match statement {
        Stmt::Local(local) => Some(&local.attrs),
        Stmt::Expr(Expr::Closure(closure), _) => Some(&closure.attrs),
        Stmt::Expr(Expr::Block(block), _) => Some(&block.attrs),
        Stmt::Expr(Expr::Group(group), _) => Some(&group.attrs),
        _ => None,
    }
}

/// Splits a staged function before any executable sequence is resolved.
#[allow(clippy::too_many_lines)] // One pass splits preparation, resolves headers, and builds local bodies.
pub(crate) fn staged(function: &ItemFn) -> Result<Option<ParsedStaged>> {
    let Some(first) = function.block.stmts.iter().position(is_stage) else {
        return Ok(None);
    };
    let mut declared = Vec::new();
    let mut targets = BTreeMap::new();
    let mut descriptions = BTreeSet::new();
    for statement in &function.block.stmts[first..] {
        if !is_stage(statement) {
            return Err(Error::new_spanned(
                statement,
                "only stage declarations may follow the first kaalang stage",
            ));
        }
        let stage = declaration(statement)?;
        let entry = stage.entry.unraw().to_string();
        if targets.insert(entry, declared.len()).is_some() {
            return Err(Error::new(
                stage.entry.span(),
                "duplicate kaalang stage entry",
            ));
        }
        if !descriptions.insert(stage.description.clone()) {
            return Err(Error::new(
                stage.span,
                "duplicate kaalang stage description",
            ));
        }
        declared.push(stage);
    }

    let mut names = super::names(function);
    let mut preparation = Vec::new();
    statements(
        &function.block.stmts[..first],
        None,
        &mut preparation,
        &mut names,
    )?;
    let empty_preparation = preparation.is_empty();
    if let Some(block) = preparation
        .iter()
        .find(|block| block.kind == BlockKind::Return)
    {
        return Err(Error::new(
            block.span,
            "a staged kaalang flow returns only from its terminal stage",
        ));
    }
    let parameters = flow_inputs(function)?;
    let direct = parameters
        .iter()
        .cloned()
        .chain(
            preparation
                .iter()
                .filter(|block| block.parent.is_none())
                .flat_map(|block| {
                    block
                        .outputs
                        .iter()
                        .enumerate()
                        .filter(|(output, _)| !block.unnamed_outputs.contains(output))
                        .map(|(_, wire)| wire.clone())
                }),
        )
        .collect::<BTreeSet<_>>();
    let common = direct
        .iter()
        .filter(|name| !targets.contains_key(&name.unraw().to_string()))
        .cloned()
        .collect::<Vec<_>>();
    for (target, stage) in declared.iter().enumerate() {
        if direct.contains(&stage.entry) {
            let alias = preparation
                .iter()
                .rev()
                .filter(|block| block.parent.is_none())
                .find_map(|block| {
                    block
                        .outputs
                        .iter()
                        .position(|name| name == &stage.entry)
                        .map(|position| block.output_binding(position).ident.clone())
                })
                .or_else(|| {
                    function
                        .sig
                        .inputs
                        .iter()
                        .find_map(|argument| match argument {
                            FnArg::Typed(argument) => match argument.pat.as_ref() {
                                Pat::Ident(binding) if binding.ident.unraw() == stage.entry => {
                                    Some(binding.ident.clone())
                                }
                                _ => None,
                            },
                            FnArg::Receiver(_) => None,
                        })
                })
                .unwrap_or_else(|| stage.entry.clone());
            preparation.push(transition(&alias, target));
        }
    }
    preparation.push(end::block(function));
    let preparation = Flow {
        flow_inputs: parameters,
        blocks: preparation,
        kind: FlowKind::Preparation,
    };
    body_captures(&preparation, function)?;

    let mut returns = 0;
    let mut stages = Vec::new();
    for declaration in declared {
        for output in &declaration.outputs {
            if !targets.contains_key(&output.unraw().to_string()) {
                return Err(Error::new(
                    output.span(),
                    format!("kaalang stage output `{output}` has no matching stage entry"),
                ));
            }
        }
        let mut blocks = Vec::new();
        statements(&declaration.statements, None, &mut blocks, &mut names)?;
        let authored_returns = blocks
            .iter()
            .filter(|block| block.kind == BlockKind::Return)
            .count();
        returns += authored_returns;
        if returns > 1 || authored_returns > 1 {
            return Err(Error::new(
                declaration.span,
                "a staged kaalang flow may declare at most one structural `return`",
            ));
        }
        if authored_returns > 0 && !declaration.outputs.is_empty() {
            return Err(Error::new(
                declaration.span,
                "a terminal kaalang stage declares no transition outputs",
            ));
        }
        if authored_returns > 0 && stages.len() + 1 != targets.len() {
            return Err(Error::new(
                declaration.span,
                "a terminal kaalang stage must be declared last",
            ));
        }
        if authored_returns == 0 {
            for (output, name) in declaration.outputs.iter().enumerate() {
                if !blocks
                    .iter()
                    .any(|block| block.parent.is_none() && block.outputs.contains(name))
                {
                    return Err(Error::new(
                        name.span(),
                        format!(
                            "a declared kaalang stage output needs a producer named `{name}` in its body"
                        ),
                    ));
                }
                let target = targets[&name.unraw().to_string()];
                blocks.push(transition(&declaration.output_bindings[output], target));
            }
        }
        blocks.push(end::block(function));
        let mut inputs = common.clone();
        inputs.push(declaration.entry.clone());
        let flow = Flow {
            flow_inputs: inputs,
            blocks,
            kind: FlowKind::Stage {
                entry: declaration.entry.clone(),
                self_output: declaration.outputs.contains(&declaration.entry),
            },
        };
        body_captures(&flow, function)?;
        stages.push(ParsedStage {
            description: declaration.description,
            entry: declaration.entry,
            entry_alias: declaration.entry_alias,
            outputs: declaration.outputs,
            flow,
            span: declaration.span,
        });
    }
    if empty_preparation && stages.len() == 1 && stages[0].outputs.is_empty() {
        return Err(Error::new(
            stages[0].span,
            "a sole kaalang stage with no preparation or transitions must be an ordinary flow",
        ));
    }
    if empty_preparation
        && let Some(stage) = stages
            .iter()
            .skip(1)
            .find(|stage| preparation.flow_inputs.contains(&stage.entry))
    {
        return Err(Error::new(
            stage.entry.span(),
            "a kaalang flow without preparation must enter its first declared stage",
        ));
    }
    Ok(Some(ParsedStaged {
        preparation,
        stages,
    }))
}

struct Declaration {
    description: String,
    entry: Ident,
    entry_alias: Ident,
    outputs: Vec<Ident>,
    output_bindings: Vec<Ident>,
    statements: Vec<Stmt>,
    span: Span,
}

#[allow(clippy::too_many_lines)] // Keeps the header's syntax checks beside its parsed fields.
fn declaration(statement: &Stmt) -> Result<Declaration> {
    let (attrs, pattern, closure) = block_statement(statement)?;
    // `is_stage` found a `#[kaa::stage]` among these, so a sole kind is that one.
    let mut kinds = attrs.iter().filter(|attr| !attr.path().is_ident("doc"));
    let (Some(kind), None) = (kinds.next(), kinds.next()) else {
        return Err(Error::new_spanned(
            statement,
            "a kaalang stage declares exactly one kind",
        ));
    };
    let description = description(kind, "kaalang stage")?;
    let Some(closure) = closure else {
        return Err(Error::new_spanned(
            statement,
            "a kaalang stage requires a header and braced body",
        ));
    };
    let original = match statement {
        Stmt::Local(local) => local.init.as_ref().map(|init| ungrouped(&init.expr)),
        Stmt::Expr(Expr::Group(group), _) => Some(ungrouped(&group.expr)),
        Stmt::Expr(expression, _) => Some(expression),
        _ => None,
    };
    if !matches!(original, Some(Expr::Closure(_)))
        || !matches!(ungrouped(&closure.body), Expr::Block(_))
    {
        return Err(Error::new_spanned(
            statement,
            "a kaalang stage requires a header and braced body",
        ));
    }
    let (inputs, body) = block_closure(&closure)?;
    let [entry] = inputs.as_slice() else {
        return Err(Error::new_spanned(
            &closure.inputs,
            "a kaalang stage header names exactly one entry",
        ));
    };
    if entry.borrowed || entry.mutable {
        return Err(Error::new(
            entry.alias.span(),
            "a kaalang stage entry is a plain wire name",
        ));
    }
    if entry.ident == "self" {
        return Err(Error::new(
            entry.alias.span(),
            "a kaalang stage entry cannot be the receiver `self`; produce a named wire in preparation",
        ));
    }
    let outputs = block_outputs(&pattern)?;
    let output_bindings = (0..outputs.len())
        .map(|index| {
            let binding = match &pattern {
                Pat::Tuple(tuple) => &tuple.elems[index],
                other => other,
            };
            let Pat::Ident(binding) = binding else {
                unreachable!("validated stage output")
            };
            if binding.mutability.is_some() {
                return Err(Error::new(
                    binding.ident.span(),
                    "a kaalang stage output cannot declare `mut`",
                ));
            }
            Ok(binding.ident.clone())
        })
        .collect::<Result<Vec<_>>>()?;
    let mut seen = BTreeSet::new();
    for output in &outputs {
        if !seen.insert(output.unraw().to_string()) {
            return Err(Error::new(
                output.span(),
                "a kaalang stage declares each output once",
            ));
        }
    }
    let Expr::Block(body) = body else {
        unreachable!("stage body is braced")
    };
    Ok(Declaration {
        description,
        entry: entry.ident.clone(),
        entry_alias: entry.alias.clone(),
        outputs,
        output_bindings,
        statements: body.block.stmts,
        span: kind.span(),
    })
}

fn transition(alias: &Ident, target: usize) -> Block {
    let mut block = forward(BlockKind::Return, alias);
    block.transition_target = Some(target);
    block
}
