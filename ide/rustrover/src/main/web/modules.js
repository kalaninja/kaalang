// Walks the module trees and reads relationship targets for the host, as
// `ide/vscode/src/module-sources.ts` does in Node. The walk asks the file
// system synchronously, so it reads through the host's `/fs/` resources.

import * as glue from "./wasm/kaalang_js.js";

const ready = WebAssembly.compileStreaming(
  fetch("/wasm/kaalang_js_bg.wasm"),
).then((module) => glue.initSync({ module }));

/** What each path holds, kept until the host reports a change. */
const canonical = new Map();

function ask(what, query) {
  const request = new XMLHttpRequest();
  request.open("GET", `/fs/${what}?${new URLSearchParams(query)}`, false);
  request.send();
  return request.status === 200 ? request.responseText : undefined;
}

const host = {
  join: (parent, parts) =>
    ask("join", { parent, parts: JSON.stringify(parts) }),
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
    canonical.clear();
    glue.forgetModules(path ?? undefined);
    return null;
  },
};

self.onmessage = async ({ data: { id, name, args } }) => {
  try {
    await ready;
    self.postMessage({ id, answer: jobs[name](...args) });
  } catch (error) {
    // The bindings throw a plain `Error` for text they cannot read; anything
    // else is a trap, which leaves the instance broken.
    if (Object.getPrototypeOf(error) !== Error.prototype) {
      self.postMessage({ id, trapped: true });
      self.close();
      return;
    }
    self.postMessage({ id, answer: null });
  }
};
