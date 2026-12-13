import assert from "node:assert/strict";
import { EventEmitter, once } from "node:events";
import {
  mkdir,
  mkdtemp,
  readFile,
  realpath,
  rename,
  rm,
  stat,
  symlink,
  writeFile,
} from "node:fs/promises";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { compileFunction } from "node:vm";
import { fileStamp } from "../out/cache.js";
import { forgetFound, treeHost } from "../out/module-sources.js";

const uri = (fsPath) => ({ scheme: "file", fsPath });

async function editor(t) {
  const directory = await realpath(
    await mkdtemp(path.join(os.tmpdir(), "kaalang-module-watches-")),
  );
  t.after(() => rm(directory, { recursive: true, force: true }));
  const watchers = new Set();
  const vscode = {
    Uri: { file: uri },
    RelativePattern: class {
      constructor(baseUri, pattern) {
        this.baseUri = baseUri;
        this.pattern = pattern;
      }
    },
    workspace: {
      workspaceFolders: [{ uri: uri(path.join(directory, "workspace")) }],
      getWorkspaceFolder: ({ fsPath }) =>
        vscode.workspace.workspaceFolders.find(({ uri }) => {
          const root = path.resolve(uri.fsPath);
          return fsPath === root || fsPath.startsWith(root + path.sep);
        }),
      createFileSystemWatcher(glob, ...ignored) {
        const events = new EventEmitter();
        const watcher = { glob, ignored, events };
        watchers.add(watcher);
        const on = (kind) => (listener) => {
          events.on(kind, listener);
          return { dispose: () => events.off(kind, listener) };
        };
        return {
          onDidCreate: on("create"),
          onDidChange: on("change"),
          onDidDelete: on("delete"),
          dispose: () => watchers.delete(watcher),
        };
      },
    },
  };
  async function load(name) {
    const file = new URL("../out/" + name + ".js", import.meta.url);
    const require = createRequire(file);
    const host = {};
    compileFunction(await readFile(file, "utf8"), ["exports", "require"], {
      filename: fileURLToPath(file),
    })(host, (key) => (key === "vscode" ? vscode : require(key)));
    return host;
  }
  /** The watches install once their directories resolve. */
  async function installed() {
    for (let turn = 0; turn < 1000 && !watchers.size; turn++)
      await new Promise((resolve) => setTimeout(resolve, 1));
  }
  /** What VS Code reports of `file`: a glob string hears the workspace folders, a pattern its directory. */
  async function report(kind, file) {
    await installed();
    const under = (root) => file === root || file.startsWith(root + path.sep);
    const hears = ({ glob }) =>
      typeof glob === "string"
        ? vscode.workspace.workspaceFolders.some(({ uri }) =>
            under(path.resolve(uri.fsPath)),
          )
        : under(glob.baseUri.fsPath);
    const index = ["create", "change", "delete"].indexOf(kind);
    for (const watcher of [...watchers])
      if (hears(watcher) && !watcher.ignored[index])
        watcher.events.emit(kind, uri(file));
  }
  return {
    directory,
    installed,
    vscode,
    watchers,
    report,
    moduleWatches: (await load("module-watches")).moduleWatches,
  };
}

test(
  "module watches follow non-Rust files and missing paths",
  { timeout: 8000 },
  async (t) => {
    const { directory, moduleWatches, report } = await editor(t);
    const inside = path.join(directory, "workspace");
    await mkdir(inside);
    const root = path.join(inside, "lib.rs"),
      custom = path.join(inside, "page.in"),
      future = path.join(inside, "nested", "mod.rs");
    const updates = new EventEmitter();
    const extra = moduleWatches((file) => updates.emit(file));
    t.after(() => extra.clear());
    const roots = [];
    const files = [root, custom, future];
    const update = () => extra.update(roots, new Set(files), new Map());
    async function expect(paths, change) {
      const observed = Promise.all(paths.map((file) => once(updates, file)));
      await change();
      await observed;
    }
    await Promise.all(
      [root, custom].map((file) => writeFile(file, "original")),
    );
    update();
    await expect([root, custom], async () => {
      await report("change", root);
      await report("change", custom);
    });
    await expect([future], async () => {
      await mkdir(path.dirname(future));
      await report("create", path.dirname(future));
    });
    update();
    await expect([future], async () => {
      await writeFile(future, "created");
      await report("create", future);
    });
    extra.update(roots, new Set([root]), new Map());
    let removed = false;
    updates.on(custom, () => {
      removed = true;
    });
    await report("change", custom);
    await expect([root], () => report("change", root));
    assert.equal(removed, false);
  },
);

test(
  "renaming a directory inside a workspace folder refreshes the module files under it",
  { timeout: 8000 },
  async (t) => {
    const { directory, moduleWatches, report } = await editor(t);
    const src = path.join(directory, "workspace", "src");
    const money = path.join(src, "catalog", "money.rs");
    await mkdir(path.dirname(money), { recursive: true });
    await writeFile(money, "pub struct Money;");
    const updates = new EventEmitter();
    const watch = moduleWatches((file) => updates.emit(file));
    t.after(() => watch.clear());
    watch.update([], new Set([money]), new Map());
    const moved = once(updates, money);
    await rename(src, src + "-moved");
    await report("delete", src);
    await moved;
  },
);

test(
  "renaming a module directory in a workspace folder opened through a symlink refreshes the files under it",
  { timeout: 8000 },
  async (t) => {
    const { directory, moduleWatches, report, vscode } = await editor(t);
    const workspace = path.join(directory, "workspace"),
      opened = path.join(directory, "opened");
    const page = path.join(workspace, "src", "page.in");
    await mkdir(path.dirname(page), { recursive: true });
    await writeFile(page, "struct Page;");
    // A junction needs no permission on Windows; elsewhere this is a plain symlink.
    await symlink(workspace, opened, "junction");
    vscode.workspace.workspaceFolders = [{ uri: uri(opened) }];
    const updates = new EventEmitter();
    const watch = moduleWatches((file) => updates.emit(file));
    t.after(() => watch.clear());
    watch.update([], new Set([page]), new Map());
    const moved = once(updates, page);
    await rename(path.dirname(page), path.dirname(page) + "-moved");
    // VS Code reports a workspace folder's entries in the spelling it was opened by.
    await report("delete", path.join(opened, "src"));
    await moved;
  },
);

test(
  "deleting the workspace folder refreshes the module files in it",
  { timeout: 8000 },
  async (t) => {
    const { directory, installed, moduleWatches, report } = await editor(t);
    const workspace = path.join(directory, "workspace");
    const lib = path.join(workspace, "src", "lib.rs");
    await mkdir(path.dirname(lib), { recursive: true });
    await writeFile(lib, "pub struct Lib;");
    const updates = new EventEmitter();
    const watch = moduleWatches((file) => updates.emit(file));
    t.after(() => watch.clear());
    watch.update([], new Set([lib]), new Map());
    await installed();
    const deleted = once(updates, lib);
    await rm(workspace, { recursive: true });
    // VS Code reports a deleted folder without what it held.
    await report("delete", workspace);
    await deleted;
  },
);

test(
  "a workspace folder spelled with a trailing separator reports the module files in it",
  { timeout: 8000 },
  async (t) => {
    const { directory, moduleWatches, report, vscode } = await editor(t);
    const workspace = path.join(directory, "workspace");
    const page = path.join(workspace, "page.in");
    await mkdir(workspace);
    await writeFile(page, "struct Page;");
    vscode.workspace.workspaceFolders = [{ uri: uri(workspace + path.sep) }];
    const updates = new EventEmitter();
    const watch = moduleWatches((file) => updates.emit(file));
    t.after(() => watch.clear());
    watch.update([], new Set([page]), new Map());
    const changed = once(updates, page);
    // VS Code reports a folder's entries without the separator it was opened with.
    await report("change", page);
    await changed;
  },
);

test(
  "a module file of a member package outside the workspace folders refreshes through the package's watch",
  { timeout: 8000 },
  async (t) => {
    const { directory, moduleWatches, report } = await editor(t);
    const billing = path.join(directory, "billing");
    const lib = path.join(billing, "src", "lib.rs");
    await mkdir(path.dirname(lib), { recursive: true });
    await writeFile(lib, "pub struct Invoice;");
    const updates = new EventEmitter();
    const watch = moduleWatches((file) => updates.emit(file));
    t.after(() => watch.clear());
    const roots = [{ root: lib, manifest: path.join(billing, "Cargo.toml") }];
    watch.update(roots, new Set([lib]), new Map());
    const changed = once(updates, lib);
    await report("change", lib);
    await changed;
  },
);

test("an edit in a workspace folder that a member package holds is reported once", async (t) => {
  const { directory, installed, moduleWatches, report, watchers } =
    await editor(t);
  const lib = path.join(directory, "workspace", "src", "lib.rs");
  await mkdir(path.dirname(lib), { recursive: true });
  await writeFile(lib, "pub struct Lib;");
  let changes = 0;
  const watch = moduleWatches(() => ++changes);
  t.after(() => watch.clear());
  // The package's root is above the folder, so it is watched as well.
  const roots = [{ root: lib, manifest: path.join(directory, "Cargo.toml") }];
  watch.update(roots, new Set([lib]), new Map());
  await installed();
  assert.equal(watchers.size, 2);
  await report("change", lib);
  assert.equal(changes, 1);
});

test("an edit in a member package inside another one outside the workspace folders is reported once", async (t) => {
  const { directory, installed, moduleWatches, report, watchers } =
    await editor(t);
  const outer = path.join(directory, "outer"),
    inner = path.join(outer, "crates", "inner");
  const lib = path.join(inner, "src", "lib.rs");
  await mkdir(path.dirname(lib), { recursive: true });
  await writeFile(lib, "pub struct Lib;");
  let changes = 0;
  const watch = moduleWatches(() => ++changes);
  t.after(() => watch.clear());
  // Cargo lists the inner package first when its name sorts first.
  const roots = [
    { root: lib, manifest: path.join(inner, "Cargo.toml") },
    { root: lib, manifest: path.join(outer, "Cargo.toml") },
  ];
  watch.update(roots, new Set([lib]), new Map());
  await installed();
  await report("change", lib);
  assert.equal(changes, 1);
  assert.deepEqual(
    [...watchers].map(({ glob }) => glob.baseUri.fsPath),
    [outer],
  );
});

test("module watches ask VS Code only for the member packages outside the workspace folders, as rust-analyzer does", async (t) => {
  const { directory, moduleWatches, report, watchers } = await editor(t);
  const workspace = path.join(directory, "workspace"),
    billing = path.join(directory, "billing");
  const money = path.join(workspace, "src", "catalog", "money.rs"),
    invoice = path.join(billing, "src", "lib.rs"),
    outside = path.join(directory, "elsewhere", "types.rs");
  await Promise.all(
    [money, invoice, outside].map((file) =>
      mkdir(path.dirname(file), { recursive: true }),
    ),
  );
  await Promise.all(
    [money, invoice, outside].map((file) =>
      writeFile(file, "pub struct Money;"),
    ),
  );
  const watch = moduleWatches(() => {});
  t.after(() => watch.clear());
  const roots = [
    { root: money, manifest: path.join(workspace, "Cargo.toml") },
    { root: invoice, manifest: path.join(billing, "Cargo.toml") },
  ];
  watch.update(roots, new Set([money, invoice, outside]), new Map());
  await report("change", money);
  // A glob string only listens to VS Code's watches of the workspace folders.
  assert.deepEqual(
    [...watchers].map(({ glob }) =>
      typeof glob === "string" ? glob : [glob.baseUri.fsPath, glob.pattern],
    ),
    ["**", [billing, "**"]],
  );
});

test(
  "a workspace's watches move to its new roots when a cfg set changes",
  { timeout: 8000 },
  async (t) => {
    const { directory, moduleWatches, report } = await editor(t);
    const first = path.join(directory, "workspace", "first.rs"),
      second = path.join(directory, "workspace", "second.rs");
    await mkdir(path.dirname(first));
    await Promise.all(
      [first, second].map((file) => writeFile(file, "original")),
    );
    const updates = new EventEmitter();
    const watch = moduleWatches((file) => updates.emit(file));
    t.after(() => watch.clear());
    const roots = (cfg) => [
      {
        root: first,
        manifest: path.join(directory, "workspace", "Cargo.toml"),
        cfg,
      },
    ];
    watch.update(roots(""), new Set([first]), new Map());
    watch.update(roots("test"), new Set([second]), new Map());
    let stale = false;
    updates.on(first, () => {
      stale = true;
    });
    const changed = once(updates, second);
    await report("change", first);
    await report("change", second);
    await changed;
    assert.equal(stale, false);
  },
);

test("a write during registration of a module watch refreshes exactly that file", async (t) => {
  const { directory, moduleWatches } = await editor(t);
  const external = path.join(directory, "workspace", "external.rs"),
    still = path.join(directory, "workspace", "unchanged.rs");
  await mkdir(path.dirname(external));
  await Promise.all(
    [external, still].map((file) => writeFile(file, "pub struct Old;")),
  );
  let notify;
  const changed = new Promise((resolve) => {
    notify = resolve;
  });
  const watch = moduleWatches((file) => notify(file));
  t.after(() => watch.clear());
  const stamps = new Map(
    await Promise.all(
      [external, still].map(async (file) => [
        file,
        fileStamp(await stat(file)),
      ]),
    ),
  );
  await writeFile(external, "pub struct Replaced;");
  watch.update([], new Set([external, still]), stamps);
  assert.equal(
    await Promise.race([
      changed,
      new Promise((_, reject) => {
        const timer = setTimeout(
          () => reject(new Error("module watch missed its initial change")),
          3000,
        );
        timer.unref();
      }),
    ]),
    external,
  );
});

test(
  "retargeting a directory link refreshes the cached module through dot segments",
  { timeout: 8000 },
  async (t) => {
    const { directory, moduleWatches, report } = await editor(t);
    const src = path.join(directory, "workspace", "src");
    const generated = path.join(directory, "workspace", "build");
    const current = path.join(generated, "current");
    const main = path.join(src, "lib.rs");
    const first = path.join(generated, "v1", "model.in");
    const second = path.join(generated, "v2", "model.in");
    await Promise.all(
      [src, path.dirname(first), path.dirname(second)].map((p) =>
        mkdir(p, { recursive: true }),
      ),
    );
    const modulePath = "../build/current/model.in";
    const source = `#[path="${modulePath}"] mod model;`;
    await Promise.all([
      writeFile(main, source),
      writeFile(first, "struct First;"),
      writeFile(second, "struct Second;"),
    ]);
    // A junction needs no permission on Windows; elsewhere this is a plain symlink.
    await symlink(path.dirname(first), current, "junction");
    await symlink(path.dirname(second), current + "-next", "junction");
    const found = new Map();
    const consulted = new Map();
    const host = treeHost(found, new Map(), consulted);
    // As the bindings join the module's path beside `lib.rs`.
    const model = [src, ...modulePath.split("/")].join(path.sep);
    assert.equal(host.canonical(model), await realpath(first));
    const events = new EventEmitter();
    const watch = moduleWatches((file) => {
      forgetFound(found, file);
      events.emit("changed");
    });
    t.after(() => watch.clear());
    watch.update([], new Set(consulted.keys()), new Map());
    const changed = once(events, "changed");
    if (process.platform === "win32") await rm(current);
    await rename(current + "-next", current);
    // VS Code merges a deletion and a creation of one path into a change.
    await report("change", current);
    await changed;
    assert.equal(host.canonical(model), await realpath(second));
  },
);
