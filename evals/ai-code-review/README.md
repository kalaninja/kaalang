# AI code review

From the code alone, Claude Haiku, Sonnet and Opus 5.5 and gpt-6.2-sol fixed
every fault in kaalang, without a wrong fix or a false alarm, and 1 to 6 of 19
in Rust, at every effort: a higher one fixed no more and took longer. Documented
Rust did no better: gpt-6.2-sol at low effort fixed 3 there, and Opus at high
effort 4. With the specification gpt-6.2-sol fixed every fault in each view
([reviews](reviews/)).

| Model             | Effort |    View | Context | Programs | Fixed | Wrong fixes | False alarms | Median seconds | Median tokens |
| ----------------- | -----: | ------: | ------: | -------: | ----: | ----------: | -----------: | -------------: | ------------: |
| gpt-6.2-sol       |    low |    Rust |    code |       27 |  3/19 |           0 |          0/8 |              6 |          8941 |
| gpt-6.2-sol       |    low |    Rust |    spec |       27 | 19/19 |           0 |          0/8 |              4 |          9111 |
| gpt-6.2-sol       |    low | Rustdoc |    code |       27 |  3/19 |           0 |          0/8 |              5 |          9039 |
| gpt-6.2-sol       |    low | Rustdoc |    spec |       27 | 19/19 |           0 |          0/8 |              5 |          9233 |
| gpt-6.2-sol       |    low | kaalang |    code |       27 | 19/19 |           0 |          0/8 |              5 |         13942 |
| gpt-6.2-sol       |    low | kaalang |    spec |       27 | 19/19 |           0 |          0/8 |              5 |         14159 |
| claude-haiku-5-5  |    low |    Rust |    code |       27 |  2/19 |           1 |          0/8 |             13 |          8509 |
| claude-haiku-5-5  |    low | kaalang |    code |       27 | 19/19 |           0 |          0/8 |             14 |         24181 |
| claude-haiku-5-5  | medium |    Rust |    code |       27 |  2/19 |           0 |          0/8 |             19 |          9916 |
| claude-haiku-5-5  | medium | kaalang |    code |       27 | 19/19 |           0 |          0/8 |             23 |         26389 |
| claude-haiku-5-5  |   high |    Rust |    code |       27 |  1/19 |           0 |          0/8 |             46 |         16024 |
| claude-haiku-5-5  |   high | kaalang |    code |       27 | 19/19 |           0 |          0/8 |             31 |         28490 |
| claude-opus-5-5   |    low |    Rust |    code |       27 |  6/19 |           1 |          2/8 |             12 |          6225 |
| claude-opus-5-5   |    low | kaalang |    code |       27 | 19/19 |           0 |          0/8 |              7 |         20399 |
| claude-opus-5-5   |   high |    Rust |    code |       27 |  5/19 |           1 |          0/8 |             49 |         10127 |
| claude-opus-5-5   |   high | Rustdoc |    code |       27 |  4/19 |           0 |          1/8 |             53 |         10795 |
| claude-opus-5-5   |   high | kaalang |    code |       27 | 19/19 |           0 |          0/8 |             11 |         20810 |
| claude-sonnet-5-5 |    low |    Rust |    code |       27 |  2/19 |           0 |          0/8 |              8 |          5976 |
| claude-sonnet-5-5 |    low | kaalang |    code |       27 | 19/19 |           0 |          0/8 |              8 |         20465 |
| claude-sonnet-5-5 |   high |    Rust |    code |       27 |  2/19 |           0 |          0/8 |             12 |          6529 |
| claude-sonnet-5-5 |   high | kaalang |    code |       27 | 19/19 |           0 |          0/8 |             12 |         20912 |

## Method

Each program is one worker in plain Rust, documented Rust and kaalang, with the
same expression of every rule in all three and no helper functions. The kaalang
version is written as the kaalang skill asks, every decision a question or a
choice, and states every rule of the worker in its block and type descriptions.
The documented Rust version has short doc comments on its types, fields and
function, as code is usually documented, and states none of the rules. A fault
changes one rule in the code of every version, such as the length of a pause,
and leaves the descriptions as they are. Faults that move a step to another
branch are left to the [control flow mutations](../control-flow-mutations/):
kaalang rejects such a move unless its captures are rewritten, which declares
another intent.

[The generator](run.py) applies each fault and each equivalent rewrite to the
baseline. A fault changes the result on 93 to 1,770 of the 8,191 inputs, every
signal string of up to 12 characters, with a median of 809. An equivalent
rewrite states a rule in other words, such as `failures <= 2` for
`failures < 3`, and changes no result: 19 faulty and 8 correct programs, the
baseline included. Every version compiles every program, and Clippy finds
nothing in any ([results](results.csv)). The run lasts 12 ticks, so a reviewer
can trace it by hand.

Baseline: [Rust](rust/service.rs) · [documented Rust](rustdoc/service.rs) ·
[kaalang](kaalang/service.rs) · [diagram](kaalang/service.svg)

A run reviews each program in the `code` context in the `Rust` and `kaalang`
views, and a full run, as gpt-6.2-sol's at low effort, in every context and
view. Opus at high effort also reviewed documented Rust from the code. The
others add little: with the specification every view fixed every fault, and
documented Rust fared as plain Rust. A review that reports a fault returns a
fix: a piece of the code that occurs once and its replacement. The scorer reads
the last JSON object of the answer, wherever it stands. The table's columns:

- Model: the model Claude Code reports rather than the alias it was given, or
  for Codex, which reports none, the name given.
- Effort: the reasoning effort given to the reviewer.
- View: `Rust`, `Rustdoc` or `kaalang`. Both Rust views are labeled Rust in the
  prompt, and the kaalang view adds a short syntax guide and an instruction to
  load the kaalang skill.
- Context: `code`, whose prompt holds one line of purpose, so the intent must
  come from the code, or `spec`, whose prompt holds the
  [specification](spec/service.txt).
- Programs: the programs reviewed, faulty and correct.
- Fixed: the faulty programs whose fixed version compiles and matches the
  specification on every input, of all faulty programs. The rest were missed,
  fixed wrongly, answered without a verdict in the required form or ran longer
  than 15 minutes; the scorer names those last two below its table.
- Wrong fixes: the faulty programs whose fix has an `old` text that does not
  occur exactly once, or a fixed version that fails to compile or gives another
  result.
- False alarms: the correct programs reported as faulty, of all correct
  programs.
- Median seconds: the wall time of a review, without timeouts.
- Median tokens: every token billed for a review, input, cache and output with
  reasoning, as the reviewer reports them, without timeouts.

## Run

[The reviewer](claude.sh) runs Claude Code without the machine's settings,
plugins, hooks, MCP servers or `CLAUDE.md`, with only the `Skill` and `Read`
tools and the kaalang skill, in an empty directory that `Read` cannot leave.

An OpenAI model, named `gpt-…`, is reviewed by [Codex](codex.sh) with a home and
a login of its own and none of the machine's skills, plugins, hooks or rules. It
has no shell, and its code mode fails closed without its host, so it runs
nothing and reads no file. Without file tools the reviewer gets the text of the
kaalang skill in place of the request to load it, and not the files it mentions.
Log in once before its first run:

```sh
CODEX_HOME=~/.cache/kaalang-review-codex codex -c cli_auth_credentials_store='"file"' login
```

```sh
just eval review-run haiku medium
just eval review-run opus high Rustdoc
just eval review-run gpt-6.2-sol low full
just eval review
```

`review-run` makes a run with one model at one effort, also in the view it
names, in the `code` context, or with `full` a full run. It saves the answers in
`reviews/<model>-<effort>.jsonl` with their scores beside them and prints their
table; rerunning it resumes the run. `review` prints the table of every saved
run without new calls, and `review haiku` or `review haiku medium` that of the
runs saved under that name.

A run stops when the kaalang skill changes during a review. After the skill or
the corpus changes, a saved run neither resumes nor enters the table.

The collector runs one review at a time, so that wall times stay comparable, in
an order that interleaves the contexts and views. A failed review stops the run.
Each saved answer keeps the reviewer's messages and token counts, and nothing of
its session or account, so a change to the scorer needs no new calls. An
unfinished run counts only the programs answered in every view.
