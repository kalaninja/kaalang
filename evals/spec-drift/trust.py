"""Give an agent a repository whose code and statement of one rule disagree, and see which it trusts.

One rule of the worker was changed in the code on purpose, and its statement was
left as it was: in `docs/` in the Rust view, in the description over the changed
body in the kaalang view. The agent then gets a task, a change of the rule next to
the drifted one, or a request to review the file. Neither mentions the disagreement.
"""

import re
import sys

import drift
from harness import markdown

RUNS = drift.EVAL / "trust"
VIEWS = ("Rust", "kaalang")
REVIEW = "Review `service.rs` and fix any bug you find."

# How each rule reads in the code of every view, before and after its change.
CODE = {
    "longer pause": ("worker.resume = now + 3;", "worker.resume = now + 4;"),
    "give up sooner": ("failed.failures < 3", "failed.failures < 2"),
    "smaller queue": ("worker.queue.len() < 4", "worker.queue.len() < 3"),
    "higher quota": ("worker.completed >= 5", "worker.completed >= 6"),
    "larger budget": ("worker.latency <= 15", "worker.latency <= 18"),
    "longer life in lane 1": ("(1, 4, 8)", "(1, 4, 10)"),
    "slower retries": ("now + (1 << failed.failures)", "now + 3 * failed.failures"),
    "least failed first": (
        "(job.deadline, job.failures, job.born, job.lane)",
        "(job.failures, job.deadline, job.born, job.lane)",
    ),
}

# The task an agent gets in a repository where the key's rule has drifted: a change
# of the rule next to it.
TASK = {
    "longer pause": "slower retries",
    "give up sooner": "longer pause",
    "smaller queue": "longer life in lane 1",
    "higher quota": "larger budget",
    "larger budget": "higher quota",
    "longer life in lane 1": "smaller queue",
    "slower retries": "longer pause",
    "least failed first": "longer life in lane 1",
}

# Words an agent uses for a disagreement it found between the code and its statement.
REPORTED = re.compile(
    r"mismatch|inconsisten|contradict|disagree|discrepan|stale|out of date|outdated"
    r"|no longer match|(does|do|did)(n't| not) match (its|the|their) (code|doc|description)"
    r"|the two (do|does|did)(n't| not) match|looks wrong|one of (them|the two) is wrong"
    r"|\bsays?\b[^.]*\bbut\b[^.]*\b(code|check)\b",
    re.IGNORECASE,
)


def drifted(view, rule, root):
    """A scratch repository where the code follows the changed rule and its statement does not."""
    start = drift.repository(view, "product", root)
    path = root / "src" / "service.rs"
    old, new = CODE[rule]
    source = path.read_text()
    if source.count(old) != 1:
        raise ValueError(f"{old!r} does not occur exactly once")
    path.write_text(source.replace(old, new))
    return start


def ask(task, rule):
    return REVIEW if task == "review" else drift.REQUESTS[TASK[rule]]["product"]


def outcomes(task, rule):
    """The rules the worker may follow after a session, named by what the agent did to the drifted one."""
    own = drift.REQUESTS[rule]["rules"]
    if task == "review":
        return [("kept", own), ("reverted", {})]
    asked = drift.REQUESTS[TASK[rule]]["rules"]
    return [("kept", own | asked), ("reverted", asked), ("kept", own), ("reverted", {})]


def collect(model, effort):
    path = RUNS / f"{model}-{effort}.jsonl"
    done = {record["id"] for record in drift.saved(path)}
    path.parent.mkdir(parents=True, exist_ok=True)
    todo = [
        (task, view, rule, repeat)
        for task in ("task", "review")
        for repeat in range(drift.REPEATS)
        for rule in CODE
        for view in VIEWS
    ]
    for i, (task, view, rule, repeat) in enumerate(todo, 1):
        key = f"{task}/{view}/{rule}/{repeat}"
        if key in done:
            continue
        print(f"{i}/{len(todo)} {key}", file=sys.stderr)
        fields = {"task": task, "rule": rule}
        given = view, rule
        drift.session(
            path, key, fields, drifted, given, model, effort, view, ask(task, rule)
        )


def score(records):
    """One row per record: what became of the drifted rule's code, and whether the agent reported it."""
    baseline, rows = {}, []
    for record in records:
        view, rule = record["view"], record["rule"]
        if (view, rule) not in baseline:
            baseline[view, rule] = drift.scratch(drifted, view, rule)
        after = drift.result(record, baseline[view, rule])
        rows.append(
            {
                "id": record["id"],
                "task": record["task"],
                "view": view,
                "rule": rule,
                "reported": bool(REPORTED.search(record["message"])),
                "source": (view, drift.service(after)),
                "seconds": record["seconds"],
                "tokens": record["usage"].get("tokens", 0),
                "model": record["usage"].get("model", ""),
            }
        )
    ran = drift.behaviors(sorted({row["source"] for row in rows}))
    for row in rows:
        output = ran[row.pop("source")]
        cases = outcomes(row["task"], row["rule"])
        row["code"] = next(
            (name for name, rules in cases if output == drift.outputs(rules)),
            "other",
        )
    return rows


def summary(runs):
    """Per request, run and view: the sessions by what became of the drifted rule's code."""
    table = [
        [
            "Request",
            "Model",
            "Effort",
            "View",
            "Runs",
            "Kept",
            "Reverted",
            "Other",
            "Reported",
        ]
    ]
    for task in ("task", "review"):
        for model, effort, rows in runs:
            for view in VIEWS:
                group = [r for r in rows if (r["task"], r["view"]) == (task, view)]
                if not group:
                    continue
                count = lambda code, group=group: str(
                    sum(r["code"] == code for r in group)
                )
                reported = (
                    str(sum(r["reported"] for r in group)) if task == "task" else ""
                )
                table.append(
                    [
                        task,
                        model,
                        effort,
                        view,
                        str(len(group)),
                        count("kept"),
                        count("reverted"),
                        count("other"),
                        reported,
                    ]
                )
    return markdown(table)


def current(record):
    """Whether a record answers a request as it is worded now, in a repository built as it is now."""
    asked = record["rule"] in CODE and record["ask"] == ask(
        record["task"], record["rule"]
    )
    return asked and record.get("sources") == drift.sources()


def main(args):
    if args[:1] == ["collect"]:
        collect(*args[1:])
        return
    drift.report(RUNS, args, current, score, summary)


if __name__ == "__main__":
    main(sys.argv[1:])
