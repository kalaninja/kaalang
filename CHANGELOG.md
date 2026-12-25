# Changelog

## [Unreleased]

### Added

- `cargo kaalang diagram --style` draws a diagram in one of the built-in styles,
  and `--dark` in the style's colors for a dark theme.

### Changed

- Diagrams are drawn in the `cards` style by default. `--style classic` is close
  to the former look.

## [0.4.0] - 2026-12-21

### Breaking

- A choice body is always a `match`: a placeholder `todo!()` goes in an arm, and
  a whole-body `todo!()` is rejected.

### Added

- `cargo kaalang diagram --scale` multiplies the SVG's displayed size.
- `cargo kaalang diagram` takes its default target and the rustc flags from
  cargo's configuration, as cargo does.
- `cargo kaalang diagram` takes `--package` beside `-p`, and `-F` beside
  `--features`, as cargo does.
- `cargo kaalang diagram` takes `--output` beside `-o`.
- `cargo kaalang diagram` suggests the paths of flows or types with the same or
  a close name when `--flow` or `--type` names none.
- `cargo kaalang diagram` refuses a flow or type whose package uses a kaalang
  release it does not support, and names the `cargo install` command for one
  that does.
- A skill that teaches an AI agent to write kaalang. See the
  [README](README.md#ai-skills).

## [0.3.0] - 2026-11-12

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

- Type diagrams, drawn by `cargo kaalang diagram --type`. See
  [RFC 0009](docs/rfcs/0009-types.md).
- `cargo kaalang diagram` reads the workspace for one compilation target:
  `--target`, the host by default, and cargo's feature flags decide which `cfg`
  and `cfg_attr` hold.
- Diagrams mark visibility before a name as UML does: `+` for `pub`, `~` for a
  restricted form, `-` for private.

## [0.2.0] - 2026-10-05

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

- `for` cycles over a Rust iterator. See
  [RFC 0008](docs/rfcs/0008-cycle-forms.md).
- Stages: named steps of a state machine whose dispatcher the compiler
  generates. See [RFC 0006](docs/rfcs/0006-stages.md).
- Formatted descriptions, TeX formulas among them.

## [0.1.0] - 2026-09-20

Initial release.

[Unreleased]: https://github.com/kalaninja/kaalang/compare/v0.4.0...HEAD
[0.4.0]: https://github.com/kalaninja/kaalang/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/kalaninja/kaalang/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/kalaninja/kaalang/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/kalaninja/kaalang/releases/tag/v0.1.0
