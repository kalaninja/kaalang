import { readFileSync, statSync } from "node:fs";
import { readFile } from "node:fs/promises";
import * as path from "node:path";
import { pathToFileURL } from "node:url";
import {
  type MessagePort,
  parentPort,
  Worker,
  workerData,
} from "node:worker_threads";

import { fileStamp, realFile, realPath } from "./cache";
import type { Placement } from "./card-places";
import { editorText } from "./offsets";
import type { CargoRoot } from "./target";

/**
 * The bindings' module trees, with each path the walk consulted, a missing
 * candidate's physical path included, and its stamp when it was consulted.
 */
export interface Tree {
  files: Record<
    string,
    { target: number; place: Placement; types: number[] | null }[]
  >;
  referring: string[];
  complete: boolean;
  stamps: [string, string][];
}

/** The jobs this worker runs. */
type Name = "moduleTree" | "forget" | "relationshipTargets" | "declaredRanges";

let parser: ReturnType<typeof start> | undefined;
let next = 0;

/** Parse off the extension host's event loop. A trap discards only this worker. */
function call(name: Name, args: unknown[]): Promise<unknown> {
  const { worker, pending } = (parser ??= start());
  const id = ++next;
  return new Promise((resolve) => {
    pending.set(id, resolve);
    worker.ref();
    worker.postMessage({ id, name, args });
  });
}

/**
 * The module trees of `roots`, reading the `unsaved` texts, by real path,
 * before the disk; `null` when the worker failed.
 */
export function moduleTree(
  roots: CargoRoot[],
  unsaved: [string, string][],
): Promise<Tree | null> {
  // A string crosses threads faster than the objects it describes.
  return (call("moduleTree", [roots, unsaved]) as Promise<string | null>).then(
    (tree) => tree && JSON.parse(tree),
  );
}

/** Forgets what the trees read of `file`, or of every file. */
export function forgetTrees(file?: string): void {
  if (parser) void call("forget", [file]);
}

/** The final identifier of each active relationship target, or `null` when the file does not parse. */
export function relationshipTargets(
  text: string,
  cfg: string,
): Promise<number[] | null> {
  return call("relationshipTargets", [text, cfg]) as Promise<number[] | null>;
}

/** A declaration's caret range and what it declares, as the bindings' `declaredRanges` gives it. */
export type Declared = [number, number, { flow?: number; datatype?: boolean }];

/** What `text` declares that kaalang draws, or `null` when the file does not parse. */
export function declaredRanges(
  text: string,
  cfg: string,
): Promise<Declared[] | null> {
  return call("declaredRanges", [text, cfg]) as Promise<Declared[] | null>;
}

export function stopModuleWorker(): void {
  void parser?.worker.terminate();
  parser = undefined;
}

function start() {
  const worker = new Worker(__filename, { workerData: "kaalang-module-files" });
  const pending = new Map<number, (answer: unknown) => void>();
  const close = () => {
    if (parser?.worker === worker) parser = undefined;
    for (const resolve of pending.values()) resolve(null);
    pending.clear();
  };
  worker.on("error", close);
  worker.on("exit", close);
  worker.on("message", ({ id, answer }: { id: number; answer: unknown }) => {
    pending.get(id)?.(answer);
    pending.delete(id);
    if (!pending.size) worker.unref();
  });
  worker.unref();
  return { worker, pending };
}

/** Resolve a missing candidate against its nearest existing parent, including directory symlinks. */
function directoryPath(directory: string): string {
  try {
    return realPath(directory);
  } catch {
    const parent = path.dirname(directory);
    if (parent === directory) return directory;
    return path.join(directoryPath(parent), path.basename(directory));
  }
}

/** What a path consulted holds: a file's real path, and the physical path to watch. */
interface Found {
  canonical?: string;
  physical: string;
  stamp: string;
}

/**
 * The file system as the bindings' walk asks it. What a path holds is kept
 * until a change forgets it; each path consulted is recorded with its stamp.
 */
export function treeHost(
  found: Map<string, Found>,
  unsaved: Map<string, string>,
  consulted: Map<string, string>,
) {
  return {
    canonical(file: string): string | undefined {
      let entry = found.get(file);
      if (!entry) {
        let canonical: string | undefined;
        let stamp = "";
        try {
          const info = statSync(file);
          stamp = fileStamp(info);
          if (info.isFile()) canonical = realPath(file);
        } catch (error) {
          const { code } = error as NodeJS.ErrnoException;
          if (code !== "ENOENT" && code !== "ENOTDIR") throw error;
        }
        const physical =
          canonical ??
          path.join(directoryPath(path.dirname(file)), path.basename(file));
        entry = { canonical, physical, stamp };
        found.set(file, entry);
      }
      consulted.set(file, entry.stamp);
      consulted.set(entry.physical, entry.stamp);
      return entry.canonical;
    },
    read: (file: string) =>
      unsaved.get(file) ?? editorText(readFileSync(file, "utf8")),
  };
}

/** Forgets what `found` holds of `file` under any spelling, or everything, and returns the spellings it forgot. */
export function forgetFound(
  found: Map<string, Found>,
  file?: string,
): string[] {
  if (file === undefined) {
    found.clear();
    return [];
  }
  const names = new Set([file, realFile(file)]);
  const physical = found.get(file)?.physical;
  if (physical) names.add(physical);
  for (const [key, entry] of found) {
    if (names.has(key) || names.has(entry.physical)) found.delete(key);
  }
  return [...names];
}

async function serve(port: MessagePort): Promise<void> {
  const wasm = path.join(__dirname, "wasm");
  const bindings = await import(
    pathToFileURL(path.join(wasm, "kaalang_js.mjs")).href
  );
  const { runJob } = await import(
    pathToFileURL(path.join(__dirname, "page", "module-jobs.mjs")).href
  );
  bindings.initSync({
    module: await readFile(path.join(wasm, "kaalang_js_bg.wasm")),
  });
  const found = new Map<string, Found>();
  const jobs = {
    moduleTree(roots: CargoRoot[], unsaved: [string, string][]): string {
      const consulted = new Map<string, string>();
      const host = treeHost(found, new Map(unsaved), consulted);
      const tree = bindings.moduleTree(JSON.stringify(roots), host);
      return `${tree.slice(0, -1)},"stamps":${JSON.stringify([...consulted])}}`;
    },
    forget(file?: string): null {
      const names = forgetFound(found, file);
      if (file === undefined) bindings.forgetModules();
      for (const name of names) bindings.forgetModules(name);
      return null;
    },
    relationshipTargets: (text: string, cfg: string): number[] =>
      JSON.parse(bindings.relationshipTargets(text, cfg)),
    declaredRanges: (text: string, cfg: string): unknown =>
      JSON.parse(bindings.declaredRanges(text, cfg)),
  };
  port.on("message", (job: { id: number; name: Name; args: unknown[] }) => {
    const done = runJob(jobs, job);
    // A trap ends the worker, which answers every pending call `null`.
    if (done.trapped) throw new Error(`The bindings trapped in ${job.name}.`);
    port.postMessage(done);
  });
}

if (parentPort && workerData === "kaalang-module-files") {
  void serve(parentPort).catch(() => parentPort?.close());
}
