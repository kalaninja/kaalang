---
name: kaalang
description: >-
  Write, change, and review Rust in kaalang, the visual flow dialect whose
  `#[kaa]` functions compile to ordinary Rust and draw as diagrams a person
  reviews instead of the code. Use this skill whenever a project depends on the
  `kaalang` crate or its source has `#[kaa]` or `#[kaa::…]` attributes and you
  add, change, fix, or review Rust there, even if the user never mentions
  kaalang or diagrams. Use it too when the user asks for a flow, a diagram of an
  algorithm or a type, `cargo kaalang`, or code that can be reviewed as a
  diagram. It covers the syntax, the compiler's diagnostics, and how to shape a
  flow so its diagram reads as a story whose main route runs straight down.
---

# kaalang

A flow is a Rust function marked `#[kaa]`. Its body is a list of described
blocks: steps, decisions, and cycles that pass named values, called wires, to
one another. The macro turns the flow into ordinary Rust and rejects one that
cannot be drawn. `cargo kaalang` draws the same flow as a diagram.

The person you work for reviews the diagram, not the code. They read the
descriptions top to bottom and do not open the Rust bodies. So a flow is good
when its diagram tells the whole story truthfully, and the route a normal run
takes goes straight down the page.

## What becomes a flow

Write as a flow every function that makes a decision or repeats work, and every
function whose steps are worth reading one by one.

Mark every new struct, enum, and alias those flows take, return, or build with
`#[kaa]`, and describe the type and each of its fields or variants: a flow's
diagram shows only their names, and an unannotated type's diagram only its Rust
fields, so without descriptions the reviewer cannot tell what the flow hands
over. Describe a field or variant you add to a marked type the same way. The
annotations change nothing in the Rust declarations.

Leave as plain Rust what has nothing to show: a one-expression helper, an
accessor, a trait impl that only forwards. Flows call such functions from a
`call` block or inside a body.

Leave existing plain functions and types as they are unless asked to convert
them. Asked to convert a function, convert it first without changing behavior
and run its tests, then make any other change in the flow. A function that
cannot be a flow stays plain: say why.

These cannot be flows: an `async fn`, a closure, a function whose parameters are
patterns rather than names, and code a macro generates (it compiles, but nothing
draws it).

## How to work

1. Check the setup once: `kaalang` is a dependency (`cargo add kaalang`), the
   crate uses edition 2024 on Rust 1.99 or later, and `cargo kaalang --version`
   answers (`cargo install kaalang-cli`).
2. Check that this skill is the project's. It serves the kaalang versions its
   branch matches, and is installed with
   `npx skills add kalaninja/kaalang#release/0.4.x`. `cargo pkgid kaalang` ends
   with the project's version, after the last `#` or `@`: `…#kaalang@0.4.1` for
   a crates.io dependency, `…/kaalang#0.4.1` for a path one, and for a git one
   `…/kaalang?tag=v0.4.1#0.4.1` or `…/kaalang.git#kaalang@0.4.1`, depending on
   the URL and pin; without a `Cargo.lock`, run `cargo generate-lockfile` first.
   When its major or minor number differs, the project uses another kaalang,
   whose syntax and diagnostics differ from what this skill teaches: tell the
   user before writing any kaalang, and give the command that installs that
   version's skill, with its numbers in `release/<major>.<minor>.x`.
3. Write the story before the Rust. List the blocks with their descriptions,
   inputs, and outputs, in the order a reader should meet them, with the main
   route first at every decision. Then fill in the bodies.
4. Run `cargo check`. The macro validates the flow there. A kaalang error is
   about the flow's shape, so fix it by restructuring;
   `references/diagnostics.md` says how for each message. Rust's own errors
   about types and borrows mean what they always mean.
5. Draw it and read it as the reviewer will:

   ```sh
   cargo kaalang diagram --flow orders::approve -o approve.svg
   cargo kaalang diagram --flow orders::approve --collapse-cycles
   cargo kaalang diagram --type orders::Order
   ```

   A flow or type is named by its Rust path from the crate root, such as
   `review::Report::approve` for a method; `-p` picks the package in a
   workspace. Without `-o` the file is named after the path's last segment:
   `./approve.svg`, or `./approve_collapsed.svg`. If you can turn an SVG into an
   image, look at it. If you cannot, the rules under "Keep the main route
   straight" tell you the layout from the source.

6. Read only the descriptions, top to bottom along the leftmost column. Do they
   say what a normal run does, with nothing important left in a body? If not,
   reshape and draw again.
7. Test the function like any other Rust function, then tell the user which
   flows and types you wrote and where their diagrams are.

## Make the diagram tell the story

**Describe what the step does, in the reviewer's words.** A description is all
the reviewer reads of a block. Say what happens in terms of the problem, as in
"Price each started kilogram at the zone's rate", and keep it true: if the body
does more than the description says, the reviewer approves something they never
saw. Write an action as a statement of what it does, a question as a yes-or-no
question, a choice as a question whose cases are its answers. When you change a
body, read its description again and fix it in the same edit, along with any
type description that states the same rule. Prefer digits for numbers, as "fewer
than 4 jobs": they read faster, and a search for a changed value finds its
description too.

A description is restricted Markdown, so paired markers are notation: `*…*` and
`_…_` emphasize, `` `…` `` is code, `~…~` and `^…^` lower and raise, `$…$` is a
formula; a line starting with `>` is a quote, and a reference such as `&amp;`
becomes its character. "Scale by 2*x*y" draws an italic x, and "$5-$10" a
formula. A marker without its pair stays literal. Put a backslash before a
marker you mean literally, or write the arithmetic as a formula;
`references/language.md` lists the notation.

**Put every decision that changes the route into a `question` or a `choice`.**
The diagram cannot see inside a body. An `if` in an action that decides whether
money moves is invisible to the reviewer:

```rust ignore
// The refusal is hidden: the diagram shows one box.
#[kaa::action("Price the parcel.")]
let quote = |zone, parcel| {
    if parcel.grams > zone.limit_grams {
        Err(Refusal::Overweight)
    } else {
        Ok(zone.cents_per_kilogram * parcel.grams.div_ceil(1000))
    }
};
```

Split it so the question and both outcomes are drawn:

```rust
    #[kaa::question("Is the parcel within the zone's weight limit?")]
    #[kaa::yes("YES")]
    #[kaa::no("NO")]
    let (accepted, overweight) = |zone, parcel| parcel.grams <= zone.limit_grams;
```

The same holds for repetition: a loop whose iterations matter is a `cycle`, not
a `for` or `while` inside an action. Arithmetic, formatting, and other detail
that decides nothing belongs in a body.

**Unwrap `Result` and `Option` with a `choice`.** A block body cannot use `?` or
`return`, and that is the point: a failure is a route, and routes are drawn.
Match the value, put the success case first, and let the failure case carry its
error to a block that handles it.

**Write blocks in reading order.** Source order is execution order and the order
the diagram shows. Keep the work of a branch next to the decision that selects
it.

**Name wires as labels.** Wire names are printed on the connections. Name data
with a noun (`price`, `zone`) and a signal with the state it stands for
(`accepted`, `overweight`, `full`).

**Give a cycle a description that stands alone.** With cycles collapsed the
description is all that is left, so state the goal and when it stops: "Walk the
row until a free seat turns up or the row ends."

**Keep one level of detail in a flow.** When a branch grows a story of its own,
or the diagram gets wide, move that part into another flow and run it with a
`call`. The reviewer then reads short diagrams instead of one tangled one. Give
a call to another flow a `call` block of its own, never a place inside a body or
a match scrutinee. A described call shows only its description, so name the
called flow there, or leave the description out and the function's path labels
the node: that name is how the reviewer finds the other diagram.

## Keep the main route straight

The first answer of a question and the first case of a choice continue straight
down. Every later one leaves to the right. After branches merge, the flow
continues in the column of the first of them. You therefore choose the straight
route by the order you write outputs in.

Decide what the main route is, the one a normal successful run takes from start
to end, and at every selection on it write its outcome first:

- A question's outputs follow the order of its `#[kaa::yes]` and `#[kaa::no]`,
  which may come in either order. The output in the place of `#[kaa::yes]` runs
  when the body is `true`, the other when it is `false`. To continue straight
  down on "no", write `#[kaa::no]` first and its output first. Do not negate the
  question to get there; ask it the natural way and reorder the answers.
- A choice's cases, outputs, and match arms correspond by position. Put the
  expected case first and reorder them together.
- Refusals, errors, and early exits go last. Give each a short block of its own
  and end it in the same output name as the main route, so the routes merge and
  the flow has one `return`.
- An optional step is a side branch that rejoins. Name the skipping output and
  the step's output the same; the step hangs to the right and the main column
  stays unbroken.
- When a new branch ends the same way as an existing one, send it to the
  existing block instead of writing a second one with the same text: name the
  branch's output like the wire that block captures, and the routes merge before
  it.

Put another outcome first only for a reason, such as a flow that cannot be
arranged otherwise or a diagram that loses many connections.

One flow with all of these:

```rust
#[kaa]
pub fn quote(parcel: &Parcel, zones: &[Zone]) -> Result<u32, Refusal> {
    #[kaa::choice("Does a zone cover the delivery address?")]
    #[kaa::case("A zone covers it.")]
    #[kaa::case("No zone covers it.")]
    let (zone, unserved) = |parcel, zones| match parcel.zone.as_ref().and_then(|id| zones.get(id.0))
    {
        Some(zone) => zone,
        None => (),
    };

    #[kaa::question("Is the parcel within the zone's weight limit?")]
    #[kaa::yes("YES")]
    #[kaa::no("NO")]
    let (accepted, overweight) = |zone, parcel| parcel.grams <= zone.limit_grams;

    #[kaa::action("💶 Price each started kilogram at the zone's rate.")]
    let mut price = |accepted, zone, parcel| zone.cents_per_kilogram * parcel.grams.div_ceil(1000);

    #[kaa::question("Is the parcel fragile?")]
    #[kaa::no("NO")]
    #[kaa::yes("YES")]
    let (priced, fragile) = |accepted, parcel| parcel.fragile;

    #[kaa::action("🥚 Add the surcharge for careful handling.")]
    let priced = |fragile, &mut price| *price += FRAGILE_SURCHARGE_CENTS;

    #[kaa::action("✅ Quote the price.")]
    let quote = |priced, price| Ok(price);

    #[kaa::action("🚫 Refuse: the parcel is too heavy for this zone.")]
    let quote = |overweight| Err(Refusal::Overweight);

    #[kaa::action("🚫 Refuse: we do not deliver to this address.")]
    let quote = |unserved| Err(Refusal::Unserved);

    |quote| return quote;
}
```

Its leftmost column reads: a zone covers the address, the parcel is within the
limit, price it, it is not fragile, quote the price. `fragile` stands in the
place of `#[kaa::yes]`, so it runs when `parcel.fragile` is `true`: the
surcharge on it hangs to the right of "Is the parcel fragile?" and rejoins at
`priced`. The refusals stand further right and join the result at `quote`.

These are easy to get wrong:

- Once a selection has split the flow, every block below belongs to one branch
  until the branches merge, and it shows which by capturing a wire of that
  branch. "Is the parcel fragile?" needs nothing from `accepted`, yet captures
  it: without it the compiler cannot tell which branch the question is on.
- Routes that merge into one wire must be neighbors in branch order. Here every
  route ends in `quote`, so any order works; when only some branches share a
  wire, keep those next to each other.

In a loop cycle the repeating routes must sit together at one edge of the body,
so pick a layout. With the exits first and the repeating route last, the
straight column runs through the cycle to whatever follows it: use this when the
cycle is one step of a longer story, and put first the exit a normal run takes,
such as the found result of a search or the end of the input of a reader, with
give-ups and failures after it. With the repeating routes first, the straight
column is one iteration's work and the exits leave on the right: use this when
the iteration is the story. Declare the cycle's outputs in the order their
routes leave, left to right.

In a flow with stages, declare the stages in the order of the story; the diagram
places them left to right in that order.

## Syntax at a glance

```rust ignore
#[kaa::action("Describe the step.")]   // kind and description
let (total, mut rest) = |price, &tax| { … };  // outputs = |inputs| body
```

| Kind       | Use                                         | Shape                                                                |
| ---------- | ------------------------------------------- | -------------------------------------------------------------------- |
| `action`   | a computation or an effect                  | `let out = \|a, &b\| expr;`, or `\|&a\| effect();` with no output    |
| `call`     | one function applied to captured inputs     | `let out = \|a, b\| path::to::function(a, b);`                       |
| `question` | a two-way decision                          | `let (a, b) = \|x\| bool_expr;`, ordered like its `yes` and `no`     |
| `choice`   | a decision with cases, which may carry data | `let (a, b) = \|x\| match x { P1 => value, P2 => () };` with `case`s |
| `cycle`    | repetition                                  | `let (out, other) = loop { … };` or `\|xs\| for x in xs { … };`      |
| `stage`    | one state of a state machine                | `let (next, done) = \|entry\| { … };`                                |
| `continue` | start the next iteration of a loop cycle    | `\|again\| continue;`                                                |
| `return`   | finish the flow, once                       | `\|result\| return result;`                                          |

- Every wire a body reads is listed between the bars: `name` moves or copies,
  `mut name` moves into a mutable local, `&name` borrows, `&mut name` borrows
  mutably and needs the wire declared `mut`.
- A wire is produced once on any one route. Blocks on different branches that
  declare the same output name merge there, and whoever captures the name runs
  once, after the merge. A value that stays on one branch needs its own name.
- A question's outputs are unit signals; a choice's outputs carry the value of
  their match arm. Either way, the first block to use a branch captures its
  output.
- A loop cycle repeats only at its one `continue` and completes when a route
  reaches the end of its body having produced one of the cycle's declared
  outputs. There is no `break` and no `while`.
- Every route that finishes reaches the flow's one structural `return`, in the
  root sequence or in the last stage of a flow with stages; write it last.

Read `references/language.md` before writing a cycle, a stage, a method, a type,
or a description with symbols in it; it has the full rules. The `examples/`
directory holds complete flows that compile: `shipping.rs` (a decision with
refusals, types), `seats.rs` (a loop cycle with alternative exits, a for cycle),
`turnstile.rs` (stages).
