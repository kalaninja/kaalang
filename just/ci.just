set working-directory := '..'

mod docs
mod ide
mod release
mod rust
mod wasm

# List the available recipes.
[default]
list:
    @just --list ci

# Run the quick checks every commit passes.
quick: docs::fmt-check rust::fmt-check wasm::fmt-check ide::fmt-check rust::clippy rust::test ide::test wasm::test release::test
    git diff --check

# Run the full validation baseline.
run: quick rust::test-exhaustive rust::test-random rust::perf rust::svg
