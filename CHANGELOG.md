# Changelog

## 0.4.0 - unreleased

### Breaking

- A choice body is always a `match`: a placeholder `todo!()` goes in an arm, and
  a whole-body `todo!()` is rejected.

### Added

- The VS Code extension shows the flow or type at the cursor. Click a connection
  or merge to inspect the wires it carries. Ctrl-click (Cmd-click on macOS) a
  node, wire name, or type path to open its source or definition.
- The RustRover plugin shows the same diagrams in an editor tab.
- In both IDEs, each cycle has a button that collapses or expands it alone.
- In both IDEs, each diagram shrinks to fit the view's width until it is zoomed
  with Ctrl+wheel (Cmd+wheel on macOS) or the toolbar; the zoom or the fit is
  kept across restarts.
- `cargo kaalang diagram --scale` multiplies the SVG's displayed size.

## 0.3.0 - 2026-11-12

### Breaking

- The attribute is `#[kaa]`, or `#[kaalang::kaa]`, instead of `#[kaalang]`, and
  block attributes take its namespace: `#[kaa::action("...")]` instead of
  `#[action("...")]`. See [RFC 0009](docs/rfcs/0009-types.md).
- `cargo kaalang diagram --flow` takes the flow's Rust path from the crate root,
  as `review::Report::approve` or `'<&Report as Approve>::approve'`, instead of
  a source file and a bare name, and searches the whole cargo workspace; `-p`
  picks the package. The default output is named after the last path segment.
- Only Rust 2024 crates are supported.
- The minimum supported Rust version is 1.99.

### Added

- Type diagrams. `#[kaa]` marks structs, enums, unions, and type aliases as
  datatypes; fields take `kaa::value` or `kaa::refer`, variants `kaa::case`.
  `cargo kaalang diagram --type <path>` draws a type under every datatype that
  refers to it, and `--columns` sets the cards per row. See
  [RFC 0009](docs/rfcs/0009-types.md).
- `cargo kaalang diagram` reads the workspace for one compilation target:
  `--target`, the host by default, and cargo's feature flags decide which `cfg`
  and `cfg_attr` hold.
- Diagrams mark visibility before a name as UML does: `+` for `pub`, `~` for a
  restricted form, `-` for private.

## 0.2.0 - 2026-10-05

### Breaking

- A loop cycle is written `loop { ... }` and repeats only at `continue`; it no
  longer completes with `break` or at the end of its body. It declares named
  outputs, each produced by a same-named wire in its body, and a tuple of
  outputs declares alternative exits instead of simultaneous results. Its header
  names at most one gate wire instead of a capture list, and inner blocks
  capture outer wires directly. See
  [RFC 0007](docs/rfcs/0007-language-refinements.md) and
  [RFC 0008](docs/rfcs/0008-cycle-forms.md).
- A block body can no longer read or assign a flow parameter it does not
  capture.
- The `--collapse-loops` option is renamed `--collapse-cycles`.
- Descriptions are restricted Markdown: existing `*`, `_`, `` ` ``, `~`, `^`,
  `$`, supported tags, a leading `>`, backslash escapes, and `&...;` character
  references render as notation unless escaped with a backslash. See
  [RFC 0005](docs/rfcs/0005-markdown.md).

### Added

- `for` cycles: `#[cycle("...")] |captures| for item in items { ... }` runs its
  body once per item of a Rust iterator, drawn between a for-entry and a for-end
  node. See [RFC 0008](docs/rfcs/0008-cycle-forms.md).
- Stages: named steps of a state machine whose dispatcher the compiler
  generates. See [RFC 0006](docs/rfcs/0006-stages.md).
- Formatted descriptions: bold, italic, strikethrough, code, superscript,
  subscript, quotes, underline, highlight, palette colors, and TeX formulas.

## 0.1.0 - 2026-09-20

Initial release.
