set working-directory := '..'

mod tooling


# List the available recipes.
[default]
list:
    @just --list docs

# Format Markdown in place.
fmt: (tooling::build "fmt")
    ./scripts/docker/run-tooling.sh kaalang-fmt prettier --write '**/*.md'

# Check Markdown formatting.
fmt-check: (tooling::build "fmt")
    ./scripts/docker/run-tooling.sh kaalang-fmt prettier --check '**/*.md'
