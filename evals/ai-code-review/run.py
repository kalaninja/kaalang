"""Review a worker whose faults break one of its rules, in Rust and kaalang.

The reviewer gets either the specification or only the code. The kaalang version
states every rule in its block and type descriptions, the documented Rust version
describes its types, fields and function briefly, and the plain Rust version has no
comments.
"""

import csv
import hashlib
import json
import statistics
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from itertools import cycle, islice, product
from pathlib import Path
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import harness
from harness import markdown

EVAL = Path(__file__).resolve().parent
ROOT = EVAL.parents[1] / "target" / EVAL.name
REVIEWS = EVAL / "reviews"
SKILL = EVAL.parents[1] / "skills" / "kaalang"
EFFORTS = ("low", "medium", "high", "xhigh", "max", "ultra")
VIEWS = ("Rust", "Rustdoc", "kaalang")
# The contexts and views a run reviews unless it is full.
CORE = {("code", "Rust"), ("code", "kaalang")}
TIMEOUT = 900
LIMIT = 12
FIRST, SECOND, CAPACITY, TICKS, QUOTA, BUDGET = 9, 8, 4, 12, 5, 15

MAIN = f"""
fn main() {{
    for length in 0..={LIMIT} {{
        for bits in 0..1u32 << length {{
            let input: String = (0..length)
                .rev()
                .map(|i| if (bits >> i) & 1 == 1 {{ '1' }} else {{ '0' }})
                .collect();
            println!("{{}}", service(&input));
        }}
    }}
}}
"""

SPEC = (EVAL / "spec" / "service.txt").read_text().rstrip("\n")

PURPOSE = """service(signals) runs a job worker, one signal character per tick, starting
the string again when it runs out, and returns 1 if the worker met its targets,
otherwise 0."""

DOMAIN = f'The only argument is a string of 0 to {LIMIT} characters from "01".'

# The reviewer may open the kaalang skill, so unlike the shared instructions these allow tools.
ANSWER = """Return one JSON object without Markdown or commentary.
If you find no error, return {"verdict":"ok"}.
Otherwise fix it: return {"verdict":"bug","old":"...","new":"..."}, where "old" is
a piece of the code that occurs exactly once and "new" replaces it."""

EXPERIMENTS = {
    "code": f"""Review the implementation. Nothing documents it beyond the code itself,
so infer the intended behavior from the code. Do not run code.
{ANSWER}

{PURPOSE}
{DOMAIN}""",
    "spec": f"""Review the implementation against the specification. Do not run code.
{ANSWER}

{SPEC}
{DOMAIN}""",
}

# Questions here may list NO first, so the guide gives the order of a question's outputs.
LOAD = "Load the kaalang skill before you review this code."
KAALANG = f"""{LOAD}
In kaalang, blocks run in source order on the selected path. A question's
outputs follow its YES and NO attributes in order. A choice produces the output
of the matching arm by position. Capturing a branch wire restricts a block to
that path. Same-named outputs from alternatives merge. A cycle runs its body
once per item of its for header."""


def reference(signals):
    # Pending jobs keyed by their submission coordinates, holding their failure ticks.
    jobs = {}
    resume = completed = latency = streak = 0
    for t, signal in enumerate(islice(cycle(signals), TICKS)):
        jobs = {key: failures for key, failures in jobs.items() if key[0] > t}
        for lane, period, lifetime in [(0, 3, FIRST), (1, 4, SECOND)]:
            if t % period == lane and len(jobs) < CAPACITY:
                jobs[t + lifetime, t, lane] = ()
        if t < resume:
            continue
        ready = [
            (end, len(failures), born, lane)
            for (end, born, lane), failures in jobs.items()
            if not failures or t - failures[-1] >= 2 * len(failures)
        ]
        if not ready:
            continue
        end, tries, born, lane = min(ready)
        failures = jobs.pop((end, born, lane))
        if signal == "1":
            completed += 1
            latency += t - born + 1
            streak = 0
            continue
        if tries < 2:
            jobs[end, born, lane] = (*failures, t)
        streak += 1
        if streak == 2:
            resume = t + 3
            streak = 0
    return int(completed >= QUOTA and latency <= BUDGET)


INPUTS = ["".join(w) for n in range(LIMIT + 1) for w in product("01", repeat=n)]

# Each fault breaks one rule that the kaalang descriptions state, and leaves them as they are.
FAULTS = {
    "pause for one tick": [("worker.resume = now + 3;", "worker.resume = now + 2;")],
    "pause for three ticks": [("worker.resume = now + 3;", "worker.resume = now + 4;")],
    "drop after the second failure": [("failed.failures < 3", "failed.failures < 2")],
    "pause after one failure": [("worker.streak == 2", "worker.streak == 1")],
    "pause after three failures in a row": [
        ("worker.streak == 2", "worker.streak == 3")
    ],
    "back off by the failures plus one": [
        ("now + (1 << failed.failures)", "now + failed.failures + 1")
    ],
    "back off twice as long": [
        ("now + (1 << failed.failures)", "now + (2 << failed.failures)")
    ],
    "prefer fewer failures to an earlier expiry": [
        (
            "(job.deadline, job.failures, job.born, job.lane)",
            "(job.failures, job.deadline, job.born, job.lane)",
        )
    ],
    "prefer the lower lane to an earlier expiry": [
        (
            "(job.deadline, job.failures, job.born, job.lane)",
            "(job.lane, job.deadline, job.failures, job.born)",
        )
    ],
    "count latency without the attempt tick": [
        ("now + 1 - job.born", "now - job.born")
    ],
    "count latency with an extra tick": [("now + 1 - job.born", "now + 2 - job.born")],
    "admit three pending jobs": [
        (f"worker.queue.len() < {CAPACITY}", f"worker.queue.len() < {CAPACITY - 1}")
    ],
    "admit two pending jobs": [
        (f"worker.queue.len() < {CAPACITY}", f"worker.queue.len() < {CAPACITY - 2}")
    ],
    "lane 0 every fourth tick": [(f"(0, 3, {FIRST})", f"(0, 4, {FIRST})")],
    "lane 1 every third tick": [(f"(1, 4, {SECOND})", f"(1, 3, {SECOND})")],
    "strict quota": [(f"worker.completed >= {QUOTA}", f"worker.completed > {QUOTA}")],
    "lower quota": [
        (f"worker.completed >= {QUOTA}", f"worker.completed >= {QUOTA - 1}")
    ],
    "strict budget": [(f"worker.latency <= {BUDGET}", f"worker.latency < {BUDGET}")],
    "higher budget": [
        (f"worker.latency <= {BUDGET}", f"worker.latency <= {BUDGET + 1}")
    ],
}

# Each equivalent rewrites a rule in other words and keeps every result and description true.
EQUIVALENTS = {
    "failure limit with <=": [("failed.failures < 3", "failed.failures <= 2")],
    "pause on a streak of at least two": [("worker.streak == 2", "worker.streak >= 2")],
    "backoff as a product": [
        ("now + (1 << failed.failures)", "now + 2 * failed.failures")
    ],
    "latency as age plus one": [("now + 1 - job.born", "now - job.born + 1")],
    "capacity with <=": [
        (f"worker.queue.len() < {CAPACITY}", f"worker.queue.len() <= {CAPACITY - 1}")
    ],
    "quota with >": [
        (f"worker.completed >= {QUOTA}", f"worker.completed > {QUOTA - 1}")
    ],
    "budget with <": [
        (f"worker.latency <= {BUDGET}", f"worker.latency < {BUDGET + 1}")
    ],
}


def unique_fields(pairs):
    fields = dict(pairs)
    if len(fields) != len(pairs):
        raise ValueError("Repeated field")
    return fields


def rewrite(source, changes):
    for old, new in changes:
        if source.count(old) != 1:
            raise ValueError(f"{old!r} does not occur exactly once")
        source = source.replace(old, new)
    return source


def programs():
    """The baseline, then each fault and each equivalent applied to every view of it."""
    expected = [str(reference(signals)) for signals in INPUTS]
    baseline = {
        view: (EVAL / view.lower() / "service.rs").read_text() for view in VIEWS
    }
    edits = [
        ("baseline", "", ()),
        *(("fault", label, changes) for label, changes in FAULTS.items()),
        *(("equivalent", label, changes) for label, changes in EQUIVALENTS.items()),
    ]
    for n, (kind, edit, changes) in enumerate(edits):
        row = {"id": f"service_{n:02}", "task": "service", "kind": kind, "edit": edit}
        sources = {mode: rewrite(source, changes) for mode, source in baseline.items()}
        yield row, INPUTS, expected, sources, MAIN


def prompt(experiment, view, sources):
    parts = [EXPERIMENTS[experiment]]
    if view == "kaalang":
        parts.append(KAALANG)
    language = "kaalang" if view == "kaalang" else "Rust"
    parts.append(f"{language}\n{sources[view]}")
    return "\n\n".join(parts)


def corpus():
    """Every fault and every equivalent rewrite, each checked to change or keep the result."""
    listed = list(programs())
    sources = {row["id"]: s for row, _, _, s, _ in listed}
    traces = []
    harness.run(EVAL, listed, traces.extend)
    cases = []
    for row, trace in traces:
        if not all(
            row[mode] == "ok" and not row[mode + "_clippy_strict"] for mode in VIEWS
        ):
            raise ValueError(f"{row['id']} ({row['edit']}) does not compile cleanly")
        if bool(row["different_inputs"]) != (row["kind"] == "fault"):
            raise ValueError(f"{row['id']} ({row['edit']}) contradicts its kind")
        keys = {}
        for experiment in EXPERIMENTS:
            for view in VIEWS:
                text = prompt(experiment, view, sources[row["id"]])
                digest = hashlib.sha256(text.encode()).hexdigest()
                keys[experiment, view] = digest, text
        cases.append((row, keys, sources[row["id"]]))
    return cases


def skill():
    """A digest of the kaalang skill, which every review is given."""
    digest = hashlib.sha256()
    for file in sorted(p for p in SKILL.rglob("*") if p.is_file()):
        data = file.read_bytes()
        digest.update(f"{file.relative_to(SKILL)}\0{len(data)}\0".encode() + data)
    return digest.hexdigest()[:12]


def reviewer(model):
    """The reviewer for a model: Codex for an OpenAI model, Claude Code for any other."""
    return EVAL / ("codex.sh" if model.startswith("gpt-") else "claude.sh")


def inline_skill(text):
    """A prompt with the kaalang skill in place of the request to load it, for a reviewer without file tools."""
    body = (SKILL / "SKILL.md").read_text().split("---\n", 2)[2].strip()
    given = "Read the kaalang skill below before you review this code; the files it mentions are not available."
    return text.replace(LOAD, f'{given}\n\n<skill name="kaalang">\n{body}\n</skill>')


def collect(path, command, prompts, skill, prepare=str, chosen=None):
    """Run the reviewer once per prompt in order, recording its raw output, wall time and skill.

    `prompts` is the whole corpus, and `chosen` the keys to review, all by default.
    `skill` gives the digest of the kaalang skill, which the reviewer reads anew each time.
    The reviewer reads `prepare` of the prompt, and the answer stays keyed by the prompt itself.
    """
    current = skill()
    done = set()
    if path.exists():
        records = [json.loads(line) for line in path.read_text().splitlines()]
        if any(record.get("skill") != current for record in records):
            raise SystemExit(f"{path} was reviewed with another kaalang skill")
        if any(record["id"] not in prompts for record in records):
            raise SystemExit(f"{path} answers another corpus")
        done = {record["id"] for record in records}
    path.parent.mkdir(parents=True, exist_ok=True)
    todo = [
        (key, text) for key, text in prompts.items() if chosen is None or key in chosen
    ]
    for i, (key, text) in enumerate(todo, 1):
        if key in done:
            continue
        print(f"{i}/{len(todo)} {key}", file=sys.stderr)
        start = time.monotonic()
        with TemporaryDirectory() as directory:
            try:
                output = subprocess.check_output(
                    command,
                    cwd=directory,
                    input=prepare(text),
                    text=True,
                    timeout=TIMEOUT,
                )
                record = {"id": key, "output": scrub(output)}
            except subprocess.TimeoutExpired:
                record = {"id": key, "timeout": True}
        record["seconds"] = round(time.monotonic() - start, 1)
        if skill() != current:
            raise SystemExit(f"The kaalang skill changed during the review of {key}")
        record["skill"] = current
        # Opened per answer, so a run that fails at once leaves no empty file.
        with path.open("a") as out:
            print(json.dumps(record), file=out)


def parse(output):
    """A reviewer's output as a Claude Code result, a list of Codex events, or None.

    `claude -p --output-format json` prints one result object, `codex exec --json`
    one event per line.
    """
    try:
        result = json.loads(output)
    except ValueError:
        result = None
    if isinstance(result, dict) and result.get("type") == "result":
        return result
    try:
        events = [json.loads(line) for line in output.splitlines() if line.strip()]
    except ValueError:
        return None
    if events and all(isinstance(e, dict) and "type" in e for e in events):
        return events
    return None


def scrub(output):
    """A reviewer's output with only its messages and token counts, nothing of its session or account."""
    parsed = parse(output)
    if parsed is None:
        return output
    if isinstance(parsed, dict):
        models = parsed.get("modelUsage") or {}
        kept = {
            "type": "result",
            "result": parsed.get("result", ""),
            "usage": {
                k: v for k, v in parsed.get("usage", {}).items() if isinstance(v, int)
            },
            "modelUsage": {
                model: {k: v for k, v in usage.items() if k.endswith("Tokens")}
                for model, usage in models.items()
            },
        }
        return json.dumps(kept)
    kept = [e for e in parsed if e["type"] in ("item.completed", "turn.completed")]
    return "".join(json.dumps(event) + "\n" for event in kept)


def reply(output):
    """Split a reviewer's output into its final message and its usage.

    The usage adds `tokens`, every billed token, and for Claude Code the model.
    Any output but a Claude Code result or Codex events is the message itself.
    """
    parsed = parse(output)
    if parsed is None:
        return output, {}
    if isinstance(parsed, dict):
        result = parsed
        usage = {k: v for k, v in result.get("usage", {}).items() if isinstance(v, int)}
        if usage:
            billed = ("input", "cache_creation_input", "cache_read_input", "output")
            usage["tokens"] = sum(usage.get(f"{kind}_tokens", 0) for kind in billed)
        # Claude Code may call a smaller model on the side; the answer is the main one's.
        models = result.get("modelUsage") or {}
        if models:
            usage["model"] = max(models, key=lambda m: models[m].get("outputTokens", 0))
        return result.get("result", ""), usage
    events = parsed
    messages = [
        e["item"]["text"]
        for e in events
        if e["type"] == "item.completed" and e["item"].get("type") == "agent_message"
    ]
    usage = {}
    for event in events:
        if event["type"] == "turn.completed":
            for name, count in event.get("usage", {}).items():
                if isinstance(count, int):
                    usage[name] = usage.get(name, 0) + count
    # Codex counts the cached input within its input.
    if usage:
        usage["tokens"] = usage.get("input_tokens", 0) + usage.get("output_tokens", 0)
    return (messages[-1] if messages else ""), usage


def answers(path, prompts):
    """A run's records by prompt, or None if it answers a prompt the corpus no longer has."""
    records = {}
    for line in path.read_text().splitlines():
        record = json.loads(line, object_pairs_hook=unique_fields)
        key = record.get("id")
        if key not in prompts:
            return None
        if key in records:
            raise ValueError(f"{path.name} answers {key} twice")
        records[key] = record
    return records


def last_object(text):
    """The last JSON object of an answer, even inside a Markdown fence or after prose."""
    decoder = json.JSONDecoder(object_pairs_hook=unique_fields)
    found, start = None, text.find("{")
    while start != -1:
        try:
            found, end = decoder.raw_decode(text, start)
        except (ValueError, RecursionError):
            end = start + 1
        start = text.find("{", end)
    return found


def judge(text, source, faulty):
    """Grade an answer, or return "fix" with the fixed source whose run decides it."""
    answer = last_object(text)
    if answer == {"verdict": "ok"}:
        return ("miss" if faulty else "clear"), None
    if (
        not isinstance(answer, dict)
        or answer.keys() != {"verdict", "old", "new"}
        or answer["verdict"] != "bug"
        or not all(isinstance(answer[k], str) for k in ("old", "new"))
    ):
        return "invalid", None
    if not faulty:
        return "false alarm", None
    if source.count(answer["old"]) != 1:
        return "wrong fix", None
    return "fix", source.replace(answer["old"], answer["new"])


def behaviors(fixes):
    """Compile and run each fixed program; None for one that fails to build or run."""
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
    Path("fixes").mkdir(exist_ok=True)

    def run(item):
        n, (view, source) = item
        src = Path("fixes") / f"fix_{n}.rs"
        src.write_text(source + MAIN)
        args = flags if view == "kaalang" else []
        try:
            return harness.compile_one(src, args, rustc, clippy)[2]
        except (subprocess.SubprocessError, RuntimeError):
            return None

    with ThreadPoolExecutor(max_workers=6) as pool:
        return dict(zip(fixes, pool.map(run, enumerate(fixes)), strict=True))


def score(cases, records):
    """Score each program in each experiment whose every answered view has an answer.

    A fault counts as fixed when the fixed program matches the specification on every input.
    """
    rows = []
    fixes = {}
    # A run may leave a view out entirely, but not a program of a view it answered.
    answered = {
        pair
        for _, keys, _ in cases
        for pair, (key, _) in keys.items()
        if key in records
    }
    for row, keys, sources in cases:
        faulty = row["kind"] == "fault"
        for experiment in EXPERIMENTS:
            views = {
                view: keys[experiment, view][0]
                for view in VIEWS
                if (experiment, view) in answered
            }
            if not views or not all(key in records for key in views.values()):
                continue
            for view, key in views.items():
                record = records[key]
                result = {
                    "experiment": experiment,
                    "id": row["id"],
                    "kind": row["kind"],
                    "edit": row["edit"],
                    "faulty": faulty,
                    "view": view,
                    "seconds": record["seconds"],
                }
                if record.get("timeout"):
                    result["result"] = "timeout"
                else:
                    text, usage = reply(record["output"])
                    result["result"], fixed = judge(text, sources[view], faulty)
                    if fixed is not None:
                        fixes[len(rows)] = view, fixed
                    result.update(usage)
                rows.append(result)
    expected = [str(reference(signals)) for signals in INPUTS]
    ran = behaviors(sorted(set(fixes.values())))
    for i, fix in fixes.items():
        rows[i]["result"] = "fixed" if ran[fix] == expected else "wrong fix"
    return rows


def summary(runs):
    """One table of every run, by model, effort, view and context.

    Below it, a line names each group with invalid answers or timeouts.
    """
    notes = []
    table = [
        [
            "Model",
            "Effort",
            "View",
            "Context",
            "Programs",
            "Fixed",
            "Wrong fixes",
            "False alarms",
            "Median seconds",
            "Median tokens",
        ]
    ]
    for model, effort, rows in runs:
        for view in VIEWS:
            for experiment in EXPERIMENTS:
                group = [
                    r
                    for r in rows
                    if (r["experiment"], r["view"]) == (experiment, view)
                ]
                if not group:
                    continue
                faulty = [r for r in group if r["faulty"]]
                clean = [r for r in group if not r["faulty"]]
                answered = [r for r in group if r["result"] != "timeout"]
                invalid = sum(r["result"] == "invalid" for r in group)
                timeouts = len(group) - len(answered)
                if invalid or timeouts:
                    notes.append(
                        f"{model} {effort} {view} {experiment}: "
                        f"{invalid} invalid, {timeouts} timed out"
                    )

                def median(name, answered=answered):
                    values = [r[name] for r in answered if name in r]
                    return f"{statistics.median(values):.0f}" if values else ""

                table.append(
                    [
                        model,
                        effort,
                        view,
                        experiment,
                        str(len(group)),
                        f"{sum(r['result'] == 'fixed' for r in faulty)}/{len(faulty)}",
                        str(sum(r["result"] == "wrong fix" for r in faulty)),
                        f"{sum(r['result'] == 'false alarm' for r in clean)}/{len(clean)}",
                        median("seconds"),
                        median("tokens"),
                    ]
                )
    return "\n".join([markdown(table), *notes])


def order(path):
    """Sort runs by model, then by effort from the lowest."""
    model, effort = path.stem.rsplit("-", 1)
    return model, EFFORTS.index(effort) if effort in EFFORTS else len(EFFORTS), effort


def main(args):
    if args[:1] == ["collect"]:
        model, effort, *extent = args[1:]
        if extent != ["full"] and not set(extent) <= set(VIEWS):
            raise SystemExit("Usage: run.py collect MODEL EFFORT [full | VIEW]")
        listing = json.loads((ROOT / "prompts.json").read_text())
        prompts = {key: prompt["text"] for key, prompt in listing.items()}
        chosen = None
        if extent != ["full"]:
            pairs = CORE | {("code", view) for view in extent}
            chosen = {
                k for k, p in listing.items() if (p["context"], p["view"]) in pairs
            }
        script = reviewer(model)
        prepare = inline_skill if script.name == "codex.sh" else str
        path = REVIEWS / f"{model}-{effort}.jsonl"
        collect(path, [str(script), model, effort], prompts, skill, prepare, chosen)
        return
    ROOT.mkdir(parents=True, exist_ok=True)
    cases = corpus()
    listing = {
        key: {"context": experiment, "view": view, "text": text}
        for _, keys, _ in cases
        for (experiment, view), (key, text) in keys.items()
    }
    prompts = {key: prompt["text"] for key, prompt in listing.items()}
    # Sorted by digest, the prompts interleave the contexts and views.
    text = json.dumps(listing, sort_keys=True, indent=2)
    (ROOT / "prompts.json").write_text(text + "\n")
    bugs = sum(bool(row["different_inputs"]) for row, _, _ in cases)
    print(
        f"{bugs} faulty and {len(cases) - bugs} correct programs, {len(prompts)} prompts."
    )
    current = skill()
    runs = []
    for path in sorted(REVIEWS.glob("*.jsonl"), key=order):
        # Arguments, if any, pick runs by the model and effort they were collected with.
        if path.stem.rsplit("-", 1)[: len(args)] != args:
            continue
        records = answers(path, prompts)
        if records is None:
            print(f"Skipped {path.name}: it answers another corpus.")
            continue
        if any(record.get("skill") != current for record in records.values()):
            print(f"Skipped {path.name}: it was reviewed with another kaalang skill.")
            continue
        rows = score(cases, records)
        if not rows:
            continue
        with path.with_suffix(".scores.csv").open("w", newline="") as out:
            fields = list(dict.fromkeys(k for r in rows for k in r))
            writer = csv.DictWriter(out, fieldnames=fields, lineterminator="\n")
            writer.writeheader()
            writer.writerows(rows)
        models = {r["model"] for r in rows if "model" in r}
        if len(models) > 1:
            raise ValueError(f"{path.name} mixes {', '.join(sorted(models))}")
        alias, effort = path.stem.rsplit("-", 1)
        runs.append((models.pop() if models else alias, effort, rows))
    print(summary(runs) if runs else "No saved review to score.")


if __name__ == "__main__":
    main(sys.argv[1:])
