# Variable substitution

The eval counts how many of 89 incorrect variable substitutions rustc and Clippy
reject. Each edit changes one variable occurrence in an expression. In kaalang
the block's declared inputs stay fixed. A compiler error counts as a rejection
in every column.

| Implementation | rustc | rustc with `-D warnings` | Clippy with `-D warnings` |
| -------------- | ----: | -----------------------: | ------------------------: |
| Rust           |  0/89 |                    47/89 |                     53/89 |
| kaalang        | 69/89 |                    69/89 |                     81/89 |

With warnings denied, kaalang with Clippy missed **4.5 times fewer incorrect
substitutions** than Rust with Clippy (8 vs. 36).

kaalang rejected all 69 substitutions that read an uncaptured variable. The
macro caught 62 reads of parameters and rustc caught seven reads of intermediate
values.

All eight substitutions that passed Clippy in kaalang changed `x + y` to `x + x`
or `y + y`. In seven of those eight, Rust warned that the omitted variable was
unused. In kaalang the block still captured it.

As a control, 11 edits changed an operator instead of a variable. Ten of them
changed the result, and neither Rust nor kaalang rejected any: an operator edit
reads the same variables, so captures do not see it.

## Reproduce

`just eval substitutions` builds kaalang from this repository and rewrites
[results.csv](results.csv) and the baselines in `kaalang/` and `rust/`. The
[eval image](../../mise/config.eval.toml) pins Rust 1.100.1 and Python 3.14.4.

Each row ID prefixes its Rust and kaalang source files under
`target/variable-substitution/runs/`. An empty `*_clippy_strict` cell means the
edit passed.

## Method

[The generator](cases.py) tries every other in-scope integer variable at each
occurrence. The table compares the same expression edits in ordinary Rust and
kaalang with the original captures.

[The runner](run.py) checks delivery charges, retry times and restock quantities
against independent Python functions on all 1,296 combinations of four inputs
from `[0, 1, 2, 5, 10, 15]`. An edit is wrong if the Rust program differs from
the reference on at least one input. The compiled kaalang flow must match its
Rust counterpart on every input.

The edits start from these flows:

![Diagram of the shipping flow](kaalang/shipping.svg)

Sources: [kaalang](kaalang/shipping.rs), [Rust](rust/shipping.rs)

![Diagram of the retry flow](kaalang/retry.svg)

Sources: [kaalang](kaalang/retry.rs), [Rust](rust/retry.rs)

![Diagram of the restock flow](kaalang/restock.svg)

Sources: [kaalang](kaalang/restock.rs), [Rust](rust/restock.rs)
