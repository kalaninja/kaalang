set working-directory := '..'

mod tooling

# List the available recipes.
[default]
list:
    @just --list eval

# Format the evals' scripts in place.
fmt: (tooling::build "fmt")
    ./scripts/run-tooling.sh kaalang-fmt ruff format --no-cache --exclude '*.md' evals

# Rerun the variable substitution eval, rewriting its files in place.
substitutions: (tooling::build "eval")
    ./scripts/run-tooling.sh kaalang-eval python3 -B evals/variable-substitution/run.py

# Rerun the control flow mutations eval, rewriting its files in place.
control-flow: (tooling::build "eval")
    ./scripts/run-tooling.sh kaalang-eval python3 -B evals/control-flow-mutations/run.py

# Rebuild the AI code review corpus, rewriting its files in place, and score the saved reviews, or those of a model, at an effort if given.
review model="" effort="": (tooling::build "eval")
    ./scripts/run-tooling.sh kaalang-eval python3 -B -m unittest discover -b -s evals/ai-code-review
    ./scripts/run-tooling.sh kaalang-eval python3 -B evals/ai-code-review/run.py {{model}} {{effort}}

# Review Rust and kaalang from the code alone, and a view if named, or with full every context and view, with a model at an effort, resuming a saved review, then score it.
review-run model effort extent="": (review model effort)
    python3 -B evals/ai-code-review/run.py collect {{quote(model)}} {{quote(effort)}} {{extent}}
    ./scripts/run-tooling.sh kaalang-eval python3 -B evals/ai-code-review/run.py {{quote(model)}} {{quote(effort)}}
