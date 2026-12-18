//! Random flows. A seed names the same flow on every machine, so a failure
//! repeats from its seed alone. The flows follow the rules of the language
//! except one, which depends on how the branches nest: those that meet may turn
//! out not to be adjacent.

use std::fmt::Write as _;

/// The `SplitMix64` generator.
struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^= mixed >> 31;
        usize::try_from(mixed % bound as u64).expect("a bound is a usize")
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick(&mut self, from: &[usize]) -> usize {
        from[self.below(from.len())]
    }
}

/// Nesting past this depth adds only size.
const DEPTH: usize = 5;

struct Generator {
    random: Random,
    source: String,
    named: usize,
    /// How many more blocks may open others.
    budget: usize,
    /// What a block may borrow here besides the wire that leads to it.
    scope: Vec<String>,
    /// Whether some branch so far never returns.
    halts: bool,
}

/// The source of one flow, `probe`.
#[must_use]
pub fn flow(seed: u64) -> String {
    let mut random = Random(seed);
    let budget = random.pick(&[8, 11, 14]);
    let mut generator = Generator {
        random,
        source: String::new(),
        named: 0,
        budget,
        scope: vec!["limit".to_owned(), "extra".to_owned()],
        halts: false,
    };
    if generator.random.chance(18) {
        generator.stages();
    } else if generator.random.chance(5) {
        generator.route("start", "forever", 0);
        generator.endless("forever");
    } else {
        generator.route("start", "end", 0);
        generator.line("|end| return;");
    }
    // An input nothing reads is an error unless its name says so.
    let inputs = ["limit", "extra"].map(|name| {
        let read = generator.source.contains(&format!("&{name}"));
        format!("{}{name}: u32", if read { "" } else { "_" })
    });
    format!(
        "#[kaa]\nfn probe({}, start: ()) {{\n{}}}\n",
        inputs.join(", "),
        generator.source
    )
}

impl Generator {
    fn line(&mut self, line: &str) {
        self.source.push_str(line);
        self.source.push('\n');
    }

    fn name(&mut self, prefix: &str) -> String {
        self.named += 1;
        let long = if self.random.chance(25) {
            "_of_every_remaining_customer_order_"
        } else {
            ""
        };
        format!("{prefix}{long}{}", self.named)
    }

    fn text(&mut self) -> String {
        self.named += 1;
        let long = if self.random.chance(25) {
            "until the total of every remaining customer order reaches the limit"
        } else {
            "it"
        };
        format!("Do {long} {}", self.named)
    }

    /// The inputs of a block on the route `gate` leads, or of one that only
    /// borrows.
    fn inputs(&mut self, gate: Option<&str>) -> String {
        let mut inputs = gate.map(str::to_owned).into_iter().collect::<Vec<_>>();
        for index in 0..self.scope.len() {
            if self.random.chance(20) {
                inputs.push(format!("&{}", self.scope[index]));
            }
        }
        if inputs.is_empty() {
            inputs.push("&limit".to_owned());
        }
        inputs.join(", ")
    }

    /// An action or a call that makes `target`, and sometimes a value beside
    /// it for later blocks to borrow.
    fn action(&mut self, gate: Option<&str>, target: &str) {
        let (text, inputs) = (self.text(), self.inputs(gate));
        let outputs = if !target.starts_with('(') && self.random.chance(15) {
            let extra = self.name("_extra");
            let outputs = format!("({target}, {extra})");
            self.scope.push(extra);
            outputs
        } else {
            target.to_owned()
        };
        let line = match self.random.below(10) {
            0 => format!("#[kaa::call] let {outputs} = |{inputs}| work::step();"),
            1 => format!("#[kaa::call(\"{text}.\")] let {outputs} = |{inputs}| step();"),
            _ => format!("#[kaa::action(\"{text}.\")] let {outputs} = |{inputs}| ();"),
        };
        self.line(&line);
    }

    /// A block beside the route: it borrows `gate`, or only outer data, and
    /// what it makes, if anything, decides nothing.
    fn aside(&mut self, gate: Option<&str>) {
        let borrowed = gate.map(|gate| format!("&{gate}"));
        if self.random.chance(30) {
            let (text, inputs) = (self.text(), self.inputs(borrowed.as_deref()));
            self.line(&format!("#[kaa::action(\"{text}.\")] |{inputs}| ();"));
            return;
        }
        let name = self.name("_aside");
        self.action(borrowed.as_deref(), &name);
        self.scope.push(name);
    }

    /// Takes the route from `gate` to `target` in one or more steps.
    fn route(&mut self, gate: &str, target: &str, depth: usize) {
        let outer = self.scope.len();
        let mut gate = gate.to_owned();
        for _ in 1..self.random.pick(&[1, 1, 1, 2, 2, 3]) {
            let next = self.name("step");
            self.step(&gate, &next, depth);
            gate = next;
            if self.random.chance(20) {
                // While branches are separate, only its wire says which one a
                // block belongs to.
                let borrows = depth > 0 || self.halts || self.random.chance(50);
                self.aside(borrows.then_some(gate.as_str()));
            }
        }
        self.step(&gate, target, depth);
        self.scope.truncate(outer);
    }

    fn step(&mut self, gate: &str, target: &str, depth: usize) {
        let kind = if self.budget == 0 || depth > DEPTH {
            0
        } else {
            self.budget -= 1;
            self.random.below(100)
        };
        match kind {
            0..=24 => self.action(Some(gate), target),
            25..=44 => self.selection(gate, target, depth),
            45..=49 => self.pair(gate, target, depth),
            50..=61 => self.for_cycle(gate, target, depth),
            _ => self.loop_cycle(gate, target, depth),
        }
    }

    /// Opens a question or a choice whose branches carry `wires`.
    fn open(&mut self, gate: Option<&str>, wires: &[String]) {
        let (text, inputs, count) = (self.text(), self.inputs(gate), wires.len());
        let wires = wires.join(", ");
        if count == 2 && self.random.chance(65) {
            self.line(&format!(
                "#[kaa::question(\"{text}?\")] let ({wires}) = |{inputs}| true;"
            ));
            return;
        }
        let (mut cases, mut arms) = (String::new(), String::new());
        for case in 0..count {
            let text = self.text();
            write!(cases, "#[kaa::case(\"{text}.\")] ").expect("a string takes any text");
            let pattern = if case + 1 == count {
                "_"
            } else {
                &case.to_string()
            };
            write!(arms, "{pattern} => (), ").expect("a string takes any text");
        }
        self.line(&format!(
            "#[kaa::choice(\"{text}?\")] {cases}let ({wires}) = |{inputs}| match 0 {{ {arms}}};"
        ));
    }

    /// Opens a selection with a branch to each of `targets` and returns the
    /// branches that still have to get there. The others carry their target.
    fn select(&mut self, gate: Option<&str>, targets: &[String]) -> Vec<(String, String)> {
        let (mut wires, mut routes) = (Vec::new(), Vec::new());
        for target in targets {
            if self.random.chance(30) && !wires.contains(target) {
                wires.push(target.clone());
            } else {
                let wire = self.name("branch");
                wires.push(wire.clone());
                routes.push((wire, target.clone()));
            }
        }
        self.open(gate, &wires);
        if self.random.chance(20) {
            routes.reverse();
        }
        routes
    }

    /// Takes each branch to its target. One that others reach too may end in a
    /// cycle that never returns, and the later ones may share a branch that a
    /// selection of its own splits.
    fn branches(&mut self, gate: Option<&str>, targets: &[String], depth: usize) {
        if targets.len() > 2 && depth < DEPTH && self.random.chance(30) {
            let (wire, rest) = (self.name("branch"), self.name("rest"));
            self.open(gate, &[wire.clone(), rest.clone()]);
            self.route(&wire, &targets[0], depth + 1);
            self.branches(Some(&rest), &targets[1..], depth + 1);
            return;
        }
        let mut reaching = targets.to_vec();
        for (wire, target) in self.select(gate, targets) {
            let others = reaching.iter().filter(|other| **other == target).count() > 1;
            if others && self.random.chance(12) {
                let at = reaching.iter().position(|other| *other == target);
                reaching.swap_remove(at.expect("the branch reaches its target"));
                self.endless(&wire);
            } else {
                self.route(&wire, &target, depth + 1);
            }
        }
    }

    fn endless(&mut self, gate: &str) {
        self.halts = true;
        let (text, next) = (self.text(), self.name("again"));
        self.line(&format!("#[kaa::cycle(\"{text}.\")] |{gate}| loop {{"));
        let outer = self.scope.len();
        self.action(None, &next);
        self.scope.truncate(outer);
        self.line(&format!("|{next}| continue; }};"));
    }

    /// A selection whose branches all reach `target`, some of them through an
    /// earlier merge of their own.
    fn selection(&mut self, gate: &str, target: &str, depth: usize) {
        let count = self.random.pick(&[2, 2, 2, 2, 3, 3, 4, 5]);
        if count == 2 || self.random.chance(50) {
            self.branches(Some(gate), &vec![target.to_owned(); count], depth);
            return;
        }
        let (merge, joined) = (self.name("merge"), 2 + self.random.below(count - 2));
        let mut targets = vec![merge.clone(); joined];
        targets.resize(count, target.to_owned());
        if self.random.chance(50) {
            targets.reverse();
        }
        let routes = self.select(Some(gate), &targets);
        let (first, rest): (Vec<_>, Vec<_>) =
            routes.into_iter().partition(|(_, target)| *target == merge);
        for (wire, merge) in first {
            self.route(&wire, &merge, depth + 1);
        }
        self.route(&merge, target, depth + 1);
        for (wire, target) in rest {
            self.route(&wire, &target, depth + 1);
        }
    }

    /// A selection whose branches each make the same two wires, which merge
    /// together and go on into one block.
    fn pair(&mut self, gate: &str, target: &str, depth: usize) {
        let (first, second) = (self.name("pair"), self.name("pair"));
        let wires = (0..self.random.pick(&[2, 2, 3]))
            .map(|_| self.name("branch"))
            .collect::<Vec<_>>();
        self.open(Some(gate), &wires);
        for wire in wires {
            let made = self.name("step");
            self.route(&wire, &made, depth + 1);
            self.action(Some(&made), &format!("({first}, {second})"));
        }
        self.action(Some(&format!("{first}, {second}")), target);
    }

    /// Runs `body` with only the flow's inputs to borrow.
    fn inside(&mut self, body: impl FnOnce(&mut Self)) {
        let outer = self.scope.split_off(2);
        body(self);
        self.scope.truncate(2);
        self.scope.extend(outer);
    }

    fn for_cycle(&mut self, gate: &str, target: &str, depth: usize) {
        let (text, item, end) = (self.text(), self.name("item"), self.name("_end"));
        self.line(&format!(
            "#[kaa::cycle(\"{text}.\")] let {target} = |{gate}, &limit| for {item} in 0..*limit {{"
        ));
        self.inside(|body| body.route(&item, &end, depth + 1));
        self.line("};");
    }

    fn loop_cycle(&mut self, gate: &str, target: &str, depth: usize) {
        let outputs = match self.random.pick(&[1, 1, 1, 2, 2, 3]) {
            1 => vec![target.to_owned()],
            count => (0..count).map(|_| self.name("output")).collect(),
        };
        let declared = match outputs.as_slice() {
            [output] => output.clone(),
            _ => format!("({})", outputs.join(", ")),
        };
        let text = self.text();
        // Outside separate branches the body's entry may borrow the gate
        // instead of the cycle capturing it.
        let borrowed = (depth == 0 && !self.halts && self.random.chance(25)).then_some(gate);
        if borrowed.is_some() {
            self.line(&format!(
                "#[kaa::cycle(\"{text}.\")] let {declared} = loop {{"
            ));
        } else {
            self.line(&format!(
                "#[kaa::cycle(\"{text}.\")] let {declared} = |{gate}| loop {{"
            ));
        }
        self.inside(|body| body.repeat(&outputs, depth, borrowed));
        self.line("};");
        if outputs.len() == 1 {
            return;
        }
        if self.random.chance(50) {
            for output in outputs {
                self.route(&output, target, depth + 1);
            }
            return;
        }
        // Each output turns into the one before it, and the first goes on.
        for pair in outputs.windows(2).rev() {
            self.route(&pair[1], &pair[0], depth + 1);
        }
        self.action(Some(&outputs[0]), target);
    }

    /// The body of a loop cycle that leaves by each of `outputs`. Its entry
    /// borrows `borrowed`, if given.
    fn repeat(&mut self, outputs: &[String], depth: usize, borrowed: Option<&str>) {
        if self.random.chance(20) {
            self.aside(None);
        }
        let repeats = vec![self.name("again"); self.random.pick(&[0, 1, 1, 1, 1, 2])];
        let mut targets = outputs.to_vec();
        if self.random.chance(15) {
            targets.push(targets[targets.len() - 1].clone());
        }
        let at = if self.random.chance(50) {
            targets.len()
        } else {
            0
        };
        targets.splice(at..at, repeats.iter().cloned());

        let entry = (borrowed.is_some() || targets.len() == 1 || self.random.chance(40))
            .then(|| self.name("entry"));
        if let Some(entry) = &entry {
            if let Some(gate) = borrowed {
                self.action(Some(&format!("&{gate}")), entry);
            } else if self.random.chance(40) {
                self.branches(None, &[entry.clone(), entry.clone()], depth);
            } else {
                self.action(None, entry);
            }
        }
        match (targets.as_slice(), &entry) {
            ([target], Some(entry)) => self.route(entry, target, depth + 1),
            _ => self.branches(entry.as_deref(), &targets, depth),
        }
        if let Some(again) = repeats.first() {
            self.line(&format!("|{again}| continue;"));
        }
    }

    /// Stages that each hand over to the next, or also jump to another.
    fn stages(&mut self) {
        let entries = (0..2 + self.random.below(3))
            .map(|_| self.name("stage"))
            .collect::<Vec<_>>();
        self.route("start", &entries[0], 1);
        for (stage, entry) in entries.iter().enumerate() {
            self.budget += 5;
            let text = self.text();
            let Some(next) = entries.get(stage + 1) else {
                self.line(&format!("#[kaa::stage(\"{text}.\")] |{entry}| {{"));
                self.route(entry, "end", 1);
                self.line("|end| return; };");
                return;
            };
            let mut outputs = vec![next.clone()];
            for other in &entries {
                if other != next && self.random.chance(35) {
                    outputs.push(other.clone());
                }
            }
            let declared = match outputs.as_slice() {
                [output] => output.clone(),
                _ => format!("({})", outputs.join(", ")),
            };
            self.line(&format!(
                "#[kaa::stage(\"{text}.\")] let {declared} = |{entry}| {{"
            ));
            match outputs.as_slice() {
                [output] => self.route(entry, output, 1),
                _ => self.branches(Some(entry), &outputs, 1),
            }
            self.line("};");
        }
    }
}
