"""Apply one control flow edit at a time to paired event traces."""

from dataclasses import dataclass
from functools import partial
from itertools import product
from textwrap import indent


@dataclass(frozen=True)
class Action:
    event: str
    gate: str = ""
    output: str = ""
    label: str = ""

    def render(self, kaa):
        push = f'trace.push("{self.event}");'
        if not kaa:
            return push
        capture = f"{self.gate}, " if self.gate else ""
        binding = f"let {self.output} = " if self.output else ""
        return (
            f'#[kaa::action("{self.label or self.event.capitalize() + "."}")]\n'
            f"{binding}|{capture}&mut trace| {push}"
        )


def function(name, argument, body, kaa):
    prefix = "#[kaalang::kaa]\n" if kaa else ""
    return (
        f"{prefix}pub fn {name}({argument}) -> Vec<&'static str> {{\n"
        + indent("\n".join(body), "    ")
        + "\n}\n"
    )


def start(kaa):
    return (['#[kaa::action("Start the log.")]'] if kaa else []) + [
        "let mut trace = Vec::new();"
    ]


def swapped(actions, index):
    result = list(actions)
    result[index], result[index + 1] = result[index + 1], result[index]
    return result


# The last two steps both require the first one. Only the second produces
# the signal for the common record step, so swapping them preserves the wires.
ROUTES = {
    "ship": [
        Action("pack", "ship", "packed"),
        Action("label", "packed", "ready"),
        Action("dispatch", "packed"),
    ],
    "pickup": [
        Action("reserve", "pickup", "reserved"),
        Action("notify", "reserved", "ready"),
        Action("collect", "reserved"),
    ],
    "cancel": [
        Action("release", "cancel", "released"),
        Action("refund", "released", "ready"),
        Action("cancel", "released"),
    ],
}


def orders():
    yield "baseline", "", ROUTES, []
    for route, actions in ROUTES.items():
        yield "skip-branch", route, ROUTES | {route: []}, []
        for i in range(len(actions) - 1):
            pair = f"{actions[i].event} / {actions[i + 1].event}"
            yield "swap", pair, ROUTES | {route: swapped(actions, i)}, []

        # Move the side effect alone, with its inputs.
        first, second, effect = actions
        shortened = ROUTES | {route: [first, second]}
        yield "unconditional", effect.event, shortened, [effect]
        for target, steps in ROUTES.items():
            if target != route:
                routes = shortened | {target: [*steps, effect]}
                yield "redirect", f"{effect.event} to {target}", routes, []


def order(kaa, routes, common):
    body = start(kaa)
    if kaa:
        body.extend(
            [
                '#[kaa::choice("How should the order be handled?")]',
                '#[kaa::case("Ship.")]',
                '#[kaa::case("Pick up.")]',
                '#[kaa::case("Cancel.")]',
                "let (ship, pickup, cancel) = |route| match route {",
                "    Route::Ship => (),",
                "    Route::Pickup => (),",
                "    Route::Cancel => (),",
                "};",
            ]
        )
        for actions in routes.values():
            body.extend(a.render(kaa) for a in actions)
    else:
        body.append("match route {")
        for route, actions in routes.items():
            body.append(f"    Route::{route.capitalize()} => {{")
            body.extend(indent(a.render(kaa), "        ") for a in actions)
            body.append("    }")
        body.append("}")
    body.extend(a.render(kaa) for a in common)
    body.append(Action("record", "ready").render(kaa))
    body.append("|trace| return trace;" if kaa else "trace")
    return "pub enum Route { Ship, Pickup, Cancel }\n\n" + function(
        "order", "route: Route", body, kaa
    )


STEPS = [
    Action("load", output="loaded"),
    Action("validate", "loaded", "valid"),
    Action("store", "valid"),
    Action("count"),
]


def batches():
    yield "baseline", "", [], STEPS, []
    for i, step in enumerate(STEPS):
        rest = STEPS[:i] + STEPS[i + 1 :]
        yield "outside-loop", f"{step.event} before", [step], rest, []
        yield "outside-loop", f"{step.event} after", [], rest, [step]
    for i in range(len(STEPS) - 1):
        pair = f"{STEPS[i].event} / {STEPS[i + 1].event}"
        yield "swap", pair, [], swapped(STEPS, i), []


def call(action, kaa):
    """A step that takes the record of the step before it and returns its own."""
    record = [action.gate] if action.gate else []
    binding = f"let {action.output} = " if action.output else ""
    if not kaa:
        return f"{binding}{action.event}({', '.join([*record, '&mut trace'])});"
    captures = ", ".join([*record, "&mut trace"])
    arguments = ", ".join([*record, "trace"])
    return (
        f'#[kaa::call("{action.event.capitalize()}.")]\n'
        f"{binding}|{captures}| {action.event}({arguments});"
    )


def helper(action):
    parameter = "_: Record, " if action.gate else ""
    returns = " -> Record" if action.output else ""
    value = "\n    Record" if action.output else ""
    return (
        f"fn {action.event}({parameter}trace: &mut Vec<&'static str>){returns} {{\n"
        f'    trace.push("{action.event}");{value}\n}}\n'
    )


def batch(kaa, before, steps, after, records=True):
    """With `records`, both versions call the same steps and pass a record between them."""

    def step(action):
        return call(action, kaa) if records else action.render(kaa)

    body = start(kaa)
    body.extend(step(a) for a in before)
    if kaa:
        body.append('#[kaa::cycle("Process each record.")]')
    body.append(("|records| " if kaa else "") + "for _ in 0..records {")
    body.extend(indent(step(a), "    ") for a in steps)
    body.append("};" if kaa else "}")
    body.extend(step(a) for a in after)
    body.append("|trace| return trace;" if kaa else "trace")
    prelude = ""
    if records:
        prelude = "#[derive(Clone, Copy)]\nstruct Record;\n\n"
        prelude += "\n".join(helper(a) for a in STEPS) + "\n"
    return prelude + function("batch", "records: u8", body, kaa)


# Each signal stands for an order a rolling deploy needs; logging needs none.
UPDATE = [
    Action("drain", output="drained", label="Drain its traffic."),
    Action("stop_old", "drained", "stopped", "Stop the old version."),
    Action("start_new", "stopped", "started", "Start the new version."),
    Action("check", "started", "checked", "Check its health."),
]
ROLLBACK = [
    Action("stop_new", "failed", "halted", "Stop the new version."),
    Action("start_old", "halted", "serving", "Start the old version."),
]
FINISH = [
    Action("admit", "serving", label="Send its traffic back."),
    Action("log", label="Log the server."),
]


def deploys():
    parts = {"update": UPDATE, "rollback": ROLLBACK, "finish": FINISH}
    yield "baseline", "", [], parts, []
    yield "skip-branch", "rollback", [], parts | {"rollback": []}, []
    for name, steps in parts.items():
        for i in range(len(steps) - 1):
            pair = f"{steps[i].event} / {steps[i + 1].event}"
            yield "swap", pair, [], parts | {name: swapped(steps, i)}, []
        if name == "rollback":
            continue
        for i, step in enumerate(steps):
            rest = parts | {name: steps[:i] + steps[i + 1 :]}
            yield "outside-loop", f"{step.event} before", [step], rest, []
            yield "outside-loop", f"{step.event} after", [], rest, [step]


def deploy(kaa, before, parts, after):
    body = start(kaa)
    body.extend(a.render(kaa) for a in before)
    if kaa:
        body.append('#[kaa::cycle("Update each server.")]')
    body.append(("|servers| " if kaa else "") + "for healthy in servers {")
    server = [a.render(kaa) for a in parts["update"]]
    rollback = [a.render(kaa) for a in parts["rollback"]]
    if kaa:
        server.extend(
            [
                '#[kaa::question("Is it healthy?")]',
                '#[kaa::yes("YES")]',
                '#[kaa::no("NO")]',
                "let (serving, failed) = |checked, healthy| *healthy;",
                *rollback,
            ]
        )
    else:
        server.extend(["if !healthy {", *(indent(a, "    ") for a in rollback), "}"])
    server.extend(a.render(kaa) for a in parts["finish"])
    body.extend(indent(s, "    ") for s in server)
    body.append("};" if kaa else "}")
    body.extend(a.render(kaa) for a in after)
    body.append("|trace| return trace;" if kaa else "trace")
    return function("deploy", "servers: &[bool]", body, kaa)


def rollout(health):
    events = []
    for healthy in health:
        events += ["drain", "stop_old", "start_new", "check"]
        if not healthy:
            events += ["stop_new", "start_old"]
        events += ["admit", "log"]
    return " ".join(events)


# In each view a right or left turn selects one of the other two views.
TURNS = {
    "front": ("side", "back"),
    "side": ("back", "front"),
    "back": ("front", "side"),
}


def carousels():
    yield "baseline", "", TURNS
    for view, targets in TURNS.items():
        for i, direction in enumerate(("right", "left")):
            for kind, target in (("drop-transition", None), ("explicit-stay", view)):
                changed = list(targets)
                changed[i] = target
                yield kind, f"{view} {direction}", TURNS | {view: changed}


def carousel(kaa, turns):
    if not kaa:
        body = [
            "enum View { Front, Side, Back }",
            "let mut view = View::Front;",
            "let mut commands = turns.bytes();",
            "let mut trace = Vec::new();",
            "loop {",
            "    match view {",
        ]
        for view, targets in turns.items():
            body.extend(
                [
                    f"        View::{view.capitalize()} => {{",
                    f'            trace.push("{view}");',
                    "            match commands.next() {",
                ]
            )
            for pattern, target in zip(("Some(b'R')", "Some(_)"), targets):
                change = f"view = View::{target.capitalize()}" if target else "{}"
                body.append(f"                {pattern} => {change},")
            body.extend(
                ["                None => break,", "            }", "        }"]
            )
        body.extend(["    }", "}", "trace"])
    else:
        body = [
            '#[kaa::action("Start at the front with an empty log.")]',
            "let (mut trace, mut commands, front) = |turns| (Vec::new(), turns.bytes(), ());",
        ]
        for view, targets in turns.items():
            # Dropping an assignment leaves the declared stage interface intact.
            exits = [
                target or original for target, original in zip(targets, TURNS[view])
            ]
            body.extend(
                [
                    f'#[kaa::stage("Show the {view} view.")]',
                    f"let ({exits[0]}, {exits[1]}, finish) = |{view}| {{",
                    f'    #[kaa::action("Record the {view} view.")]',
                    f'    |&mut trace| trace.push("{view}");',
                    '    #[kaa::choice("Which way to turn?")]',
                    '    #[kaa::case("Right.")]',
                    '    #[kaa::case("Left.")]',
                    '    #[kaa::case("No more turns.")]',
                    "    let (right, left, finish) = |&mut commands| match commands.next() {",
                    "        Some(b'R') => (),",
                    "        Some(_) => (),",
                    "        None => (),",
                    "    };",
                ]
            )
            for direction, target in zip(("right", "left"), targets):
                if target:
                    body.extend(
                        [
                            f'    #[kaa::action("Turn to the {target}.")]',
                            f"    let {target} = |{direction}| ();",
                        ]
                    )
            body.append("};")
        body.extend(
            [
                '#[kaa::stage("Return the views.")]',
                "|finish| { |trace| return trace; };",
            ]
        )
    return function("carousel", "turns: &str", body, kaa)


def views(commands):
    index = 0
    result = ["front"]
    for command in commands:
        index = (index + (1 if command == "R" else -1)) % 3
        result.append(("front", "side", "back")[index])
    return " ".join(result)


def tasks():
    # The expected traces are independent of the edited action lists and stage exits.
    yield (
        order,
        orders(),
        None,
        {
            "Route::Ship": "pack label dispatch record",
            "Route::Pickup": "reserve notify collect record",
            "Route::Cancel": "release refund cancel record",
        },
    )
    yield (
        batch,
        batches(),
        # An edit that breaks a record's path does not compile in Rust either;
        # the steps without records still show what it would do.
        partial(batch, False, records=False),
        {str(n): " ".join(["load validate store count"] * n) for n in range(5)},
    )
    yield (
        deploy,
        deploys(),
        None,
        {
            "&[" + ", ".join(str(h).lower() for h in health) + "][..]": rollout(health)
            for size in range(4)
            for health in product((True, False), repeat=size)
        },
    )
    yield (
        carousel,
        carousels(),
        None,
        {
            '"' + "".join(commands) + '"': views(commands)
            for size in range(5)
            for commands in product("LR", repeat=size)
        },
    )
