//! Where the parts of a flow or a type stand in the text they were read from.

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
}
