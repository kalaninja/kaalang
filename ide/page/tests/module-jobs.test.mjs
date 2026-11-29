import assert from "node:assert/strict";
import test from "node:test";

import { runJob } from "../module-jobs.mjs";

const jobs = {
  read: (text) => {
    if (text === "invalid") throw new Error("parse error");
    if (text === "trap") throw new WebAssembly.RuntimeError("unreachable");
    if (text === "overflow") throw new RangeError("stack");
    return text.length;
  },
};
const run = (text) => runJob(jobs, { id: 1, name: "read", args: [text] });

test("a job answers what the bindings return", () => {
  assert.deepEqual(run("ok"), { id: 1, answer: 2 });
});

test("a text the bindings cannot read answers null", () => {
  assert.deepEqual(run("invalid"), { id: 1, answer: null });
});

test("any error but a plain Error ends the worker", () => {
  assert.deepEqual(run("trap"), { id: 1, trapped: true });
  assert.deepEqual(run("overflow"), { id: 1, trapped: true });
});
