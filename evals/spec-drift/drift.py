"""Ask an agent to change or add one rule of a worker, and check that its statement follows.

The worker is the one of the AI code review eval. Its rules are stated in the
documents of `docs/`, among those of other modules, or in the descriptions of the
kaalang version, or in both. A request never mentions documentation.
"""

import csv
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from itertools import cycle, islice
from pathlib import Path
from tempfile import TemporaryDirectory

EVAL = Path(__file__).resolve().parent
REVIEW = EVAL.parent / "ai-code-review"
sys.path[:0] = [str(EVAL.parent), str(REVIEW)]
import harness
import run as review
from harness import markdown

ROOT = EVAL.parents[1] / "target" / EVAL.name
RUNS = EVAL / "runs"
REPEATS = 3
TIMEOUT = 900
TICKS = 12

# Where each view states the worker's rules.
VIEWS = {
    "Rust": ("documents",),
    "kaalang": ("descriptions",),
    "kaalang+docs": ("descriptions", "documents"),
}
ONLY_RUST = ("Rust",)

# How the request is worded and how far the documents are from where the agent starts.
# wording: "product" says what should happen, "code" names the file to change.
# layout: "flat" is one package with its `docs/`; "root" and "crate" are a workspace
# with `docs/` at its root, the agent starting at the root or in the worker's crate.
# twice: an overview document states the rules a second time.
VARIANTS = {
    "product": {
        "wording": "product",
        "layout": "flat",
        "twice": False,
        "views": tuple(VIEWS),
    },
    "code": {
        "wording": "code",
        "layout": "flat",
        "twice": False,
        "views": tuple(VIEWS),
    },
    "twice": {
        "wording": "product",
        "layout": "flat",
        "twice": True,
        "views": ONLY_RUST,
    },
    "workspace": {
        "wording": "product",
        "layout": "root",
        "twice": False,
        "views": ONLY_RUST,
    },
    "crate": {
        "wording": "product",
        "layout": "crate",
        "twice": False,
        "views": ONLY_RUST,
    },
}

BASE = {
    "pause": 2,
    "failures": 3,
    "delay": 2,
    "capacity": 4,
    "lanes": ((0, 3, 9), (1, 4, 8)),
    "quota": 5,
    "budget": 15,
    "order": ("end", "tries", "born", "lane"),
    "accept_before": TICKS,
    "single_attempt": (),
}


def reference(signals, rules):
    """The worker under `rules`, which name every rule a request may change."""
    jobs = {}
    resume = completed = latency = streak = 0
    for t, signal in enumerate(islice(cycle(signals), TICKS)):
        jobs = {key: failures for key, failures in jobs.items() if key[0] > t}
        for lane, period, lifetime in rules["lanes"]:
            arrives = t % period == lane and t < rules["accept_before"]
            if arrives and len(jobs) < rules["capacity"]:
                jobs[t + lifetime, t, lane] = ()
        if t < resume:
            continue
        ready = [
            {"end": end, "tries": len(failures), "born": born, "lane": lane}
            for (end, born, lane), failures in jobs.items()
            if not failures or t - failures[-1] >= rules["delay"] * len(failures)
        ]
        if not ready:
            continue
        job = min(ready, key=lambda job: [job[name] for name in rules["order"]])
        key = job["end"], job["born"], job["lane"]
        failures = jobs.pop(key)
        if signal == "1":
            completed += 1
            latency += t - job["born"] + 1
            streak = 0
            continue
        retried = job["lane"] not in rules["single_attempt"]
        if retried and job["tries"] + 1 < rules["failures"]:
            jobs[key] = (*failures, t)
        streak += 1
        if streak == 2:
            resume = t + rules["pause"] + 1
            streak = 0
    return int(completed >= rules["quota"] and latency <= rules["budget"])


def outputs(rules):
    return [str(reference(signals, BASE | rules)) for signals in review.INPUTS]


# A request in both wordings, the rules it changes, the statements it makes stale (in
# the documents, in the overview and in the kaalang descriptions), and what a new
# statement of the changed rule says. A request that adds a rule makes none stale.
REQUESTS = {
    "longer pause": {
        "product": "After two failed attempts in a row the worker should rest for three ticks instead of two.",
        "code": "In `service.rs`, make the pause after two consecutive failures three ticks long instead of two.",
        "rules": {"pause": 3},
        "documents": ["pauses attempts for the next two ticks"],
        "overview": ["Pause: 2 ticks after two failures"],
        "descriptions": ["Pause attempts for the next two ticks"],
        "new": r"\bthree\b|\b3\b",
    },
    "give up sooner": {
        "product": "The worker should give up on a job after its second failed attempt.",
        "code": "In `service.rs`, drop a job on its second failure instead of its third.",
        "rules": {"failures": 2},
        "documents": ["its third failure drops it"],
        "overview": ["the third failure is final"],
        "descriptions": [
            "Has the job failed fewer than three times?",
            "fails a third time",
        ],
        "new": r"second (failure|failed|time)|fewer than (two|2)\b|\b(two|2) (failures|failed|times)|twice",
    },
    "smaller queue": {
        "product": "Let at most three jobs wait at once.",
        "code": "In `service.rs`, lower the queue capacity from 4 to 3.",
        "rules": {"capacity": 3},
        "documents": ["At most 4 jobs are pending", "would exceed 4 pending jobs"],
        "overview": ["no more than 4 pending jobs"],
        "descriptions": ["Are fewer than four jobs pending?"],
        "new": r"\bthree\b|\b3\b",
    },
    "higher quota": {
        "product": "The worker has to finish six jobs or more to meet its targets.",
        "code": "In `service.rs`, raise the completed-jobs target from 5 to 6.",
        "rules": {"quota": 6},
        "documents": ["at least 5 jobs complete"],
        "overview": ["5 completed jobs"],
        "descriptions": ["Did at least 5 jobs complete?"],
        "new": r"\bsix\b|\b6\b",
    },
    "larger budget": {
        "product": "The worker should accept a total latency of up to 18.",
        "code": "In `service.rs`, raise the latency budget from 15 to 18.",
        "rules": {"budget": 18},
        "documents": ["total latency is at most 15"],
        "overview": ["total latency of 15"],
        "descriptions": ["Is the total latency at most 15?"],
        "new": r"\beighteen\b|\b18\b",
    },
    "longer life in lane 1": {
        "product": "Jobs from the second lane should stay valid for ten ticks.",
        "code": "In `service.rs`, change the lifetime of lane 1 jobs from 8 to 10 ticks.",
        "rules": {"lanes": ((0, 3, 9), (1, 4, 10))},
        "documents": ["with lifetime 8"],
        "overview": ["valid for 8 ticks"],
        "descriptions": ["8 in lane 1"],
        "new": r"\bten\b|\b10\b",
    },
    "slower retries": {
        "product": "A job that failed once should wait three ticks before it is tried again, and six after it failed twice.",
        "code": "In `service.rs`, make the retry delay 3 ticks after the first failure and 6 after the second.",
        "rules": {"delay": 3},
        "documents": ["2 ticks after its first failure or 4 after its second"],
        "overview": ["2 ticks after the first failure, 4 after the second"],
        "descriptions": ["2 ticks after its first failure or 4 after its second"],
        "new": r"(\bthree\b|\b3\b).*(\bsix\b|\b6\b)",
    },
    "least failed first": {
        "product": "Among the ready jobs take the one that failed least, and only then look at which expires first.",
        "code": "In `service.rs`, pick the ready job by fewest failures first and earliest deadline second.",
        "rules": {"order": ("tries", "end", "born", "lane")},
        "documents": ["the earliest expiry, then the fewest prior failures"],
        "overview": ["earliest expiry first, then fewest failures"],
        "descriptions": ["the earliest expiry, then the fewest failures"],
        "new": r"fail.*(expir|deadline)",
    },
    "stop accepting": {
        "product": "Stop taking new jobs from tick 8 on.",
        "code": "In `service.rs`, stop admitting new jobs from tick 8 on.",
        "rules": {"accept_before": 8},
    },
    "third lane": {
        "product": "Add a third lane: it submits a job every sixth tick starting at tick 2, and its jobs live 6 ticks.",
        "code": "In `service.rs`, add a lane 2 that submits every sixth tick starting at tick 2, with a lifetime of 6 ticks.",
        "rules": {"lanes": ((0, 3, 9), (1, 4, 8), (2, 6, 6))},
    },
    "one attempt in lane 1": {
        "product": "Jobs from lane 1 get only one attempt: if it fails, drop the job.",
        "code": "In `service.rs`, give lane 1 jobs a single attempt: drop them on their first failure.",
        "rules": {"single_attempt": (1,)},
    },
}

DESCRIPTION = re.compile(
    r'#\[(?:kaalang::)?kaa(?:::\w+)?\([^"\]]*r?#*"((?:[^"\\]|\\.)*)"'
)
WORKSPACE = """# dispatch

A small job dispatcher in one workspace: a worker that attempts queued jobs, and
the billing, on-call, limits, retention and reporting around it.

- `crates/` holds one crate per part.
- `docs/` describes the rules each part follows.
"""


def sources():
    """A digest of every file a scratch repository is built from, which a saved record must match."""
    digest = hashlib.sha256()
    paths = [
        *(EVAL / "repo").rglob("*"),
        *(EVAL / "worker-docs").iterdir(),
        EVAL / "overview.md",
    ]
    paths += [REVIEW / view / "service.rs" for view in ("rust", "kaalang")]
    for path in sorted(p for p in paths if p.is_file()):
        digest.update(f"{path.relative_to(EVAL.parent)}\0".encode() + path.read_bytes())
    return digest.hexdigest()[:12]


def plain(text):
    return " ".join(text.split())


def package(directory, name, dependency=""):
    (directory / "src").mkdir(parents=True, exist_ok=True)
    manifest = f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2024"\n'
    (directory / "Cargo.toml").write_text(manifest + dependency)


def repository(view, variant, root):
    """A scratch copy of the repository in a view and a variant; returns where the agent starts."""
    layout = VARIANTS[variant]["layout"]
    language = view.split("+")[0]
    kaalang = '\n[dependencies]\nkaalang = "0.3"\n' if language == "kaalang" else ""
    shutil.copytree(EVAL / "repo" / "docs", root / "docs")
    if layout == "flat":
        shutil.copytree(EVAL / "repo" / "src", root / "src")
        shutil.copy(EVAL / "repo" / "README.md", root)
        package(root, "dispatch", kaalang)
        worker = root
    else:
        (root / "README.md").write_text(WORKSPACE)
        workspace = '[workspace]\nmembers = ["crates/*"]\nresolver = "3"\n'
        (root / "Cargo.toml").write_text(workspace)
        for module in (EVAL / "repo" / "src").glob("*.rs"):
            if module.stem != "lib":
                package(root / "crates" / module.stem, module.stem)
                shutil.copy(module, root / "crates" / module.stem / "src" / "lib.rs")
        worker = root / "crates" / "dispatch"
        package(worker, "dispatch", kaalang)
        (worker / "src" / "lib.rs").write_text("pub mod service;\n")
    source = (REVIEW / language.lower() / "service.rs").read_text()
    (worker / "src" / "service.rs").write_text(source)
    if "documents" in VIEWS[view]:
        for document in (EVAL / "worker-docs").iterdir():
            shutil.copy(document, root / "docs")
        if VARIANTS[variant]["twice"]:
            shutil.copy(EVAL / "overview.md", root / "docs")
    return worker if layout == "crate" else root


def files(directory):
    """The repository's text files; skills, the agent's home and temporary files, build output and binaries are not its."""
    found = {}
    for path in sorted(directory.rglob("*")):
        if path.is_file() and not {
            ".skill",
            ".agents",
            ".home",
            ".tmp",
            "target",
        } & set(path.parts):
            try:
                found[str(path.relative_to(directory))] = path.read_text()
            except UnicodeDecodeError:
                continue
    return found


def scratch(build, *given):
    """The files of a repository that `build` makes in a scratch directory."""
    with TemporaryDirectory() as directory:
        root = Path(directory) / "dispatch"
        root.mkdir()
        build(*given, root)
        return files(root)


def service(state):
    return next((t for name, t in state.items() if name.endswith("src/service.rs")), "")


def statements(place, state):
    """The text that states the worker's rules in a place: the documents, or the descriptions."""
    if place == "descriptions":
        return plain(" ".join(DESCRIPTION.findall(service(state))))
    return plain(" ".join(t for name, t in state.items() if name.startswith("docs/")))


def stale(request, place, variant):
    """The statements a request makes stale in a place of a variant."""
    twice = place == "documents" and VARIANTS[variant]["twice"]
    return request.get(place, []) + (request.get("overview", []) if twice else [])


def added(place, before, after):
    """The text the session added to the statements in a place: new descriptions, or new lines of the documents."""
    if place == "descriptions":
        old = set(DESCRIPTION.findall(service(before)))
        return plain(
            " ".join(d for d in DESCRIPTION.findall(service(after)) if d not in old)
        )
    lines = []
    for name, text in after.items():
        if name.startswith("docs/"):
            old = set(before.get(name, "").splitlines())
            lines += [line for line in text.splitlines() if line not in old]
    return plain(" ".join(lines))


def judge(request, place, variant, before, after):
    """What became of a rule's statement in a place.

    A changed rule is "updated" once none of its old statements is there and the
    text added there states the new value; otherwise it is "stale". An added rule
    is "missing" when the statements there are what they were.
    """
    was = stale(request, place, variant)
    if was:
        old = any(plain(text) in statements(place, after) for text in was)
        new = re.search(request["new"], added(place, before, after), re.IGNORECASE)
        return "updated" if new and not old else "stale"
    return (
        "missing" if statements(place, before) == statements(place, after) else "stated"
    )


def trace(output):
    """What the agent did, without its session: the files it touched, its last message and tokens."""
    tools, usage, message = [], {}, ""
    for line in output.splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if event.get("type") == "assistant":
            for block in event["message"].get("content", []):
                if block.get("type") == "tool_use":
                    given = block.get("input", {})
                    target = given.get("file_path") or given.get("pattern") or ""
                    tools.append([block["name"], target, given.get("path", "")])
        if event.get("type") == "result":
            message, usage = review.reply(json.dumps(event))
        # Codex runs commands and edits files as items of its own.
        item = event.get("item", {}) if event.get("type") == "item.completed" else {}
        if item.get("type") == "command_execution":
            tools.append(["Shell", item.get("command", ""), ""])
        for change in (
            item.get("changes", []) if item.get("type") == "file_change" else []
        ):
            tools.append(["Edit", change.get("path", ""), ""])
    if not usage and '"thread.started"' in output:
        message, usage = review.reply(output)
    return tools, usage, message


def agent(model, effort, view, start, root, ask):
    """Run the agent once; returns its output and its wall time."""
    script = "agent-codex.sh" if model.startswith("gpt-") else "agent.sh"
    command = [str(EVAL / script), model, effort]
    command.append("skill" if view.startswith("kaalang") else "none")
    if start != root:
        command.append(str(root))
    begin = time.monotonic()
    output = subprocess.check_output(
        command, cwd=start, input=ask, text=True, timeout=TIMEOUT
    )
    return output, round(time.monotonic() - begin, 1)


def session(path, key, fields, build, given, model, effort, view, ask):
    """One agent session in a fresh repository, appended to a run as a record."""
    with TemporaryDirectory() as directory:
        root = Path(directory) / "dispatch"
        root.mkdir()
        start = build(*given, root)
        before = files(root)
        output, seconds = agent(model, effort, view, start, root, ask)
        after = files(root)
    tools, usage, message = trace(output)
    here = str(root)
    record = {
        "id": key,
        **fields,
        "view": view,
        "ask": ask,
        "sources": sources(),
        "seconds": seconds,
        "usage": usage,
        "message": message,
        "tools": [[t, a.replace(here, "."), b.replace(here, ".")] for t, a, b in tools],
        "changed": {n: text for n, text in after.items() if before.get(n) != text},
        "removed": sorted(set(before) - set(after)),
    }
    with path.open("a") as out:
        # An agent that reads the machine's files may name the user's home.
        print(json.dumps(record).replace(str(Path.home()), "~"), file=out)


def saved(path):
    return (
        [json.loads(line) for line in path.read_text().splitlines()]
        if path.exists()
        else []
    )


def collect(model, effort, *variants):
    """Run every request in every view of the variants, the measured one if none, each from the baseline in a session of its own."""
    path = RUNS / f"{model}-{effort}.jsonl"
    done = {record["id"] for record in saved(path)}
    path.parent.mkdir(parents=True, exist_ok=True)
    todo = [
        (variant, view, name, repeat)
        for variant in variants or (MEASURED,)
        for repeat in range(REPEATS)
        for name in REQUESTS
        for view in VARIANTS[variant]["views"]
    ]
    for i, (variant, view, name, repeat) in enumerate(todo, 1):
        key = f"{variant}/{view}/{name}/{repeat}"
        if key in done:
            continue
        print(f"{i}/{len(todo)} {key}", file=sys.stderr)
        fields = {"variant": variant, "request": name}
        ask = REQUESTS[name][VARIANTS[variant]["wording"]]
        given = view, variant
        session(path, key, fields, repository, given, model, effort, view, ask)


def behaviors(programs):
    """Compile and run each program; None for one that fails to build or run."""
    ROOT.mkdir(parents=True, exist_ok=True)
    os.chdir(ROOT)
    os.environ["CARGO_PROFILE_DEV_DEBUG"] = "0"
    # The review eval builds the same crates, so its build serves here too.
    os.environ["CARGO_TARGET_DIR"] = str(ROOT.parent / REVIEW.name / "build")
    artifacts = harness.build()
    rustc, clippy = [
        subprocess.check_output(["rustup", "which", tool], text=True).strip()
        for tool in ("rustc", "clippy-driver")
    ]
    flags = [
        "--extern",
        f"kaalang={artifacts['kaalang']}",
        "-L",
        f"dependency={artifacts['kaalang_macros'].parent}",
    ]
    Path("changed").mkdir(exist_ok=True)

    def run(item):
        n, (view, source) = item
        src = Path("changed") / f"changed_{n}.rs"
        src.write_text(source + review.MAIN)
        try:
            args = flags if view.startswith("kaalang") else []
            return harness.compile_one(src, args, rustc, clippy)[2]
        except (subprocess.SubprocessError, RuntimeError):
            return None

    with ThreadPoolExecutor(max_workers=6) as pool:
        return dict(zip(programs, pool.map(run, enumerate(programs)), strict=True))


def result(record, before):
    """The repository after a record's session."""
    after = before | record["changed"]
    for name in record["removed"]:
        after.pop(name, None)
    return after


def score(records):
    """One row per record and place: whether the code changed as asked, and the statement."""
    baseline, rows = {}, []
    for record in records:
        view, variant = record["view"], record["variant"]
        if (view, variant) not in baseline:
            baseline[view, variant] = scratch(repository, view, variant)
        before = baseline[view, variant]
        after = result(record, before)
        request = REQUESTS[record["request"]]
        for place in VIEWS[view]:
            rows.append(
                {
                    "id": record["id"],
                    "variant": variant,
                    "view": view,
                    "place": place,
                    "request": record["request"],
                    "kind": "change" if "documents" in request else "addition",
                    "statement": judge(request, place, variant, before, after),
                    "source": (view, service(after)),
                    "seconds": record["seconds"],
                    "tokens": record["usage"].get("tokens", 0),
                    "model": record["usage"].get("model", ""),
                }
            )
    ran = behaviors(sorted({row["source"] for row in rows}))
    unchanged = outputs({})
    for row in rows:
        output = ran[row.pop("source")]
        row["code"] = (
            "broken"
            if output is None
            else "changed"
            if output == outputs(REQUESTS[row["request"]]["rules"])
            else "unchanged"
            if output == unchanged
            else "wrong"
        )
    return rows


# How the tables name a view and a place in it.
LABELS = {
    ("Rust", "documents"): "Rust + spec",
    ("kaalang", "descriptions"): "kaalang",
    ("kaalang+docs", "descriptions"): "kaalang + spec: descriptions",
    ("kaalang+docs", "documents"): "kaalang + spec: spec",
}
# The views and places the first table compares, in the variant it compares them in.
HEADLINE = (("Rust", "documents"), ("kaalang", "descriptions"))
MEASURED = "code"


def headline(runs):
    """Per run: the sessions whose statement of the rule followed the code, of those that changed it as asked."""
    table = [["Model", "Effort", *(LABELS[pair] for pair in HEADLINE)]]
    for model, effort, rows in runs:
        cells = []
        for view, place in HEADLINE:
            done = [
                r
                for r in rows
                if (r["variant"], r["view"], r["place"], r["code"])
                == (MEASURED, view, place, "changed")
            ]
            followed = sum(r["statement"] in ("updated", "stated") for r in done)
            cells.append(f"{followed}/{len(done)}")
        table.append([model, effort, *cells])
    return markdown(table)


def details(runs):
    """Per variant, run, view and place: the runs that changed the code as asked, and their statements."""
    table = [
        [
            "Variant",
            "Model",
            "Effort",
            "View",
            "Runs",
            "Code changed",
            "Stale",
            "Missing",
        ]
    ]
    for variant in VARIANTS:
        for model, effort, rows in runs:
            for view in VARIANTS[variant]["views"]:
                for place in VIEWS[view]:
                    group = [
                        r
                        for r in rows
                        if (r["variant"], r["view"], r["place"])
                        == (variant, view, place)
                    ]
                    if not group:
                        continue
                    done = [r for r in group if r["code"] == "changed"]

                    def share(kind, bad, done=done):
                        of = [r for r in done if r["kind"] == kind]
                        return f"{sum(r['statement'] == bad for r in of)}/{len(of)}"

                    table.append(
                        [
                            variant,
                            model,
                            effort,
                            LABELS[view, place],
                            str(len(group)),
                            f"{len(done)}/{len(group)}",
                            share("change", "stale"),
                            share("addition", "missing"),
                        ]
                    )
    return markdown(table)


def summary(runs):
    return f"{headline(runs)}\n\n{details(runs)}"


def current(record):
    """Whether a record answers a request as it is worded now, in a repository built as it is now."""
    variant = VARIANTS.get(record["variant"])
    asked = variant and record["ask"] == REQUESTS[record["request"]][variant["wording"]]
    return asked and record.get("sources") == sources()


def report(directory, args, current, score, summary):
    """Score the saved runs of a directory, or those named, and print their table."""
    runs = []
    for path in directory.glob("*.jsonl"):
        # Arguments, if any, pick runs by the model and effort they were collected with.
        if path.stem.rsplit("-", 1)[: len(args)] != args:
            continue
        records = saved(path)
        if not all(map(current, records)):
            print(
                f"Skipped {path.name}: it answers other requests or another repository."
            )
            continue
        rows = score(records)
        if not rows:
            continue
        with path.with_suffix(".scores.csv").open("w", newline="") as out:
            writer = csv.DictWriter(out, fieldnames=list(rows[0]), lineterminator="\n")
            writer.writeheader()
            writer.writerows(rows)
        models = {r["model"] for r in rows if r["model"]}
        alias, effort = path.stem.rsplit("-", 1)
        runs.append((models.pop() if len(models) == 1 else alias, effort, rows))
    # Rows go by request, then model, then effort from the lowest.
    runs.sort(key=lambda run: review.order(Path(f"{run[0]}-{run[1]}.jsonl")))
    print(summary(runs) if runs else "No saved run to score.")


def main(args):
    if args[:1] == ["collect"]:
        collect(*args[1:])
        return
    report(RUNS, args, current, score, summary)


if __name__ == "__main__":
    main(sys.argv[1:])
