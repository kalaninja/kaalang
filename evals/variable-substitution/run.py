"""Measure compile-time rejections of variable substitutions and operator edits."""

import itertools
import sys
from pathlib import Path

from cases import TASKS, edits, render

EVAL = Path(__file__).resolve().parent
sys.path.insert(0, str(EVAL.parent))
from harness import MODES, results_table, run

VALUES = (0, 1, 2, 5, 10, 15)
GRID = list(itertools.product(VALUES, repeat=4))


def runner(task):
    args = task.inputs.split()
    lines = ["", "fn main() {"]
    for index, var in enumerate(args, 1):
        lines.append("    " * index + f"for {var} in {list(VALUES)} {{")
    call = f"{task.name}({', '.join(args)})"
    lines.append("    " * (len(args) + 1) + f'println!("{{:?}}", {call});')
    lines.extend("    " * i + "}" for i in reversed(range(len(args) + 1)))
    return "\n".join(lines) + "\n"


def programs():
    for task in TASKS:
        reference = [task.reference(*inputs) for inputs in GRID]
        for number, edit in enumerate(edits(task)):
            row = dict(id=f"{task.name}_{number:03}", task=task.name, **edit)
            sources = {mode: render(task, mode, edit) for mode in MODES}
            yield row, GRID, reference, sources, runner(task)


def summary(rows):
    """The README's results table and the line on the operator controls."""
    wrong = [r for r in rows if r["kind"] == "variable" and r["different_inputs"]]
    lines = [results_table(wrong)]
    controls = [r for r in rows if r["kind"] == "operator"]
    changed = [r for r in controls if r["different_inputs"]]
    caught = sum(any(r[m + "_clippy_strict"] for m in MODES) for r in changed)
    lines += [
        "",
        (
            f"Of {len(controls)} control edits to operators, {len(changed)} changed the result"
            f" and {caught} were rejected."
        ),
    ]
    return "\n".join(lines)


if __name__ == "__main__":
    print(summary(run(EVAL, programs())))
