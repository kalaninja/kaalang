# Releasing

## Versions and changelogs

The crates, the VS Code extension, and the RustRover plugin each have their own
version:

| Component  | Version                                                                                                  | Changelog                    |
| ---------- | -------------------------------------------------------------------------------------------------------- | ---------------------------- |
| the crates | root `Cargo.toml`, in `[workspace.package]` and in each path crate's entry in `[workspace.dependencies]` | `CHANGELOG.md`               |
| VS Code    | `ide/vscode/package.json` and `package-lock.json`                                                        | `ide/vscode/CHANGELOG.md`    |
| RustRover  | `ide/rustrover/build.gradle.kts`                                                                         | `ide/rustrover/CHANGELOG.md` |

The crates' version also names its branch, `release/<major.minor>.x`, in the
skill's link and install command in `README.md` and in
`skills/kaalang/SKILL.md`.

A VS Code release also sets the extension's `engines.vscode` to the newest
rust-analyzer's, and `@types/vscode` to the version it names, so that it
installs wherever rust-analyzer does.

A release's commit turns its changelogs' `## [Unreleased]` into the version and
its date, with the compare links at the end. A plugin draws the kaalang release
its bindings were built for, the workspace version.

## Publishing

A pushed tag publishes what it names, through `.github/workflows/release.yml`:

| Tag                    | Publishes                                                              |
| ---------------------- | ---------------------------------------------------------------------- |
| `v<version>`           | the crates to crates.io, and every plugin whose version has no tag yet |
| `vscode-v<version>`    | the VS Code extension to VS Code Marketplace and Open VSX              |
| `rustrover-v<version>` | the RustRover plugin to JetBrains Marketplace                          |

A crates pre-release publishes the crates alone: the marketplaces take no
pre-release.

Every release is made on its line's `release/<major.minor>.x`, whose README
links point at the branch, so that the published crates keep linking their own
files. `just release crates-start`, `vscode-start`, or `rustrover-start` pushes
the tag there together with the branch HEAD is on, in one push that lands whole
or not at all, so that `main`'s README names the line's branch only once it
exists:

- from `main`, the line's branch takes `main`'s tree with its README pointed at
  the branch: a line's first version opens the branch on `main`, and a later one
  merges `main` into it. Its README always comes from `main`.
- from the line's branch, the tag goes on its head: a fix for a line `main` has
  moved past.

`main` belongs to its line until it holds a change the line must not get: until
then every release from `main`, a plugin's too, carries all of `main` onto the
line's branch; after it, the line's releases come from its branch, with fixes
cherry-picked from `main`.

The workflow checks every component the tag names, packages and publishes them,
creates the GitHub Release with their changelog sections as notes and the
plugins' `.vsix` and signed zip attached, and tags each plugin a crates tag
published `<plugin>-v<version>`. The crates' newest release stays marked latest.

### A full release

1. On `main`, set the crates' version and date its changelog section, as above,
   and the same for each plugin with changes.
2. Run `just release crates-package`, then commit.
3. Optionally run `just release publish-dry-run`, which refuses an uncommitted
   tree.
4. Run `just release crates-start`.

A fix for a line `main` has moved past is prepared the same way on its
`release/<major.minor>.x`; its dated sections are carried back to `main` after.
A release from the line's branch while `main` is still on that line leaves the
branch with commits `main` lacks, which a start from `main` refuses: once their
changes are on `main`, `git merge -s ours origin/release/<major.minor>.x`
records them there.

### A plugin release

1. On `main`, set the plugin's version and date its changelog section, then
   commit.
2. Run `just release vscode-start` or `rustrover-start`. The check refuses
   bindings that are not the release the workspace version names: tag
   `v<workspace version>` must exist, and the crates the bindings build from be
   unchanged since. When they changed, release the crates too, or release the
   plugin from the line's branch.

### The skill

`skills/kaalang/` is not published: `npx skills add` installs it from the
`release/<major.minor>.x` branch of the kaalang version a project uses, which
takes `main`'s at every release of its line from `main`. A fix needed sooner is
cherry-picked onto the branch, where `npx skills update` finds it.

### A failed release

Re-run the failed run: each publishing step skips the version its registry
already has, and the GitHub Release is created once. A plugin tag the workflow
fails to push is pushed by hand before the re-run, after
`git fetch --tags --force origin`:
`git push origin <release tag>:refs/tags/<plugin>-v<version>`; the run that push
starts publishes nothing. A plugin version a registry refuses, such as the first
on JetBrains Marketplace, is uploaded by hand from the release's assets and
tagged by hand at once, so that a crates release before the re-run leaves it
out. A RustRover release is re-run once JetBrains Marketplace has approved the
version it uploaded.

A release on the wrong commit, or whose workflow is broken, is deleted with its
tag, `gh release delete <tag> --cleanup-tag` or, before it has a release,
`git push --delete origin <tag>`, and started again: a tag runs the workflow of
its commit. Run **Release** from the Actions tab before releasing after a change
to the workflow: run by hand, it packages every component and publishes nothing.
The steps that read the tag run only for a pushed tag.

## One-time setup

1. VS Code Marketplace: publisher `kalaninja`, with a trusted publishing policy
   for repository `kalaninja/kaalang`, workflow `release.yml`, and environment
   `release`.
2. Open VSX: an Eclipse account that signed the publisher agreement, a token,
   and namespace `kalaninja`, made with
   `npx ovsx create-namespace kalaninja -p <token>` and
   [claimed](https://github.com/eclipse-openvsx/openvsx/wiki/Namespace-Access):
   an unclaimed namespace can leave its extensions inactive.
3. JetBrains Marketplace: an account and a token. The plugin's first version is
   uploaded by hand.
4. crates.io: a token that can publish new crates.
5. A plugin signing certificate and an unencrypted key, made with `openssl` as
   [JetBrains documents](https://plugins.jetbrains.com/docs/intellij/plugin-signing.html).
6. GitHub: environment `release`, deployable only from tags `v*`, `vscode-v*`,
   and `rustrover-v*`, with secrets `CARGO_REGISTRY_TOKEN`, `OVSX_PAT`,
   `JETBRAINS_MARKETPLACE_TOKEN`, `RUSTROVER_CERTIFICATE_CHAIN`, and
   `RUSTROVER_PRIVATE_KEY`; and releases left mutable, so that a failed release
   can be deleted with its tag and started again.
