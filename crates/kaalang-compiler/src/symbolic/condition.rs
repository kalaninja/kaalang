//! Canonical conditions over structural selections, with shared suffixes.

use std::{
    collections::HashMap,
    hash::{BuildHasherDefault, Hasher},
};

pub(super) type Condition = u32;
pub(super) const NEVER: Condition = 0;
pub(super) const ALWAYS: Condition = 1;

pub(super) type Memo<K, V> = HashMap<K, V, BuildHasherDefault<IdHasher>>;

/// The cuts of a condition, as [`Conditions::cuts`] finds them.
pub(super) type Cuts = Vec<(usize, Condition)>;

/// Hashes the small ids the conditions are keyed by, which no input chooses,
/// so the standard hasher's protection against chosen keys only costs time.
#[derive(Default)]
pub(super) struct IdHasher(u64);

impl Hasher for IdHasher {
    fn write(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks::<8>();
        for &word in words {
            self.write_u64(u64::from_le_bytes(word));
        }
        if !rest.is_empty() {
            let mut word = [0; 8];
            word[..rest.len()].copy_from_slice(rest);
            self.write_u64(u64::from_le_bytes(word));
        }
    }

    fn write_u64(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    fn write_u32(&mut self, word: u32) {
        self.write_u64(u64::from(word));
    }

    fn write_usize(&mut self, word: usize) {
        self.write_u64(word as u64);
    }

    fn write_u8(&mut self, word: u8) {
        self.write_u64(u64::from(word));
    }

    /// A product mixes upward, and a table takes its slot from the low bits.
    fn finish(&self) -> u64 {
        self.0.rotate_left(26)
    }
}

/// The sorted operands of a meet, hashed as two words: as an array they would
/// go through the slice path, a length and then bytes, which the dev profile,
/// the macro's, does not inline.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Operands([Condition; 3]);

impl std::hash::Hash for Operands {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let [first, second, third] = self.0;
        state.write_u64(u64::from(first) << 32 | u64::from(second));
        state.write_u32(third);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meet_holds_exactly_where_the_conjunction_is_not_never() {
        let mut conditions = Conditions::new(vec![3, 3, 2, 2]);
        let first = conditions.selected(0, 1);
        let second = conditions.selected(2, 0);
        let either = conditions.or(first, second);
        let neither = conditions.not(either);
        let only_first = conditions.minus(first, second);
        let operands = [ALWAYS, NEVER, first, second, either, neither, only_first];
        for &a in &operands {
            for &b in &operands {
                for &c in &operands {
                    let both = conditions.and(a, b);
                    let all = conditions.and(both, c);
                    assert_eq!(conditions.meet([a, b, c]), all != NEVER, "{a} {b} {c}");
                }
            }
        }
    }

    #[test]
    fn simplified_conditions_agree_wherever_the_care_set_holds() {
        let mut conditions = Conditions::new(vec![3, 3, 4, 4, 2, 2]);
        let first = conditions.selected(0, 1);
        let second = conditions.selected(2, 2);
        let third = conditions.selected(4, 1);
        let either = conditions.or(first, second);
        let only_either = conditions.minus(either, third);
        let neither = conditions.not(either);
        let one = conditions.xor(second, third);
        let operands = [
            ALWAYS,
            NEVER,
            first,
            second,
            third,
            either,
            only_either,
            neither,
            one,
        ];
        let mut memo = Memo::default();
        for &condition in &operands {
            for &care in &operands {
                let simplified = conditions.simplify(condition, care, &mut memo);
                let exact = conditions.and(condition, care);
                assert_eq!(
                    conditions.and(simplified, care),
                    exact,
                    "{condition} {care}"
                );
            }
        }
    }

    /// Conditions over four variables and their partners: some fall apart,
    /// some do not, and the rest test them.
    fn wholes_and_operands(conditions: &mut Conditions) -> (Vec<Condition>, Vec<Condition>) {
        let first = conditions.selected(0, 1);
        let second = conditions.selected(2, 2);
        let third = conditions.selected(4, 1);
        let fourth = conditions.selected(6, 0);
        let either = conditions.or(first, second);
        let one = conditions.xor(third, fourth);
        let neither = conditions.not(either);
        let independent = conditions.and(either, one);
        let tied = conditions.xor(first, fourth);
        let matched = matched(conditions);
        let chain = chain(conditions);
        let wholes = vec![
            independent,
            tied,
            matched,
            chain,
            either,
            one,
            neither,
            ALWAYS,
            NEVER,
        ];
        let operands = vec![
            ALWAYS, NEVER, first, second, third, fourth, either, one, neither,
        ];
        (wholes, operands)
    }

    /// The first two variables agree, and the third is set: two nodes lead
    /// to the third, so it alone crosses no cut above the second variable.
    fn matched(conditions: &mut Conditions) -> Condition {
        let mut agree = NEVER;
        for value in 0..2 {
            let left = conditions.selected(0, value);
            let right = conditions.selected(2, value);
            let both = conditions.and(left, right);
            agree = conditions.or(agree, both);
        }
        let third = conditions.selected(4, 1);
        conditions.and(agree, third)
    }

    fn chain(conditions: &mut Conditions) -> Condition {
        [(0, 1), (2, 2), (4, 1), (6, 0)]
            .into_iter()
            .fold(ALWAYS, |sum, (variable, value)| {
                let selected = conditions.selected(variable, value);
                conditions.and(sum, selected)
            })
    }

    #[test]
    fn cuts_decide_meeting_as_the_whole_condition_does() {
        let mut conditions = Conditions::new(vec![3, 3, 4, 4, 2, 2, 3, 3]);
        let (wholes, operands) = wholes_and_operands(&mut conditions);
        for whole in wholes {
            let cuts = conditions.cuts(whole);
            for &a in &operands {
                for &b in &operands {
                    let below = conditions.below(&cuts, &[a, b]);
                    let expected = conditions.meet([whole, a, b]);
                    assert_eq!(conditions.meet([below, a, b]), expected, "{whole} {a} {b}");
                }
            }
        }
    }

    #[test]
    fn cuts_decide_covering_as_the_whole_condition_does() {
        let mut conditions = Conditions::new(vec![3, 3, 4, 4, 2, 2, 3, 3]);
        let (wholes, operands) = wholes_and_operands(&mut conditions);
        for whole in wholes {
            let cuts = conditions.cuts(whole);
            for &a in &operands {
                for &b in &operands {
                    let joint = conditions.and(a, b);
                    let below = conditions.below(&cuts, &[joint]);
                    let expected = conditions.minus(whole, joint) == NEVER;
                    let covered = conditions.minus(below, joint) == NEVER;
                    assert_eq!(covered, expected, "{whole} {joint}");
                }
            }
        }
    }

    #[test]
    fn a_cut_rises_no_higher_than_the_edges_into_its_node() {
        let mut conditions = Conditions::new(vec![3, 3, 4, 4, 2, 2, 3, 3]);
        let matched = matched(&mut conditions);
        let third = conditions.selected(4, 1);
        assert_eq!(conditions.cuts(matched), [(0, matched), (3, third)]);
    }

    #[test]
    fn below_picks_the_last_cut_above_the_first_operand() {
        let mut conditions = Conditions::new(vec![3, 3, 4, 4, 2, 2, 3, 3]);
        let chain = chain(&mut conditions);
        let cuts = conditions.cuts(chain);
        let [first, second, third, fourth] = [(0, 1), (2, 2), (4, 1), (6, 0)]
            .map(|(variable, value)| conditions.selected(variable, value));
        let partner = conditions.selected(3, 0);
        let last = fourth;
        let middle = conditions.and(third, fourth);
        let rest = conditions.and(second, middle);
        assert_eq!(cuts, [(0, chain), (1, rest), (3, middle), (5, last)]);
        for (operands, expected) in [
            (vec![first], chain),
            (vec![second], rest),
            (vec![third, second], rest),
            (vec![partner], middle),
            (vec![third], middle),
            (vec![fourth], last),
            (vec![ALWAYS], last),
        ] {
            assert_eq!(conditions.below(&cuts, &operands), expected, "{operands:?}");
        }
    }

    #[test]
    fn simplification_drops_what_the_care_set_decides() {
        let mut conditions = Conditions::new(vec![3, 3, 2, 2]);
        let absent = conditions.selected(0, 2);
        let present = conditions.not(absent);
        let selected = conditions.selected(2, 1);
        let both = conditions.and(present, selected);
        let simplified = conditions.simplify(both, present, &mut Memo::default());
        assert_eq!(simplified, selected);
    }

    #[test]
    fn unions_find_exactly_the_items_that_meet_both_conditions() {
        let mut conditions = Conditions::new(vec![3, 3, 4, 4, 2, 2]);
        let first = conditions.selected(0, 1);
        let second = conditions.selected(2, 2);
        let third = conditions.selected(4, 1);
        let either = conditions.or(first, second);
        let neither = conditions.not(either);
        let both = conditions.and(first, third);
        let items = [first, NEVER, second, third, either, neither, both];
        let operands = [ALWAYS, NEVER, first, second, third, neither];
        for count in 0..=items.len() {
            let unions = Unions::new(&mut conditions, &items[..count]);
            assert_eq!(unions.len(), count);
            for &a in &operands {
                for &b in &operands {
                    let expected: Vec<_> = (0..count)
                        .filter(|&index| conditions.meet([a, b, items[index]]))
                        .collect();
                    assert_eq!(unions.meeting(&mut conditions, a, b), expected, "{a} {b}");
                }
            }
        }
    }

    #[test]
    fn conditions_match_complete_truth_tables_and_survive_compaction() {
        let mut conditions = Conditions::new(vec![3, 3, 4, 4, 2, 2]);
        let first = conditions.selected(0, 1);
        let second = conditions.selected(2, 2);
        let third = conditions.selected(4, 1);
        let either = conditions.or(first, second);
        let expression = conditions.minus(either, third);
        let partner = conditions.partner(expression);
        let projected = conditions.project(expression, &[0, 4]);
        let complement = conditions.not(expression);
        let restricted = conditions.restrict(expression, 0, 0);
        assert_eq!(conditions.count(expression), 6);
        assert_eq!(conditions.count_up_to(expression, Some(5)), 5);
        assert_eq!(conditions.count_up_to(expression, Some(7)), 6);
        let enormous = Conditions::new(vec![2; (usize::BITS as usize + 1) * 2]);
        assert_eq!(enormous.count_up_to(ALWAYS, Some(65)), 65);
        assert_eq!(enormous.count_up_to(NEVER, Some(65)), 0);
        let mut retained = conditions.clone();
        let mut roots = [expression, partner, projected, complement, restricted];
        retained.retain(&mut roots);
        for a in 0..3 {
            for b in 0..3 {
                for c in 0..4 {
                    for d in 0..4 {
                        for e in 0..2 {
                            for f in 0..2 {
                                let assignment = [a, b, c, d, e, f];
                                let expected = [
                                    (a == 1 || c == 2) && e != 1,
                                    (b == 1 || d == 2) && f != 1,
                                    e != 1,
                                    !((a == 1 || c == 2) && e != 1),
                                    c == 2 && e != 1,
                                ];
                                for (&condition, expected) in roots.iter().zip(expected) {
                                    assert_eq!(
                                        retained.matches(condition, &assignment),
                                        expected,
                                        "{assignment:?}"
                                    );
                                    if let Some(witness) = retained.witness(condition) {
                                        assert!(retained.matches(condition, &witness));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Conditions with the unions of their halves, quarters and so on, to find
/// the few of them that meet given conditions without testing each.
pub(super) struct Unions {
    /// A complete binary tree with its root at 1 and the conditions as leaves.
    tree: Vec<Condition>,
    leaves: usize,
    len: usize,
}

impl Unions {
    pub(super) fn new(conditions: &mut Conditions, items: &[Condition]) -> Self {
        let leaves = items.len().next_power_of_two();
        let mut tree = vec![NEVER; 2 * leaves];
        tree[leaves..leaves + items.len()].copy_from_slice(items);
        for node in (1..leaves).rev() {
            tree[node] = conditions.or(tree[2 * node], tree[2 * node + 1]);
        }
        Self {
            tree,
            leaves,
            len: items.len(),
        }
    }

    pub(super) fn len(&self) -> usize {
        self.len
    }

    pub(super) fn get(&self, index: usize) -> Condition {
        self.tree[self.leaves + index]
    }

    /// In order, the positions of the conditions that meet both `first` and
    /// `second`.
    pub(super) fn meeting(
        &self,
        conditions: &mut Conditions,
        first: Condition,
        second: Condition,
    ) -> Vec<usize> {
        let mut found = Vec::new();
        let mut pending = vec![1];
        while let Some(node) = pending.pop() {
            if !conditions.meet([first, second, self.tree[node]]) {
                continue;
            }
            if node >= self.leaves {
                found.push(node - self.leaves);
            } else {
                pending.extend([2 * node + 1, 2 * node]);
            }
        }
        found
    }
}

#[derive(Clone)]
pub(super) struct Conditions {
    pub(super) widths: Vec<usize>,
    /// Per node, its variable and where its children start in `children`; a
    /// node has as many children as its variable has values.
    nodes: Vec<(u32, u32)>,
    children: Vec<Condition>,
    /// The nodes by the hash of their variable and children, with the low half
    /// of that hash: open addressing, so a node's children are stored once.
    unique: Vec<(Condition, u32)>,
    /// Children being built, so that building a node allocates nothing.
    stack: Vec<Condition>,
    ands: Memo<u64, Condition>,
    ors: Memo<u64, Condition>,
    complements: Memo<Condition, Condition>,
    restrictions: Memo<(Condition, usize, usize), Condition>,
    meetings: Memo<Operands, bool>,
}

impl Conditions {
    /// Retains only the predicates needed by the saved semantic model.
    pub(super) fn retain(&mut self, roots: &mut [Condition]) {
        fn copy(
            old: &Conditions,
            new: &mut Conditions,
            id: Condition,
            copied: &mut Memo<Condition, Condition>,
        ) -> Condition {
            if id < 2 {
                return id;
            }
            if let Some(&result) = copied.get(&id) {
                return result;
            }
            let children: Vec<_> = old
                .children_of(id)
                .iter()
                .map(|&child| copy(old, new, child, copied))
                .collect();
            let result = new.node(old.variable(id), &children);
            copied.insert(id, result);
            result
        }
        let mut retained = Self::new(self.widths.clone());
        let mut copied = Memo::default();
        for root in roots {
            *root = copy(self, &mut retained, *root, &mut copied);
        }
        *self = retained;
    }

    pub(super) fn new(widths: Vec<usize>) -> Self {
        Self {
            widths,
            nodes: Vec::new(),
            children: Vec::new(),
            unique: vec![(NEVER, 0); 64],
            stack: Vec::new(),
            ands: Memo::default(),
            ors: Memo::default(),
            complements: Memo::from_iter([(NEVER, ALWAYS), (ALWAYS, NEVER)]),
            restrictions: Memo::default(),
            meetings: Memo::default(),
        }
    }

    fn children_of(&self, id: Condition) -> &[Condition] {
        let (variable, start) = self.nodes[id as usize - 2];
        let start = start as usize;
        &self.children[start..start + self.widths[variable as usize]]
    }

    /// The child of `id` for `branch` of `variable`, or `id` itself where it
    /// does not test `variable`.
    fn child(&self, id: Condition, variable: usize, branch: usize) -> Condition {
        if self.variable(id) == variable {
            self.children[self.nodes[id as usize - 2].1 as usize + branch]
        } else {
            id
        }
    }

    fn node(&mut self, variable: usize, children: &[Condition]) -> Condition {
        debug_assert!(
            children
                .iter()
                .all(|&child| self.variable(child) > variable)
        );
        if children.iter().all(|&child| child == children[0]) {
            return children[0];
        }
        let mut hasher = IdHasher::default();
        hasher.write_usize(variable);
        for &child in children {
            hasher.write_u32(child);
        }
        #[allow(clippy::cast_possible_truncation)] // The low half picks the slot.
        let hash = hasher.finish() as u32;
        let mask = self.unique.len() - 1;
        let mut slot = hash as usize & mask;
        loop {
            let (id, stored) = self.unique[slot];
            if id == NEVER {
                break;
            }
            if stored == hash && self.variable(id) == variable && self.children_of(id) == children {
                return id;
            }
            slot = (slot + 1) & mask;
        }
        let id = Condition::try_from(self.nodes.len() + 2).expect("conditions fit in 32 bits");
        let start = u32::try_from(self.children.len()).expect("conditions fit in 32 bits");
        let variable = u32::try_from(variable).expect("variables fit in 32 bits");
        self.nodes.push((variable, start));
        self.children.extend_from_slice(children);
        self.unique[slot] = (id, hash);
        if self.nodes.len() * 2 > self.unique.len() {
            let mut unique = vec![(NEVER, 0); self.unique.len() * 2];
            let mask = unique.len() - 1;
            for &(id, hash) in self.unique.iter().filter(|&&(id, _)| id != NEVER) {
                let mut slot = hash as usize & mask;
                while unique[slot].0 != NEVER {
                    slot = (slot + 1) & mask;
                }
                unique[slot] = (id, hash);
            }
            self.unique = unique;
        }
        id
    }

    /// The node of `variable` whose children were pushed onto the stack from
    /// `start` on, which it pops.
    fn node_from(&mut self, variable: usize, start: usize) -> Condition {
        let mut stack = std::mem::take(&mut self.stack);
        let result = self.node(variable, &stack[start..]);
        stack.truncate(start);
        self.stack = stack;
        result
    }

    pub(super) fn selected(&mut self, variable: usize, branch: usize) -> Condition {
        let mut children = vec![NEVER; self.widths[variable]];
        children[branch] = ALWAYS;
        self.node(variable, &children)
    }

    pub(super) fn and(&mut self, first: Condition, second: Condition) -> Condition {
        self.combine(false, first, second)
    }

    pub(super) fn or(&mut self, first: Condition, second: Condition) -> Condition {
        self.combine(true, first, second)
    }

    /// Whether some selection satisfies all of `operands`. Unlike testing
    /// their conjunction, this builds nothing and stops at the first one.
    pub(super) fn meet(&mut self, mut operands: [Condition; 3]) -> bool {
        // A repeated operand adds nothing.
        for (first, second) in [(0, 1), (0, 2), (1, 2)] {
            if operands[first] == operands[second] {
                operands[second] = ALWAYS;
            }
        }
        operands.sort_unstable();
        if operands[0] == NEVER {
            return false;
        }
        // Every condition but `NEVER` holds somewhere.
        if operands[1] == ALWAYS {
            return true;
        }
        if let Some(&met) = self.meetings.get(&Operands(operands)) {
            return met;
        }
        let variable = operands
            .iter()
            .map(|&operand| self.variable(operand))
            .min()
            .expect("three operands");
        let met = (0..self.widths[variable]).any(|branch| {
            let children = operands.map(|id| self.child(id, variable, branch));
            self.meet(children)
        });
        self.meetings.insert(Operands(operands), met);
        met
    }

    pub(super) fn minus(&mut self, first: Condition, second: Condition) -> Condition {
        let other = self.not(second);
        self.and(first, other)
    }

    pub(super) fn xor(&mut self, first: Condition, second: Condition) -> Condition {
        let left = self.minus(first, second);
        let right = self.minus(second, first);
        self.or(left, right)
    }

    pub(super) fn not(&mut self, condition: Condition) -> Condition {
        if let Some(&complement) = self.complements.get(&condition) {
            return complement;
        }
        let variable = self.variable(condition);
        let start = self.stack.len();
        for branch in 0..self.widths[variable] {
            let child = self.child(condition, variable, branch);
            let complement = self.not(child);
            self.stack.push(complement);
        }
        let complement = self.node_from(variable, start);
        self.complements.insert(condition, complement);
        self.complements.insert(complement, condition);
        complement
    }

    /// Where every path through `condition` passes one node, the variables
    /// above that node are independent of those below, so only the node
    /// decides whether a condition testing later variables meets `condition`
    /// or holds wherever it does. Per such cut, the first variable below it
    /// and that node, in order: first `(0, condition)`, and no cut below every
    /// variable the condition tests.
    pub(super) fn cuts(&self, condition: Condition) -> Cuts {
        let levels = self.widths.len();
        if condition < 2 {
            return vec![(0, condition)];
        }
        let level = |id: Condition| self.variable(id).min(levels);
        // Per node, the edges into it and the first cut all of them cross.
        let mut nodes = Memo::<Condition, (usize, usize)>::default();
        // The root has one edge in, from above every variable.
        nodes.insert(condition, (1, 0));
        // Per cut, the change in how many edges cross it.
        let mut crossing = vec![0isize; levels + 2];
        crossing[0] += 1;
        crossing[level(condition) + 1] -= 1;
        let mut pending = vec![condition];
        while let Some(id) = pending.pop() {
            let from = self.variable(id) + 1;
            for &child in self.children_of(id) {
                if child == NEVER {
                    continue;
                }
                crossing[from] += 1;
                crossing[level(child) + 1] -= 1;
                let (edges, first) = nodes.entry(child).or_insert_with(|| {
                    if child >= 2 {
                        pending.push(child);
                    }
                    (0, from)
                });
                *edges += 1;
                *first = (*first).max(from);
            }
        }
        let mut sum = 0;
        for count in &mut crossing {
            sum += *count;
            *count = sum;
        }
        // Where a node alone crosses a cut, it alone crosses each later one
        // down to its own variable: every path past the cut leads to it.
        let mut cuts: Cuts = nodes
            .into_iter()
            .filter_map(|(node, (edges, first))| {
                let edges = edges.cast_signed();
                let mut cut = level(node);
                if crossing[cut] != edges {
                    return None;
                }
                while cut > first && crossing[cut - 1] == edges {
                    cut -= 1;
                }
                (node != ALWAYS).then_some((cut, node))
            })
            .collect();
        cuts.sort_unstable();
        cuts
    }

    /// The node below the last of `cuts` above every variable `operands` test,
    /// which meets them, or holds only where they hold, exactly where the
    /// condition the cuts were taken of does.
    pub(super) fn below(&self, cuts: &[(usize, Condition)], operands: &[Condition]) -> Condition {
        let mut first = usize::MAX;
        for &operand in operands {
            first = first.min(self.variable(operand));
        }
        // By hand: in the dev profile, the macro's, `partition_point` calls its
        // closure per probe.
        let (mut low, mut high) = (0, cuts.len());
        while high - low > 1 {
            let middle = usize::midpoint(low, high);
            if cuts[middle].0 <= first {
                low = middle;
            } else {
                high = middle;
            }
        }
        cuts[low].1
    }

    fn variable(&self, condition: Condition) -> usize {
        if condition < 2 {
            usize::MAX
        } else {
            self.nodes[condition as usize - 2].0 as usize
        }
    }

    fn combine(&mut self, union: bool, first: Condition, second: Condition) -> Condition {
        let (first, second) = (first.min(second), first.max(second));
        if first == second || (union && first == NEVER) || (!union && first == ALWAYS) {
            return second;
        }
        if (!union && first == NEVER) || (union && (first == ALWAYS || second == ALWAYS)) {
            return if union { ALWAYS } else { NEVER };
        }
        let key = u64::from(first) << 32 | u64::from(second);
        let memo = if union { &self.ors } else { &self.ands };
        if let Some(&result) = memo.get(&key) {
            return result;
        }
        let variable = self.variable(first).min(self.variable(second));
        let start = self.stack.len();
        for branch in 0..self.widths[variable] {
            let child = self.combine(
                union,
                self.child(first, variable, branch),
                self.child(second, variable, branch),
            );
            self.stack.push(child);
        }
        let result = self.node_from(variable, start);
        let memo = if union { &mut self.ors } else { &mut self.ands };
        memo.insert(key, result);
        result
    }

    pub(super) fn restrict(
        &mut self,
        condition: Condition,
        variable: usize,
        value: usize,
    ) -> Condition {
        let own = self.variable(condition);
        if own > variable {
            return condition;
        }
        let key = (condition, variable, value);
        if let Some(&result) = self.restrictions.get(&key) {
            return result;
        }
        let result = if own == variable {
            self.child(condition, variable, value)
        } else {
            let start = self.stack.len();
            for branch in 0..self.widths[own] {
                let child = self.child(condition, own, branch);
                let restricted = self.restrict(child, variable, value);
                self.stack.push(restricted);
            }
            self.node_from(own, start)
        };
        self.restrictions.insert(key, result);
        result
    }

    /// A condition that agrees with `condition` wherever `care` holds, and
    /// tests no more: a value `care` rules out takes whatever lets a node go.
    pub(super) fn simplify(
        &mut self,
        condition: Condition,
        care: Condition,
        memo: &mut Memo<(Condition, Condition), Condition>,
    ) -> Condition {
        if care == NEVER {
            return NEVER;
        }
        if care == ALWAYS || condition < 2 {
            return condition;
        }
        if let Some(&result) = memo.get(&(condition, care)) {
            return result;
        }
        let tested = self.variable(care);
        let result = if tested < self.variable(condition) {
            // `condition` does not test it, so any value `care` allows will do.
            let mut allowed = NEVER;
            for branch in 0..self.widths[tested] {
                let child = self.child(care, tested, branch);
                allowed = self.or(allowed, child);
            }
            self.simplify(condition, allowed, memo)
        } else {
            let variable = self.variable(condition);
            let children: Vec<_> = (0..self.widths[variable])
                .map(|branch| {
                    let care = self.child(care, variable, branch);
                    (care != NEVER).then(|| {
                        let child = self.child(condition, variable, branch);
                        self.simplify(child, care, memo)
                    })
                })
                .collect();
            let mut cared = children.iter().flatten();
            let first = *cared.next().expect("a reduced condition holds somewhere");
            if cared.all(|&child| child == first) {
                first
            } else {
                let children: Vec<_> = children
                    .into_iter()
                    .map(|child| child.unwrap_or(NEVER))
                    .collect();
                self.node(variable, &children)
            }
        };
        memo.insert((condition, care), result);
        result
    }

    /// Rebuilds `id` bottom-up: `build` replaces each node, given its variable
    /// and its rebuilt children.
    fn rebuild(
        &mut self,
        id: Condition,
        cache: &mut Memo<Condition, Condition>,
        build: &impl Fn(&mut Self, usize, Vec<Condition>) -> Condition,
    ) -> Condition {
        if id < 2 {
            return id;
        }
        if let Some(&result) = cache.get(&id) {
            return result;
        }
        let variable = self.variable(id);
        let children = (0..self.widths[variable])
            .map(|branch| {
                let child = self.child(id, variable, branch);
                self.rebuild(child, cache, build)
            })
            .collect();
        let result = build(self, variable, children);
        cache.insert(id, result);
        result
    }

    pub(super) fn project(&mut self, condition: Condition, retained: &[usize]) -> Condition {
        self.rebuild(condition, &mut Memo::default(), &|c, variable, children| {
            if retained.contains(&variable) {
                c.node(variable, &children)
            } else {
                children
                    .into_iter()
                    .fold(NEVER, |sum, child| c.or(sum, child))
            }
        })
    }

    /// Moves a single-execution predicate to the adjacent variables of its partner.
    pub(super) fn partner(&mut self, condition: Condition) -> Condition {
        self.rebuild(condition, &mut Memo::default(), &|c, variable, children| {
            debug_assert_eq!(variable % 2, 0);
            c.node(variable + 1, &children)
        })
    }

    pub(super) fn matches(&self, mut condition: Condition, assignment: &[usize]) -> bool {
        while condition >= 2 {
            let variable = self.variable(condition);
            condition = self.child(condition, variable, assignment[variable]);
        }
        condition == ALWAYS
    }

    pub(super) fn witness(&self, mut condition: Condition) -> Option<Vec<usize>> {
        if condition == NEVER {
            return None;
        }
        let mut assignment = vec![0; self.widths.len()];
        while condition >= 2 {
            let variable = self.variable(condition);
            let children = self.children_of(condition);
            let branch = children
                .iter()
                .position(|&child| child != NEVER)
                .expect("a reduced condition has a successor");
            assignment[variable] = branch;
            condition = children[branch];
        }
        Some(assignment)
    }

    pub(super) fn count(&self, condition: Condition) -> usize {
        self.count_up_to(condition, None)
    }

    pub(super) fn count_up_to(&self, condition: Condition, limit: Option<usize>) -> usize {
        fn bounded(count: Option<usize>, limit: Option<usize>) -> usize {
            let count = count.unwrap_or_else(|| limit.expect("the execution count exceeds usize"));
            limit.map_or(count, |limit| count.min(limit))
        }
        fn visit(
            c: &Conditions,
            id: Condition,
            from: usize,
            limit: Option<usize>,
            memo: &mut Memo<(Condition, usize), usize>,
        ) -> usize {
            if id == NEVER {
                return 0;
            }
            if let Some(&count) = memo.get(&(id, from)) {
                return count;
            }
            let until = c.variable(id).min(c.widths.len());
            let factor = (from..until)
                .filter(|v| v % 2 == 0)
                .fold(1usize, |n, v| bounded(n.checked_mul(c.widths[v]), limit));
            let rest = if id == ALWAYS {
                1
            } else {
                c.children_of(id).iter().fold(0usize, |n, &child| {
                    bounded(
                        n.checked_add(visit(c, child, until + 1, limit, memo)),
                        limit,
                    )
                })
            };
            let result = bounded(factor.checked_mul(rest), limit);
            memo.insert((id, from), result);
            result
        }
        visit(self, condition, 0, limit, &mut Memo::default())
    }
}
