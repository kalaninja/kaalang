set working-directory := '..'

mod tooling

# List the available recipes.
[default]
list:
    @just --list eval

# Format the evals' scripts in place.
fmt: (tooling::build "fmt")
    ./scripts/run-tooling.sh kaalang-fmt ruff format --no-cache --exclude '*.md' evals

# Rerun the variable substitution eval, rewriting its results and diagrams.
substitutions: (tooling::build "eval")
    ./scripts/run-tooling.sh kaalang-eval python3 -B evals/variable-substitution/run.py
