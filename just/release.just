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

# Check the release script's tag reading, changelog dating, and release notes in a scratch repository.
test: (tooling::build "rust")
    ./scripts/run-tooling.sh kaalang-rust bash scripts/release-test.sh

# Package and verify the crates, the VS Code extension, and the RustRover plugin.
package: crates-package vscode-package rustrover-package

# Verify the complete publication without uploading.
publish-dry-run: (tooling::build "rust") vscode-package rustrover-package
    ./scripts/run-tooling.sh kaalang-rust cargo publish {{ crates }} --dry-run

# Check that CHANGELOG.md dates the crates' version.
crates-check: (tooling::build "release")
    {{ run }} scripts/release.sh check crates

# Package and verify every publishable crate together, in an image no token reaches: building runs the dependencies' build scripts and proc macros.
crates-package: (tooling::build "rust")
    ./scripts/run-tooling.sh kaalang-rust cargo package {{ crates }} --allow-dirty

# Publish, in dependency order, the crates crates.io does not have yet, as crates-package verified them.
crates-publish: (tooling::build "release")
    {{ run }} scripts/release.sh publish crates

# Check that the VS Code extension's changelog has unreleased changes for a new version, and that its bindings are a released kaalang's.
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

# Check that the RustRover plugin's changelog has unreleased changes for a new version, and that its bindings are a released kaalang's.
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
