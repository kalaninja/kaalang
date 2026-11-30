import assert from "node:assert";
import test from "node:test";

import { clampZoom, fitZoom, stepZoom } from "../zoom.js";

test("a zoom that is no number reads as 1", () => {
  for (const value of [NaN, Infinity, -Infinity, undefined, null, "2"]) {
    assert.equal(clampZoom(value), 1);
  }
});

test("a zoom outside the steps' range stops at its ends", () => {
  assert.equal(clampZoom(0), 0.25);
  assert.equal(clampZoom(-3), 0.25);
  assert.equal(clampZoom(9), 4);
  assert.equal(clampZoom(1.13), 1.13);
});

test("a step from between two steps goes to the nearer one on its side", () => {
  assert.equal(stepZoom(1.13, 1), 1.25);
  assert.equal(stepZoom(1.13, -1), 1);
  assert.equal(stepZoom(1, 1), 1.25);
  assert.equal(stepZoom(1, -1), 0.75);
});

test("a step from a zoom shown as a step's percent passes that step", () => {
  assert.equal(stepZoom(0.7509, -1), 0.5);
  assert.equal(stepZoom(0.9987, 1), 1.25);
});

test("a step past either end stays there", () => {
  assert.equal(stepZoom(4, 1), 4);
  assert.equal(stepZoom(0.25, -1), 0.25);
});

test("a fit shrinks a wider diagram and never grows a narrower one", () => {
  assert.equal(fitZoom(500, 1000), 0.5);
  assert.equal(fitZoom(500, 300), 1);
  assert.equal(fitZoom(100, 1000), 0.25);
});
