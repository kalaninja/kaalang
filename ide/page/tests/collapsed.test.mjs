import assert from "node:assert";
import test from "node:test";

import { carry } from "../collapsed.js";

/** Two cycles, the second inside the first. */
const before =
  '#[kaa::cycle("Outer.")]\nloop {\n    #[kaa::cycle("Inner.")]\n    loop {}\n}\n';
const outer = before.indexOf("#[kaa::cycle");
const inner = before.lastIndexOf("#[kaa::cycle");

/** `before` with `inserted` in place of what lies between `start` and `end`. */
const edit = (start, end, inserted) =>
  before.slice(0, start) + inserted + before.slice(end);

test("an insertion before both cycles moves them", () => {
  const after = edit(0, 0, "// note\n");
  assert.deepEqual(carry([outer, inner], before, after), [
    outer + 8,
    inner + 8,
  ]);
});

test("text typed right at a cycle's attribute moves that cycle", () => {
  const after = edit(inner, inner, "x");
  assert.deepEqual(carry([outer, inner], before, after), [outer, inner + 1]);
});

test("an edit inside a cycle's attribute keeps where the cycle starts", () => {
  const description = before.indexOf("Inner.");
  const after = edit(description, description, "The ");
  assert.deepEqual(carry([outer, inner], before, after), [outer, inner]);
});

test("an insertion after a cycle keeps where it starts", () => {
  const after = edit(before.length, before.length, "\n");
  assert.deepEqual(carry([outer, inner], before, after), [outer, inner]);
});

test("a deletion before a cycle moves it back", () => {
  const loop = before.indexOf("loop {");
  const after = edit(loop, loop + "loop ".length, "");
  assert.deepEqual(carry([outer, inner], before, after), [outer, inner - 5]);
});

test("a deletion across a cycle's start drops that cycle", () => {
  const after = edit(before.indexOf("loop {"), inner + 2, "");
  assert.deepEqual(carry([outer, inner], before, after), [outer]);
});

test("unicode text counts in UTF-16 code units", () => {
  const after = edit(0, 0, "// 🦀\n");
  assert.deepEqual(carry([inner], before, after), [inner + 6]);
});

/** Two cycles side by side, each a block of whole lines. */
const cycle = (description) =>
  `    #[kaa::cycle("${description}")]\n    let done = loop {\n        |again| continue;\n    };\n`;
const siblings = `fn run() {\n${cycle("First.")}${cycle("Second.")}}\n`;
const first = siblings.indexOf(cycle("First."));
const second = siblings.indexOf(cycle("Second."));
const length = cycle("First.").length;

test("removing a cycle before another leaves that one its own state", () => {
  const after = siblings.replace(cycle("First."), "");
  assert.deepEqual(carry([second], siblings, after), [second - length]);
  assert.deepEqual(carry([first], siblings, after), []);
});

test("restoring a removed cycle moves the next one's state past it", () => {
  const removed = siblings.replace(cycle("First."), "");
  assert.deepEqual(carry([first], removed, siblings), [second]);
});

test("pasting a cycle before a collapsed one leaves the state on the old one", () => {
  const after = siblings.replace(
    cycle("Second."),
    cycle("Pasted.") + cycle("Second."),
  );
  assert.deepEqual(carry([second], siblings, after), [
    second + cycle("Pasted.").length,
  ]);
});

test("an edit in two places keeps the cycles between them", () => {
  const after = `// Note.\n${siblings.replace("}\n", "    return;\n}\n")}`;
  assert.deepEqual(carry([first, second], siblings, after), [
    first + 9,
    second + 9,
  ]);
});

test("of two alike attribute lines across an edit each keeps its own state", () => {
  const twins = `fn run() {\n${cycle("Same.")}${cycle("Same.")}}\n`;
  const later = twins.lastIndexOf("#[kaa::cycle");
  const after = `// Note.\n${twins.replace(/}\n$/, "    return;\n}\n")}`;
  assert.deepEqual(carry([later], twins, after), [later + 9]);
});

test("an edit in two places drops a cycle whose line it removes", () => {
  const after = `// Note.\n${siblings.replace(cycle("First."), "").replace("}\n", "    return;\n}\n")}`;
  assert.deepEqual(carry([first, second], siblings, after), [
    second - length + 9,
  ]);
});
