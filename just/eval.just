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

# Score the saved spec drift runs, or those of a model, at an effort if given.
drift model="" effort="": (tooling::build "eval")
    ./scripts/run-tooling.sh kaalang-eval python3 -B -m unittest discover -b -s evals/spec-drift
    ./scripts/run-tooling.sh kaalang-eval python3 -B evals/spec-drift/drift.py {{model}} {{effort}}
    ./scripts/run-tooling.sh kaalang-eval python3 -B evals/spec-drift/trust.py {{model}} {{effort}}

# Run the spec drift sessions with a model at an effort, in the variants named or the measured one, resuming a saved run, then score it.
drift-run model effort *variants: (drift model effort)
    python3 -B evals/spec-drift/drift.py collect {{quote(model)}} {{quote(effort)}} {{variants}}
    python3 -B evals/spec-drift/trust.py collect {{quote(model)}} {{quote(effort)}}
    ./scripts/run-tooling.sh kaalang-eval python3 -B evals/spec-drift/drift.py {{quote(model)}} {{quote(effort)}}
    ./scripts/run-tooling.sh kaalang-eval python3 -B evals/spec-drift/trust.py {{quote(model)}} {{quote(effort)}}
