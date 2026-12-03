// What a `Cargo.lock` records of the packages a workspace member depends on.

interface Locked {
  name: string | undefined;
  version: string | undefined;
  /** A workspace member, or a path dependency, has no source. */
  sourced: boolean;
  /** `name`, or `name version` and maybe its source where the name is ambiguous. */
  dependencies: string[];
}

/**
 * The version of the package `dependency` that the workspace member `member`
 * depends on, as `lock` records it; none when it does not depend on one or the
 * lockfile does not tell.
 */
export function lockedVersion(
  lock: string,
  member: string,
  dependency: string,
): string | undefined {
  const packages: Locked[] = lock
    .split(/^\[\[package\]\]$/m)
    .slice(1)
    .map((block) => ({
      name: /^name = "([^"]*)"$/m.exec(block)?.[1],
      version: /^version = "([^"]*)"$/m.exec(block)?.[1],
      sourced: /^source = /m.test(block),
      dependencies: [
        ...(/^dependencies = \[([^\]]*)\]/m.exec(block)?.[1] ?? "").matchAll(
          /"([^"]*)"/g,
        ),
      ].map((match) => match[1]),
    }));
  const own = packages.find((pkg) => pkg.name === member && !pkg.sourced);
  const entry = own?.dependencies.find(
    (each) => each.split(" ")[0] === dependency,
  );
  if (entry === undefined) return undefined;
  const version = entry.split(" ")[1];
  if (version !== undefined) return version;
  const named = packages.filter((pkg) => pkg.name === dependency);
  return named.length === 1 ? named[0].version : undefined;
}
