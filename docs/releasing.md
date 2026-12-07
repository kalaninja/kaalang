# Releasing

## Versions and changelogs

The crates, the VS Code extension, and the RustRover plugin are released apart,
each with its own version:

| Component  | Version                                                                                                  | Changelog                    |
| ---------- | -------------------------------------------------------------------------------------------------------- | ---------------------------- |
| the crates | root `Cargo.toml`, in `[workspace.package]` and in each path crate's entry in `[workspace.dependencies]` | `CHANGELOG.md`               |
| VS Code    | `ide/vscode/package.json` and `package-lock.json`                                                        | `ide/vscode/CHANGELOG.md`    |
| RustRover  | `ide/rustrover/build.gradle.kts`                                                                         | `ide/rustrover/CHANGELOG.md` |

A release turns its changelog's `## [Unreleased]` into the version and its date,
with the compare links at the end. A plugin draws the kaalang release its
bindings were built for, the workspace version.

## Publishing

A GitHub Release publishes the component its tag names, through
`.github/workflows/release.yml`:

| Tag                    | Publishes to                     |
| ---------------------- | -------------------------------- |
| `v<version>`           | crates.io                        |
| `vscode-v<version>`    | VS Code Marketplace and Open VSX |
| `rustrover-v<version>` | JetBrains Marketplace            |

The tag's version must be the component's, and its commit must be on `main` or
on a `release/<major.minor>` branch. The release creates the tag and fills its
notes from the component's changelog.

### The crates

1. Set the version and date its changelog section, as above.
2. Run `just release crates-package`, then commit and push the version and the
   date.
3. Optionally run `just release publish-dry-run`, which refuses an uncommitted
   tree.
4. Create the release `v<version>` on that commit. It publishes the crates
   crates.io does not have yet.

### A plugin

1. Set its version and list its changes under `## [Unreleased]`, then commit and
   push.
2. Create the release `vscode-v<version>` or `rustrover-v<version>`. It checks
   that the bindings are the release the workspace version names: tag
   `v<workspace version>` exists, and the crates the bindings build from are
   unchanged since. It then dates the changelog, attaches the `.vsix` or the
   signed zip to the release, publishes, and opens a pull request with the dated
   changelog against the release's branch. The crates' newest release stays
   marked latest.
3. Merge the pull request. CI does not run on a pull request the workflow opens.

When `main` holds compiler changes after the crates' tag, the check refuses
`main`. Release the plugin from `release/<major.minor>`, cut from the crates'
tag if it does not exist, with the plugin's fixes cherry-picked from `main`,
then carry the dated changelog section back to `main`. Crate patch releases come
from the same branch.

### A failed release

Re-run the failed run: each publishing step skips the version its registry
already has. A version a registry refuses, such as a plugin's first on JetBrains
Marketplace, is uploaded by hand from the release's assets before the re-run. A
RustRover release is re-run once JetBrains Marketplace has approved the version
it uploaded.

A release on the wrong commit, or whose workflow is broken, is deleted with its
tag, `gh release delete <tag> --cleanup-tag`, and created again: a release runs
the workflow of its tag's commit, and a release for an existing tag takes that
tag's commit. Run **Release** from the Actions tab before releasing after a
change to the workflow: run by hand, it packages every component and publishes
nothing. The steps that read the tag, from the check to the pull request, run
only in a release.

## One-time setup

1. VS Code Marketplace: publisher `kalaninja`, with a trusted publishing policy
   for repository `kalaninja/kaalang`, workflow `release.yml`, and environment
   `release`.
2. Open VSX: an Eclipse account that signed the publisher agreement, a token,
   and the namespace, made with
   `npx ovsx create-namespace kalaninja -p <token>`.
3. JetBrains Marketplace: an account and a token. The plugin's first version is
   uploaded by hand.
4. crates.io: a token that can publish new crates.
5. A plugin signing certificate and key, made with `openssl` as
   [JetBrains documents](https://plugins.jetbrains.com/docs/intellij/plugin-signing.html).
6. GitHub: environment `release`, deployable only from branches `main` and
   `release/*` and tags `v*`, `vscode-v*`, and `rustrover-v*`, with secrets
   `CARGO_REGISTRY_TOKEN`, `OVSX_PAT`, `PUBLISH_TOKEN`, `CERTIFICATE_CHAIN`,
   `PRIVATE_KEY`, and `PRIVATE_KEY_PASSWORD`; Actions allowed to create pull
   requests; and releases left mutable, since the workflow attaches packages and
   notes after publication.
