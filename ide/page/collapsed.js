// Where the collapsed cycles of a document start, carried through its edits, so
// that a cycle keeps its view while text changes before, after, or around it.

/**
 * `positions` in `before`, carried into `after`. The change is what lies
 * between the texts' longest common suffix and, before it, prefix: an
 * ambiguous change goes as early as it can, since cycles start alike and one
 * added or removed before another must not take that one's place. A position
 * before the change stays, and one after it moves by the change in length.
 * One inside it, as an edit in several places leaves, follows the line its
 * attribute starts: to as many such lines into the change as it was, or it is
 * dropped when the change holds fewer.
 *
 * @param {number[]} positions
 * @param {string} before
 * @param {string} after
 * @returns {number[]}
 */
export function carry(positions, before, after) {
  const shorter = Math.min(before.length, after.length);
  let suffix = 0;
  while (
    suffix < shorter &&
    before[before.length - 1 - suffix] === after[after.length - 1 - suffix]
  ) {
    suffix++;
  }
  let prefix = 0;
  while (prefix < shorter - suffix && before[prefix] === after[prefix]) {
    prefix++;
  }
  const end = before.length - suffix;
  const changed = after.length - suffix;
  return positions.flatMap((position) => {
    if (position < prefix) return [position];
    if (position >= end) return [position + changed - end];
    const newline = before.indexOf("\n", position);
    const line = before.slice(position, newline < 0 ? undefined : newline);
    let earlier = 0;
    for (let at = before.indexOf(line, prefix); at < position; earlier++) {
      at = before.indexOf(line, at + 1);
    }
    let found = after.indexOf(line, prefix);
    for (; earlier > 0 && found >= 0; earlier--) {
      found = after.indexOf(line, found + 1);
    }
    return found >= 0 && found < changed ? [found] : [];
  });
}
