"""Measure compile-time rejections of edits with a concrete runtime counterexample."""

import csv
import itertools
import json
import os
import subprocess as sp
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from cases import TASKS, edits, render

MODES = ("Rust", "kaalang")
VALUES = (0, 1, 2, 5, 10, 15)
GRID = list(itertools.product(VALUES, repeat=4))
EVAL = Path(__file__).resolve().parent
ROOT = EVAL.parents[1]


def build():
    command = [
        "cargo",
        "build",
        "--locked",
        "-p",
        "kaalang",
        "-p",
        "kaalang-cli",
        "--message-format=json-render-diagnostics",
    ]
    artifacts = {}
    for line in sp.check_output(command, cwd=ROOT, text=True).splitlines():
        message = json.loads(line)
        if message["reason"] == "compiler-artifact":
            artifacts[message["target"]["name"]] = Path(message["filenames"][0])
    return artifacts


def draw(artifacts):
    package = Path("flows")
    (package / "src").mkdir(parents=True, exist_ok=True)
    (package / "Cargo.toml").write_text(f"""[workspace]

[package]
name = "pilot"
version = "0.1.0"
edition = "2024"

[dependencies]
kaalang = {{ path = "{ROOT / "crates/kaalang"}" }}
""")
    sources = (Path(f"{task.name}_kaalang.rs").read_text() for task in TASKS)
    (package / "src/lib.rs").write_text("\n".join(sources))
    for task in TASKS:
        sp.run(
            [
                artifacts["cargo-kaalang"],
                "kaalang",
                "diagram",
                "--flow",
                task.name,
                "-o",
                EVAL / "diagrams" / f"{task.name}.svg",
            ],
            cwd=package,
            check=True,
        )


def runner(task):
    args = task.inputs.split()
    lines = ["", "fn main() {"]
    for index, var in enumerate(args, 1):
        lines.append("    " * index + f"for {var} in {list(VALUES)} {{")
    call = f"{task.name}({', '.join(args)})"
    lines.append("    " * (len(args) + 1) + f'println!("{{:?}}", {call});')
    lines.extend("    " * i + "}" for i in reversed(range(len(args) + 1)))
    return "\n".join(lines) + "\n"


def diagnostics(command):
    result = sp.run(command, text=True, capture_output=True, timeout=25)
    messages = list(map(json.loads, result.stderr.splitlines()))
    errors = [
        d["message"]
        for d in messages
        if d["level"] == "error" and not d["message"].startswith("aborting")
    ]
    warnings = [d["message"] for d in messages if d["level"] == "warning" and d["code"]]
    if result.returncode != int(bool(errors)):
        raise RuntimeError(result.stderr)
    return " | ".join(errors), " | ".join(warnings)


def compile_one(src, flags, rustc, clippy):
    exe = src.with_suffix("")
    args = ["--edition=2024", "--error-format=json", src, *flags]
    errors, warnings = diagnostics([rustc, *args, "-o", exe])
    if errors:
        return "error", errors, None, "compiler error"

    strict = [*args, "-Dwarnings", "--emit=metadata", "-o", src.with_suffix(".rmeta")]
    denied, _ = diagnostics([rustc, *strict])
    if bool(denied) != bool(warnings):
        raise RuntimeError(f"Unexpected strict build result for {src}: {denied}")
    issues, _ = diagnostics([clippy, *strict])
    values = sp.check_output([exe], text=True, timeout=10).splitlines()
    exe.unlink()
    if len(values) != len(GRID):
        raise RuntimeError(f"Incomplete output for {src}")
    return "warning" if warnings else "ok", warnings, values, issues


def record(row, reference, results):
    rust = results["Rust"][2]
    if rust is None:
        raise RuntimeError(
            f"Missing Rust comparison for {row['id']}: {results['Rust'][1]}"
        )
    mismatch = [i for i, expected in enumerate(reference) if rust[i] != expected]
    row.update(different_inputs=len(mismatch), input="", expected="", actual="")
    if mismatch:
        i = mismatch[0]
        row.update(input=GRID[i], expected=reference[i], actual=rust[i])
    for mode, (status, reason, values, issues) in results.items():
        if row["kind"] == "baseline" and (
            status != "ok" or values != reference or issues
        ):
            raise RuntimeError(
                f"Invalid baseline {row['id']} {mode}: {reason} {issues}"
            )
        if values is not None and values != rust:
            raise RuntimeError(f"Implementations disagree for {row['id']} {mode}")
        row[mode] = status
        row[mode + "_clippy_strict"] = issues
        row[mode + "_diagnostics"] = reason
    return row


def run(artifacts):
    rustc, clippy = [
        sp.check_output(["rustup", "which", tool], text=True).strip()
        for tool in ("rustc", "clippy-driver")
    ]
    for tool in (rustc, clippy):
        sp.run([tool, "--version"], check=True)
    flags = [
        "--extern",
        f"kaalang={artifacts['kaalang']}",
        "-L",
        f"dependency={artifacts['kaalang_macros'].parent}",
    ]
    Path("runs").mkdir(exist_ok=True)
    cases = []
    with ThreadPoolExecutor(max_workers=6) as pool:
        for task in TASKS:
            reference = [task.reference(*inputs) for inputs in GRID]
            for number, edit in enumerate(edits(task)):
                name = f"{task.name}_{number:03}"
                jobs = {}
                for mode in MODES:
                    code = render(task, mode, edit)
                    if number == 0:
                        Path(f"{task.name}_{mode}.rs").write_text(code)
                    src = Path("runs") / f"{name}_{mode}.rs"
                    src.write_text(code + runner(task))
                    args = [] if mode == "Rust" else flags
                    jobs[mode] = pool.submit(compile_one, src, args, rustc, clippy)
                cases.append((dict(id=name, task=task.name, **edit), reference, jobs))
        rows = [
            record(row, reference, {m: job.result() for m, job in jobs.items()})
            for row, reference, jobs in cases
        ]

    with open(EVAL / "results.csv", "w", newline="") as output:
        writer = csv.DictWriter(output, fieldnames=rows[0].keys(), lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)
    return rows


def summary(rows):
    """The README's results table and the line on the operator controls."""
    wrong = [r for r in rows if r["kind"] == "variable" and r["different_inputs"]]
    table = [
        [
            "Implementation",
            "rustc",
            "rustc with `-D warnings`",
            "Clippy with `-D warnings`",
        ]
    ]
    for mode in MODES:
        counts = (
            sum(r[mode] == "error" for r in wrong),
            sum(r[mode] != "ok" for r in wrong),
            sum(bool(r[mode + "_clippy_strict"]) for r in wrong),
        )
        table.append([mode, *(f"{n}/{len(wrong)}" for n in counts)])
    widths = [max(len(row[i]) for row in table) for i in range(len(table[0]))]
    rule = ["-" * widths[0], *("-" * (w - 1) + ":" for w in widths[1:])]
    lines = [
        "| "
        + " | ".join(
            [row[0].ljust(widths[0])]
            + [c.rjust(w) for c, w in zip(row[1:], widths[1:])]
        )
        + " |"
        for row in [table[0], rule, *table[1:]]
    ]

    controls = [r for r in rows if r["kind"] == "operator"]
    changed = [r for r in controls if r["different_inputs"]]
    caught = sum(any(r[m + "_clippy_strict"] for m in MODES) for r in changed)
    lines += [
        "",
        f"Of {len(controls)} control edits to operators, {len(changed)} changed the result"
        f" and {caught} were rejected.",
    ]
    return "\n".join(lines)


if __name__ == "__main__":
    work = ROOT / "target/variable-substitution"
    work.mkdir(parents=True, exist_ok=True)
    os.chdir(work)
    os.environ["CARGO_PROFILE_DEV_DEBUG"] = "0"
    os.environ["CARGO_TARGET_DIR"] = str(Path.cwd() / "build")
    artifacts = build()
    rows = run(artifacts)
    draw(artifacts)
    print(summary(rows))
