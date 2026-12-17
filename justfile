# CI commands
mod ci 'just/ci.just'

# Documentation commands
mod docs 'just/docs.just'

# Eval commands
mod eval 'just/eval.just'

# IDE commands
mod ide 'just/ide.just'

# Release commands
mod release 'just/release.just'

# Rust commands
mod rust 'just/rust.just'

# Tooling image commands
mod tooling 'just/tooling.just'

# WebAssembly commands
mod wasm 'just/wasm.just'

# List the available recipes.
[default]
list:
    @just --list

# Format Markdown, web, Rust, and Kotlin sources in place.
fmt: docs::fmt rust::fmt wasm::fmt ide::fmt

# Check Markdown, web, Rust, and Kotlin formatting.
fmt-check: docs::fmt-check rust::fmt-check wasm::fmt-check ide::fmt-check

# Run the Rust, WebAssembly, IDE, and release script tests but the budgets, exhaustive ones, and random flows.
test: rust::test wasm::test ide::test release::test
