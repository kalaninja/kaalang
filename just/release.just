set working-directory := '..'

mod ide
mod tooling
mod wasm

run := './scripts/run-tooling.sh kaalang-release'
crates := '--workspace --exclude kaalang-testing --exclude kaalang-js'

# List the available recipes.
[default]
list:
    @just --list release

# Check the release script's tag reading, changelog checks, release notes, and release start in a scratch repository.
test: (tooling::build "rust")
    ./scripts/run-tooling.sh kaalang-rust bash scripts/release-test.sh

# Fetch the branches and tags the checks and the release start read.
[private]
fetch:
    # A tag deleted to start a release again takes its new commit.
    git fetch --quiet --tags --force origin

# Package and verify the crates, the VS Code extension, and the RustRover plugin.
package: crates-package vscode-package rustrover-package

# Verify the complete publication without uploading.
publish-dry-run: (tooling::build "rust") vscode-package rustrover-package
    ./scripts/run-tooling.sh kaalang-rust cargo publish {{ crates }} --dry-run

# Check that CHANGELOG.md dates the crates' version, and that a final one's changelogs date every plugin version without a tag, which the release publishes too.
crates-check: (tooling::build "release")
    {{ run }} scripts/release.sh check crates

# Release the crates and, for a final version, every plugin whose version has no tag yet: push the crates' tag on the line's release branch, which takes main's tree first when HEAD is on main, with the branch HEAD is on. Runs the host's git, as you.
crates-start: fetch crates-check
    bash scripts/release.sh start crates

# Package and verify every publishable crate together, in an image no token reaches: building runs the dependencies' build scripts and proc macros.
crates-package: (tooling::build "rust")
    ./scripts/run-tooling.sh kaalang-rust cargo package {{ crates }} --allow-dirty

# Publish, in dependency order, the crates crates.io does not have yet, as crates-package verified them.
crates-publish: (tooling::build "release")
    {{ run }} scripts/release.sh publish crates

# Release the VS Code extension alone: push its tag on the line's release branch, which takes main's tree first when HEAD is on main, with the branch HEAD is on. Runs the host's git, as you.
vscode-start: fetch vscode-check
    bash scripts/release.sh start vscode

# Check that the VS Code extension's changelog dates its version, and that its bindings are a released kaalang's.
vscode-check: (tooling::build "release")
    {{ run }} scripts/release.sh check vscode

# Package the VS Code extension into target/vscode.
vscode-package: ide::vscode-build (tooling::build "release")
    rm -rf target/vscode
    mkdir -p target/vscode
    {{ run }} sh -c 'cd ide/vscode && vsce package --no-dependencies --skip-license --out ../../target/vscode/'

# Publish the packaged VS Code extension to the VS Code Marketplace, by trusted publishing from GitHub Actions, and to Open VSX with the token in OVSX_PAT.
vscode-publish: (tooling::build "release")
    {{ run }} sh -c 'vsce publish --oidc --skip-duplicate --packagePath target/vscode/*.vsix'
    {{ run }} sh -c 'ovsx publish --skip-duplicate target/vscode/*.vsix'

# Release the RustRover plugin alone: push its tag on the line's release branch, which takes main's tree first when HEAD is on main, with the branch HEAD is on. Runs the host's git, as you.
rustrover-start: fetch rustrover-check
    bash scripts/release.sh start rustrover

# Check that the RustRover plugin's changelog dates its version, and that its bindings are a released kaalang's.
rustrover-check: (tooling::build "release")
    {{ run }} scripts/release.sh check rustrover

# Package the RustRover plugin into ide/rustrover/build/distributions, signed when its key is set, and check it with the plugin verifier.
rustrover-package: wasm::build (tooling::build "release")
    {{ run }} sh -c 'cd ide/rustrover && gradle signPlugin verifyPlugin'

# Sign the RustRover plugin rustrover-package built, with the key in CERTIFICATE_CHAIN, PRIVATE_KEY, and PRIVATE_KEY_PASSWORD, without building it again.
rustrover-sign: (tooling::build "release")
    {{ run }} scripts/release.sh sign rustrover

# Publish the signed RustRover plugin to JetBrains Marketplace, unless it has this version.
rustrover-publish: (tooling::build "release")
    {{ run }} scripts/release.sh publish rustrover
