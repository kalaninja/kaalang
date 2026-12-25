import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import test from "node:test";
import { compileFunction } from "node:vm";

const ignore = () => {};
/** An API whose events never fire, unless `api` takes their handlers. */
const events = (api = {}) =>
  new Proxy(api, {
    get: (target, name) =>
      target[name] ??
      (typeof name === "string" && name.startsWith("onDid")
        ? ignore
        : undefined),
  });

const uri = (path) => ({
  scheme: "file",
  path,
  toString: () => `file://${path}`,
});
const editor = (path) => ({
  document: {
    uri: uri(path),
    languageId: "rust",
    version: 1,
    getText: () => path,
    offsetAt: () => 0,
    positionAt: (offset) => offset,
  },
  selection: { active: 0 },
});
const named = (editors) => editors.map((e) => e.document.uri.toString());
const located = { place: {}, cfg: "", roots: [] };

/** Whatever registers an emitter or a lens provider, which `lenses` takes. */
const lensApi = (lenses = {}) => ({
  EventEmitter: class {
    event = ignore;
    fire() {}
  },
  CodeLens: class {
    constructor(range, command) {
      Object.assign(this, { range, command });
    }
  },
  Range: class {
    constructor(start, end) {
      Object.assign(this, { start, end });
    }
  },
  languages: events({
    registerCodeLensProvider: (selector, provider) =>
      Object.assign(lenses, { selector, provider }),
  }),
});

/**
 * The extension showing a diagram of `active` with the folder `/workspace`
 * open, where locating an editor's source waits for `pending(editor)` and the
 * bindings answer `declared` in turn, then that nothing is declared.
 */
async function following(active, ...declared) {
  const commands = new Map(),
    configured = {},
    forgotten = [],
    ownership = new Map(),
    posted = [],
    saved = new Map(),
    shown = [],
    targets = [];
  const handlers = {},
    lenses = {};
  const webview = events({
    asWebviewUri: (uri) => uri,
    onDidReceiveMessage: (handle) => (handlers.receive = handle),
    postMessage(message) {
      posted.push(message);
      if (message.type === "document") {
        assert.equal(message.waitForTarget, true);
        shown.push(message.uri);
      }
      if (message.type === "target") targets.push(message);
    },
  });
  const vscode = {
    ...lensApi(lenses),
    Uri: {
      joinPath: (base, name) => uri(`${base.path}/${name}`),
      parse: (text) => uri(text.replace("file://", "")),
    },
    ViewColumn: { Active: 1 },
    commands: { registerCommand: (name, handle) => commands.set(name, handle) },
    window: events({
      activeTextEditor: active,
      createOutputChannel: () => ({ appendLine: ignore }),
      onDidChangeActiveTextEditor: (handle) => (handlers.changeEditor = handle),
      onDidChangeTextEditorSelection: (handle) =>
        (handlers.changeSelection = handle),
      createWebviewPanel: () =>
        (handlers.panel = events({
          webview,
          visible: true,
          onDidChangeViewState: (handle) => (handlers.viewState = handle),
          onDidDispose: (handle) => (handlers.dispose = handle),
        })),
    }),
    languages: events({
      registerCodeLensProvider: (selector, provider) =>
        Object.assign(lenses, { selector, provider }),
      onDidChangeDiagnostics: (handle) => (handlers.diagnostics = handle),
    }),
    workspace: events({
      isTrusted: true,
      workspaceFolders: [uri("/workspace")],
      getWorkspaceFolder: (uri) =>
        uri.path.startsWith("/workspace/") ? uri : undefined,
      createFileSystemWatcher: () => events(),
      getConfiguration: (section) => ({
        get: (name) => configured[`${section}.${name}`],
      }),
      onDidChangeConfiguration: (handle) => (handlers.configure = handle),
      onDidChangeTextDocument: (handle) => (handlers.changeText = handle),
    }),
  };
  const modules = {
    vscode,
    "node:path": path,
    "./module-sources": {
      declaredRanges: async () => (declared.length ? declared.shift() : []),
      stopModuleWorker: ignore,
    },
    "./references": {
      forgetReferences: (source, report = true) =>
        forgotten.push([source?.toString(), report]),
    },
    "./card-places": { watchModuleSources: ignore },
    "./target": {
      affectsCfg: () => false,
      forgetAnalyzedCfg: ignore,
      watchOutsideManifests: ignore,
      analyzedCfg: async () => "",
      analyzedKaalang: async () => "0.4.1",
      located: (uri) => {
        if (!ownership.has(uri)) ownership.set(uri, Promise.withResolvers());
        return ownership.get(uri).promise;
      },
    },
  };
  const host = {};
  const source = await readFile(
    new URL("../out/extension.js", import.meta.url),
    "utf8",
  );
  compileFunction(source, ["exports", "require"])(
    host,
    (name) => modules[name] ?? {},
  );
  host.activate({
    extensionUri: uri("/extension"),
    subscriptions: [],
    globalState: {
      get: (key, fallback) => (saved.has(key) ? saved.get(key) : fallback),
      update: async (key, value) => void saved.set(key, value),
    },
  });
  commands.get("kaalang.showDiagram")();
  return {
    ...handlers,
    configured,
    lenses,
    show: () => commands.get("kaalang.showDiagram")(),
    pending: (editor) => ownership.get(editor.document.uri),
    forgotten,
    posted,
    shown,
    targets,
  };
}

test("the diagram keeps a pending external Rust editor when its webview takes focus", async () => {
  const external = editor("/outside.rs"),
    pending = editor("/other.rs"),
    local = editor("/workspace/lib.rs");
  const host = await following(external);
  const first = host.pending(external);
  host.changeEditor(undefined);
  first.resolve(located);
  await first.promise;
  assert.deepEqual(host.shown, named([external]));

  host.changeEditor(pending);
  const second = host.pending(pending);
  host.changeEditor(local);
  second.resolve(located);
  await second.promise;
  assert.deepEqual(host.shown, named([external, local]));
});

test("an answer to a page started again since is dropped", async () => {
  const host = await following(editor("/workspace/lib.rs"));
  const asked = host.receive({
    type: "target",
    id: 1,
    uri: "file:///workspace/lib.rs",
  });
  host.receive({ type: "ready" });
  await asked;
  assert.deepEqual(host.targets, []);
});

test("a question for the cfg set is answered with its id and the kaalang version", async () => {
  const local = editor("/workspace/lib.rs");
  const host = await following(local);
  await host.receive({
    type: "target",
    id: 7,
    uri: "file:///workspace/lib.rs",
  });
  assert.deepEqual(host.targets, [
    { type: "target", id: 7, cfg: "", kaalang: "0.4.1" },
  ]);
});

test("a page gets the view it last sent before its first document", async () => {
  const host = await following(editor("/workspace/lib.rs"));
  await host.receive({ type: "ready" });
  assert.deepEqual(
    host.posted.slice(-3).map(({ type, view }) => [type, view]),
    [
      ["view", undefined],
      ["session", undefined],
      ["document", undefined],
    ],
  );
  const view = { zoom: 1.5, later: [true] };
  await host.receive({ type: "view", view });
  await host.receive({ type: "ready" });
  assert.deepEqual(host.posted.at(-3), { type: "view", view });
});

test("a page gets the diagram's settings before its first document and on their change", async () => {
  const host = await following(editor("/workspace/lib.rs"));
  host.configured["kaalang.diagram.style"] = "rails";
  host.configured["kaalang.diagram.theme"] = "dark";
  const settings = { type: "settings", style: "rails", theme: "dark" };
  await host.receive({ type: "ready" });
  assert.deepEqual(
    host.posted.slice(-4).map(({ type }) => type),
    ["settings", "view", "session", "document"],
  );
  assert.deepEqual(host.posted.at(-4), settings);

  host.configured["kaalang.diagram.theme"] = "auto";
  const changed = (section) => ({
    affectsConfiguration: (name) => section.startsWith(name),
  });
  host.configure(changed("editor.fontSize"));
  assert.equal(host.posted.at(-1).type, "document");
  host.configure(changed("kaalang.diagram.theme"));
  assert.deepEqual(host.posted.at(-1), { ...settings, theme: "auto" });
});

test("a page gets the session its panel's page last sent, until the panel closes", async () => {
  const host = await following(editor("/workspace/lib.rs"));
  const session = {
    collapsed: [["file:///workspace/lib.rs", { positions: [3] }]],
  };
  await host.receive({ type: "session", session });
  await host.receive({ type: "ready" });
  assert.deepEqual(host.posted.at(-2), { type: "session", session });
  host.dispose();
  host.show();
  await host.receive({ type: "ready" });
  assert.deepEqual(host.posted.at(-2), { type: "session", session: undefined });
});

test("a lens stands at each `#[kaa]` flow and datatype, none at a plain type", async () => {
  const local = editor("/workspace/lib.rs");
  const host = await following(local, [
    [0, 9, { flow: 0, path: "settle" }],
    [10, 19, { type: "Plain", datatype: false }],
    [20, 29, { type: "Order", datatype: true }],
  ]);
  assert.deepEqual(host.lenses.selector, { language: "rust" });
  const lenses = await host.lenses.provider.provideCodeLenses(local.document);
  assert.deepEqual(
    lenses.map(({ range, command }) => [range.start, command.arguments[1]]),
    [
      [0, 0],
      [20, 20],
    ],
  );
});

test("a Rust file outside the open folders gets no lens, and its place is not looked for", async () => {
  const local = editor("/workspace/lib.rs"),
    external = editor("/outside.rs");
  const host = await following(local, [[0, 9, { flow: 0, path: "settle" }]]);
  const lenses = await host.lenses.provider.provideCodeLenses(
    external.document,
  );
  assert.deepEqual(lenses, []);
  assert.equal(host.pending(external), undefined);
});

test("the lenses stay while the text does not parse", async () => {
  const local = editor("/workspace/lib.rs");
  const host = await following(
    local,
    [[0, 9, { flow: 0, path: "settle" }]],
    null,
  );
  const parsed = await host.lenses.provider.provideCodeLenses(local.document);
  const typing = await host.lenses.provider.provideCodeLenses(local.document);
  assert.equal(parsed.length, 1);
  assert.deepEqual(typing, parsed);
});

test("a hidden diagram gets the document and a change it missed once shown", async () => {
  const local = editor("/workspace/lib.rs");
  const host = await following(local);
  const before = host.posted.length;
  host.panel.visible = false;
  host.changeSelection({ textEditor: local });
  host.diagnostics({ uris: [uri("/workspace/lib.rs")] });
  assert.equal(host.posted.length, before);
  host.panel.visible = true;
  host.viewState({ webviewPanel: host.panel });
  assert.deepEqual(
    host.posted.slice(before).map(({ type }) => type),
    ["changed", "document"],
  );
});

test("an edit of the followed document while hidden is a change the page gets once shown", async () => {
  const local = editor("/workspace/lib.rs");
  const host = await following(local);
  const before = host.posted.length;
  host.panel.visible = false;
  local.document.version += 1;
  host.changeText({ document: local.document, contentChanges: [{}] });
  host.panel.visible = true;
  host.viewState({ webviewPanel: host.panel });
  assert.deepEqual(
    host.posted.slice(before).map(({ type }) => type),
    ["changed", "document"],
  );
});

test("an edit of the followed document forgets the references unreported, another reported", async () => {
  const local = editor("/workspace/lib.rs"),
    other = editor("/workspace/other.rs");
  const host = await following(local);
  host.changeText({ document: local.document, contentChanges: [{}] });
  host.changeText({ document: other.document, contentChanges: [{}] });
  assert.deepEqual(host.forgotten.slice(-2), [
    ["file:///workspace/lib.rs", false],
    ["file:///workspace/other.rs", true],
  ]);
});

test("a cursor move sends no text, an edit and a page started anew get it", async () => {
  const local = editor("/workspace/lib.rs");
  const host = await following(local);
  const texts = () =>
    host.posted
      .filter(({ type }) => type === "document")
      .map((message) => "text" in message);
  host.changeSelection({ textEditor: local });
  host.changeSelection({ textEditor: local });
  local.document.version += 1;
  host.changeSelection({ textEditor: local });
  host.receive({ type: "ready" });
  assert.deepEqual(texts(), [true, false, true, true]);
});

test("an edit in the source leaves a pending external Rust editor to follow", async () => {
  const local = editor("/workspace/lib.rs"),
    external = editor("/outside.rs");
  const host = await following(local);
  host.changeEditor(external);
  const pending = host.pending(external);
  host.changeSelection({ textEditor: local });
  pending.resolve(located);
  await pending.promise;
  assert.deepEqual(host.shown.at(-1), external.document.uri.toString());
});

/**
 * The extension activated with the `target` module's `forget…` functions,
 * where `out` is a build directory, and a watcher's handlers by a part of its
 * pattern.
 */
async function watching(target) {
  const watchers = new Map();
  const modules = {
    vscode: {
      ...lensApi(),
      Uri: { joinPath: ignore },
      commands: { registerCommand: ignore },
      window: events({ createOutputChannel: ignore }),
      workspace: events({
        asRelativePath: ({ fsPath }) =>
          fsPath.replace("/target/workspace/", ""),
        createFileSystemWatcher: (pattern) => {
          const handlers = {};
          watchers.set(pattern, handlers);
          return events({
            onDidCreate: (handle) => (handlers.created = handle),
            onDidDelete: (handle) => (handlers.deleted = handle),
          });
        },
      }),
    },
    "./card-places": { watchModuleSources: ignore },
    "./references": { forgetReferences: ignore },
    "./target": {
      forgetCfg: ignore,
      forgetAnalyzedCfg: ignore,
      forgetTargets: ignore,
      inBuildDirectory: (file) => file.startsWith("/target/workspace/out/"),
      watchOutsideManifests: ignore,
      ...target,
    },
  };
  const host = {};
  const source = await readFile(
    new URL("../out/extension.js", import.meta.url),
    "utf8",
  );
  compileFunction(source, ["exports", "require"])(
    host,
    (name) => modules[name] ?? {},
  );
  host.activate({ subscriptions: [] });
  return (part) => [...watchers].find(([pattern]) => pattern.includes(part))[1];
}

test("a removed target folder reads the targets again, a source or built file does not", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let forgotten = 0;
  const { deleted: removed } = (
    await watching({ forgetCfg: () => ++forgotten })
  )("tests");

  removed({ fsPath: "/target/workspace/tests/api.rs" });
  removed({ fsPath: "/target/workspace/target/debug/examples/api-1f" });
  removed({ fsPath: "/target/workspace/out/debug/examples/api-1f" });
  t.mock.timers.tick(500);
  assert.equal(forgotten, 0);
  removed({ fsPath: "/target/workspace/tests" });
  t.mock.timers.tick(500);
  assert.equal(forgotten, 1);
});

test("a source file a build writes leaves the targets, a workspace one forgets them", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let forgotten = 0;
  const { created, deleted } = (
    await watching({ forgetTargets: () => ++forgotten })
  )("*.rs");

  created({ fsPath: "/target/workspace/target/debug/build/api-1f/out/gen.rs" });
  deleted({ fsPath: "/target/workspace/out/package/api-0.1.0/src/lib.rs" });
  assert.equal(forgotten, 0);
  created({ fsPath: "/target/workspace/tests/api.rs" });
  assert.equal(forgotten, 1);
});
