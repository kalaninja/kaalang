set working-directory := '..'

mod tooling

# List the available recipes.
[default]
list:
    @just --list rust

# Format the workspace and the style fixtures' page in place.
fmt: (tooling::build "fmt")
    ./scripts/run-tooling.sh kaalang-fmt cargo fmt --all
    ./scripts/run-tooling.sh kaalang-fmt cargo fmt --all --manifest-path ide/sample/Cargo.toml
    ./scripts/run-tooling.sh kaalang-fmt prettier --write crates/kaalang/tests/style/index.html

# Check the formatting of the workspace and the style fixtures' page.
fmt-check: (tooling::build "fmt")
    ./scripts/run-tooling.sh kaalang-fmt cargo fmt --all -- --check
    ./scripts/run-tooling.sh kaalang-fmt cargo fmt --all --manifest-path ide/sample/Cargo.toml -- --check
    ./scripts/run-tooling.sh kaalang-fmt prettier --check crates/kaalang/tests/style/index.html

# Type-check the workspace, the quick local loop.
check: (tooling::build "rust")
    ./scripts/run-tooling.sh kaalang-rust cargo check --workspace

# Lint the workspace with warnings denied, the budgets too.
clippy: (tooling::build "rust")
    ./scripts/run-tooling.sh kaalang-rust cargo clippy --workspace --all-targets -- -D warnings
    ./scripts/run-tooling.sh kaalang-rust cargo clippy --workspace --test performance -- -D warnings

# Run the workspace tests but the performance budgets.
test: (tooling::build "rust")
    ./scripts/run-tooling.sh kaalang-rust cargo test --workspace

# Draw the gallery examples through the CLI.
gallery: (tooling::build "rust")
    ./scripts/run-tooling.sh kaalang-rust bash scripts/draw-gallery.sh

# Redraw fixture and gallery diagrams and show the diff to review.
svg: gallery
    ./scripts/run-tooling.sh kaalang-rust cargo test -p kaalang --test diagrams -- --ignored
    git diff -- '*.svg'

# Run the exhaustive comparisons `test` leaves out.
test-exhaustive: (tooling::build "rust")
    ./scripts/run-tooling.sh kaalang-rust cargo test -p kaalang-compiler -p kaalang-arrange --lib -- --ignored --nocapture

# Compile and draw random flows.
test-random: (tooling::build "rust")
    ./scripts/run-tooling.sh kaalang-rust cargo test --config profile.test.opt-level=2 -p kaalang-svg --test random -- --ignored

# Measure the performance budgets and print what they found.
perf: (tooling::build "rust")
    #!/usr/bin/env bash
    set -uo pipefail
    for crate in kaalang-compiler kaalang-render kaalang-svg; do
        printf '\n%s\n' "$crate"
        if ! measured=$(./scripts/run-tooling.sh kaalang-rust cargo test -q -p "$crate" --test performance -- --nocapture --test-threads=1 2>&1); then
            printf '%s\n' "$measured"
            exit 1
        fi
        printf '%s\n' "$measured" \
            | sed 's/^\.*//' \
            | grep -E '^[a-z].*: ' \
            | grep -vE '^(test|running|warning|error|note|help)' \
            | awk -F': ' '{
                value = $NF
                label = substr($0, 1, length($0) - length(value) - 2)
                printf "  %s\t%s\n", label, value
            }' \
            | column -t -s $'\t' || true
    done
