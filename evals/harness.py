"""Build, lint and execute paired Rust and kaalang programs for the evals."""

import csv
import json
import os
import subprocess as sp
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

MODES = ("Rust", "kaalang")
ROOT = Path(__file__).resolve().parents[1]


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


def draw(artifacts, directory, names):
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
    sources = ((directory / f"{name}.rs").read_text() for name in names)
    (package / "src/lib.rs").write_text("\n".join(sources))
    for name in names:
        sp.run(
            [
                artifacts["cargo-kaalang"],
                "kaalang",
                "diagram",
                "--flow",
                name,
                "-o",
                directory / f"{name}.svg",
            ],
            cwd=package,
            check=True,
        )


def diagnostics(command):
    result = sp.run(command, check=False, text=True, capture_output=True, timeout=25)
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
    return "warning" if warnings else "ok", warnings, values, issues


def record(row, inputs, reference, behavior, results):
    if behavior is None:
        raise RuntimeError(f"No behavior for {row['id']}: {results['Rust'][1]}")
    if len(behavior) != len(inputs) or len(reference) != len(inputs):
        raise RuntimeError(f"Incomplete output for {row['id']}")
    mismatch = [i for i, expected in enumerate(reference) if behavior[i] != expected]
    row.update(different_inputs=len(mismatch), input="", expected="", actual="")
    if mismatch:
        i = mismatch[0]
        row.update(input=inputs[i], expected=reference[i], actual=behavior[i])
    for mode, (status, reason, values, issues) in results.items():
        if row["kind"] == "baseline" and (
            status != "ok" or values != reference or issues
        ):
            raise RuntimeError(
                f"Invalid baseline {row['id']} {mode}: {reason} {issues}"
            )
        if values is not None and values != behavior:
            if values != reference:
                raise RuntimeError(f"Implementations disagree for {row['id']} {mode}")
            # The edit left this implementation's behavior as it was.
            status = "unchanged"
        row[mode] = status
        row[mode + "_clippy_strict"] = issues
        row[mode + "_diagnostics"] = reason
    return row


def run(directory, programs, check=None):
    """Compile both versions of each edit and compare their outputs on the same inputs.

    An `oracle` source, when given, is a Rust version that always compiles: it shows
    what an edit does even when the measured Rust version rejects it.
    """
    work = ROOT / "target" / directory.name
    work.mkdir(parents=True, exist_ok=True)
    os.chdir(work)
    os.environ["CARGO_PROFILE_DEV_DEBUG"] = "0"
    os.environ["CARGO_TARGET_DIR"] = str(work / "build")
    artifacts = build()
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
    baselines = {}
    cases = []
    with ThreadPoolExecutor(max_workers=6) as pool:
        for row, inputs, reference, sources, main in programs:
            jobs = {}
            if row["kind"] == "baseline":
                baselines[row["task"]] = sources
            for mode, source in sources.items():
                src = Path("runs") / f"{row['id']}_{mode}.rs"
                src.write_text(source + main)
                args = flags if mode == "kaalang" else []
                jobs[mode] = pool.submit(compile_one, src, args, rustc, clippy)
            cases.append((row, inputs, reference, jobs))
        rows = []
        traces = []
        for row, inputs, reference, jobs in cases:
            results = {mode: job.result() for mode, job in jobs.items()}
            behavior = results.pop("oracle", results["Rust"])[2]
            rows.append(record(row, inputs, reference, behavior, results))
            traces.append((row, behavior))
    if check is not None:
        check(traces)

    for mode in MODES:
        (directory / mode.lower()).mkdir(exist_ok=True)
        for name, sources in baselines.items():
            (directory / mode.lower() / f"{name}.rs").write_text(sources[mode])
    draw(artifacts, directory / "kaalang", baselines)
    with open(directory / "results.csv", "w", newline="") as output:
        writer = csv.DictWriter(output, fieldnames=rows[0].keys(), lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)
    return rows


def prevented(rows, mode):
    """Count the edits that did not become a wrong program passing each check."""
    unchanged = [r[mode] == "unchanged" for r in rows]
    return (
        sum(r[mode] == "error" or u for r, u in zip(rows, unchanged)),
        sum(r[mode] != "ok" for r in rows),
        sum(bool(r[mode + "_clippy_strict"]) or u for r, u in zip(rows, unchanged)),
    )


def results_table(wrong):
    table = [
        [
            "Implementation",
            "rustc",
            "rustc with `-D warnings`",
            "Clippy with `-D warnings`",
        ]
    ]
    for mode in MODES:
        counts = prevented(wrong, mode)
        table.append([mode, *(f"{n}/{len(wrong)}" for n in counts)])
    return markdown(table)


def markdown(table):
    """Lay out a header and rows as a Markdown table with the counts right-aligned."""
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
    return "\n".join(lines)
