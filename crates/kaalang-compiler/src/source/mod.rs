//! Reads flows and types from the text of a Rust source file, for a renderer
//! to draw: what one compilation target compiles of the file, the flow or type
//! a caller selects in it, and the text a diagram quotes from the source as
//! authored.
//!
//! Positions come from `proc-macro2`'s `span-locations`, which the `source`
//! feature enables. The macro leaves it off: rustc gives it tokens, not text.

use std::{cell::OnceCell, collections::BTreeMap, error::Error, fmt, ops::Range};

use kaalang_model::{
    Places, Position, ProducerId, SourceFlow, SourceRelationship, SourceType,
    topology::{Node, NodeId, NodeKind},
};
use proc_macro2::{Ident, Span};
use syn::{
    Attribute, Fields, FnArg, Generics, ImplItem, Item, Meta, PatType, Receiver, ReceiverKind,
    ReturnType, Signature, TraitItem, Visibility, ext::IdentExt, spanned::Spanned,
};

use crate::{
    BlockKind, Built, CfgSet, FlowItem, Owner, Relationship, built,
    datatype::{Annotation, Field, TypeForm, parts},
    flows, is_kaalang_attribute, type_declaration, type_items,
};

mod cards;
mod ribbons;
mod spans;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceError {
    /// The input is not a syntactically valid Rust file.
    Parse {
        /// The 1-based source line and column where the error starts.
        line: usize,
        column: usize,
        message: String,
    },
    /// No `#[kaa]` function stands at the requested position among the file's
    /// flows.
    FlowNotFound(usize),
    /// The selected function is not a valid kaalang flow.
    InvalidFlow {
        name: String,
        /// The 1-based source line and column where the error starts.
        line: usize,
        column: usize,
        message: String,
    },
    /// No type has the requested path.
    TypeNotFound(String),
    /// The type has annotations that are not valid.
    InvalidType {
        name: String,
        /// The 1-based source line and column where the error starts.
        line: usize,
        column: usize,
        message: String,
    },
}

impl fmt::Display for SourceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse {
                line,
                column,
                message,
            } => write!(
                formatter,
                "could not parse Rust source at {line}:{column}: {message}"
            ),
            Self::FlowNotFound(position) => {
                write!(
                    formatter,
                    "no `#[kaa]` function stands at position {position}"
                )
            }
            Self::InvalidFlow {
                name,
                line,
                column,
                message,
            } => write!(
                formatter,
                "invalid kaalang flow `{name}` at {line}:{column}: {message}"
            ),
            Self::TypeNotFound(name) => {
                write!(formatter, "type `{name}` was not found")
            }
            Self::InvalidType {
                name,
                line,
                column,
                message,
            } => write!(
                formatter,
                "invalid type `{name}` at {line}:{column}: {message}"
            ),
        }
    }
}

impl Error for SourceError {}

/// A Rust source file as one compilation target compiles it.
pub struct SourceFile<'a> {
    /// The text the parser tokenized, which positions count from: the given
    /// text without a byte order mark or a shebang line. The newline that ends
    /// a shebang line stays, so line numbers match the given text.
    tokenized: &'a str,
    /// How many bytes of the given text precede the tokenized text.
    prefix: usize,
    items: Vec<Item>,
    /// Where each function and type the file declares starts, at its first
    /// attribute, a `cfg` the target removed included, by where its name
    /// starts.
    starts: BTreeMap<usize, usize>,
    /// Every type declaration with its path within the file, listed on first
    /// use: a flow's diagram needs none.
    types: OnceCell<Vec<(String, Item)>>,
}

impl<'a> SourceFile<'a> {
    /// Parses `text` and removes what `target` does not compile.
    ///
    /// # Errors
    ///
    /// Returns [`SourceError::Parse`] when `text` is not valid Rust.
    pub fn parse(text: &'a str, target: &CfgSet) -> Result<Self, SourceError> {
        let mut file = syn::parse_file(text).map_err(|error| {
            let (line, column) = line_and_column(error.span());
            SourceError::Parse {
                line,
                column,
                message: error.to_string(),
            }
        })?;
        let mut starts = BTreeMap::new();
        collect_starts(&file.items, &mut starts);
        target.configure(&mut file);
        let prefix = source_prefix(text, &file);
        Ok(Self {
            tokenized: &text[prefix..],
            prefix,
            items: file.items,
            starts,
            types: OnceCell::new(),
        })
    }

    /// The flows and types the file declares that kaalang draws, in source
    /// order: a flow by its position and path as [`SourceFile::flow_named`]
    /// takes them, a type by its path as [`SourceFile::ty`] takes it. Each runs
    /// from its first attribute, a `cfg` that holds included, to just past its
    /// last character, where an editor's caret still stands in it, in bytes of
    /// the text as given. Where two meet, the one starting there takes the
    /// caret. A byte order mark, a shebang line, the space between
    /// declarations, and what the target does not compile declare nothing.
    #[must_use]
    pub fn declared_ranges(&self) -> Vec<(Range<usize>, Declared)> {
        let start = |name: &Ident, otherwise| {
            self.prefix
                + self
                    .starts
                    .get(&name.span().byte_range().start)
                    .copied()
                    .unwrap_or(otherwise)
        };
        let mut ranges = Vec::new();
        for (position, flow) in flows(&self.items).iter().enumerate() {
            let function = &flow.function;
            let end = self.prefix + function.block.brace_token.span.close().byte_range().end;
            ranges.push((
                start(
                    &function.sig.ident,
                    function.sig.fn_token.span.byte_range().start,
                )..end,
                Declared::Flow(position, flow_path(flow)),
            ));
        }
        for (path, item) in self.type_items() {
            if let (Some((attributes, name, _)), Some(bounds)) = (parts(item), type_bounds(item)) {
                ranges.push((
                    start(name, bounds.start)..self.prefix + bounds.end,
                    Declared::Type(path.clone(), attributes.iter().any(is_kaalang_attribute)),
                ));
            }
        }
        ranges.sort_unstable_by_key(|(range, _)| range.start);
        ranges
    }

    /// What the target compiles of the file, for a caller to list its flows
    /// with [`fn@flows`] or its types with [`type_items`].
    #[must_use]
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// What the target compiles of the file, for a caller that keeps it
    /// beyond the text.
    #[must_use]
    pub fn into_items(self) -> Vec<Item> {
        self.items
    }

    /// The bytes under `span`, a span of what was read from this file,
    /// counted from the start of the text as given: a byte order mark and a
    /// shebang line count.
    #[must_use]
    pub fn range(&self, span: Span) -> Range<usize> {
        let range = span.byte_range();
        self.prefix + range.start..self.prefix + range.end
    }

    /// Reads the flow at `position` among the file's flows, counted in source
    /// order as [`fn@flows`] lists them. Each cycle `collapsed` accepts by
    /// where its attribute starts, in bytes of the text as given, draws as one
    /// node. The caller selected the flow by its own rules.
    ///
    /// # Errors
    ///
    /// Returns [`SourceError::FlowNotFound`] when no flow stands at `position`
    /// and [`SourceError::InvalidFlow`] when that function is not a valid
    /// kaalang flow.
    pub fn flow(
        &self,
        position: usize,
        collapsed: &dyn Fn(usize) -> bool,
    ) -> Result<SourceFlow, SourceError> {
        let item = flows(&self.items)
            .into_iter()
            .nth(position)
            .ok_or(SourceError::FlowNotFound(position))?;
        self.read_flow(item, collapsed)
    }

    /// Reads the flow at the file-local `path` from [`Declared::Flow`], even
    /// after edits have moved it from `position`. If the path occurs more
    /// than once, its previous position takes precedence. Returns `None`
    /// when the file no longer declares that flow. `collapsed` selects cycles
    /// as [`SourceFile::flow`] takes it.
    ///
    /// # Errors
    ///
    /// Returns [`SourceError::InvalidFlow`] when the selected function is
    /// not a valid kaalang flow.
    pub fn flow_named(
        &self,
        path: &str,
        position: usize,
        collapsed: &dyn Fn(usize) -> bool,
    ) -> Result<Option<SourceFlow>, SourceError> {
        let mut flows = flows(&self.items);
        let matches = |flow: &FlowItem| flow_path(flow) == path;
        let item = if flows.get(position).is_some_and(matches) {
            Some(flows.swap_remove(position))
        } else {
            flows.into_iter().find(matches)
        };
        item.map(|item| self.read_flow(item, collapsed)).transpose()
    }

    fn read_flow(
        &self,
        item: FlowItem,
        collapsed: &dyn Fn(usize) -> bool,
    ) -> Result<SourceFlow, SourceError> {
        let model = built(&item.function, &|block| {
            collapsed(self.range(block.span).start)
        })
        .map_err(|error| invalid_flow(&item.path, &error))?;
        let analysis = &model.analysis;
        let mut cycles: Vec<_> = std::iter::once(analysis)
            .chain(analysis.stages.iter().map(|stage| &*stage.analysis))
            .flat_map(|part| &part.flow.blocks)
            .filter(|block| block.kind == BlockKind::Cycle)
            .map(|block| {
                let description = block.description.clone().unwrap_or_default();
                (self.range(block.span).start, description)
            })
            .collect();
        cycles.sort_unstable();
        let signature = &item.function.sig;
        let places = std::iter::once((None, signature.span()))
            .chain(
                analysis
                    .stages
                    .iter()
                    .enumerate()
                    .map(|(index, stage)| (Some(index), stage.entry.span())),
            )
            .map(|(part, start)| self.places(&model, part, start))
            .collect();
        Ok(SourceFlow {
            path: item.path,
            name: signature.ident.to_string(),
            cycles,
            places,
            // A trait's method has its trait's, which the file may not tell.
            visibility: (!item.trait_method).then(|| visibility_of(&item.function.vis)),
            parameter_positions: signature
                .inputs
                .iter()
                .map(|parameter| position(parameter.span()))
                .collect(),
            return_type_position: match &signature.output {
                ReturnType::Default => None,
                ReturnType::Type(_, ty) => Some(position(ty.span())),
            },
            header: self.header(signature),
            parameters: signature
                .inputs
                .iter()
                .map(|parameter| self.collapsed(parameter.span()))
                .collect(),
            parameter_paths: signature
                .inputs
                .iter()
                .map(|parameter| match parameter {
                    FnArg::Typed(PatType { ty, .. })
                    | FnArg::Receiver(Receiver {
                        kind: ReceiverKind::Typed(_, ty),
                        ..
                    }) => self.named_paths(parameter.span(), ty),
                    // `self` and `&self` write no type.
                    FnArg::Receiver(_) => Vec::new(),
                })
                .collect(),
            return_type: match &signature.output {
                ReturnType::Default => "()".to_owned(),
                ReturnType::Type(_, ty) => self.collapsed(ty.span()),
            },
            model: model.model,
        })
    }

    /// Where the drawn parts of the local flow `part` of `model` stand, its
    /// start node's label at `start`.
    fn places(&self, model: &Built, part: Option<usize>, start: Span) -> Places {
        let root = &model.analysis;
        let local = model.part(part);
        let flow = &local.analysis.flow;
        let headers = local.topology.cycle_boundaries.iter().map(|boundary| Node {
            id: NodeId::Block(boundary.header),
            kind: NodeKind::Cycle,
        });
        let nodes = local
            .topology
            .nodes
            .iter()
            .cloned()
            .chain(headers)
            .filter_map(|node| Some((node.id, self.range(root.node_span(part, &node)?))))
            .collect();
        let outputs = flow
            .blocks
            .iter()
            .enumerate()
            .flat_map(|(block, declaration)| {
                (0..declaration.outputs.len())
                    .map(move |output| ProducerId::BlockOutput { block, output })
            });
        let producers = (0..flow.flow_inputs.len())
            .map(ProducerId::FlowInput)
            .chain(outputs);
        let by_wire = root.captures(part);
        let (mut bindings, mut captures) = (BTreeMap::new(), BTreeMap::new());
        for producer in producers {
            bindings.insert(producer, self.range(root.binding(part, producer)));
            let spans = by_wire.get(&flow.wire(producer).to_string());
            let ranges = spans.into_iter().flatten().map(|&span| self.range(span));
            captures.insert(producer, ranges.collect());
        }
        Places {
            start: position(start),
            labels: flow
                .blocks
                .iter()
                .map(|block| position(block.span))
                .collect(),
            nodes,
            callees: flow
                .blocks
                .iter()
                .enumerate()
                .filter(|(_, block)| block.kind == BlockKind::Call)
                .map(|(index, block)| (index, self.range(block.callee_name().span())))
                .collect(),
            bindings,
            captures,
            ribbons: local.ribbons(),
        }
    }

    /// Reads the type at `path` within the file, as [`type_items`] lists it.
    ///
    /// # Errors
    ///
    /// Returns [`SourceError::TypeNotFound`] when `path` names no type the
    /// target compiles and [`SourceError::InvalidType`] when that type's
    /// annotations are not valid.
    pub fn ty(&self, path: &str) -> Result<SourceType, SourceError> {
        // Only code rustc rejects declares a path twice for one target.
        let Some((_, item)) = self.type_items().iter().find(|(listed, _)| listed == path) else {
            return Err(SourceError::TypeNotFound(path.to_owned()));
        };
        let declaration = type_declaration(item).map_err(|error| {
            let (line, column) = line_and_column(error.span());
            SourceError::InvalidType {
                name: path.to_owned(),
                line,
                column,
                message: error.to_string(),
            }
        })?;
        // Every form `type_items` lists has a name.
        let (Some((_, name, _)), Some(visibility)) = (parts(item), visibility(item)) else {
            return Err(SourceError::TypeNotFound(path.to_owned()));
        };
        let name = name.clone();
        // Relationships number in the order the fields list them.
        let mut relationships = Vec::new();
        let mut relationship = |relationship: &Relationship| {
            let target = self.collapsed(relationship.target.span());
            let to_self = target == "Self";
            relationships.push(SourceRelationship {
                // `Self` names the declaring type.
                target_range: self.range(if to_self {
                    name.span()
                } else {
                    cards::target_span(&relationship.target)
                }),
                target,
                to_self,
            });
            relationships.len() - 1
        };
        let form = self.form(&declaration.form, &mut relationship);
        Ok(SourceType {
            path: path.to_owned(),
            name: name.to_string(),
            name_range: self.range(name.span()),
            visibility: visibility_of(visibility),
            position: position(item.span()),
            description: declaration.description.clone(),
            form,
            generics: self.generics(&declaration.generics),
            representations: self.representations(item),
            relationships,
        })
    }

    /// A form as a card reads it, `relationship` numbering each relationship
    /// in the order the fields list them.
    fn form(
        &self,
        form: &TypeForm,
        relationship: &mut dyn FnMut(&Relationship) -> usize,
    ) -> kaalang_model::TypeForm {
        let mut field =
            |name: Option<&Ident>,
             visibility: &Visibility,
             description: Option<&String>,
             ty: &syn::Type,
             refers: Option<&Relationship>| kaalang_model::Field {
                name: name.map(|name| name.unraw().to_string()),
                visibility: visibility_of(visibility),
                description: description.cloned(),
                ty: self.collapsed(ty.span()),
                paths: self.named_paths(ty.span(), ty),
                relationship: refers.map(&mut *relationship),
            };
        let mut fields = |declared: &[Field]| -> Vec<kaalang_model::Field> {
            declared
                .iter()
                .map(|declared| {
                    let (description, refers) = match &declared.annotation {
                        None => (None, None),
                        Some(Annotation::Value(description)) => (Some(description), None),
                        Some(Annotation::Refer(relationship)) => {
                            (Some(&relationship.description), Some(relationship))
                        }
                    };
                    let name = declared.name.as_ref();
                    field(
                        name,
                        &declared.visibility,
                        description,
                        &declared.ty,
                        refers,
                    )
                })
                .collect()
        };
        match form {
            TypeForm::Struct(declared) => kaalang_model::TypeForm::Struct(fields(declared)),
            TypeForm::Union(declared) => kaalang_model::TypeForm::Union(fields(declared)),
            TypeForm::Enum(variants) => kaalang_model::TypeForm::Enum(
                variants
                    .iter()
                    .map(|variant| kaalang_model::Variant {
                        name: variant.name.unraw().to_string(),
                        case: variant.case.clone(),
                        fields: fields(&variant.fields),
                    })
                    .collect(),
            ),
            TypeForm::Alias(ty, refers) => {
                let refers = refers.as_ref();
                let description = refers.map(|relationship| &relationship.description);
                kaalang_model::TypeForm::Alias(field(
                    None,
                    &Visibility::Inherited,
                    description,
                    ty,
                    refers,
                ))
            }
        }
    }

    fn type_items(&self) -> &[(String, Item)] {
        self.types.get_or_init(|| type_items(&self.items))
    }

    /// The authored text under a span with every whitespace run collapsed to
    /// one space.
    fn collapsed(&self, span: Span) -> String {
        collapsed_text(&self.tokenized[span.byte_range()])
    }

    fn generics(&self, generics: &Generics) -> String {
        if generics.params.is_empty() {
            return String::new();
        }
        let parameters: Vec<String> = generics
            .params
            .iter()
            .map(|parameter| self.collapsed(parameter.span()))
            .collect();
        format!("<{}>", parameters.join(", "))
    }

    fn header(&self, signature: &Signature) -> String {
        let start = signature.span().byte_range().start;
        // The generics follow from the parameters the target keeps.
        let end = signature.generics.lt_token.map_or_else(
            || signature.paren_token.span.open().byte_range().start,
            |open| open.span.byte_range().start,
        );
        let keyword = signature.fn_token.span.byte_range();
        let mut header = self.tokenized[start..end].to_owned();
        header.replace_range(keyword.start - start..keyword.end - start, "");
        let mut authored = collapsed_text(&header);
        authored.push_str(&self.generics(&signature.generics));
        if let Some(where_clause) = &signature.generics.where_clause {
            authored.push(' ');
            authored.push_str(&self.collapsed(where_clause.span()));
        }
        authored
    }

    /// The authored arguments of each `repr` attribute of a struct, an enum,
    /// or a union. A `repr` under a `cfg_attr` that holds is one of them,
    /// since configuring the file expanded it.
    fn representations(&self, item: &Item) -> Vec<String> {
        let attributes = match item {
            Item::Struct(declaration) => &declaration.attrs,
            Item::Enum(declaration) => &declaration.attrs,
            Item::Union(declaration) => &declaration.attrs,
            _ => return Vec::new(),
        };
        attributes
            .iter()
            .filter(|attribute| attribute.path().is_ident("repr"))
            .filter_map(|attribute| match &attribute.meta {
                Meta::List(list) => {
                    let delimiters = list.delimiter.span();
                    Some(collapsed_text(
                        &self.tokenized[delimiters.open().byte_range().end
                            ..delimiters.close().byte_range().start],
                    ))
                }
                _ => None,
            })
            // An empty `repr()` leaves the default, as Rust reads it.
            .filter(|representation| !representation.is_empty())
            .collect()
    }
}

/// Bytes syn strips before tokenizing a whole Rust file.
fn source_prefix(text: &str, file: &syn::File) -> usize {
    usize::from(text.starts_with('\u{feff}')) * '\u{feff}'.len_utf8()
        + file.shebang.as_ref().map_or(0, String::len)
}

/// What a place in a source file declares that kaalang draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Declared {
    /// A flow, by its position among the file's flows and its file-local path.
    Flow(usize, String),
    /// A type, by its path within the file, and whether it is a datatype.
    Type(String, bool),
}

/// A method's path names its owner within its module; a free function's
/// already includes its inline modules.
fn flow_path(flow: &FlowItem) -> String {
    match flow.owner {
        Owner::Module => flow.path.clone(),
        Owner::Impl(_) | Owner::Trait(_) => format!("{}{}", flow.module, flow.path),
    }
}

/// Records where each function and type among `items` that has attributes
/// starts, at its first one, by where its name starts, before the target
/// removes any of them. One without attributes starts where its span does.
fn collect_starts(items: &[Item], starts: &mut BTreeMap<usize, usize>) {
    for item in items {
        let (attributes, name) = match item {
            Item::Fn(function) => (&function.attrs, &function.sig.ident),
            Item::Mod(module) => {
                if let Some((_, items)) = &module.content {
                    collect_starts(items, starts);
                }
                continue;
            }
            Item::Impl(block) => {
                for item in &block.items {
                    if let ImplItem::Fn(function) = item {
                        record(&function.attrs, &function.sig.ident, starts);
                    }
                }
                continue;
            }
            Item::Trait(declaration) => {
                for item in &declaration.items {
                    if let TraitItem::Fn(function) = item {
                        record(&function.attrs, &function.sig.ident, starts);
                    }
                }
                continue;
            }
            item => match parts(item) {
                Some((attributes, name, _)) => (attributes, name),
                None => continue,
            },
        };
        record(attributes, name, starts);
    }
}

/// Where a type item runs without its attributes, from its first token to its
/// last: a whole item's span would rebuild its tokens.
fn type_bounds(item: &Item) -> Option<Range<usize>> {
    let (visibility, keyword, end) = match item {
        Item::Struct(declaration) => (
            &declaration.vis,
            declaration.struct_token.span,
            match (&declaration.fields, declaration.semi_token) {
                (_, Some(semi)) => semi.spans[0],
                (Fields::Named(fields), None) => fields.brace_token.span.close(),
                _ => return None,
            },
        ),
        Item::Enum(declaration) => (
            &declaration.vis,
            declaration.enum_token.span,
            declaration.brace_token.span.close(),
        ),
        Item::Union(declaration) => (
            &declaration.vis,
            declaration.union_token.span,
            declaration.fields.brace_token.span.close(),
        ),
        Item::Type(declaration) => (
            &declaration.vis,
            declaration.type_token.span,
            declaration.semi_token.spans[0],
        ),
        _ => return None,
    };
    let start = match visibility {
        Visibility::Public(token) => token.span,
        Visibility::Restricted(restricted) => restricted.pub_token.span,
        Visibility::Inherited => keyword,
    };
    Some(start.byte_range().start..end.byte_range().end)
}

fn record(attributes: &[Attribute], name: &Ident, starts: &mut BTreeMap<usize, usize>) {
    if let Some(first) = attributes.first() {
        starts.insert(
            name.span().byte_range().start,
            first.pound_token.span.byte_range().start,
        );
    }
}

/// The 1-based line and column where `span` starts in the text its file was
/// parsed from.
#[must_use]
pub fn line_and_column(span: Span) -> (usize, usize) {
    let start = span.start();
    (start.line, start.column + 1)
}

fn visibility_of(visibility: &Visibility) -> kaalang_model::Visibility {
    match visibility {
        Visibility::Public(_) => kaalang_model::Visibility::Public,
        Visibility::Restricted(_) => kaalang_model::Visibility::Restricted,
        Visibility::Inherited => kaalang_model::Visibility::Inherited,
    }
}

fn position(span: Span) -> Position {
    let (line, column) = line_and_column(span);
    Position { line, column }
}

fn invalid_flow(name: &str, error: &syn::Error) -> SourceError {
    let (line, column) = line_and_column(error.span());
    SourceError::InvalidFlow {
        name: name.to_owned(),
        line,
        column,
        message: error.to_string(),
    }
}

fn visibility(item: &Item) -> Option<&Visibility> {
    match item {
        Item::Struct(declaration) => Some(&declaration.vis),
        Item::Enum(declaration) => Some(&declaration.vis),
        Item::Union(declaration) => Some(&declaration.vis),
        Item::Type(declaration) => Some(&declaration.vis),
        _ => None,
    }
}

fn collapsed_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const COPY: &str = "fn copy(input: u8) -> u8 {\n    #[kaa::action(\"Return the input\")]\n    let end = |input| { input };\n    |end| return end;\n}\n";

    /// What reading the first flow of `source` for no target fails with.
    fn flow_error(source: &str) -> SourceError {
        SourceFile::parse(source, CfgSet::EMPTY)
            .and_then(|file| file.flow(0, &|_| false).map(|_| ()))
            .expect_err("the source declares no valid flow")
    }

    #[test]
    fn a_type_is_selected_by_its_path_annotated_or_not() {
        let source = "mod model { #[kaa(\"\")] struct Empty; }\nstruct Plain { id: u32 }\n";
        let file = SourceFile::parse(source, CfgSet::EMPTY).unwrap();

        assert_eq!(
            file.ty("Missing").err(),
            Some(SourceError::TypeNotFound("Missing".into()))
        );
        assert!(matches!(
            file.ty("model::Empty"),
            Err(SourceError::InvalidType { name, line: 1, .. }) if name == "model::Empty"
        ));
        assert!(file.ty("Plain").is_ok_and(|ty| ty.fields()[0].ty == "u32"));
    }

    #[test]
    fn a_type_is_read_as_its_target_compiles_it() {
        let source = "#[cfg(unix)]\nstruct Handle(u8, #[cfg(windows)] isize);\n#[cfg(not(unix))]\nstruct Handle(u16);\n#[cfg(windows)]\nstruct Raw;\n";
        let unix: CfgSet = "unix".parse().unwrap();
        let types = |target| {
            let file = SourceFile::parse(source, target).unwrap();
            let ty = file.ty("Handle").ok()?;
            Some(
                ty.fields()
                    .into_iter()
                    .map(|field| field.ty.clone())
                    .collect::<Vec<_>>(),
            )
        };

        assert_eq!(types(&unix), Some(vec!["u8".to_owned()]));
        assert_eq!(types(CfgSet::EMPTY), Some(vec!["u16".to_owned()]));
        assert_eq!(
            SourceFile::parse(source, &unix).unwrap().ty("Raw").err(),
            Some(SourceError::TypeNotFound("Raw".into()))
        );
    }

    #[test]
    fn a_type_numbers_its_fields_relationships_in_source_order() {
        let source = r#"#[kaa] enum Approval {
            Named(#[kaa::refer(Member, "One.")] Vec< u8 >),
            Quorum { votes: u16, #[kaa::refer(directory :: Team, "Two.")] voters: u32 },
        }
        #[kaa] #[kaa::refer(Member, "The member.")] type MemberRef = u64;"#;
        let file = SourceFile::parse(source, CfgSet::EMPTY).unwrap();

        let approval = file
            .ty("Approval")
            .unwrap_or_else(|error| panic!("{error}"));
        let fields = |ty: &SourceType| -> Vec<(String, Option<String>)> {
            let target = |at: usize| ty.relationships[at].target.clone();
            let fields = ty.fields().into_iter();
            fields
                .map(|field| (field.ty.clone(), field.relationship.map(target)))
                .collect()
        };
        let named = |ty: &str, target: Option<&str>| (ty.to_owned(), target.map(str::to_owned));
        assert_eq!(
            fields(&approval),
            [
                named("Vec< u8 >", Some("Member")),
                named("u16", None),
                named("u32", Some("directory :: Team")),
            ]
        );
        let alias = file
            .ty("MemberRef")
            .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(fields(&alias), [named("u64", Some("Member"))]);
    }

    #[test]
    fn a_representation_under_a_cfg_attr_counts_when_it_holds() {
        let source = "#[kaa] #[repr(C)] #[repr(align(8))] struct Combined(u8);\n#[kaa] #[cfg_attr(unix, cfg_attr(target_pointer_width = \"64\", repr(C)))] struct Conditional(u8);\n";
        let unix: CfgSet = "unix\ntarget_pointer_width=\"64\"".parse().unwrap();
        let representations = |path, target| {
            let file = SourceFile::parse(source, target).unwrap();
            file.ty(path).map(|ty| ty.representations).ok()
        };

        assert_eq!(
            representations("Combined", CfgSet::EMPTY),
            Some(vec!["C".to_owned(), "align(8)".to_owned()])
        );
        assert_eq!(
            representations("Conditional", &unix),
            Some(vec!["C".to_owned()])
        );
        assert_eq!(representations("Conditional", CfgSet::EMPTY), Some(vec![]));
    }

    #[test]
    fn a_type_lists_the_generic_parameters_its_target_compiles() {
        let source = "struct Handle<#[cfg(windows)] W, #[cfg(unix)] U>(u8);\n";
        let unix: CfgSet = "unix".parse().unwrap();
        let generics = |target| {
            let file = SourceFile::parse(source, target).unwrap();
            file.ty("Handle").map(|ty| ty.generics).ok()
        };

        assert_eq!(generics(&unix).as_deref(), Some("<U>"));
        assert_eq!(generics(CfgSet::EMPTY).as_deref(), Some(""));
    }

    #[test]
    fn a_flow_lists_the_parameters_its_target_compiles() {
        let source = "#[kaa]\nfn copy<#[cfg(windows)] W, #[cfg(unix)] U>(#[cfg(windows)] raw: W, #[cfg(unix)] input: U) -> U {\n    #[kaa::action(\"Return the input\")]\n    let end = |input| { input };\n    |end| return end;\n}\n";
        let unix: CfgSet = "unix".parse().unwrap();

        let flow = SourceFile::parse(source, &unix)
            .unwrap()
            .flow(0, &|_| false)
            .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(flow.header, "copy<U>");
        assert_eq!(flow.parameters, ["input: U"]);
        assert_eq!(flow.return_type, "U");
    }

    #[test]
    fn a_header_keeps_its_qualifiers_and_where_clause_without_the_keyword() {
        let source = format!(
            "#[kaa]\npub const  unsafe fn copy<T>(input: u8) -> u8\nwhere\n    T: Copy,\n{}",
            COPY.split_once("-> u8 ").unwrap().1
        );

        let flow = SourceFile::parse(&source, CfgSet::EMPTY)
            .unwrap()
            .flow(0, &|_| false)
            .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(flow.header, "const unsafe copy<T> where T: Copy,");
    }

    #[test]
    fn a_flow_is_found_under_a_reexported_attribute() {
        let source = format!("#[facade::kaa]\n{COPY}");
        let file = SourceFile::parse(&source, CfgSet::EMPTY).unwrap();
        assert!(file.flow(0, &|_| false).is_ok());
    }

    #[test]
    fn a_stages_ranges_count_the_byte_order_mark_and_the_shebang() {
        let source = "\u{feff}#!/usr/bin/env rustx\n#[kaa] fn settle(flag: bool) -> u8 {
            #[kaa::question(\"Big?\")]
            let (yes, no) = |flag| flag;
            #[kaa::action(\"Take one.\")]
            let base = |yes| 1u8;
            #[kaa::action(\"Take two.\")]
            let base = |no| 2u8;
            #[kaa::action(\"Begin.\")]
            let go = |&base| ();
            #[kaa::stage(\"Return it.\")]
            |go| {
                |base| return base;
            };
        }";
        let flow = SourceFile::parse(source, CfgSet::EMPTY)
            .unwrap()
            .flow(0, &|_| false)
            .unwrap_or_else(|error| panic!("{error}"));
        let stage = &flow.places[1];
        let at = |context: &str, word: &str| {
            let start = source.find(context).unwrap() + context.find(word).unwrap();
            start..start + word.len()
        };
        let shared = crate::ProducerId::FlowInput(0);
        let entry = crate::ProducerId::FlowInput(2);
        let start = &stage.nodes[&crate::topology::NodeId::Start];
        assert_eq!(start.start, at("#[kaa::stage", "#").start);
        // A wire the stage shares binds where preparation first binds it.
        assert_eq!(stage.bindings[&shared], at("let base", "base"));
        assert_eq!(stage.bindings[&entry], at("|go| {", "go"));
        assert_eq!(stage.captures[&shared], [at("|base| return", "base")]);
    }

    #[test]
    fn a_flows_ranges_count_the_byte_order_mark_and_the_shebang() {
        let source = "\u{feff}#!/usr/bin/env rustx\n#[kaa] fn run(value: u8) -> u8 {
            #[kaa::call]
            let end = |value| math::twice(value);
            |end| return end;
        }";
        let flow = SourceFile::parse(source, CfgSet::EMPTY)
            .unwrap()
            .flow(0, &|_| false)
            .unwrap_or_else(|error| panic!("{error}"));
        let places = &flow.places[0];
        let text = |range: &std::ops::Range<usize>| &source[range.clone()];
        let input = crate::ProducerId::FlowInput(0);
        assert_eq!(text(&places.nodes[&crate::topology::NodeId::Start]), "run");
        assert_eq!(text(&places.callees[&0]), "twice");
        assert_eq!(text(&places.bindings[&input]), "value");
        assert_eq!(
            places.captures[&input].iter().map(text).collect::<Vec<_>>(),
            ["value"]
        );
    }

    #[test]
    fn a_cycle_collapses_by_where_its_attribute_starts_in_the_text() {
        let source = format!(
            "\u{feff}{}",
            include_str!("../../../kaalang/tests/flow/cycle/nested_cycles.rs")
        );
        let inner = source.find("#[kaa::cycle(\"Advance the inner").unwrap();

        let flow = SourceFile::parse(&source, CfgSet::EMPTY)
            .unwrap()
            .flow(0, &|start| start == inner)
            .unwrap_or_else(|error| panic!("{error}"));
        let blocks = &flow.model.flow.blocks;
        let collapsed = flow
            .model
            .topology
            .nodes
            .iter()
            .filter_map(|node| match node.id {
                crate::topology::NodeId::Block(block)
                    if node.kind == crate::topology::NodeKind::Cycle =>
                {
                    blocks[block].description.as_deref()
                }
                _ => None,
            });
        assert_eq!(
            collapsed.collect::<Vec<_>>(),
            ["Advance the inner counter to the outer counter."]
        );
    }

    #[test]
    fn a_flow_lists_the_cycles_a_collapsed_one_hides_by_where_they_start() {
        let source = format!(
            "\u{feff}{}",
            include_str!("../../../kaalang/tests/flow/cycle/nested_cycles.rs")
        );
        let start = |description: &str| {
            let attribute = format!("#[kaa::cycle(\"{description}\")]");
            (source.find(&attribute).unwrap(), description.to_owned())
        };
        let outer = start("Advance the outer counter to the limit.");
        let inner = start("Advance the inner counter to the outer counter.");

        let flow = SourceFile::parse(&source, CfgSet::EMPTY)
            .unwrap()
            .flow(0, &|at| at == outer.0)
            .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(flow.cycles, [outer, inner]);
    }

    /// What `source`, read for `target`, declares where `marker` starts.
    fn declared(source: &str, target: &CfgSet, marker: &str) -> Option<Declared> {
        let offset = source.find(marker).expect("the source has the marker");
        declared_at(&SourceFile::parse(source, target).unwrap(), offset)
    }

    /// What `file` declares at `offset`, as an editor finds the caret's
    /// declaration among the ranges: the last one that holds it.
    fn declared_at(file: &SourceFile<'_>, offset: usize) -> Option<Declared> {
        file.declared_ranges()
            .into_iter()
            .rfind(|(range, _)| range.contains(&offset) || range.end == offset)
            .map(|(_, declared)| declared)
    }

    const DECLARED: &str = "/// A flow.\n#[kaa]\nfn first(input: u8) -> u8 {\n    |input| return input;\n}\n\nmod model {\n    pub struct Member { id: u8 }\n    impl Member {\n        #[kaa]\n        fn second(input: u8) -> u8 {\n            |input| return input;\n        }\n    }\n}\n";

    #[test]
    fn a_flow_is_declared_from_its_first_attribute_to_just_past_its_end() {
        for marker in ["/// A flow", "#[kaa]\nfn first", "first(", "\n\nmod"] {
            assert_eq!(
                declared(DECLARED, CfgSet::EMPTY, marker),
                Some(Declared::Flow(0, "first".into())),
                "{marker:?}"
            );
        }
    }

    #[test]
    fn a_method_in_a_module_is_declared_as_a_flow() {
        assert_eq!(
            declared(DECLARED, CfgSet::EMPTY, "fn second"),
            Some(Declared::Flow(1, "model::Member::second".into()))
        );
    }

    #[test]
    fn a_type_in_a_module_is_declared_by_its_path() {
        assert_eq!(
            declared(DECLARED, CfgSet::EMPTY, "id: u8"),
            Some(Declared::Type("model::Member".into(), false))
        );
    }

    #[test]
    fn a_type_marked_kaa_is_declared_as_a_datatype() {
        let source = "#[kaalang::kaa]\nstruct Marked;\nstruct Plain;\n";
        assert_eq!(
            declared(source, CfgSet::EMPTY, "struct Marked"),
            Some(Declared::Type("Marked".into(), true))
        );
        assert_eq!(
            declared(source, CfgSet::EMPTY, "struct Plain"),
            Some(Declared::Type("Plain".into(), false))
        );
    }

    #[test]
    fn nothing_is_declared_between_declarations_or_in_a_module_header() {
        for marker in ["\nmod", "mod model", "impl Member"] {
            assert_eq!(
                declared(DECLARED, CfgSet::EMPTY, marker),
                None,
                "{marker:?}"
            );
        }
    }

    #[test]
    fn a_cfg_that_holds_starts_its_declaration() {
        let source = "#[cfg(unix)]\n#[kaa]\nfn flow(input: u8) -> u8 {\n    |input| return input;\n}\n#[cfg(unix)]\nstruct Kept;\n#[cfg(windows)]\nstruct Removed;\n";
        let unix: CfgSet = "unix".parse().unwrap();

        assert_eq!(
            declared(source, &unix, "#[cfg(unix)]"),
            Some(Declared::Flow(0, "flow".into()))
        );
        assert_eq!(
            declared(source, &unix, "#[cfg(unix)]\nstruct"),
            Some(Declared::Type("Kept".into(), false))
        );
        assert_eq!(declared(source, &unix, "struct Removed"), None);
    }

    #[test]
    fn a_flow_marked_through_a_cfg_attr_is_declared_from_it() {
        let source =
            "#[cfg_attr(unix, kaa)]\nfn flow(input: u8) -> u8 {\n    |input| return input;\n}\n";
        let unix: CfgSet = "unix".parse().unwrap();

        assert_eq!(
            declared(source, &unix, "#[cfg_attr"),
            Some(Declared::Flow(0, "flow".into()))
        );
        assert_eq!(declared(source, CfgSet::EMPTY, "fn flow"), None);
    }

    #[test]
    fn offsets_count_the_byte_order_mark_and_the_shebang() {
        let source = format!("\u{feff}#!/usr/bin/env rustx\n{DECLARED}");

        assert_eq!(declared(&source, CfgSet::EMPTY, "\u{feff}"), None);
        assert_eq!(declared(&source, CfgSet::EMPTY, "rustx"), None);
        assert_eq!(
            declared(&source, CfgSet::EMPTY, "first("),
            Some(Declared::Flow(0, "first".into()))
        );
    }

    #[test]
    fn text_that_is_not_rust_is_a_parse_error() {
        assert!(matches!(flow_error("fn"), SourceError::Parse { .. }));
    }

    #[test]
    fn the_next_declaration_owns_the_byte_where_it_starts() {
        let source = "#[kaa] fn a() {}#[kaa] fn b() {}struct C;struct D;#[kaa] fn e() {}";
        for (marker, expected) in [
            ("#[kaa] fn b", Declared::Flow(1, "b".into())),
            ("struct C", Declared::Type("C".into(), false)),
            ("struct D", Declared::Type("D".into(), false)),
            ("#[kaa] fn e", Declared::Flow(2, "e".into())),
        ] {
            assert_eq!(declared(source, CfgSet::EMPTY, marker), Some(expected));
        }
    }

    #[test]
    fn a_moved_method_is_found_by_its_path_including_its_module() {
        let source = "mod a { impl Owner { #[kaa] fn run() { || return; } } }\nmod b { impl Owner { #[kaa] fn run() { || return; } } }";
        let file = SourceFile::parse(source, CfgSet::EMPTY).unwrap();
        let Declared::Flow(position, path) =
            declared_at(&file, source.rfind("run").unwrap()).unwrap()
        else {
            panic!("the cursor is in a flow");
        };
        let edited = format!("#[kaa] fn start() {{ || return; }}\n{source}");
        let file = SourceFile::parse(&edited, CfgSet::EMPTY).unwrap();
        let method = file
            .flow_named(&path, position, &|_| false)
            .unwrap()
            .unwrap();
        // The edit put `mod b` on the third line.
        assert_eq!(method.places[0].start.line, 3);
        assert!(
            file.flow_named("b::Owner::gone", position, &|_| false)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn the_position_disambiguates_a_flow_path_while_editing() {
        let source = "#[kaa] fn run() { || return; }\n#[kaa] fn run(input: u8) -> u8 { |input| return input; }";
        let file = SourceFile::parse(source, CfgSet::EMPTY).unwrap();
        let flow = file.flow_named("run", 1, &|_| false).unwrap().unwrap();
        assert_eq!(flow.parameters, ["input: u8"]);
    }

    #[test]
    fn a_flow_marked_through_the_crate_path_is_found() {
        let source = format!("#[kaalang::kaa]\n{COPY}");

        assert!(
            SourceFile::parse(&source, CfgSet::EMPTY)
                .unwrap()
                .flow(0, &|_| false)
                .is_ok()
        );
    }

    #[test]
    fn kaa_arguments_are_an_invalid_flow() {
        for attribute in ["kaa", "kaalang::kaa"] {
            assert_eq!(
                flow_error(&format!("#[{attribute}(unexpected)]\n{COPY}")),
                SourceError::InvalidFlow {
                    name: "copy".into(),
                    line: 1,
                    column: 1,
                    message: "#[kaa] on a function does not accept arguments".into(),
                }
            );
        }
    }

    #[test]
    fn a_flow_takes_one_active_attribute() {
        let source = format!("#[kaa]\n#[cfg_attr(unix, kaalang::kaa)]\n{COPY}");
        let enabled = SourceFile::parse(&source, &"unix".parse().unwrap()).unwrap();
        assert!(matches!(
            enabled.flow(0, &|_| false),
            Err(SourceError::InvalidFlow { line: 2, message, .. })
                if message == "a function takes one `#[kaa]` attribute"
        ));
        let disabled = SourceFile::parse(&source, CfgSet::EMPTY).unwrap();
        assert!(disabled.flow(0, &|_| false).is_ok());
    }

    #[test]
    fn a_raw_cfg_attribute_configures_like_a_plain_one() {
        let source = r#"
            mod sample {
                #[kaalang::kaa]
                fn flow(#[r#cfg_attr(all(), r#cfg(any()))] (a,b): (u8,u8), value: u8) -> u8 {
                    |value| return value;
                }
                struct Destination;
                #[kaalang::kaa("The owner.")]
                struct Owner<#[r#cfg(any())] Destination> {
                    #[r#cfg_attr(all(), kaa::refer(Destination, "The destination."))] id: u8,
                }
            }
        "#;
        let source = SourceFile::parse(source, CfgSet::EMPTY).unwrap();
        assert_eq!(
            source.flow(0, &|_| false).unwrap().parameters,
            ["value: u8"]
        );
        let owner = source.ty("sample::Owner").unwrap();
        assert_eq!(owner.description.as_deref(), Some("The owner."));
        assert_eq!(owner.relationships.len(), 1);
    }

    #[test]
    fn a_model_error_is_reported_at_its_source_position() {
        let source = "#[kaa]\nfn invalid(input: u8) -> u8 {\n    #[kaa::action(\"Copy the input\")]\n    let input = |input| { input };\n    |input| return input;\n}\n";

        assert_eq!(
            flow_error(source),
            SourceError::InvalidFlow {
                name: "invalid".into(),
                line: 4,
                column: 9,
                message: "a kaalang block output must not reuse a flow input name".into(),
            }
        );
    }

    /// Language validation rejects this before a renderer can receive a plan
    /// that repeats the shared consumer.
    #[test]
    fn a_late_alternative_producer_is_an_invalid_flow() {
        let source = r#"#[kaa]
fn invalid(condition: bool) -> u32 {
    #[kaa::question("Choose a value")]
    let (yes, no) = |condition| { condition };

    #[kaa::action("Build the first value")]
    let selected = |yes| { 1 };

    #[kaa::action("Use the selected value")]
    let end = |selected| { selected };

    #[kaa::action("Build the later alternative")]
    let selected = |no| { 2 };

    |end| return end;
}
"#;

        assert_eq!(
            flow_error(source),
            SourceError::InvalidFlow {
                name: "invalid".into(),
                line: 13,
                column: 9,
                message: "every producer of a kaalang wire must be declared before its consumers"
                    .into(),
            }
        );
    }

    #[test]
    fn source_prefixes_preserve_labels_and_error_locations() {
        const SOURCE: &str =
            "#[kaa]\nfn idéntity(value: u32) -> u32 {\n    |value| return value;\n}\n";
        const PREFIXES: [(&str, usize); 4] = [
            ("", 0),
            ("\u{feff}", 0),
            ("#!/usr/bin/env rustx\n", 1),
            ("\u{feff}#!/usr/bin/env rustx\r\n", 1),
        ];

        let labels = |source: &str| {
            let flow = SourceFile::parse(source, CfgSet::EMPTY)
                .unwrap()
                .flow(0, &|_| false)
                .unwrap_or_else(|error| panic!("{error}"));
            (flow.header, flow.parameters, flow.return_type)
        };
        let reference = labels(SOURCE);
        assert_eq!(
            reference,
            (
                "idéntity".to_owned(),
                vec!["value: u32".to_owned()],
                "u32".to_owned()
            )
        );
        for (prefix, _) in PREFIXES {
            assert_eq!(labels(&format!("{prefix}{SOURCE}")), reference);
        }
        assert_eq!(
            labels(&format!("#![allow(dead_code)]\n{SOURCE}")),
            reference
        );

        let invalid = [
            "fn invalid(",
            "#[kaa]\nfn invalid(input: u8) -> u8 {\n    #[kaa::action(\"Copy\")]\n    let input = |input| input;\n    |input| return input;\n}\n",
        ];
        let location = |error: &SourceError| match error {
            SourceError::Parse { line, column, .. }
            | SourceError::InvalidFlow { line, column, .. } => (*line, *column),
            other => panic!("expected a source-spanned error, got {other:?}"),
        };
        for source in invalid {
            let expected = flow_error(source);
            let (line, column) = location(&expected);
            for (prefix, added_lines) in PREFIXES {
                let error = flow_error(&format!("{prefix}{source}"));
                assert_eq!(location(&error), (line + added_lines, column));
                assert_eq!(
                    std::mem::discriminant(&error),
                    std::mem::discriminant(&expected)
                );
            }
        }
    }
}
