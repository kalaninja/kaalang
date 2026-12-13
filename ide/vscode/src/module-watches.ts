import { realpath, stat } from "node:fs/promises";
import * as path from "node:path";
import * as vscode from "vscode";

import { fileStamp } from "./cache";
import type { CargoRoot } from "./target";

/** A case-insensitive file system can report a path in another casing. */
const pathKey =
  process.platform === "linux"
    ? (file: string) => file
    : (file: string) => file.toLowerCase();

/** Report the changes VS Code sees to module files and the directories above them. */
export function moduleWatches(changed: (file: string) => void) {
  // A workspace's roots come anew with each change of a cfg set: its files stay.
  const workspaces = new Map<string, ReturnType<typeof subscribe>>();
  const key = (roots: CargoRoot[]) => roots.map(({ root }) => root).join("\n");

  function subscribe(
    roots: CargoRoot[],
    files: ReadonlySet<string>,
    stamps: ReadonlyMap<string, string>,
  ) {
    let disposed = false;
    const watches: vscode.Disposable[] = [];
    const current = {
      files,
      directoriesChanged: false,
      dispose() {
        disposed = true;
        for (const watch of watches) watch.dispose();
      },
    };
    const initial = new Map([...files].map((file) => [file, stamps.get(file)]));
    function notify(file: string) {
      if (disposed) return;
      initial.delete(file);
      changed(file);
    }
    const directories = new Set<string>();
    for (const file of files)
      for (let dir = path.dirname(file); !directories.has(dir); ) {
        directories.add(dir);
        dir = path.dirname(dir);
      }
    function descendants(dir: string) {
      const prefix = dir.endsWith(path.sep) ? dir : dir + path.sep;
      return [...files].filter((file) => file.startsWith(prefix));
    }
    function directoryChanged(dir: string) {
      current.directoriesChanged = true;
      for (const file of descendants(dir)) notify(file);
    }
    // Each spelling of a module directory by where VS Code reports its entries.
    const spellings = new Map<string, string[]>();
    function reported(entry: vscode.Uri) {
      // A watched directory deleted or created again comes alone, without what it held.
      for (const dir of spellings.get(pathKey(entry.fsPath)) ?? [])
        directoryChanged(dir);
      const name = path.basename(entry.fsPath);
      const dirs = spellings.get(pathKey(path.dirname(entry.fsPath))) ?? [];
      for (const dir of dirs) {
        // A module path can cross a symlink before `..`. Keep the watched spelling.
        const spelled = dir.endsWith(path.sep)
          ? dir + name
          : dir + path.sep + name;
        if (files.has(spelled)) notify(spelled);
        // A directory deleted and created again comes as a change.
        if (directories.has(spelled)) directoryChanged(spelled);
      }
    }
    const realOrNone = (dir: string) => realpath(dir).catch(() => undefined);
    const resolved = (dirs: Iterable<string>) =>
      Promise.all(
        [...dirs].map(async (dir) => [dir, await realOrNone(dir)] as const),
      );
    void (async () => {
      const [found, folders, packages] = await Promise.all([
        resolved(directories),
        resolved(
          (vscode.workspace.workspaceFolders ?? []).map(
            ({ uri }) => uri.fsPath,
          ),
        ),
        resolved(new Set(roots.map(({ manifest }) => path.dirname(manifest)))),
      ]);
      if (disposed) return;
      const exist = (
        base: readonly [string, string | undefined],
      ): base is readonly [string, string] => base[1] !== undefined;
      function within(dir: string, root: string) {
        const prefix = root.endsWith(path.sep) ? root : root + path.sep;
        return (
          pathKey(dir) === pathKey(root) ||
          pathKey(dir).startsWith(pathKey(prefix))
        );
      }
      const open = folders.filter(exist);
      // rust-analyzer has VS Code watch each member package outside the workspace folders,
      // so watching one holds no directory that rust-analyzer does not.
      const unopened = packages
        .filter(exist)
        .filter(([, root]) => !open.some(([, folder]) => within(root, folder)));
      // A package inside another one is heard through the outer one's watch.
      const outside = unopened.filter(
        ([, root]) =>
          !unopened.some(
            ([, other]) =>
              pathKey(other) !== pathKey(root) && within(root, other),
          ),
      );
      const watched = new Set<string>();
      for (const [dir, real] of found) {
        // A missing directory's parent reports its creation.
        if (real === undefined) continue;
        const base = [...open, ...outside].find(([, root]) =>
          within(real, root),
        );
        if (!base) continue;
        const [at, root] = base;
        watched.add(at);
        // VS Code reports an entry in the spelling its watch was asked with, and on disk below it.
        const key = pathKey(path.resolve(at, path.relative(root, real)));
        const known = spellings.get(key);
        if (known) known.push(dir);
        else spellings.set(key, [dir]);
      }
      function listen(
        watcher: vscode.FileSystemWatcher,
        report: (entry: vscode.Uri) => void = reported,
      ) {
        watches.push(
          watcher,
          watcher.onDidCreate(report),
          watcher.onDidChange(report),
          watcher.onDidDelete(report),
        );
      }
      // On Windows a directory watch keeps the directories above it from being renamed,
      // so what neither VS Code nor rust-analyzer watches, only VS Code's editors report.
      // A glob string listens to VS Code's watches of the workspace folders without
      // asking for one, which would keep the files.watcherExclude of its time.
      if (open.some(([folder]) => watched.has(folder)))
        listen(vscode.workspace.createFileSystemWatcher("**"));
      for (const [root] of outside)
        if (watched.has(root))
          listen(
            vscode.workspace.createFileSystemWatcher(
              new vscode.RelativePattern(vscode.Uri.file(root), "**"),
            ),
            // A package can hold a workspace folder, which the glob string hears.
            (entry) =>
              vscode.workspace.getWorkspaceFolder(entry) || reported(entry),
          );
      // Cover edits between reading the source and installing its watches.
      for (const [file, seen] of initial) {
        if (disposed) return;
        if (seen === undefined) continue;
        const info = await stat(file).catch(() => undefined);
        if (initial.has(file) && fileStamp(info) !== seen) notify(file);
      }
      initial.clear();
    })();
    return current;
  }

  return {
    clear() {
      for (const current of workspaces.values()) current.dispose();
      workspaces.clear();
    },
    update(
      roots: CargoRoot[],
      files: ReadonlySet<string>,
      stamps: ReadonlyMap<string, string>,
    ) {
      const old = workspaces.get(key(roots));
      if (
        old &&
        !old.directoriesChanged &&
        old.files.size === files.size &&
        [...files].every((file) => old.files.has(file))
      )
        return;
      old?.dispose();
      if (files.size)
        workspaces.set(key(roots), subscribe(roots, files, stamps));
      else workspaces.delete(key(roots));
    },
  };
}
