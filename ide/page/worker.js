// One instance of the bindings, answering the page's calls in the order they
// come. A trap leaves the instance broken, so the worker reports it and closes;
// the page starts another.

/** The message of the last panic, which the bindings write before a trap. */
let panic = null;
const report = console.error;
console.error = (...parts) => {
  panic = parts.join(" ");
  report(...parts);
};

/** @type {Promise<Record<string, (...args: unknown[]) => string>>} */
let bindings;
/** The instance's memory, which a call's answer reports the size of. */
let memory;

self.onmessage = async ({ data }) => {
  if (data.module) {
    bindings = import(data.glue).then((glue) => {
      ({ memory } = glue.initSync({ module: data.module }));
      return glue;
    });
    return;
  }
  const { id, name, args } = data;
  panic = null;
  try {
    const glue = await bindings;
    const value = JSON.parse(glue[name](...args));
    self.postMessage({ id, value, memory: memory.buffer.byteLength });
  } catch (error) {
    // The bindings throw a plain `Error` for text they cannot draw; anything
    // else is a failed load or a trap, a `RuntimeError` or a `RangeError` for
    // the stack.
    if (Object.getPrototypeOf(error) === Error.prototype) {
      self.postMessage({
        id,
        error: error.message,
        memory: memory.buffer.byteLength,
      });
    } else {
      // V8's stack runs out before the module's on a deeply nested text.
      const deep = /call stack/.test(error.message);
      self.postMessage({
        id,
        crash:
          panic ?? (deep ? "the text nests too deeply to read" : String(error)),
      });
      self.close();
    }
  }
};
