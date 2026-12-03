// Starts the shared page in RustRover's browser. `/host.js` defines
// `kaalangSend`, which carries a message to the host; the host calls
// `kaalangReceive`. The host walks the module trees here too, in a worker of
// its own, since only a browser runs the bindings.

import { start } from "./page/page.js";

const send = (message) => kaalangSend(JSON.stringify(message));
const at = (path) => new URL(path, location.href).href;
const page = start(document.querySelector("#page"), {
  send,
  wasm: {
    worker: at("/page/worker.js"),
    glue: at("/wasm/kaalang_js.js"),
    module: at("/wasm/kaalang_js_bg.wasm"),
  },
});

let modules = null;
/** The jobs the module worker holds, answered `null` if it ends. */
const pending = new Set();

function moduleWorker() {
  if (modules) return modules;
  modules = new Worker(at("/modules.js"), { type: "module" });
  const end = () => {
    modules?.terminate();
    modules = null;
    for (const id of pending) send({ type: "modules", id, answer: null });
    pending.clear();
  };
  modules.onmessage = ({ data }) => {
    if (data.trapped) return end();
    pending.delete(data.id);
    // A `forget` goes as id 0, and nothing waits for its answer.
    if (data.id) send({ type: "modules", id: data.id, answer: data.answer });
  };
  modules.onerror = end;
  return modules;
}

window.kaalangReceive = (message) => {
  if (message.type !== "modules") return page(message);
  // A worker not started yet has read nothing to forget.
  if (message.name === "forget" && !modules) return;
  if (message.id) pending.add(message.id);
  moduleWorker().postMessage(message);
};
