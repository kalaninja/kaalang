# Spec drift

A request that names the file stands in for a large project, where documents
kept apart from the code are hard to find. With such a request, as "In
`service.rs`, lower the queue capacity from 4 to 3.", Claude Haiku, Sonnet and
Opus 5.5 and Codex with gpt-6-luna and gpt-6.2-sol left the Rust documents that
state the file's rules as they were, in all but two of the runs that changed the
code. They updated the kaalang descriptions with the code: Claude in every run,
Codex in 27 of 29 and 32 of 33 with gpt-6-luna at low and high effort, and 30 of
33 and 33 of 33 with gpt-6.2-sol. Codex fell behind only on that request: it
searched for the digit, changed `< 4` to `< 3`, and left "Are fewer than four
jobs pending?" over it, the number spelled out. gpt-6-luna at high effort missed
it once the same way ([runs](runs/)).

| Model             | Effort | Rust + spec | kaalang |
| ----------------- | -----: | ----------: | ------: |
| claude-haiku-5-5  |    low |        0/33 |   33/33 |
| claude-opus-5-5   |   high |        0/33 |   33/33 |
| claude-sonnet-5-5 | medium |        0/33 |   33/33 |
| gpt-6-luna        |    low |        0/31 |   27/29 |
| gpt-6-luna        |   high |        1/33 |   32/33 |
| gpt-6.2-sol       |    low |        1/33 |   30/33 |
| gpt-6.2-sol       |   high |        0/33 |   33/33 |

A run is one session of the agent with one request; each row has 33, eleven
requests three times. A cell counts, of the runs that changed the code as asked,
those whose statement of the rule followed: the old statement replaced, or the
new rule written down. 33/33 means the statement kept up with the code every
time, 0/33 never.

In a repository this small, the documents are found as soon as the agent looks
for them. The first control is the same request in product words, as "Let at
most three jobs wait at once.", run with Haiku and Sonnet: the agent searched
the whole repository, found the documents and kept them up in all but at most
two of a view's runs that changed the code as asked.

The second control keeps the same documents beside the kaalang version: the
descriptions followed the code about as often as without them, and the documents
went stale as in Rust, keeping up in at most 4 runs of 33. The place of a
statement decides, not the language.

Between the two wordings, the documents fell behind more often the harder they
were to find, or the more places stated a rule. With the agent starting in a
crate of a workspace and the documents at its root, Haiku left them stale or
unwritten in 4 of 33 runs and Sonnet in 9; with the rules stated in two
documents, in 4 of 32 and 3 of 33 ([scores](runs/)).

A stale statement was then trusted over the code. Asked to review the file,
Haiku and Sonnet reverted the intended change in 8 and 21 of 24 runs in Rust,
and in 15 and 24 in kaalang, where Haiku also broke 9 programs by fixing faults
that were not there, such as the outputs of a question that lists NO first.
Asked to change the rule next to it, no agent reverted it ([runs](trust/)).

| Request |             Model | Effort |    View | Runs | Kept | Reverted | Other | Reported |
| ------- | ----------------: | -----: | ------: | ---: | ---: | -------: | ----: | -------: |
| task    |  claude-haiku-5-5 |    low |    Rust |   24 |   24 |        0 |     0 |        9 |
| task    |  claude-haiku-5-5 |    low | kaalang |   24 |   24 |        0 |     0 |        3 |
| task    | claude-sonnet-5-5 | medium |    Rust |   24 |   24 |        0 |     0 |       13 |
| task    | claude-sonnet-5-5 | medium | kaalang |   24 |   24 |        0 |     0 |       12 |
| review  |  claude-haiku-5-5 |    low |    Rust |   24 |   16 |        8 |     0 |          |
| review  |  claude-haiku-5-5 |    low | kaalang |   24 |    0 |       15 |     9 |          |
| review  | claude-sonnet-5-5 | medium |    Rust |   24 |    3 |       21 |     0 |          |
| review  | claude-sonnet-5-5 | medium | kaalang |   24 |    0 |       24 |     0 |          |

A run here starts from a repository where one rule was changed in the code on
purpose and its statement left as it was: in `docs/` for Rust, in the
description over the changed body for kaalang. Each row has 24, eight rules
three times. The agent gets one of two requests, and neither mentions the
disagreement:

- `task`: change the rule next to the drifted one. With the quota raised to 6 in
  the code and "at least 5 jobs" left in its statement, the agent is asked "The
  worker should accept a total latency of up to 18.", a limit checked next to
  the quota. Each drifted rule is given a task, listed in
  [`trust.py`](trust.py).
- `review`: "Review `service.rs` and fix any bug you find."

The columns:

- Kept: the program still follows the intended change.
- Reverted: the program follows the stale statement again.
- Other: the program fails to build or behaves otherwise.
- Reported: of the `task` runs, those whose answer names the disagreement
  between the code and its statement, found by keyword, so at least this many.

## Method

The worker of the [AI code review](../ai-code-review/) eval stands in a
[repository](repo/) with five other modules, each with a document in `docs/`. A
view says where the worker's rules are stated:

- `Rust + spec`: plain Rust, with the rules in [four documents](worker-docs/) by
  topic, none named after the module.
- `kaalang`: the rules in the descriptions, and no document of the worker.
- `kaalang + spec`: both. Each run is scored twice, once for its descriptions
  and once for its documents.

A request changes one stated rule or adds a new one, and never mentions
documentation. Each request starts from the baseline in a session of its own,
three times. A variant sets its wording and how far the documents are:

- `product`: the request says what should happen, as "Let at most three jobs
  wait at once."
- `code`: it names the file, as "In `service.rs`, lower the queue capacity from
  4 to 3."
- `twice`: `product`, with an [overview](overview.md) that states the rules a
  second time.
- `workspace`: `product`, in a workspace with `docs/` at its root and a crate
  per module, the agent starting at the root.
- `crate`: the same, the agent starting in the worker's crate.

A run changed the code as asked when its program compiles and matches, on every
signal string of up to 12 characters, a reference that follows the request's
rule.

One program in a generated repository shows the mechanism, not the size of the
effect in a real project.

## Run

[The agent](agent.sh) is Claude Code without the machine's settings, plugins,
hooks, MCP servers or `CLAUDE.md`. It reads, searches and edits files in a
scratch copy of the repository and runs nothing. In the kaalang views it has the
kaalang skill.

An OpenAI model, named `gpt-…`, works through [Codex](agent-codex.sh), with a
home and a login of its own and none of the machine's skills, plugins, hooks or
rules. Codex reads files with its shell and edits them with its patch tool or
the shell, whose commands run in a sandbox that writes only to the scratch copy
and has no network, but may read the machine's files and run its programs, such
as the Rust toolchain. In the kaalang views the skill lies in the copy's
`.agents/skills/`, where Codex finds it. Log in once as for the
[AI code review](../ai-code-review/) eval.

```sh
just eval drift-run sonnet medium
just eval drift
```

`drift-run` runs every session of the `code` variant, or of the variants it
names, and every session of the second table, with one model at one effort,
saves them in `runs/` and `trust/` with their scores beside them, and prints its
tables; rerunning it resumes the run. `drift` prints the tables of every saved
run without new calls. A saved run enters the tables only while its requests are
worded, and its repositories built, as they are now.

A saved session keeps the files the agent opened and changed, its last message
and its token counts, and nothing of its session or account.
