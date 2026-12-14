"""Generate paired Rust and kaalang edits and their independent reference results."""

import re
from collections.abc import Callable
from dataclasses import dataclass


@dataclass(frozen=True)
class Task:
    name: str
    inputs: str
    result: str
    reference: Callable
    steps: tuple[tuple[str, str, str], ...]
    condition: tuple[str, str]
    yes: tuple[str, str]
    no: tuple[str, str]

    def sites(self):
        scope = self.inputs.split()
        for name, description, expression in self.steps:
            yield name, description, expression, tuple(scope)
            scope.append(name)
        for name in ("condition", "yes", "no"):
            description, expression = getattr(self, name)
            yield name, description, expression, tuple(scope)


def shipping(items, coupon, delivery, threshold):
    net = items - min(items, coupon)
    return str(net + delivery * int(net < threshold))


def retry(start, now, delay, timeout):
    budget = timeout - (now - start)
    return "None" if delay >= budget else f"Some({now + delay})"


def restock(stock, reserved, incoming, target):
    gap = (target + reserved) - (stock + incoming)
    return str(max(0, gap))


TASKS = (
    Task(
        "shipping",
        "items coupon delivery threshold",
        "i64",
        shipping,
        (
            (
                "subtotal",
                "Apply the coupon without going below zero.",
                "(items - coupon).max(0)",
            ),
        ),
        (
            "Does the discounted amount qualify for free delivery?",
            "subtotal >= threshold",
        ),
        ("Charge just the discounted amount.", "subtotal"),
        ("Include the delivery fee.", "subtotal + delivery"),
    ),
    Task(
        "retry",
        "start now delay timeout",
        "Option<i64>",
        retry,
        (
            (
                "deadline",
                "Set the deadline from the original start time.",
                "start + timeout",
            ),
            ("candidate", "Schedule the next attempt after the delay.", "now + delay"),
        ),
        ("Would the retry start before the deadline?", "candidate < deadline"),
        ("Return the scheduled time.", "Some(candidate)"),
        ("Skip the retry.", "None"),
    ),
    Task(
        "restock",
        "stock reserved incoming target",
        "i64",
        restock,
        (
            ("supply", "Count the stock and the incoming units.", "stock + incoming"),
            (
                "available",
                "Deduct all reservations, including backorders.",
                "supply - reserved",
            ),
        ),
        ("Is the available quantity below the target?", "available < target"),
        ("Order the missing units.", "target - available"),
        ("Order nothing.", "0"),
    ),
)

OPERATORS = {"+": "-", "-": "+", ">=": ">", "<": "<=", "max": "min"}


def uses(expression, scope):
    for match in re.finditer(r"\b[a-z]+\b", expression):
        if match.group() in scope:
            yield match


def edits(task):
    yield {
        "kind": "baseline",
        "site": "",
        "original": "",
        "altered": "",
        "old": "",
        "new": "",
    }
    for site, _, original, scope in task.sites():

        def replace(kind, match, new):
            altered = original[: match.start()] + new + original[match.end() :]
            return {
                "kind": kind,
                "site": site,
                "original": original,
                "altered": altered,
                "old": match.group(),
                "new": new,
            }

        for match in uses(original, scope):
            for new in scope:
                if new != match.group():
                    yield replace("variable", match, new)
        for match in re.finditer(r">=|<|\+|-|\bmax\b", original):
            yield replace("operator", match, OPERATORS[match.group()])


def render(task, mode, edit):
    args = ", ".join(f"{name}: i64" for name in task.inputs.split())
    code = [] if mode == "Rust" else ["#[kaalang::kaa]"]
    code.append(f"pub fn {task.name}({args}) -> {task.result} {{")
    for site, description, original, scope in task.sites():
        expr = edit["altered"] if site == edit["site"] else original
        if mode == "Rust":
            if site == "condition":
                code.append(f"    if {expr} {{")
            elif site == "yes":
                code.extend([f"        {expr}", "    } else {"])
            elif site == "no":
                code.extend([f"        {expr}", "    }"])
            else:
                code.append(f"    let {site} = {expr};")
            continue

        inputs = list(dict.fromkeys(m.group() for m in uses(original, scope)))
        output = site
        if site == "condition":
            output = "(yes, no)"
            code.extend(
                [
                    f'    #[kaa::question("{description}")]',
                    '    #[kaa::yes("YES")]',
                    '    #[kaa::no("NO")]',
                ]
            )
        else:
            if site in ("yes", "no"):
                output = "result"
                inputs.insert(0, site)
            code.append(f'    #[kaa::action("{description}")]')
        code.extend([f"    let {output} = |{', '.join(inputs)}| {expr};", ""])
    if mode != "Rust":
        code.append("    |result| return result;")
    return "\n".join(code + ["}", ""])
