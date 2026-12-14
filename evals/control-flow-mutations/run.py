"""Count rejected control flow edits with observable changes in event order."""

import sys
from pathlib import Path

from cases import tasks

EVAL = Path(__file__).resolve().parent
sys.path.insert(0, str(EVAL.parent))
from harness import MODES, markdown, prevented, run

# Each implementation's column and the check it counts by: Clippy adds nothing for kaalang.
COLUMNS = {"Rust": ("Rust + Clippy", 2), "kaalang": ("kaalang", 0)}

# Transition controls are left out: they share the traces of their deletions.
KINDS = {
    "skip-branch": "Remove all work from one branch",
    "swap": "Swap adjacent actions",
    "unconditional": "Move the last action of a branch to the common path",
    "redirect": "Move that action to another branch",
    "outside-loop": "Move one action before or after the loop",
    "drop-transition": "Delete a state transition",
}


def programs():
    for render, edits, oracle, examples in tasks():
        task = render.__name__
        inputs = list(examples)
        reference = list(examples.values())
        main = f"""
fn main() {{
    for input in [{", ".join(inputs)}] {{
        println!("{{}}", {task}(input).join(" "));
    }}
}}
"""
        for number, (kind, detail, *args) in enumerate(edits):
            row = {
                "id": f"{task}_{number:03}",
                "task": task,
                "kind": kind,
                "edit": detail,
            }
            sources = {mode: render(mode == "kaalang", *args) for mode in MODES}
            if oracle:
                sources["oracle"] = oracle(*args)
            yield row, inputs, reference, sources, main


def summary(rows):
    unknown = {r["kind"] for r in rows} - {*KINDS, "baseline", "explicit-stay"}
    if unknown:
        raise RuntimeError(f"No table row for {unknown}")
    counted = [r for r in rows if r["different_inputs"] and r["kind"] in KINDS]
    table = [["Edit", *(COLUMNS[mode][0] for mode in MODES)]]
    for kind, title in [*KINDS.items(), (None, "Total")]:
        group = [r for r in counted if kind in (None, r["kind"])]
        counts = (prevented(group, mode)[COLUMNS[mode][1]] for mode in MODES)
        table.append([title, *(f"{n}/{len(group)}" for n in counts)])
    unchanged = (sum(r[mode] == "unchanged" for r in counted) for mode in MODES)
    traces = ", ".join(f"{mode} {n}" for mode, n in zip(MODES, unchanged))
    clippy = prevented(counted, "kaalang")[2]
    return (
        f"{markdown(table)}\n\nUnchanged traces: {traces}"
        f"\nkaalang + Clippy: {clippy}/{len(counted)}"
    )


def check_traces(cases):
    """Only paired transition controls may duplicate another edit's behavior."""
    deletions = {}
    controls = {}
    seen = set()
    for row, traces in cases:
        if row["kind"] == "baseline":
            continue
        if not row["different_inputs"]:
            raise RuntimeError(f"No counterexample for {row['id']}")
        if row["kind"] == "explicit-stay":
            controls[row["edit"]] = traces
            continue
        if row["kind"] == "drop-transition":
            deletions[row["edit"]] = traces
        key = (row["task"], tuple(traces))
        if key in seen:
            raise RuntimeError(f"Duplicate behavior for {row['id']}")
        seen.add(key)
    if controls != deletions:
        raise RuntimeError("Each missing transition needs a matching explicit stay")


if __name__ == "__main__":
    print(summary(run(EVAL, programs(), check_traces)))
