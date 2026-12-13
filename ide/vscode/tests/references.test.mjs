import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { compileFunction } from "node:vm";
import test from "node:test";

/** The URL of `file`, absolute on this platform. */
const at = (file) => pathToFileURL(path.resolve(file)).href;
const root = at("/project/lib.rs");
const alias = at("/project/names.rs");
const review = at("/project/integration.rs");
const other = at("/project/other.rs");
const author =
  '#[kaa] struct Review { #[kaa::refer(Author, "author")] id: u8 }';
const focus = { uri: root, offset: 7 };

/** Where a file stands: in `module` of crate `app`. */
const place = (module) => ({
  package: "app",
  group: 0,
  crate: "app",
  root: "/project/lib.rs",
  module,
  order: [],
});

/**
 * The built host with isolated editor, Cargo and language server answers:
 * `texts` holds each file, `references` the files the editor finds the focus
 * in. The workspace's module tree holds every file that may refer to it, and
 * only `Author` in `review` names the focus.
 */
async function host(texts, analyzedPath = (file) => file) {
  const state = { references: [root], queries: 0, parses: 0, version: 1 };
  const uri = (key) => ({
    toString: () => key,
    scheme: "file",
    fsPath: new URL(key).pathname,
  });
  const modules = {
    vscode: {
      Uri: { parse: uri },
      workspace: { getWorkspaceFolder: () => ({}) },
      commands: {
        executeCommand: async () =>
          (state.during?.(), state.references).map((key) => ({
            uri: uri(key),
            range: {
              start: { line: 0, character: texts.get(key).indexOf("Focus") },
            },
          })),
      },
    },
    "./target": {
      analyzedPath,
      located: async (file) => ({
        cfg: `cfg of ${file.toString()}`,
        place: place(new URL(file.toString()).pathname),
        roots: [],
      }),
    },
    "./documents": {
      openDocument: async (key) => ({
        uri: uri(key),
        get version() {
          return state.version;
        },
        getText: () => texts.get(key),
        positionAt: (offset) => ({ line: 0, character: offset }),
      }),
      documentText: async (uri) => texts.get(uri.toString()),
    },
    "./card-places": {
      forgetModules: () => {},
      editorTree: async () => ({
        referring: [review, other]
          .filter((key) => texts.has(key))
          .map((key) => fileURLToPath(key)),
      }),
    },
    "./module-sources": {
      relationshipTargets: async (text) => (
        ++state.parses,
        state.unreadable ? null : [text.indexOf("Author")]
      ),
    },
    "./analyzer": {
      analyzerClient: () => ({}),
      locations: async (_client, uri) => {
        ++state.queries;
        return uri.endsWith("/integration.rs")
          ? [{ uri: root, position: { line: 0, character: 7 } }]
          : [];
      },
    },
  };
  const file = new URL("../out/references.js", import.meta.url);
  const require = createRequire(file);
  const exports = {};
  compileFunction(await readFile(file, "utf8"), ["exports", "require"], {
    filename: fileURLToPath(file),
  })(exports, (name) => modules[name] ?? require(name));
  return { ...exports, state, texts };
}

const referring = ({ referringFiles, texts }) =>
  referringFiles(root, focus.offset, texts.get(root), () => {});

test("a reference search without a renaming use asks no definition", async () => {
  const texts = new Map([
    [root, "struct Focus; fn wide(id: u8) -> u32 { id as u32 }"],
    [review, author],
  ]);
  const loaded = await host(texts);
  const answer = await referring(loaded);
  assert.deepEqual(answer.files, []);
  assert.deepEqual(answer.focus, { place: place(new URL(root).pathname) });
  assert.equal(loaded.state.queries, 0);
});

test("a renaming use brings in each file whose target's definition is the focus, once, with its place", async () => {
  const texts = new Map([
    [root, "struct Focus;"],
    [alias, "pub use crate::Focus as Author;"],
    [review, author],
    [other, author.replace("Review", "Other")],
  ]);
  const loaded = await host(texts);
  loaded.state.references = [root, alias];
  const { files } = await referring(loaded);
  assert.deepEqual(files, [
    {
      uri: review,
      text: author,
      cfg: `cfg of ${review}`,
      offsets: [author.indexOf("Author")],
      place: place(new URL(review).pathname),
    },
  ]);
  // A second search in the same source revision asks again only what had no answer.
  const asked = loaded.state.queries;
  await referring(loaded);
  assert.equal(loaded.state.queries, asked + 1);
});

test("a renaming use is found across comments, nested ones included", async () => {
  const texts = new Map([
    [root, "struct Focus;"],
    [
      alias,
      "pub use crate::Focus /* a /* nested */ note */ as // why\n Author;",
    ],
    [review, author],
  ]);
  const loaded = await host(texts);
  loaded.state.references = [root, alias];
  const { files } = await referring(loaded);
  assert.deepEqual(
    files.map(({ uri }) => uri),
    [review],
  );
});

test("a qualified path that casts the focus to a trait asks no definition", async () => {
  const texts = new Map([
    [root, "struct Focus;"],
    [alias, "type Name = <Focus as Named>::Name;"],
    [review, author],
  ]);
  const loaded = await host(texts);
  loaded.state.references = [root, alias];
  const { files } = await referring(loaded);
  assert.deepEqual(files, []);
  assert.equal(loaded.state.queries, 0);
});

test("a file the module tree names goes by the path rust-analyzer knows", async () => {
  const opened = at("/opened/integration.rs");
  const texts = new Map([
    [root, "struct Focus;"],
    [alias, "pub use crate::Focus as Author;"],
    [review, author],
    [opened, author],
  ]);
  const loaded = await host(texts, (file) =>
    file.replace(path.join("/project/"), path.join("/opened/")),
  );
  loaded.state.references = [root, alias];
  const { files } = await referring(loaded);
  assert.deepEqual(
    files.map(({ uri }) => uri),
    [opened],
  );
});

test("a source change asks the definitions again", async () => {
  const texts = new Map([
    [root, "struct Focus;"],
    [alias, "pub use crate::Focus as Author;"],
    [review, author],
  ]);
  const loaded = await host(texts);
  loaded.state.references = [root, alias];
  await referring(loaded);
  loaded.forgetReferences();
  await referring(loaded);
  assert.equal(loaded.state.queries, 2);
});

test("a search for a text the document no longer holds is left unanswered", async () => {
  const texts = new Map([
    [root, "struct Focus;"],
    [review, author],
  ]);
  const { referringFiles } = await host(texts);
  const answer = await referringFiles(
    root,
    focus.offset,
    "struct Other;",
    () => {},
  );
  assert.equal(answer, undefined);
});

test("an edit during a search that changes the text leaves it unanswered", async () => {
  const texts = new Map([
    [root, "struct Focus;"],
    [review, author],
  ]);
  const loaded = await host(texts);
  loaded.state.during = () => texts.set(root, "struct Focus; struct Other;");
  assert.equal(
    await loaded.referringFiles(root, focus.offset, "struct Focus;", () => {}),
    undefined,
  );
});

test("an edit during a search that leaves the text as it was keeps the answer", async () => {
  const texts = new Map([
    [root, "struct Focus;"],
    [review, author],
  ]);
  const loaded = await host(texts);
  loaded.state.during = () => {
    loaded.state.version += 1;
    loaded.forgetReferences(root, false);
  };
  assert.notEqual(await referring(loaded), undefined);
});

test("a change the page hears of during a search leaves it unanswered", async () => {
  const texts = new Map([
    [root, "struct Focus;"],
    [review, author],
  ]);
  const loaded = await host(texts);
  loaded.state.during = () => loaded.forgetReferences(review);
  assert.equal(await referring(loaded), undefined);
});

test("a search parses a referring file's targets again only after it changes", async () => {
  const texts = new Map([
    [root, "struct Focus;"],
    [alias, "pub use crate::Focus as Author;"],
    [review, author],
  ]);
  const loaded = await host(texts);
  loaded.state.references = [root, alias];
  await referring(loaded);
  await referring(loaded);
  const unchanged = loaded.state.parses;
  texts.set(review, `${author}\n`);
  await referring(loaded);
  assert.deepEqual([unchanged, loaded.state.parses], [1, 2]);
});

test("a file whose targets could not be read is read again", async () => {
  const texts = new Map([
    [root, "struct Focus;"],
    [alias, "pub use crate::Focus as Author;"],
    [review, author],
  ]);
  const loaded = await host(texts);
  loaded.state.references = [root, alias];
  loaded.state.unreadable = true;
  await referring(loaded);
  loaded.state.unreadable = false;
  await referring(loaded);
  assert.equal(loaded.state.parses, 2);
});
