# kaalang

Language support for [kaalang](https://github.com/kalaninja/kaalang), a visual
flow dialect of Rust. You write an algorithm as described steps, decisions, and
cycles with explicit inputs and outputs; this extension draws it beside the code
and redraws it as you type.

<p>
  <a href="https://raw.githubusercontent.com/kalaninja/kaalang/main/ide/assets/screenshots/vscode/flow.png"><img src="https://raw.githubusercontent.com/kalaninja/kaalang/main/ide/assets/screenshots/vscode/flow.png" width="32%" alt="A flow diagram beside its code"></a>
  <a href="https://raw.githubusercontent.com/kalaninja/kaalang/main/ide/assets/screenshots/vscode/wires.png"><img src="https://raw.githubusercontent.com/kalaninja/kaalang/main/ide/assets/screenshots/vscode/wires.png" width="32%" alt="The wires of a connection with their Rust types"></a>
  <a href="https://raw.githubusercontent.com/kalaninja/kaalang/main/ide/assets/screenshots/vscode/type.png"><img src="https://raw.githubusercontent.com/kalaninja/kaalang/main/ide/assets/screenshots/vscode/type.png" width="32%" alt="A type diagram under the types that refer to it"></a>
</p>

## Features

- **Flow diagrams.** The `#[kaa]` flow at the cursor, its blocks and the wires
  between them. Each cycle collapses and expands on its own.
- **Type diagrams.** The type at the cursor as a card of its fields and
  variants, under every type that refers to it.
- **Navigation.** Ctrl+click (Cmd+click on macOS) on a block, a wire, or a type
  goes to its code, and Go Back returns.
- **Wire types.** A click on a connection lists its wires with their Rust types.
- **Styles.** `kaalang.diagram.style` in the settings sets the diagrams' style,
  and `kaalang.diagram.theme` whether their colors follow the editor's theme.
- **The target's code.** The diagram counts the code the editor shows as active,
  under the target's `cfg` options and the package's features.

## Getting started

Add the crate with `cargo add kaalang`, mark a function `#[kaa]` as the
[language overview](https://github.com/kalaninja/kaalang#introduction) shows,
then click **Show Diagram** above it or the diagram button in the editor's title
bar. **kaalang: Show Source** in the diagram's title bar returns to the code.

Completion and hover work inside a flow the macro accepts, or rejects only for a
value nothing consumes yet. So sketch a new flow's blocks and its `return`
first, then fill them in: a block's body may be `todo!()`, inside a match arm in
a choice, but a call applies its function from the start.

## Requirements

- The package depends on a kaalang release the extension supports. Code on
  another release gets a message in place of its diagram that names the
  supported one.
- rust-analyzer (`rust-lang.rust-analyzer`), which the extension offers to
  install.
