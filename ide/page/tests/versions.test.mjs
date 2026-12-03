import assert from "node:assert";
import test from "node:test";

import { unsupported } from "../versions.js";

test("code on the drawn major and minor draws, whatever its patch", () => {
  assert.equal(unsupported("0.4.0", "0.4.0"), null);
  assert.equal(unsupported("0.4.7", "0.4.0"), null);
  assert.equal(unsupported("0.4.0-alpha.1", "0.4.2"), null);
});

test("from 1.0 on, code on the drawn major draws", () => {
  assert.equal(unsupported("1.3.0", "1.0.0"), null);
  assert.equal(unsupported("1.0.0", "1.3.0"), null);
});

test("code on a newer release asks for a newer plugin", () => {
  for (const used of ["0.5.0", "1.0.0"]) {
    assert.equal(
      unsupported(used, "0.4.2"),
      `This code uses kaalang ${used}, but this plugin supports kaalang 0.4. Check for a newer version of the plugin.`,
    );
  }
  assert.match(unsupported("2.0.0", "1.3.0"), /supports kaalang 1\.3\. Check/);
});

test("code on an older release points to an earlier plugin", () => {
  for (const used of ["0.3.9", "0.0.1"]) {
    assert.equal(
      unsupported(used, "0.4.2"),
      `This code uses kaalang ${used}, but this plugin supports kaalang 0.4. An earlier version of the plugin may support it.`,
    );
  }
  assert.match(
    unsupported("0.9.0", "1.0.0"),
    /supports kaalang 1\.0\. An earlier/,
  );
});

test("an unknown version draws", () => {
  assert.equal(unsupported(null, "0.4.0"), null);
  assert.equal(unsupported("", "0.4.0"), null);
  assert.equal(unsupported("main", "0.4.0"), null);
});
