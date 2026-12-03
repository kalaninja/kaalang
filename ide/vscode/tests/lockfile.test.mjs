import assert from "node:assert/strict";
import test from "node:test";

import { lockedVersion } from "../out/lockfile.js";

const REGISTRY = '"registry+https://github.com/rust-lang/crates.io-index"';

test("a member's sole kaalang dependency gives that package's version", () => {
  const lock = `version = 4

[[package]]
name = "kaalang"
version = "0.4.2"
source = ${REGISTRY}
checksum = "00"

[[package]]
name = "shop"
version = "0.1.0"
dependencies = [
 "kaalang",
 "serde",
]
`;
  assert.equal(lockedVersion(lock, "shop", "kaalang"), "0.4.2");
});

test("where several kaalang versions are locked, the member's entry names its own", () => {
  const lock = `[[package]]
name = "kaalang"
version = "0.3.1"
source = ${REGISTRY}

[[package]]
name = "kaalang"
version = "0.4.0"
source = ${REGISTRY}

[[package]]
name = "billing"
version = "0.1.0"
dependencies = [
 "kaalang 0.3.1",
]

[[package]]
name = "shop"
version = "0.1.0"
dependencies = [
 "kaalang 0.4.0 (${REGISTRY.slice(1, -1)})",
]
`;
  assert.equal(lockedVersion(lock, "billing", "kaalang"), "0.3.1");
  assert.equal(lockedVersion(lock, "shop", "kaalang"), "0.4.0");
});

test("a path dependency on kaalang gives its own manifest's version", () => {
  const lock = `[[package]]
name = "kaalang"
version = "0.3.0"
dependencies = [
 "kaalang-macros",
]

[[package]]
name = "shop"
version = "0.1.0"
dependencies = [
 "kaalang",
]
`;
  assert.equal(lockedVersion(lock, "shop", "kaalang"), "0.3.0");
});

test("no kaalang dependency, no member entry, or no lockfile content gives none", () => {
  const lock = `[[package]]
name = "kaalang-macros"
version = "0.4.0"
source = ${REGISTRY}

[[package]]
name = "shop"
version = "0.1.0"
dependencies = [
 "kaalang-macros",
]

[[package]]
name = "plain"
version = "0.1.0"
`;
  assert.equal(lockedVersion(lock, "shop", "kaalang"), undefined);
  assert.equal(lockedVersion(lock, "plain", "kaalang"), undefined);
  assert.equal(lockedVersion(lock, "kaalang-macros", "kaalang"), undefined);
  assert.equal(lockedVersion("", "shop", "kaalang"), undefined);
});
