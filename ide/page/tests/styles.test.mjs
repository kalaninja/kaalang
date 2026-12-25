import assert from "node:assert";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";

import { STYLES, isDark, knownStyle } from "../styles.js";

test("a setting that names no style gives the default one", () => {
  assert.equal(knownStyle("blueprint"), "blueprint");
  for (const value of [undefined, null, 3, "neon", "toString"]) {
    assert.equal(knownStyle(value), "cards");
  }
});

test("VS Code's settings offer every style, the default first", () => {
  const manifest = path.join(import.meta.dirname, "../../vscode/package.json");
  const { contributes } = JSON.parse(fs.readFileSync(manifest, "utf8"));
  const style = contributes.configuration.properties["kaalang.diagram.style"];
  assert.deepEqual(style.enum, STYLES);
  assert.equal(style.default, STYLES[0]);
});

test("a background is dark or light by its luminance", () => {
  assert.ok(isDark("rgb(31, 31, 31)"));
  assert.ok(isDark("rgb(0, 43, 54)"));
  assert.ok(!isDark("rgb(253, 246, 227)"));
  assert.ok(!isDark("rgba(255, 255, 255, 1)"));
});
