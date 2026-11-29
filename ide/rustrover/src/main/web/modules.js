// Walks the module trees and reads relationship targets for the host, as
// `ide/vscode/src/module-sources.ts` does in Node. The walk asks the file
// system synchronously, so it reads through the host's `/fs/` resources.

import { runJob } from "./page/module-jobs.mjs";
import * as glue from "./wasm/kaalang_js.js";

const ready = WebAssembly.compileStreaming(
  fetch("/wasm/kaalang_js_bg.wasm"),
).then((module) => glue.initSync({ module }));

/**
 * The real path of each path, or `undefined` for none, kept until the host
 * reports a file created, deleted, or moved: an edit changes no real path.
 */
const canonical = new Map();

function ask(what, query) {
  const request = new XMLHttpRequest();
  request.open("GET", `/fs/${what}?${new URLSearchParams(query)}`, false);
  request.send();
  return request.status === 200 ? request.responseText : undefined;
}

const host = {
  canonical(path) {
    if (!canonical.has(path)) canonical.set(path, ask("canonical", { path }));
    return canonical.get(path);
  },
  read(path) {
    const text = ask("read", { path });
    if (text === undefined) throw new Error(`cannot read ${path}`);
    return text;
  },
};

const jobs = {
  moduleTree: (roots) => glue.moduleTree(roots, host),
  relationshipTargets: (text, cfg) => glue.relationshipTargets(text, cfg),
  forget(path) {
    if (path === null) canonical.clear();
    glue.forgetModules(path ?? undefined);
    return null;
  },
};

// Bindings that fail to load end the worker, which answers every job `null`.
self.onmessage = async ({ data }) => {
  const done = await ready.then(
    () => runJob(jobs, data),
    () => ({ id: data.id, trapped: true }),
  );
  self.postMessage(done);
  if (done.trapped) self.close();
};
