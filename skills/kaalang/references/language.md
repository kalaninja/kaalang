# kaalang language reference

- [Flows](#flows)
- [Block statements](#block-statements)
- [Bodies](#bodies)
- [Actions and calls](#actions-and-calls)
- [Questions and choices](#questions-and-choices)
- [Wires, branches, and merges](#wires-branches-and-merges)
- [Loop cycles](#loop-cycles)
- [For cycles](#for-cycles)
- [Stages](#stages)
- [Types](#types)
- [Descriptions](#descriptions)

Blocks marked `rust ignore` are fragments. The others are taken from the files
in `examples/`, which compile.

## Flows

`use kaalang::kaa;` then mark a function `#[kaa]`. It may be a free function, an
associated function, or a method, generic or `const`, but not `async`. The crate
must use edition 2024 and Rust 1.99 or later.

Each named parameter is a wire. `mut name: T` lets blocks borrow it mutably. A
parameter is a plain name or `_`; a pattern is rejected. A block output cannot
reuse a parameter's name.

A method's receiver is the wire `self`, captured by how it is passed: `|self|`
for `self`, `mut self`, or `self: Box<Self>`; `|&self|` for `&self` or
`self: &Self`; `|&mut self|` for `&mut self` or `self: &mut Self`.

Every route that finishes ends at the flow's one structural `return`, in the
root sequence or in the last stage of a flow with stages; write it last:
`|result| return result;`, `|a, b| return (a, b);`, or `return;` for `()`. Its
value is a captured wire, a tuple of them, or `()`: compute the result in a
block above. A flow with nothing to compute is still written with its `return`;
only a flow that never finishes has none.

## Block statements

```rust ignore
#[kaa::action("Describe the step.")]
let (first, mut second) = |moved, mut local, &shared, &mut changed| body;
```

- The attribute gives the kind and a nonempty description. Only a `call` may
  omit the description; its function path then labels it.
- Outputs are one name, a flat tuple of names, or nothing, each optionally
  `mut`. No type annotations, `_`, or nested patterns. A tuple of an action or
  call destructures the body's tuple.
- With no outputs, drop the `let`: `|&total| println!("{total}");`.
- With no inputs, drop the bars: `let count = 0;`. With neither, write the
  braced body alone:
  `#[kaa::action("Announce the start.")] { println!("start"); };`.
- Only kaalang blocks and comments may stand in a flow body; a bare Rust
  statement is rejected.

## Bodies

A body sees only the wires its block captures; reading any other wire or
parameter is an error. The capture forms are Rust's own: `name` moves or copies,
`mut name` moves into a mutable local, `&name` and `&mut name` borrow.
`&mut name` requires the wire's producer to say `mut`. A mutation through `&mut`
is seen by every later capture of that wire. kaalang inserts no clones: once a
non-`Copy` wire is moved, no later block can capture it, and neither can the
next pass of a cycle or a stage, so borrow until the last use.

A body is ordinary Rust with these limits, which exist so that every change of
route is drawn:

- no `?` and no `return`; match the value in a `choice` instead;
- `break` and `continue` only for Rust loops inside the same body;
- nothing that should be a block of its own: see SKILL.md on decisions.

They hold inside macro arguments too, which `#[kaa]` does not check.

`todo!()` is a valid body while a flow takes shape, except in a call; in a
choice it goes in a match arm.

## Actions and calls

An action's body is any Rust expression, braced or not.

A call's body is exactly one function path applied to captured wires:
`let total = |price, &rates| billing::with_tax(price, rates);`. No literals,
expressions, method-call syntax, or nested calls as arguments; do that work in
an action, or make it a function. A call may capture a wire it does not pass,
such as a branch signal, and cannot capture `mut name`. Use a call when the step
is another function, and especially another flow. A described call shows only
its description, so name the called function in it; without a description the
node is labelled with the function's path.

## Questions and choices

A question has one or more inputs, a `bool` body, and exactly two outputs, unit
signals for its answers:

```rust
    #[kaa::question("Is the parcel fragile?")]
    #[kaa::no("NO")]
    #[kaa::yes("YES")]
    let (priced, fragile) = |accepted, parcel| parcel.fragile;
```

`#[kaa::yes]` and `#[kaa::no]` label the answers and match the outputs by
position; write both or neither. The output in the place of `#[kaa::yes]` runs
when the body is `true`: here `fragile`. With neither, the first output is
"yes". The first output continues straight down in the diagram.

A choice has one or more inputs, two or more `#[kaa::case("…")]` attributes, as
many outputs, and a body that is one `match` with one arm per case, all in the
same order. Each output carries its arm's value, so cases can hand different
types to their branches; an arm with nothing to hand over yields `()`:

```rust
        #[kaa::choice("What is at this position?")]
        #[kaa::case("A free seat.")]
        #[kaa::case("The end of the row.")]
        #[kaa::case("A taken seat.")]
        let (free, full, occupied) = |taken, seat| match taken.get(seat) {
            Some(false) => seat,
            None => (),
            Some(true) => (),
        };
```

An arm's value is owned, or borrows from something that outlives the choice,
such as a borrowed input. It cannot borrow a binding of its own arm. When
several patterns belong to one case, join them in one arm with `|` or a guard.

## Wires, branches, and merges

These rules are what the compiler checks most often. They all follow from one
idea: the diagram must show, without crossing lines, which blocks run on which
route.

**One producer per route.** A wire is produced once in any one execution.
Sequential shadowing does not exist: to change a value, declare the wire `mut`
and capture it with `&mut`, or give the new value a new name.

**Same name on different branches means merge.** Blocks on mutually exclusive
branches that declare the same output name are alternative producers of one
wire. A block that captures the name runs once, after the merge, whichever
branch ran. The producers must agree on type and on `mut`. A question or choice
output may itself be one of the producers: that is how a branch with no work of
its own rejoins.

**A value that stays on its branch needs its own name.** After a merge only the
merged wire exists. Anything a later shared block needs must come through a
merged wire or have been produced before the selection.

**Every wire is used.** A parameter, an output, or a for cycle's item that
nothing captures is an error unless its name starts with `_`. A question or
choice output must be captured by the first block of its branch.

**After a selection, every block belongs to a branch.** Until the branches
merge, each block below a question or choice must capture a wire that exists
only on its branch: the branch output, or something produced from it. Capturing
only wires from above the selection is the error "runs while the branches of …
are still separate". Unit signals are `Copy`, so several blocks of a branch can
capture the same one.

**Shared work goes below the merge, or above the selection.** A block cannot
belong to two branches. Merge them first and capture the merged wire, or move
the block above the selection.

**One selection at a time.** A second question or choice cannot start while the
first one's branches are open, unless it sits on one of those branches. Two
independent selections cannot both decide whether one block runs: nest one
inside a branch of the other, or merge before the second.

**Merging branches are neighbors.** The branches that produce one merged wire
must be adjacent in the order their outputs are written, counting nested
selections. Reorder the answers or cases so that no outsider stands between
them.

**Finish a branch before using its merge.** Every block that belongs to one of
the merging branches is written above the first block that captures the merged
wire.

## Loop cycles

```rust
    #[kaa::cycle("Walk the row until a free seat turns up or the row ends.")]
    let (free, full) = loop {
        #[kaa::choice("What is at this position?")]
        #[kaa::case("A free seat.")]
        #[kaa::case("The end of the row.")]
        #[kaa::case("A taken seat.")]
        let (free, full, occupied) = |taken, seat| match taken.get(seat) {
            Some(false) => seat,
            None => (),
            Some(true) => (),
        };

        #[kaa::action("👉 Step to the next seat.")]
        |occupied, &mut seat| *seat += 1;

        |occupied| continue;
    };
```

- The body is a nested sequence of blocks. Its blocks capture outer wires
  directly; every such wire must exist whenever the cycle is entered.
- State that survives an iteration lives outside: declare a `mut` wire above the
  cycle and change it through `&mut` inside. Wires produced in the body are
  fresh on each iteration and cannot reuse the name of a visible outer wire.
- The outputs after `let` are alternative exits, not a tuple to destructure. A
  route completes the cycle by reaching the end of the body having produced a
  wire with one of those names; that output then exists after the cycle. Several
  outputs are branch outputs, like a choice's: the first block after the cycle
  on each route captures its output. A single output is an ordinary result. To
  hand out several values at once, produce one tuple-valued wire.
- A route repeats by reaching the cycle's single `continue`. Give it the
  repeating branch's signal, as in `|occupied| continue;`. Several repeating
  branches first merge into one wire, which the `continue` captures.
- Each route does exactly one of the two. Producing an output and then reaching
  `continue`, or reaching the end with no output, is an error.
- Repeating routes sit together at the left or the right edge of the body, and
  outputs are declared in the order their routes leave, left to right.
- A cycle with no outputs repeats forever unless a nested cycle diverges; give a
  cycle that only signals completion a unit output such as `done`.
- `|gate| loop { … }` names one wire that gates entry, to place the cycle on a
  branch. It is not a capture list.
- When a branch moves a non-`Copy` value before repeating, have that action
  produce a unit wire and capture it at the `continue`.

A `while` is written as a loop cycle that starts with its question; a
`do … while` ends with it.

## For cycles

```rust
    #[kaa::cycle("Count the free seats in the row.")]
    |taken| {
        for seat in taken {
            #[kaa::question("Is this seat free?")]
            #[kaa::yes("YES")]
            #[kaa::no("NO")]
            let (free, _checked) = |seat| !*seat;

            #[kaa::action("➕ Count the seat.")]
            let _checked = |free, &mut count| *count += 1;
        }
    };
```

- Use a for cycle when the body runs once per item and never leaves early. A
  search that stops at a hit is a loop cycle.
- The header captures are ordinary captures that feed only the `in` expression,
  which is any Rust iterator expression over them: `0..n`,
  `values.iter().enumerate()`. Blocks in the body do not see them and capture
  outer wires themselves. To iterate a collection by reference, borrow it there,
  as in `|&values| for value in values.iter()`; a value capture is consumed, as
  in `|values| for value in values`, and the collection is gone afterwards. Like
  an action's, the captures also place the cycle: after a selection, capture its
  branch output there, as in `|unpaid, &values| for value in values.iter()`.
- The item is one name, optionally `mut`, or `_`. Destructure a pair in an
  action inside the body.
- The body has no `continue` and no `return`. Every route reaches its end, and
  branches inside it merge before that. A branch with nothing to do merges
  through a same-named output, as `_checked` does above; the underscore lets the
  merged wire go unused.
- A result leaves through outer state: a `mut` wire declared above and changed
  inside.
- The cycle may declare one output, a unit signal provided when the items run
  out. Blocks below a for cycle run after it without one; declare it to tie what
  follows to a branch, to merge with a same-named wire, or as a stage
  transition. The body cannot produce a wire of that name, and the item cannot
  share it.

## Stages

Stages write a state machine or a flow with phases that jump back.

```rust
    #[kaa::stage("Unlocked: wait for a push.")]
    let (locked, unlocked, finish) = |unlocked| {
        #[kaa::choice("What happens next?")]
        #[kaa::case("Someone pushes the arm.")]
        #[kaa::case("Another coin drops in.")]
        #[kaa::case("Nothing more happens.")]
        let (pushed, unlocked, finish) = |&mut pending| match pending.next() {
            Some(Event::Push) => (),
            Some(Event::Coin) => (),
            None => (),
        };

        #[kaa::action("🚶 Let one person through and lock the arm.")]
        let locked = |pushed, &mut passed| *passed += 1;
    };
```

- A staged flow is preparation, then stages. Preparation is ordinary blocks that
  run once, set up shared `mut` state, and produce the wire that enters the
  first stage to run. After the first stage, only stages may follow.
- A stage's header names its entry, one plain wire. Entry names are unique in
  the flow, and so are stage descriptions.
- A stage's outputs are its transitions: each is the entry name of the stage to
  go to, its own included. Every route through the body ends having produced
  exactly one of them, and the value it carries arrives as that stage's entry.
  Outputs are alternatives, as in a loop cycle, and cannot be `mut`.
- Stage bodies capture parameters and preparation outputs directly. Wires
  produced in a stage are fresh on every visit and cannot take the name of a
  parameter or of a preparation wire that carries data. A stage entry's name is
  a signal, not data: producing it is a transition when the stage declares it as
  an output, as `turnstile.rs` produces `locked` in the unlocked stage, and its
  own entry's name is the transition back into the stage.
- The entry cannot be captured with `&mut`. To change an owned entry across
  blocks, move it into a `mut` wire of the stage first.
- In a `const fn`, the value a transition carries must be `Copy`.
- The terminal stage is declared last, has no outputs, and holds the flow's
  `return`.
- A flow that only runs top to bottom, or only repeats in one place, needs no
  stages.

`examples/turnstile.rs` has the whole flow.

## Types

`#[kaa]` on a struct, enum, union, or type alias makes it a datatype: its
diagram adds the descriptions and relationships of its annotations to the Rust
structure an unannotated type draws alone. The annotations change nothing in the
Rust declaration.

```rust
#[kaa("A parcel handed in for delivery.")]
pub struct Parcel {
    #[kaa::value("Whether the contents need careful handling.")]
    pub fragile: bool,
    #[kaa::value("The weight on the scales, in grams.")]
    pub grams: u32,
    #[kaa::refer(Zone, "The zone of the delivery address, when one covers it.")]
    pub zone: Option<ZoneId>,
}
```

- `#[kaa("…")]` describes the type; the description is optional.
- `#[kaa::value("…")]` describes a field.
- `#[kaa::refer(Target, "…")]` describes a field and says which type it refers
  to, whatever the field stores: an id, a reference, a collection of keys. The
  target is a struct, enum, union, or alias of the workspace, written as a name
  or path without generic arguments, or `Self`. Use it wherever a field points
  at another domain type; the diagram draws that relationship.
- `#[kaa::case("…")]` describes an enum variant. The variant's fields take
  `value` and `refer` like a struct's, as in
  `BadLine(#[kaa::value("The line's number.")] usize)`.
- On an alias, `#[kaa::refer(Target, "…")]` stands beside `#[kaa]`.

Describe what the value means to the domain, not its Rust type, which the
diagram already shows. `cargo kaalang diagram --type path::to::Type` draws a
type with every type that refers to it.

## Descriptions

A description is restricted Markdown. The notation changes only the diagram:

| Write                                                            | Shows                                                                   |
| ---------------------------------------------------------------- | ----------------------------------------------------------------------- |
| `**bold**` or `__bold__`, `*italic*` or `_italic_`, `~~struck~~` | bold, italic, strikethrough                                             |
| `> quote` at the start of a line                                 | a quoted line                                                           |
| `&amp;`, `&#8594;`                                               | the character the reference names                                       |
| `` `code` ``                                                     | inline code                                                             |
| `x^2^`, `H~2~O`                                                  | superscript, subscript                                                  |
| `$\sqrt{x}$`, `$$\sum_i x_i$$`                                   | a TeX formula, inline or in display layout                              |
| `<u>…</u>`, `<mark>…</mark>`, `<color name="red">…</color>`      | underline, highlight, color (`red`, `green`, `blue`, `purple`, `muted`) |

In an ordinary Rust string double each backslash, or use a raw string:
`r"$\sqrt{x}$"`. A marker without its pair stays literal; a pair you did not
mean, as in "2*x*y" or "$5-$10", is drawn as notation, so put a backslash before
such a marker. Use `` `code` `` for names from the code and a formula where the
step is one; an emoji at the start of a description helps the reader tell steps
apart. Keep the rest plain. A line that Markdown reads as a list item or a
heading, such as `1. Charge the card` or `- Charge`, stays literal as a whole,
markers included.
