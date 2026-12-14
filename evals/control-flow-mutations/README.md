# Control flow mutations

Of 53 mutation scenarios, **45 in Rust and 11 in kaalang** produced an incorrect
event trace despite passing rustc and Clippy with warnings denied.

The table counts edits that failed a check or preserved the original trace. In
Rust, rustc rejected seven edits and Clippy caught the empty `if` left after
removing the rollback. In kaalang, **36** edits failed to compile and **6**
preserved the original trace, accounting for **42/53**. Clippy caught no further
edits in kaalang.

| Edit                                                | Rust + Clippy | kaalang |
| --------------------------------------------------- | ------------: | ------: |
| Remove all work from one branch                     |           1/4 |     4/4 |
| Swap adjacent actions                               |          2/14 |    9/14 |
| Move the last action of a branch to the common path |           0/3 |     3/3 |
| Move that action to another branch                  |           0/6 |     6/6 |
| Move one action before or after the loop            |          5/20 |   14/20 |
| Delete a state transition                           |           0/6 |     6/6 |
| Total                                               |          8/53 |   42/53 |

In `batch`, both versions pass records between steps and reject the same edits.
In `order` and `deploy`, kaalang also expresses dependencies with unit signals.
In `order_002`, labelling before packing fails because the `packed` signal is
unavailable. In `order_003`, dispatch before labelling passes because both
actions require `packed` and neither requires the other.

kaalang missed 11 edits, and Rust passed all of them. Nine move or swap a step
that no signal orders, as in `order_003`. The other two move the first step of
the cycle before it, `load` in `batch` and `drain` in `deploy`: its signal,
produced once, then serves every iteration.

An action's inputs determine its branch in kaalang. Moving the last action of an
`order` branch down to the common path or a later branch preserves its inputs,
branch and trace. Moving it to an earlier branch places it before the action
that produces its input, so compilation fails.

## Transition control

Deleting a state assignment in Rust leaves the view unchanged. Deleting the
corresponding kaalang action leaves a declared stage output without a producer.
Six controls explicitly select the current view again. Each must reproduce its
paired deletion's traces on all 31 inputs. Both implementations accepted all six
controls. The table excludes them.

## Reproduce

`just eval control-flow` builds this checkout in the
[eval image](../../mise/config.eval.toml) and rewrites
[results.csv](results.csv) and the baselines in `kaalang/` and `rust/`. Each row
ID prefixes its pair of sources in `target/control-flow-mutations/runs/`.

## Method

[The generator](cases.py) applies each edit to both versions. Every move keeps
the action's inputs and outputs. In `deploy`, signals encode the required order
of steps. Logging has no ordering dependency. The healthy branch has no action,
so `deploy` has no moves across branches.

[The runner](run.py) compares event traces with independent Python references.
Both baselines must pass every check. The runner counts a scenario if the edited
Rust trace differs from the reference on at least one input. Within a task, each
counted scenario must produce a distinct sequence of traces across all inputs.
For `batch`, a Rust version without records supplies the traces even when the
version with records fails to compile.

Distinct Rust scenarios can produce identical kaalang source. `order_004` and
`order_006` produce the same code, as do `order_010` and `order_012`. In
`order_016` the kaalang source is identical to the baseline. Each compiled
kaalang program must match either the full set of edited Rust traces or the full
set of reference traces.

`order` covers shipping, pickup and cancellation.

![Order processing](kaalang/order.svg)

[kaalang source](kaalang/order.rs) · [Rust source](rust/order.rs)

`batch` processes zero through four records.

![Batch processing](kaalang/batch.svg)

[kaalang source](kaalang/batch.rs) · [Rust source](rust/batch.rs)

`deploy` updates every sequence of zero through three servers, each healthy or
not.

![Rolling deploy](kaalang/deploy.svg)

[kaalang source](kaalang/deploy.rs) · [Rust source](rust/deploy.rs)

`carousel` starts at the front and records every view on all 31 sequences of
zero through four left or right turns.

![Carousel views](kaalang/carousel.svg)

[kaalang source](kaalang/carousel.rs) · [Rust source](rust/carousel.rs)
