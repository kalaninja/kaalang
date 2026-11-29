// What each host's module worker does with a job for the bindings, in Node in
// VS Code and in the page in RustRover. An `.mjs` file, which both load as a
// module.

/**
 * Runs `job` on `jobs` and returns what the worker posts back: the job's
 * `answer`; `null` for a text the bindings cannot read, which they throw as a
 * plain `Error`; or `trapped` for anything else, a Wasm trap among them, which
 * leaves the instance broken, so that the worker ends.
 */
export function runJob(jobs, { id, name, args }) {
  try {
    return { id, answer: jobs[name](...args) };
  } catch (error) {
    if (Object.getPrototypeOf(error) !== Error.prototype) {
      return { id, trapped: true };
    }
    return { id, answer: null };
  }
}
