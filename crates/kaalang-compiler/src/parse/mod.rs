//! Parses a kaalang flow and validates each block's local syntax.

use std::{borrow::Cow, collections::BTreeSet};

use proc_macro2::{Ident, Span};
use quote::ToTokens;
use syn::{
    Attribute, Error, Expr, ExprAsync, ExprBlock, ExprClosure, ExprForLoop, ExprLoop, ExprReturn,
    ExprTry, FnArg, Item, ItemFn, LitStr, MacroDelimiter, Meta, Pat, Receiver, ReceiverKind,
    Result, ReturnType, Stmt, Type,
    ext::IdentExt,
    parse_quote_spanned,
    spanned::Spanned,
    visit::{self, Visit},
};

pub(crate) use self::stage::{ParsedStaged, staged};
use crate::{
    BlockKind, conditional,
    model::{Block, Flow, FlowKind, Input},
};

mod action;
mod call;
mod capture;
mod choice;
mod continue_block;
mod cycle;
mod end;
mod question;
mod return_block;
mod stage;

pub(crate) fn flow(function: &ItemFn) -> Result<Flow> {
    let flow = Flow {
        flow_inputs: flow_inputs(function)?,
        blocks: blocks(function)?,
        kind: FlowKind::Plain,
    };
    body_captures(&flow, function)?;

    Ok(flow)
}

/// Whether a parameter is a flow input: every one but `_`.
pub(crate) fn is_flow_input(argument: &FnArg) -> bool {
    !matches!(argument, FnArg::Typed(argument)
        if matches!(argument.pat.as_ref(), Pat::Wild(wildcard) if wildcard.attrs.is_empty()))
}

/// Extracts identifier flow parameters, preserving mutability in the signature.
fn flow_inputs(function: &ItemFn) -> Result<Vec<Ident>> {
    let mut inputs = Vec::new();
    let mut under_cfg = Vec::new();
    for argument in function
        .sig
        .inputs
        .iter()
        .filter(|argument| is_flow_input(argument))
    {
        let input = flow_input(argument)?;
        let guarded = !conditional::guards(argument).is_empty();
        // Same-named parameters under `cfg` provide one wire: rustc keeps one
        // of them or none, or rejects two.
        if (guarded || under_cfg.contains(&input)) && inputs.contains(&input) {
            continue;
        }
        if guarded {
            under_cfg.push(input.clone());
        }
        inputs.push(input);
    }
    Ok(inputs)
}

/// The wire a flow parameter provides.
pub(crate) fn flow_input(argument: &FnArg) -> Result<Ident> {
    match argument {
        FnArg::Typed(argument) => simple_binding(&argument.pat, "kaalang flow parameters", true)
            .map(|input| input.unraw()),
        // A receiver is a flow input like any other, under the one name
        // Rust gives it. Its wire is the receiver itself, so no capture
        // rebinds it and no spelling other than the authored one is legal.
        FnArg::Receiver(receiver) => Ok(Ident::new("self", receiver.self_token.span())),
    }
}

/// How RFC 0001 §5 spells a capture of the receiver, with whether it borrows
/// and whether mutably.
pub(crate) fn receiver_capture(receiver: &Receiver) -> (&'static str, bool, bool) {
    let borrows = match &receiver.kind {
        ReceiverKind::Reference(_, _, mutability) => Some(mutability.is_some()),
        ReceiverKind::Typed(_, ty) => match ty.as_ref() {
            Type::Reference(reference) => Some(reference.mutability.is_some()),
            _ => None,
        },
        _ => None,
    };
    match borrows {
        Some(true) => ("&mut self", true, true),
        Some(false) => ("&self", true, false),
        None => ("self", false, false),
    }
}

/// Checks captures against every authored function parameter.
fn body_captures(flow: &Flow, function: &ItemFn) -> Result<()> {
    capture::validate(flow, function)?;
    receiver_captures(flow, function.sig.receiver())
}

/// Checks every use of the receiver against RFC 0001 §5.
///
/// The receiver binds itself, so a capture cannot borrow or move it into
/// anything else and nothing can put the name out of a body's reach. This walk
/// is what keeps an uncaptured read off the diagram from compiling.
fn receiver_captures(flow: &Flow, receiver: Option<&Receiver>) -> Result<()> {
    for block in &flow.blocks {
        for capture in block.inputs.iter().filter(|input| input.ident == "self") {
            let Some(receiver) = receiver else {
                return Err(Error::new(
                    capture.alias.span(),
                    "`self` names the receiver of a kaalang method, and this flow declares none",
                ));
            };
            let (spelling, borrowed, mutable) = receiver_capture(receiver);
            if (capture.borrowed, capture.mutable) != (borrowed, mutable) {
                return Err(Error::new(
                    capture.alias.span(),
                    format!(
                        "a kaalang capture of the receiver is spelled `{spelling}`, as the signature declares it"
                    ),
                ));
            }
        }
        // A cycle's body holds the statements that parse into their own blocks,
        // and each of those is checked in turn; a for cycle's header reads its
        // iterated expression itself.
        let body = match (block.kind, &block.iteration) {
            (BlockKind::Cycle, Some(iteration)) => &iteration.items,
            (BlockKind::Cycle, None) => continue,
            _ => &block.body,
        };
        if block.inputs.iter().any(|input| input.ident == "self") {
            continue;
        }
        if let Some(span) = receiver_use(body) {
            return Err(Error::new(
                span,
                match receiver {
                    Some(_) => "a kaalang block body that reads `self` must capture the receiver",
                    None => {
                        "`self` names the receiver of a kaalang method, and this flow declares none"
                    }
                },
            ));
        }
    }

    Ok(())
}

/// Where a body first names the receiver, if it does. A nested item owns no
/// receiver and macro tokens are opaque, so the walk reaches neither.
fn receiver_use(body: &Expr) -> Option<Span> {
    #[derive(Default)]
    struct FirstUse(Option<Span>);

    impl<'ast> Visit<'ast> for FirstUse {
        fn visit_expr_path(&mut self, path: &'ast syn::ExprPath) {
            if self.0.is_none() && path.qself.is_none() && path.path.is_ident("self") {
                self.0 = Some(path.path.span());
            }
        }

        fn visit_item(&mut self, _: &'ast Item) {}
    }

    let mut first = FirstUse::default();
    first.visit_expr(body);
    first.0
}

/// Parses every function-body statement as one kaalang block, then appends the
/// implicit completion boundary.
fn blocks(function: &ItemFn) -> Result<Vec<Block>> {
    let mut blocks = Vec::new();
    statements(
        &function.block.stmts,
        None,
        &mut blocks,
        &mut names(function),
    )?;
    if let Some(second) = blocks
        .iter()
        .filter(|block| block.kind == BlockKind::Return)
        .nth(1)
    {
        return Err(Error::new(
            second.span,
            "a kaalang flow may declare at most one structural `return`",
        ));
    }
    blocks.push(end::block(function));

    Ok(blocks)
}

/// Reserves authored names before adding any synthetic wires.
fn names(function: &ItemFn) -> BTreeSet<Ident> {
    #[derive(Default)]
    struct Names(BTreeSet<Ident>);
    impl<'ast> Visit<'ast> for Names {
        fn visit_ident(&mut self, ident: &'ast Ident) {
            self.0.insert(ident.unraw());
        }
    }
    let mut names = Names::default();
    names.visit_item_fn(function);
    names.0
}

/// Flattens lexical cycle regions without changing their authored order.
fn statements(
    statements: &[Stmt],
    parent: Option<usize>,
    blocks: &mut Vec<Block>,
    names: &mut BTreeSet<Ident>,
) -> Result<()> {
    for statement in statements {
        if stage::is_stage(statement) {
            return Err(Error::new_spanned(
                statement,
                "a kaalang stage declaration belongs only in the root stage section",
            ));
        }
        let mut inputs = Vec::new();
        let mut normalized = None;
        let expression = if let Stmt::Expr(expression, _) = statement {
            if let Expr::Closure(closure) = expression
                && closure.attrs.is_empty()
            {
                let (captures, body) = block_closure(closure)?;
                let body = structural_expression(&body);
                if matches!(
                    body,
                    Expr::Loop(_)
                        | Expr::ForLoop(_)
                        | Expr::Break(_)
                        | Expr::Return(_)
                        | Expr::Continue(_)
                ) {
                    inputs = captures;
                    normalized = Some(body.clone());
                }
            }
            Some(normalized.as_ref().unwrap_or(expression))
        } else {
            None
        };
        let mut block = match expression {
            // Only a cycle is written as a `loop` or `for`.
            Some(
                expression @ (Expr::Loop(ExprLoop { attrs, .. })
                | Expr::ForLoop(ExprForLoop { attrs, .. })),
            ) if !attrs
                .iter()
                .any(|attribute| is_annotation(attribute, "cycle")) =>
            {
                return Err(cycle::structural_cycle(expression));
            }
            Some(Expr::Break(expression)) => return Err(cycle::structural_break(expression)),
            Some(Expr::Return(expression)) => return_block::parse(expression, inputs, parent)?,
            Some(Expr::Continue(expression)) => {
                continue_block::parse(expression, inputs, parent, blocks)?
            }
            Some(Expr::While(expression)) => {
                return Err(Error::new_spanned(
                    expression,
                    "kaalang does not support structural `while`; use a `#[kaa::cycle(\"description\")] loop` with a question and `continue`",
                ));
            }
            _ => parse_block(statement)?,
        };
        // A trailing semicolon means nothing to kaalang; Rust decides where a
        // statement needs one.
        block.parent = parent;
        let index = blocks.len();
        blocks.push(block);
        if blocks[index].kind == BlockKind::Cycle {
            let Expr::Block(body) = &blocks[index].body else {
                unreachable!("a cycle body is normalized to a block")
            };
            let statements = body.block.stmts.clone();
            if blocks[index].iteration.is_some() {
                cycle::open_iteration(blocks, index, names)?;
            }
            self::statements(&statements, Some(index), blocks, names)?;
            cycle::exports(blocks, index)?;
            blocks[index].cycle_end = Some(blocks.len());
        }
    }
    Ok(())
}

/// What a diagnostic calls one block kind.
pub(crate) fn noun(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::Action => "action",
        BlockKind::Call => "call",
        BlockKind::Question => "question",
        BlockKind::Choice => "choice",
        BlockKind::Cycle => "cycle",
        BlockKind::Continue => "continue",
        BlockKind::Return => "return",
        BlockKind::End | BlockKind::Export => unreachable!("this block is implicit"),
    }
}

/// Peels invisible macro groups without discarding authored attributes.
pub(crate) fn ungrouped(mut expression: &Expr) -> &Expr {
    while let Expr::Group(group) = expression
        && group.attrs.is_empty()
    {
        expression = &group.expr;
    }
    expression
}

/// Braces and macro groups around a single structural expression do not
/// change its meaning.
fn structural_expression(mut expression: &Expr) -> &Expr {
    loop {
        expression = ungrouped(expression);
        let Expr::Block(block) = expression else {
            break;
        };
        if !block.attrs.is_empty() || block.label.is_some() {
            break;
        }
        let [Stmt::Expr(inner, _)] = block.block.stmts.as_slice() else {
            break;
        };
        expression = inner;
    }
    expression
}

fn structural_block(kind: BlockKind, span: Span, inputs: Vec<Input>) -> Block {
    Block {
        kind,
        description: None,
        question_branches: Vec::new(),
        case_descriptions: Vec::new(),
        outputs: Vec::new(),
        unnamed_outputs: Vec::new(),
        output_pattern: syn::parse_quote!(()),
        output_span: span,
        inputs,
        body: syn::parse_quote!({}),
        span,
        parent: None,
        cycle_end: None,
        export_target: None,
        transition_target: None,
        iteration: None,
    }
}

/// A structural block that passes `alias` on unchanged.
fn forward(kind: BlockKind, alias: &Ident) -> Block {
    let span = alias.span();
    let mut block = structural_block(kind, span, vec![input(alias.clone(), false, false)]);
    block.body = parse_quote_spanned!(span=> #alias);
    block
}

fn parse_block(statement: &Stmt) -> Result<Block> {
    let (attributes, output_pattern, closure) = block_statement(statement)?;
    let closure = closure.as_deref();
    let (kind, kind_attribute, companions) = block_kind(attributes, statement.span())?;
    let (inputs, body) = match closure {
        Some(closure) => block_closure(closure)?,
        None => (Vec::new(), bare_block_body(statement, kind)?),
    };
    let outputs = block_outputs(&output_pattern)?;
    let output_span = output_pattern.span();
    let syntax = BlockSyntax {
        kind,
        closure,
        kind_attribute,
        companions,
        inputs,
        outputs,
        output_pattern,
        output_span,
        body,
    };

    if kind != BlockKind::Cycle {
        reject_control_transfers(&syntax.body)?;
    }
    match kind {
        BlockKind::Action => action::parse(syntax),
        BlockKind::Call => call::parse(syntax),
        BlockKind::Question => question::parse(syntax),
        BlockKind::Choice => choice::parse(syntax),
        BlockKind::Cycle => cycle::parse(syntax),
        BlockKind::End | BlockKind::Export | BlockKind::Continue | BlockKind::Return => {
            unreachable!("structural blocks parse separately")
        }
    }
}

/// One block's syntax, before its kind decides which rules apply.
pub(crate) struct BlockSyntax<'a> {
    pub(crate) kind: BlockKind,
    pub(crate) closure: Option<&'a ExprClosure>,
    pub(crate) kind_attribute: &'a Attribute,
    /// Attributes that accompany the one declaring the kind, such as `#[kaa::case]`.
    pub(crate) companions: Vec<&'a Attribute>,
    pub(crate) inputs: Vec<Input>,
    pub(crate) outputs: Vec<Ident>,
    pub(crate) output_pattern: Pat,
    pub(crate) output_span: Span,
    pub(crate) body: Expr,
}

impl<'a> BlockSyntax<'a> {
    /// Returns the companion attributes this kind accepts, rejecting any other.
    pub(crate) fn accept_companions(&self, accepted: &[&str]) -> Result<Vec<&'a Attribute>> {
        self.companions
            .iter()
            .map(|companion| {
                if accepted.iter().any(|name| is_annotation(companion, name)) {
                    Ok(*companion)
                } else {
                    Err(unexpected_companion(companion))
                }
            })
            .collect()
    }

    pub(crate) fn reject_companions(&self) -> Result<()> {
        match self.companions.first() {
            Some(companion) => Err(unexpected_companion(companion)),
            None => Ok(()),
        }
    }

    pub(crate) fn require_inputs(&self, name: &str) -> Result<()> {
        if self.inputs.is_empty() {
            return Err(Error::new(
                self.closure
                    .map_or_else(|| self.body.span(), |closure| closure.inputs_end.span()),
                format!("a kaalang {name} requires at least one input"),
            ));
        }
        Ok(())
    }

    /// Turns syntax its own kind has accepted into a flow block.
    pub(crate) fn into_block(
        self,
        description: Option<String>,
        case_descriptions: Vec<String>,
    ) -> Block {
        Block {
            kind: self.kind,
            description,
            question_branches: Vec::new(),
            case_descriptions,
            outputs: self.outputs,
            unnamed_outputs: Vec::new(),
            output_pattern: self.output_pattern,
            output_span: self.output_span,
            inputs: self.inputs,
            body: self.body,
            span: self.kind_attribute.span(),
            parent: None,
            cycle_end: None,
            export_target: None,
            transition_target: None,
            iteration: None,
        }
    }
}

fn decorated_body(body: impl ToTokens) -> Error {
    Error::new_spanned(
        body,
        "kaalang block bodies do not support attributes or labels",
    )
}

fn unexpected_companion(companion: &Attribute) -> Error {
    let name = annotation_name(companion).expect("companion attributes are kaalang annotations");

    Error::new_spanned(
        companion,
        format!("`#[kaa::{name}]` is not valid on this kind of kaalang block"),
    )
}

/// A block's capture list and body. An initializer written without a capture
/// list is read as `|| body`, so only that one is synthesized.
type Closure<'a> = Cow<'a, ExprClosure>;

/// Extracts a block's attributes, interfaces, and body. An expression statement
/// declares no outputs; a bare block or bare application additionally declares
/// no inputs.
fn block_statement(statement: &Stmt) -> Result<(&[Attribute], Pat, Option<Closure<'_>>)> {
    match statement {
        Stmt::Local(local) => {
            let Some(initializer) = &local.init else {
                return Err(Error::new_spanned(
                    local,
                    "a kaalang block requires an initializer",
                ));
            };
            if let Some((_, diverge)) = &initializer.diverge {
                return Err(Error::new_spanned(
                    diverge,
                    "kaalang blocks do not support `let else`",
                ));
            }
            // A closure or body written by another macro arrives in an
            // invisible group.
            let closure = match ungrouped(initializer.expr.as_ref()) {
                Expr::Closure(closure) if !closure.attrs.is_empty() => {
                    return Err(Error::new_spanned(
                        closure,
                        "kaalang block attributes belong before the statement",
                    ));
                }
                Expr::Closure(closure) => Cow::Borrowed(closure),
                body => Cow::Owned(parse_quote_spanned!(body.span()=> || #body)),
            };
            Ok((local.attrs.as_slice(), local.pat.clone(), Some(closure)))
        }
        Stmt::Expr(Expr::Closure(closure), _) => Ok((
            &closure.attrs,
            parse_quote_spanned!(closure.inputs_end.span()=> ()),
            Some(Cow::Borrowed(closure)),
        )),
        Stmt::Expr(
            body @ (Expr::Block(ExprBlock { attrs, .. })
            | Expr::Loop(ExprLoop { attrs, .. })
            | Expr::ForLoop(ExprForLoop { attrs, .. })),
            _,
        ) => Ok((attrs, parse_quote_spanned!(body.span()=> ()), None)),
        // A call's body is one application, so it needs no braces to delimit
        // it. The attributes decide: an unattributed application is ordinary
        // Rust, which a flow body does not accept, and it must keep reporting
        // that through the arm below.
        Stmt::Expr(Expr::Call(call), _) if !call.attrs.is_empty() => {
            Ok((&call.attrs, parse_quote_spanned!(call.span()=> ()), None))
        }
        // A statement written by another macro carries its attributes on the
        // substitution rather than on the body inside it.
        Stmt::Expr(Expr::Group(group), _)
            if !group.attrs.is_empty()
                && matches!(
                    ungrouped(&group.expr),
                    Expr::Block(ExprBlock { attrs, .. })
                        | Expr::Loop(ExprLoop { attrs, .. })
                        | Expr::ForLoop(ExprForLoop { attrs, .. })
                        | Expr::Call(syn::ExprCall { attrs, .. }) if attrs.is_empty()
                ) =>
        {
            Ok((&group.attrs, parse_quote_spanned!(group.span()=> ()), None))
        }
        // A closure statement written the same way.
        Stmt::Expr(Expr::Group(group), _)
            if !group.attrs.is_empty()
                && matches!(ungrouped(&group.expr), Expr::Closure(closure) if closure.attrs.is_empty()) =>
        {
            let Expr::Closure(closure) = ungrouped(&group.expr) else {
                unreachable!("the guard matched a closure")
            };
            Ok((
                &group.attrs,
                parse_quote_spanned!(closure.inputs_end.span()=> ()),
                Some(Cow::Borrowed(closure)),
            ))
        }
        _ => Err(Error::new_spanned(
            statement,
            "a kaalang flow body may contain only attributed block statements",
        )),
    }
}

fn bare_block_body(statement: &Stmt, kind: BlockKind) -> Result<Expr> {
    let Stmt::Expr(expression, _) = statement else {
        unreachable!("a missing closure denotes an expression statement")
    };
    let expression = match expression {
        Expr::Group(group) => ungrouped(&group.expr),
        expression => expression,
    };
    let application = match expression {
        Expr::Block(block) => {
            if block.label.is_some()
                || block
                    .attrs
                    .iter()
                    .any(|attribute| matches!(attribute.style, syn::AttrStyle::Inner(_)))
            {
                return Err(decorated_body(block));
            }
            let mut body = block.clone();
            body.attrs.clear();
            if kind == BlockKind::Call {
                return Err(call::braced(&Expr::Block(body)));
            }
            return Ok(Expr::Block(body));
        }
        // Macro groups must obey the same restriction as directly written cycles.
        body @ (Expr::Loop(_) | Expr::ForLoop(_)) => {
            if kind != BlockKind::Cycle {
                return Err(cycle::structural_cycle(body));
            }
            let mut body = body.clone();
            if let Expr::Loop(ExprLoop { attrs, .. }) | Expr::ForLoop(ExprForLoop { attrs, .. }) =
                &mut body
            {
                attrs.retain(|attribute| matches!(attribute.style, syn::AttrStyle::Inner(_)));
            }
            return Ok(body);
        }
        // A statement carries its attributes on its expression, and the kind
        // attribute was classified before this ran.
        Expr::Call(call) => {
            let mut application = call.clone();
            application.attrs.clear();
            application
        }
        _ => unreachable!("a missing closure denotes a bare block, loop, or application body"),
    };
    if kind != BlockKind::Call {
        return Err(Error::new_spanned(
            &application,
            "only a kaalang call may be written as a bare application; another kind needs a capture list or braces",
        ));
    }
    Ok(parse_quote_spanned!(application.span()=> { #application }))
}

/// Determines which kind a block declares, that it declares exactly one, and
/// which attributes accompany it.
fn block_kind(
    attributes: &[Attribute],
    fallback_span: Span,
) -> Result<(BlockKind, &Attribute, Vec<&Attribute>)> {
    let mut declared = None;
    let mut companions = Vec::new();

    for attribute in attributes {
        match attribute_role(attribute)? {
            Role::Kind(_) if declared.is_some() => {
                return Err(Error::new_spanned(
                    attribute,
                    "a kaalang block must declare exactly one kind",
                ));
            }
            Role::Kind(kind) => declared = Some((kind, attribute)),
            Role::Companion if declared.is_none() => {
                return Err(if is_annotation(attribute, "case") {
                    choice::case_before_choice(attribute)
                } else {
                    question::answer_before_question(attribute)
                });
            }
            Role::Companion => companions.push(attribute),
            Role::Comment => {}
        }
    }

    let Some((kind, attribute)) = declared else {
        return Err(Error::new(
            fallback_span,
            "a kaalang block must declare its kind, such as `#[kaa::action(\"description\")]`",
        ));
    };

    Ok((kind, attribute, companions))
}

/// What one attribute written on a kaalang block means.
enum Role {
    Kind(BlockKind),
    Companion,
    Comment,
}

fn attribute_role(attribute: &Attribute) -> Result<Role> {
    if attribute.path().is_ident("doc") {
        return Ok(Role::Comment);
    }
    let name = annotation_name(attribute).map(ToString::to_string);

    Ok(match name.as_deref() {
        Some("action") => Role::Kind(BlockKind::Action),
        Some("call") => Role::Kind(BlockKind::Call),
        Some("question") => Role::Kind(BlockKind::Question),
        Some("choice") => Role::Kind(BlockKind::Choice),
        Some("cycle") => Role::Kind(BlockKind::Cycle),
        Some("end") => return Err(end::authored(attribute.span())),
        Some("case" | "yes" | "no") => Role::Companion,
        Some(name) => {
            return Err(Error::new_spanned(
                attribute,
                format!("`kaa::{name}` is not a kaalang block attribute"),
            ));
        }
        None => {
            return Err(Error::new_spanned(
                attribute,
                "kaalang blocks support only comments and `kaa::` attributes",
            ));
        }
    })
}

/// Extracts inputs and the authored body from a block's closure-shaped syntax.
fn block_closure(closure: &ExprClosure) -> Result<(Vec<Input>, Expr)> {
    if closure.lifetimes.is_some()
        || closure.constness.is_some()
        || closure.asyncness.is_some()
        || closure.capture.is_some()
    {
        return Err(Error::new_spanned(
            closure,
            "kaalang block statements do not support `move`, `async`, `const`, or lifetime modifiers",
        ));
    }

    if !matches!(closure.output, ReturnType::Default) {
        return Err(Error::new_spanned(
            &closure.output,
            "kaalang block closures do not support return type annotations",
        ));
    }

    let body = match ungrouped(&closure.body) {
        Expr::Group(group) => return Err(decorated_body(group)),
        Expr::Block(block) if !block.attrs.is_empty() || block.label.is_some() => {
            return Err(decorated_body(block));
        }
        body @ Expr::Block(_) => body.clone(),
        // As `{ () }`, a unit body would draw `clippy::unused_unit` on an
        // author who wrote no block.
        Expr::Tuple(unit) if unit.elems.is_empty() && unit.attrs.is_empty() => {
            parse_quote_spanned!(unit.span()=> {})
        }
        // rustfmt removes braces around a closure's single expression. Keep
        // one body shape for validation and lowering regardless of spelling.
        body => Expr::Block(ExprBlock {
            attrs: Vec::new(),
            label: None,
            block: syn::Block {
                brace_token: syn::token::Brace(body.span()),
                stmts: vec![Stmt::Expr(body.clone(), None)],
            },
        }),
    };

    let inputs = closure
        .inputs
        .iter()
        .map(block_input)
        .collect::<Result<_>>()?;
    Ok((inputs, body))
}

fn block_input(pattern: &Pat) -> Result<Input> {
    match pattern {
        Pat::Ident(binding) => Ok(input(
            simple_binding(pattern, "kaalang block inputs", true)?,
            false,
            binding.mutability.is_some(),
        )),
        Pat::Reference(reference) if reference.attrs.is_empty() => Ok(input(
            simple_binding(&reference.pat, "kaalang block inputs", false)?,
            true,
            reference.mutability.is_some(),
        )),
        _ => Err(Error::new_spanned(
            pattern,
            "kaalang block inputs must contain only `name`, `mut name`, `&name`, or `&mut name`",
        )),
    }
}

/// Pairs one authored input spelling with the logical wire it names.
fn input(alias: Ident, borrowed: bool, mutable: bool) -> Input {
    Input {
        borrowed,
        mutable,
        ident: alias.unraw(),
        alias,
        derived: false,
    }
}

/// Whether one of a block's captures is spelled `name`, raw or not.
pub(super) fn captured(inputs: &[Input], name: &Ident) -> bool {
    capture(inputs, name).is_some()
}

/// The block's capture spelled `name`, raw or not.
pub(crate) fn capture<'a>(inputs: &'a [Input], name: &Ident) -> Option<&'a Input> {
    inputs
        .iter()
        .find(|input| input.alias.unraw() == name.unraw())
}

/// Rejects transfers out of the body's own control-flow scope. A nested
/// closure, async block, or item owns its control flow, and macro token streams
/// are opaque, so the walk stops at each of those.
fn reject_control_transfers(body: &Expr) -> Result<()> {
    #[derive(Default)]
    struct FirstTransfer {
        error: Option<Error>,
        // A label and whether this Rust construct is a loop rather than a block.
        scopes: Vec<(Option<Ident>, bool)>,
    }

    impl<'ast> Visit<'ast> for FirstTransfer {
        fn visit_expr(&mut self, expression: &'ast Expr) {
            let scope = match expression {
                Expr::Loop(loop_) => Some((loop_.label.as_ref(), true)),
                Expr::While(loop_) => Some((loop_.label.as_ref(), true)),
                Expr::Block(block) if block.label.is_some() => Some((block.label.as_ref(), false)),
                _ => None,
            };
            if let Some((label, is_loop)) = scope {
                self.scopes
                    .push((label.map(|label| label.name.ident.clone()), is_loop));
            }
            let transfer = match expression {
                Expr::Break(transfer) => Some((transfer.label.as_ref(), false)),
                Expr::Continue(transfer) => Some((transfer.label.as_ref(), true)),
                _ => None,
            };
            if let Some((label, continuing)) = transfer {
                let local = self.scopes.iter().rev().any(|(name, is_loop)| match label {
                    Some(label) => name.as_ref() == Some(&label.ident) && (!continuing || *is_loop),
                    None => *is_loop,
                });
                if !local {
                    self.error.get_or_insert_with(|| Error::new_spanned(expression,
                        "a kaalang block body must not use `break` or `continue` outside its own Rust loops"));
                }
            }
            visit::visit_expr(self, expression);
            if scope.is_some() {
                self.scopes.pop();
            }
        }

        fn visit_expr_async(&mut self, _: &'ast ExprAsync) {}

        fn visit_expr_closure(&mut self, _: &'ast ExprClosure) {}

        fn visit_expr_for_loop(&mut self, expression: &'ast ExprForLoop) {
            for attribute in &expression.attrs {
                self.visit_attribute(attribute);
            }
            if let Some(label) = &expression.label {
                self.visit_label(label);
            }
            self.visit_pat(&expression.pat);
            // Rust evaluates the iterator before entering the `for` loop.
            self.visit_expr(&expression.expr);
            self.scopes.push((
                expression
                    .label
                    .as_ref()
                    .map(|label| label.name.ident.clone()),
                true,
            ));
            self.visit_block(&expression.body);
            self.scopes.pop();
        }

        fn visit_expr_return(&mut self, expression: &'ast ExprReturn) {
            self.error.get_or_insert_with(|| {
                Error::new_spanned(
                    expression,
                    "a kaalang block body must not use a `return` expression",
                )
            });
        }

        fn visit_expr_try(&mut self, expression: &'ast ExprTry) {
            self.error.get_or_insert_with(|| {
                Error::new_spanned(
                    expression,
                    "a kaalang block body must not use the `?` operator",
                )
            });
        }

        fn visit_item(&mut self, _: &'ast Item) {}
    }

    let mut first = FirstTransfer::default();
    first.visit_expr(body);
    first.error.map_or(Ok(()), Err)
}

/// Parses an identifier or flat tuple of output bindings, retaining the pattern
/// so an action distinguishes binding a whole value from tuple destructuring.
fn block_outputs(pattern: &Pat) -> Result<Vec<Ident>> {
    match pattern {
        Pat::Tuple(tuple) if tuple.attrs.is_empty() => {
            tuple.elems.iter().map(output_ident).collect()
        }
        output => Ok(vec![output_ident(output)?]),
    }
}

fn output_ident(pattern: &Pat) -> Result<Ident> {
    let ident = simple_binding(pattern, "kaalang block outputs", true)?.unraw();
    if ident == "self" {
        return Err(Error::new(
            ident.span(),
            "`self` names the receiver of a kaalang method and cannot name a block output",
        ));
    }

    Ok(ident)
}

/// The name in a `#[kaa::name]` attribute, the form every block and type
/// annotation takes.
pub(crate) fn annotation_name(attribute: &Attribute) -> Option<&Ident> {
    path_annotation_name(attribute.path())
}

/// The name under `kaa::` that `path` names, as `value` in `kaa::value`.
pub(crate) fn path_annotation_name(path: &syn::Path) -> Option<&Ident> {
    (path.leading_colon.is_none() && path.segments.len() == 2 && path.segments[0].ident == "kaa")
        .then(|| &path.segments[1].ident)
}

pub(crate) fn is_annotation(attribute: &Attribute, name: &str) -> bool {
    annotation_name(attribute).is_some_and(|annotation| annotation == name)
}

/// Extracts a parenthesized, nonempty description.
pub(crate) fn description(attribute: &Attribute, subject: &str) -> Result<String> {
    let Meta::List(description) = &attribute.meta else {
        return Err(Error::new_spanned(
            attribute,
            format!("a {subject} attribute requires a parenthesized description"),
        ));
    };
    if !matches!(description.delimiter, MacroDelimiter::Paren(_)) {
        return Err(Error::new_spanned(
            attribute,
            format!("a {subject} description must use parentheses"),
        ));
    }
    let description = attribute.parse_args::<LitStr>().map_err(|_| {
        Error::new_spanned(
            attribute,
            format!("a {subject} description must be a string literal"),
        )
    })?;
    let text = literal_text(&description);
    if text.trim().is_empty() {
        return Err(Error::new_spanned(
            description,
            format!("a {subject} requires a non-empty description"),
        ));
    }

    Ok(text)
}

/// A string literal's value as rustc reads it. rustc turns a file's CRLF into
/// a line feed before it reads anything; syn does so in a cooked string and
/// leaves a raw one as the file has it.
pub(crate) fn literal_text(literal: &LitStr) -> String {
    let text = literal.value();
    if text.contains("\r\n") && literal.token().to_string().starts_with('r') {
        text.replace("\r\n", "\n")
    } else {
        text
    }
}

fn simple_binding(pattern: &Pat, subject: &str, allow_mut: bool) -> Result<Ident> {
    match pattern {
        Pat::Ident(binding)
            if binding.attrs.is_empty()
                && binding.by_ref.is_none()
                && (allow_mut || binding.mutability.is_none())
                && binding.subpat.is_none() =>
        {
            Ok(binding.ident.clone())
        }
        _ => Err(Error::new_spanned(
            pattern,
            format!("{subject} must use simple identifiers"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use proc_macro2::Ident;
    use syn::{ItemFn, parse_quote};

    use super::{block_input, block_outputs, flow, literal_text, reject_control_transfers};
    use crate::BlockKind;

    #[test]
    fn a_literal_reads_a_crlf_in_the_file_as_a_line_feed() {
        let text = |literal: &str| literal_text(&syn::parse_str(literal).expect("a string"));
        assert_eq!(text("r\"one\r\ntwo\""), "one\ntwo");
        assert_eq!(text("\"one\r\ntwo\""), "one\ntwo");
        // An escape is the author's own carriage return.
        assert_eq!(text(r#""one\r\ntwo""#), "one\r\ntwo");
    }

    #[test]
    fn captures_preserve_borrowing_mutability_and_authored_spelling() {
        for (pattern, borrowed, mutable) in [
            (parse_quote!(r#value), false, false),
            (parse_quote!(mut r#value), false, true),
            (parse_quote!(&r#value), true, false),
            (parse_quote!(&mut r#value), true, true),
        ] {
            let input = block_input(&pattern).expect("one of the four capture forms");
            assert_eq!((input.borrowed, input.mutable), (borrowed, mutable));
            assert_eq!(input.ident, "value");
            assert_eq!(input.alias, "r#value");
        }
    }

    #[test]
    fn mutability_does_not_admit_other_input_patterns() {
        for pattern in [
            parse_quote!(ref mut value),
            parse_quote!(&mut mut value),
            parse_quote!(&mut (value,)),
            parse_quote!(&mut _),
            parse_quote!(&mut &value),
            parse_quote!(mut value @ _),
        ] {
            assert!(block_input(&pattern).is_err());
        }
    }

    #[test]
    fn outputs_accept_only_plain_or_mutable_identifiers_in_a_flat_pattern() {
        for pattern in [
            parse_quote!(_),
            parse_quote!((value, _)),
            parse_quote!((value, (nested,))),
            parse_quote!(ref value),
            parse_quote!(ref mut value),
            parse_quote!(&value),
            parse_quote!(value @ _),
            parse_quote!([value]),
            parse_quote!(Some(value)),
            parse_quote!(Value { field }),
        ] {
            assert!(block_outputs(&pattern).is_err());
        }
        for pattern in [
            parse_quote!(value),
            parse_quote!(mut r#value),
            parse_quote!((value,)),
            parse_quote!((mut left, right)),
            parse_quote!(()),
        ] {
            assert!(block_outputs(&pattern).is_ok());
        }
    }

    #[test]
    fn every_flow_ends_with_an_implicit_zero_input_block() {
        let function: ItemFn = parse_quote! {
            fn double(input: u32) -> u32 {
                #[kaa::action("Double the input.")]
                let result = |input| { input * 2 };

                |result| return result;
            }
        };

        let flow = flow(&function).expect("the flow parses");
        let [action, return_block, end] = flow.blocks.as_slice() else {
            panic!("two authored blocks and the implicit end")
        };
        assert_eq!(action.kind, BlockKind::Action);
        assert_eq!(return_block.kind, BlockKind::Return);
        assert_eq!(end.kind, BlockKind::End);
        assert_eq!(end.outputs, Vec::<Ident>::new());
        assert!(end.description.is_none());
        assert!(end.inputs.is_empty());
    }

    #[test]
    fn a_flow_may_declare_at_most_one_structural_return() {
        let function: ItemFn = parse_quote! {
            fn decide(condition: bool, value: u32) -> u32 {
                #[kaa::question("Choose a return.")]
                let (first, second) = |condition| condition;

                |first, value| return value;
                |second, value| return value;
            }
        };

        assert_eq!(
            error(&function),
            "a kaalang flow may declare at most one structural `return`"
        );
    }

    #[test]
    fn an_authored_end_statement_is_rejected() {
        let function: ItemFn = parse_quote! {
            fn double(input: u32) -> u32 {
                #[kaa::action("Double the input.")]
                let end = |input| { input * 2 };

                #[kaa::end]
                |end| {};
            }
        };

        assert_eq!(
            error(&function),
            "a kaalang flow has no end statement; use a structural `return` to finish it"
        );
    }

    #[test]
    fn an_action_may_declare_no_outputs_in_either_spelling() {
        for function in [
            parse_quote! {
                fn effects(input: u32) {
                    #[kaa::action("Take the input without producing a wire.")]
                    let () = |input| { drop(input) };
                    #[kaa::action("Finish.")]
                    let end = || {};
                }
            },
            parse_quote! {
                fn effects(input: u32) {
                    #[kaa::action("Take the input without producing a wire.")]
                    |input| { drop(input) };
                    #[kaa::action("Finish.")]
                    let end = || {};
                }
            },
        ] {
            let flow: ItemFn = function;
            let flow = super::flow(&flow).expect("an action may declare no outputs");
            assert_eq!(flow.blocks[0].outputs, Vec::<Ident>::new());
        }
    }

    #[test]
    fn an_expression_body_is_normalized_to_a_block() {
        let function: ItemFn = parse_quote! {
            fn invalid(input: u32) -> u32 {
                #[kaa::action("Double the input.")]
                let end = |input| input * 2;
            }
        };

        let model = flow(&function).expect("expression bodies are accepted");
        assert!(matches!(model.blocks[0].body, syn::Expr::Block(_)));
    }

    #[test]
    fn macro_groups_preserve_body_restrictions() {
        use proc_macro2::{Delimiter, Group};
        use quote::quote;

        for (attribute, body, diagnostic) in [
            (
                quote!(#[kaa::action("Run the body.")]),
                quote!('label: {}),
                "kaalang block bodies do not support attributes or labels",
            ),
            (
                quote!(#[kaa::action("Run the body.")]),
                quote!(
                    {
                        #![allow(unused)]
                    }
                ),
                "kaalang block bodies do not support attributes or labels",
            ),
            (
                quote!(#[kaa::cycle("Repeat the body.")]),
                quote!('label: loop {}),
                "kaalang block bodies do not support attributes or labels",
            ),
            (
                quote!(#[kaa::call]),
                quote!({ ping() }),
                "a kaalang call body is one application and takes no braces or attributes of its own; that work belongs in an action",
            ),
        ] {
            let body = Group::new(Delimiter::None, body);
            let function = parse_quote! {
                fn invalid() {
                    #attribute
                    let output = || #body;
                }
            };
            assert_eq!(error(&function), diagnostic);
        }

        let body = Group::new(Delimiter::None, quote!({}));
        let function = parse_quote! {
            fn invalid() {
                #[kaa::action("Run the body.")]
                let output = || #[allow(unused)] #body;
            }
        };
        assert_eq!(
            error(&function),
            "kaalang block bodies do not support attributes or labels"
        );
    }

    #[test]
    fn macro_groups_do_not_turn_bare_cycles_into_other_blocks() {
        use proc_macro2::{Delimiter, Group};
        use quote::quote;

        for attribute in [
            quote!(#[kaa::call]),
            quote!(#[kaa::action("Run the body.")]),
            quote!(#[kaa::question("Run the body?")]),
            quote!(#[kaa::choice("Select the body.")]),
        ] {
            for (body, keyword) in [(quote!(loop {}), "loop"), (quote!(for _ in 0..1 {}), "for")] {
                let body = Group::new(Delimiter::None, body);
                let function = parse_quote! {
                    fn invalid() {
                        #attribute
                        #body;
                        return;
                    }
                };
                assert_eq!(
                    error(&function),
                    format!(
                        "a `{keyword}` in a kaalang flow is a cycle and needs `#[kaa::cycle(\"description\")]`"
                    )
                );
            }
        }
    }

    #[test]
    fn expression_bodies_keep_the_control_transfer_restrictions() {
        for (body, diagnostic) in [
            (
                parse_quote!(return input),
                "a kaalang block body must not use a `return` expression",
            ),
            (
                parse_quote!(input?),
                "a kaalang block body must not use the `?` operator",
            ),
        ] {
            let body: syn::Expr = body;
            let function = parse_quote! {
                fn invalid(input: Option<u32>) -> u32 {
                    #[kaa::action("Attempt a control transfer.")]
                    let end = |input| #body;
                }
            };
            assert_eq!(error(&function), diagnostic);
        }
    }

    #[test]
    fn a_for_iterator_does_not_open_the_for_loop_scope() {
        for body in [
            parse_quote!(for _ in {
                break;
                0..1
            } {}),
            parse_quote!(for _ in {
                continue;
                0..1
            } {}),
        ] {
            assert_eq!(
                reject_control_transfers(&body)
                    .expect_err("the transfer escapes the body")
                    .to_string(),
                "a kaalang block body must not use `break` or `continue` outside its own Rust loops"
            );
        }
    }

    #[test]
    fn a_for_iterator_keeps_enclosing_loop_scopes() {
        let body = parse_quote! {
            'local: loop {
                for _ in { break 'local; 0..1 } {}
            }
        };

        reject_control_transfers(&body).expect("the iterator transfer targets the local loop");
    }

    #[test]
    fn a_bare_cycle_may_omit_its_semicolon_before_later_statements() {
        let function: ItemFn = parse_quote! {
            fn spin() -> ! {
                #[kaa::cycle("Repeat the outer cycle.")]
                loop {
                    #[kaa::cycle("Repeat the inner cycle.")]
                    loop {
                        continue;
                    }
                    continue;
                }
            }
        };

        let flow = flow(&function).expect("rustfmt's spelling parses");
        assert_eq!(flow.blocks[1].kind, BlockKind::Cycle);
        assert_eq!(flow.blocks[1].parent, Some(0));
    }

    #[test]
    fn a_bare_for_cycle_may_omit_its_semicolon_before_later_statements() {
        let function: ItemFn = parse_quote! {
            fn knock() {
                #[kaa::cycle("Knock three times.")]
                for _ in 0..3 {
                    #[kaa::action("Knock once.")]
                    || knock();
                }
                return;
            }
        };

        let flow = flow(&function).expect("rustfmt's spelling parses");
        assert!(flow.blocks[0].iteration.is_some());
        assert_eq!(flow.blocks[2].kind, BlockKind::Action);
    }

    #[test]
    fn a_for_cycle_output_may_be_named_after_a_keyword() {
        let function: ItemFn = parse_quote! {
            fn visit(values: Vec<u32>) {
                #[kaa::cycle("Visit every value.")]
                let r#match = |values| for value in values {
                    #[kaa::action("Use the value.")]
                    |value| drop(value);
                };

                |r#match| return;
            }
        };

        flow(&function).expect("the raw output binds");
    }

    #[test]
    fn braces_may_enclose_a_cycle_loop() {
        let function: ItemFn = parse_quote! {
            fn spin() -> ! {
                #[kaa::cycle("Repeat.")]
                || {
                    loop {
                        continue;
                    }
                };
            }
        };

        let flow = flow(&function).expect("the braced loop is the same cycle");
        assert_eq!(flow.blocks[1].kind, BlockKind::Continue);
        assert_eq!(flow.blocks[1].parent, Some(0));
    }

    #[test]
    fn a_while_condition_keeps_its_labeled_loop_scope() {
        let body = parse_quote! {
            'local: while { break 'local; true } {}
        };

        reject_control_transfers(&body).expect("the condition transfer targets the while loop");
    }

    #[test]
    fn an_empty_output_tuple_is_rejected_for_a_question_and_a_choice() {
        let question: ItemFn = parse_quote! {
            fn invalid(input: u32) -> u32 {
                #[kaa::question("Ask without outputs.")]
                let () = |&input| { true };
            }
        };
        let choice: ItemFn = parse_quote! {
            fn invalid(input: u32) -> u32 {
                #[kaa::choice("Pick without outputs.")]
                #[kaa::case("First.")]
                #[kaa::case("Second.")]
                let () = |&input| {
                    match input {
                        0 => (),
                        _ => (),
                    }
                };
            }
        };

        assert_eq!(
            error(&question),
            "a kaalang question must declare exactly two outputs"
        );
        assert_eq!(
            error(&choice),
            "a kaalang choice must declare exactly one output for each case"
        );
    }

    #[test]
    fn question_answers_follow_their_attribute_order() {
        let function: ItemFn = parse_quote! {
            fn decide(input: bool) -> u8 {
                #[kaa::question("Decide.")]
                #[kaa::no("Use the fallback.")]
                #[kaa::yes]
                let (fallback, proceed) = |input| { input };
            }
        };
        let parsed = flow(&function).expect("the answer attributes are valid");
        let branches = &parsed.blocks[0].question_branches;

        assert_eq!(branches.len(), 2);
        assert!(!branches[0].is_yes);
        assert_eq!(
            branches[0].description.as_deref(),
            Some("Use the fallback.")
        );
        assert!(branches[1].is_yes);
        assert!(branches[1].description.is_none());

        let implicit: ItemFn = parse_quote! {
            fn decide(input: bool) -> u8 {
                #[kaa::question("Decide.")]
                let (proceed, fallback) = |input| { input };
            }
        };
        let parsed = flow(&implicit).expect("questions keep their implicit yes-no order");
        assert!(parsed.blocks[0].question_branches[0].is_yes);
        assert!(!parsed.blocks[0].question_branches[1].is_yes);
    }

    fn error(function: &ItemFn) -> String {
        match flow(function) {
            Err(error) => error.to_string(),
            Ok(_) => panic!("the flow is rejected"),
        }
    }
}
