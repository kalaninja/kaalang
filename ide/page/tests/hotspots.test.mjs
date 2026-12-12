import assert from "node:assert";
import test from "node:test";

import {
  carryingAt,
  flowLinks,
  innermost,
  request,
  typeParts,
  wires,
} from "../hotspots.js";

/** A cycle boundary around a node and a wire name in its body. */
const boundary = {
  kind: "cycle",
  collapsed: false,
  left: 0,
  top: 0,
  right: 400,
  bottom: 300,
  start: 0,
  end: 90,
};
const node = {
  kind: "call",
  left: 40,
  top: 40,
  right: 200,
  bottom: 100,
  start: 10,
  end: 40,
  calleeStart: 30,
  calleeEnd: 33,
};
const wire = {
  kind: "wire",
  left: 120,
  top: 120,
  right: 160,
  bottom: 134,
  start: 50,
  end: 55,
  captures: [70],
};
/**
 * Two connections sharing a rail inside the cycle, below the node, along
 * y = 200; a third along y = 220, near enough that their strips overlap; and
 * the merge where the first two meet the third.
 */
const left = {
  kind: "connection",
  left: 28,
  top: 188,
  right: 212,
  bottom: 212,
  ribbon: [0, 1],
};
const right = {
  kind: "connection",
  left: 108,
  top: 188,
  right: 312,
  bottom: 212,
  ribbon: [2, 3],
};
const below = {
  kind: "connection",
  left: 28,
  top: 208,
  right: 212,
  bottom: 232,
  ribbon: [3],
};
const merge = {
  kind: "merge",
  left: 188,
  top: 188,
  right: 212,
  bottom: 212,
  ribbon: [1],
};
const hotspots = [boundary, node, wire, left, right, below, merge];
/** The diagram's wires, which ribbons list by position. */
const listed = [
  { name: "total", start: 60, end: 65 },
  { name: "count", start: 20, end: 25 },
  { name: "total", start: 70, end: 75 },
  { name: "rest", start: 80, end: 84 },
];

test("a click on a node inside a cycle takes the node", () => {
  assert.equal(innermost(hotspots, 100, 70), node);
});

test("a click on a wire name inside a cycle takes the wire name", () => {
  assert.equal(innermost(hotspots, 140, 127), wire);
});

test("a click inside a cycle off its body takes the cycle", () => {
  assert.equal(innermost(hotspots, 300, 250), boundary);
});

test("a click outside every hotspot takes nothing", () => {
  assert.equal(innermost(hotspots, 500, 10), null);
});

test("a navigating click on a connection inside a cycle takes the cycle", () => {
  assert.equal(innermost(hotspots, 60, 200), boundary);
});

test("a click on a connection lists its ribbon, in text order", () => {
  assert.deepEqual(
    wires(carryingAt(hotspots, 60, 200), listed).map((wire) => wire.name),
    ["count", "total"],
  );
});

test("a click on a shared rail lists each wire there once, with its first binding", () => {
  assert.deepEqual(wires(carryingAt(hotspots, 150, 200), listed), [
    { name: "count", start: 20, end: 25 },
    { name: "total", start: 60, end: 65 },
    { name: "rest", start: 80, end: 84 },
  ]);
});

test("a click between two connections lists the nearer one's ribbon", () => {
  assert.deepEqual(carryingAt(hotspots, 60, 209), [left]);
  assert.deepEqual(carryingAt(hotspots, 60, 211), [below]);
});

test("a click by a corner lists the connection whose segment runs nearest", () => {
  // `down` turns into `across` at (100, 100); `under` runs 20 below `across`.
  const down = {
    kind: "connection",
    left: 88,
    top: 38,
    right: 112,
    bottom: 112,
    ribbon: [0],
  };
  const across = {
    kind: "connection",
    left: 88,
    top: 88,
    right: 212,
    bottom: 112,
    ribbon: [0],
  };
  const under = {
    kind: "connection",
    left: 38,
    top: 108,
    right: 212,
    bottom: 132,
    ribbon: [1],
  };
  assert.deepEqual(carryingAt([down, across, under], 100, 111), [under]);
  assert.deepEqual(carryingAt([down, across, under], 101, 109), [down, across]);
});

test("a click near a merge lists the merge's ribbon, not its connections'", () => {
  assert.deepEqual(carryingAt(hotspots, 195, 205), [merge]);
});

test("a navigating click on a merge takes the cycle around it", () => {
  assert.equal(innermost(hotspots, 200, 200), boundary);
});

test("a click off every connection lists nothing", () => {
  assert.deepEqual(carryingAt(hotspots, 100, 70), []);
});

test("a call asks for its callee's definition", () => {
  assert.deepEqual(request(node, ["a.rs"]), {
    type: "definition",
    uri: "a.rs",
    offset: 30,
  });
});

test("a wire name asks for its value's type, with where blocks capture it", () => {
  assert.deepEqual(request(wire, ["a.rs"]), {
    type: "typeDefinition",
    uri: "a.rs",
    offset: 50,
    captures: [70],
  });
});

test("a cycle or any other node asks to reveal its code", () => {
  assert.deepEqual(request(boundary, ["a.rs"]), {
    type: "reveal",
    uri: "a.rs",
    start: 0,
    end: 90,
  });
});

test("a path in a card or a target asks for its definition", () => {
  for (const kind of ["path", "target"]) {
    const spot = {
      kind,
      left: 0,
      top: 0,
      right: 9,
      bottom: 9,
      source: 0,
      start: 7,
      end: 10,
    };
    assert.deepEqual(request(spot, ["a.rs"]), {
      type: "definition",
      uri: "a.rs",
      offset: 7,
    });
  }
});

test("a hotspot from another file names its drawn text", () => {
  const header = {
    kind: "header",
    left: 0,
    top: 0,
    right: 9,
    bottom: 9,
    source: 1,
    start: 4,
    end: 10,
  };
  assert.deepEqual(request(header, ["a.rs", "b.rs"], ["focus", "snapshot"]), {
    type: "reveal",
    start: 4,
    end: 10,
    uri: "b.rs",
    text: "snapshot",
  });
});

test("a type's text names each capitalized type once, a path by its last segment", () => {
  assert.deepStrictEqual(typeParts("&'a mut Vec<crate::catalog::Line>"), [
    { text: "&'a mut " },
    { text: "Vec", name: "Vec" },
    { text: "<" },
    { text: "crate::catalog::Line", name: "Line" },
    { text: ">" },
  ]);
  assert.deepStrictEqual(typeParts("(u32, [Option<Self>; 2])"), [
    { text: "(u32, [" },
    { text: "Option", name: "Option" },
    { text: "<" },
    { text: "Self", name: "Self" },
    { text: ">; 2])" },
  ]);
  assert.deepStrictEqual(typeParts("u8"), [{ text: "u8" }]);
});

test("a flow's parameter panel links only the capitalized types it names", () => {
  const text = "fn f(a: u8, b: &Order, c: Option<r#Hold>, d: T)";
  const path = (name) => {
    const start = text.indexOf(name);
    return { kind: "path", start, end: start + name.length };
  };
  const node = { kind: "node", start: 0, end: 2 };
  const linked = flowLinks(
    [
      node,
      path("u8"),
      path("Order"),
      path("Option"),
      path("r#Hold"),
      path("T"),
    ],
    text,
  ).map((hotspot) => text.slice(hotspot.start, hotspot.end));
  assert.deepStrictEqual(linked, ["fn", "Order", "Option", "r#Hold", "T"]);
});
