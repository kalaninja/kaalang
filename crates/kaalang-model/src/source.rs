//! Where the parts of a flow or a type stand in the text they were read from,
//! and what a drawing reports beside them. Ranges are bytes of the text as
//! given, a byte order mark and a shebang line included, unless a field names
//! another text.

use std::{collections::BTreeMap, ops::Range};

#[cfg(doc)]
use crate::topology::Topology;
use crate::{ProducerId, SemanticModel, topology::NodeId};

/// One flow of a source file, validated, with the text its diagram quotes from
/// its signature.
pub struct SourceFlow {
    /// The flow's path within the file.
    pub path: String,
    pub name: String,
    /// The function's own visibility, or none for a trait's method.
    pub visibility: Option<Visibility>,
    /// Its model, with each cycle the caller collapsed as one node.
    pub model: SemanticModel,
    /// Each of its cycles, those inside a collapsed one too, in source order:
    /// where its attribute starts, in bytes of the text as given, which is how
    /// the caller names the cycles to collapse, and its description.
    pub cycles: Vec<(usize, String)>,
    /// The authored header without its parameters and return type: the
    /// qualifiers and the name, then the generic parameters the target keeps
    /// and the where clause.
    pub header: String,
    /// The authored parameters the target keeps, in order.
    pub parameters: Vec<String>,
    /// The paths each of those parameters' types names, in its quoted text.
    pub parameter_paths: Vec<Vec<NamedPath>>,
    /// The authored return type, or `()` when the signature has none.
    pub return_type: String,
    /// Where each local flow's drawn parts stand: the flow itself or its
    /// preparation, then each stage.
    pub places: Vec<Places>,
    /// Where each parameter of the signature starts, in order.
    pub parameter_positions: Vec<Position>,
    /// Where the authored return type starts, when the signature has one.
    pub return_type_position: Option<Position>,
}

/// Where a construct starts: a 1-based line, and a 1-based column counted in
/// characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

/// Where the drawn parts of one local flow stand in its source.
#[derive(Clone, Debug)]
pub struct Places {
    /// Where the start node's label stands: the flow's signature, or the header
    /// of the stage it draws.
    pub start: Position,
    /// Where each block starts, which a label of the block reports an invalid
    /// character at.
    pub labels: Vec<Position>,
    /// The source each drawn node stands for: where its block starts, at its
    /// kind attribute. Start stands for the flow's name, a stage's entry for its
    /// stage and a transition for the stage it selects, each at the stage's
    /// attribute, end for the `return`, a for cycle's caps for their cycle, a
    /// case for its `match` arm, and an expanded cycle's header for its cycle.
    /// End stands for nothing in a part without a `return`.
    pub nodes: BTreeMap<NodeId, Range<usize>>,
    /// Each call block's callee name: the last segment of its path.
    pub callees: BTreeMap<usize, Range<usize>>,
    /// Where each producer binds its wire: in the signature, or in an output
    /// pattern. A stage's entry is bound where the stage's header names it, and
    /// a wire a stage shares with preparation where preparation binds it.
    pub bindings: BTreeMap<ProducerId, Range<usize>>,
    /// Where the expansion binds each producer's wire to a block's own name for
    /// it: each capture the expansion copies from the source, a borrow binding a
    /// reference to the wire's value. A wire preparation shares with a stage
    /// counts the stage's captures too.
    pub captures: BTreeMap<ProducerId, Vec<Range<usize>>>,
    pub ribbons: Ribbons,
}

/// The ribbon of each drawn connection and junction of one local flow. A wire
/// stands as its producer; once alternative producers meet, the first of them
/// stands for the merged wire. A connection that carries different wires in
/// different executions carries them all.
#[derive(Clone, Debug)]
pub struct Ribbons {
    /// Per connection, in [`Topology::connections`] order, in source order.
    pub connections: Vec<Vec<ProducerId>>,
    /// Per back edge, in [`Topology::back_edges`] order, in source order.
    pub back_edges: Vec<Vec<ProducerId>>,
    /// Per junction, in [`Topology::junctions`] order, in source order: what
    /// reaches it and is captured there or further along.
    pub junctions: Vec<Vec<ProducerId>>,
}

/// One type of a source file, with the text its card quotes from the
/// declaration.
#[derive(Clone, Debug)]
pub struct SourceType {
    /// The type's path within the file.
    pub path: String,
    /// Its name in its declaration.
    pub name: String,
    pub name_range: Range<usize>,
    pub visibility: Visibility,
    /// Where the declaration starts, which a label of its card reports an
    /// invalid character at.
    pub position: Position,
    /// The description from `#[kaa("description")]`, if any.
    pub description: Option<String>,
    /// Its form, with every field in source order.
    pub form: TypeForm,
    /// The generic parameters the target keeps, each as authored, between
    /// angle brackets, or nothing when it keeps none.
    pub generics: String,
    /// The authored arguments of each `repr` attribute that has any, in source
    /// order. An alias has none.
    pub representations: Vec<String>,
    /// Every relationship, in the order its fields declare them.
    pub relationships: Vec<SourceRelationship>,
}

impl SourceType {
    /// Every field in the order `form` lists them, or an alias's right-hand
    /// side alone.
    #[must_use]
    pub fn fields(&self) -> Vec<&Field> {
        match &self.form {
            TypeForm::Struct(fields) | TypeForm::Union(fields) => fields.iter().collect(),
            TypeForm::Enum(variants) => variants
                .iter()
                .flat_map(|variant| &variant.fields)
                .collect(),
            TypeForm::Alias(right) => vec![right],
        }
    }
}

/// A type's declaration form with its immediate structure.
#[derive(Clone, Debug)]
pub enum TypeForm {
    Struct(Vec<Field>),
    Enum(Vec<Variant>),
    Union(Vec<Field>),
    /// The alias's right-hand side, as a field with no name, `Inherited`, and
    /// described by the alias's own relationship, if it has one.
    Alias(Field),
}

#[derive(Clone, Debug)]
pub struct Variant {
    /// Without a raw prefix.
    pub name: String,
    /// The description from `#[kaa::case("description")]`, if any.
    pub case: Option<String>,
    pub fields: Vec<Field>,
}

#[derive(Clone, Debug)]
pub struct Field {
    /// Without a raw prefix; `None` for a tuple field, which is named by its
    /// position.
    pub name: Option<String>,
    /// As declared; `Inherited` on every enum-variant field.
    pub visibility: Visibility,
    /// The description of its annotation: the value's, or the relationship's.
    pub description: Option<String>,
    /// Its authored type, each whitespace run one space.
    pub ty: String,
    /// The paths `ty` names.
    pub paths: Vec<NamedPath>,
    /// Its relationship's position among [`SourceType::relationships`].
    pub relationship: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    /// `pub`.
    Public,
    /// `pub(crate)`, `pub(super)`, `pub(self)` or `pub(in path)`.
    Restricted,
    /// None written.
    Inherited,
}

/// One path a type's text names, as a card or a parameter panel quotes the
/// text.
#[derive(Clone, Debug)]
pub struct NamedPath {
    /// Where the path stands in the collapsed text, without generic arguments.
    pub range: Range<usize>,
    /// Its last segment, where an engine resolves the path.
    pub segment: Range<usize>,
}

/// A relationship's target as a card quotes it.
#[derive(Clone, Debug)]
pub struct SourceRelationship {
    /// As authored.
    pub target: String,
    /// Where it names its type, for an engine to resolve: its last segment, or
    /// the declaring type's name for `Self`.
    pub target_range: Range<usize>,
    /// Whether it is `Self`, the declaring type.
    pub to_self: bool,
}
