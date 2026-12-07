set working-directory := '..'

mod ide
mod tooling
mod wasm

run := './scripts/docker/run-tooling.sh kaalang-release'
crates := '--workspace --exclude kaalang-testing --exclude kaalang-js'

# List the available recipes.
[default]
list:
    @just --list release

# Check that CHANGELOG.md dates the crates' version.
check-crates: (tooling::build "release")
    {{ run }} scripts/release.sh check crates

# Check that the VS Code extension's changelog has unreleased changes for a new version, and that its bindings are a released kaalang's.
check-vscode: (tooling::build "release")
    {{ run }} scripts/release.sh check vscode

# Check that the RustRover plugin's changelog has unreleased changes for a new version, and that its bindings are a released kaalang's.
check-rustrover: (tooling::build "release")
    {{ run }} scripts/release.sh check rustrover

# Package and verify the crates, the VS Code extension, and the RustRover plugin.
package: package-crates package-vscode package-rustrover

# Package and verify every publishable crate together.
package-crates: (tooling::build "release")
    {{ run }} cargo package {{ crates }} --allow-dirty

# Package the VS Code extension into target/vscode.
package-vscode: ide::vscode-build (tooling::build "release")
    rm -rf target/vscode
    mkdir -p target/vscode
    {{ run }} sh -c 'cd ide/vscode && vsce package --no-dependencies --skip-license --out ../../target/vscode/'

# Package the RustRover plugin into ide/rustrover/build/distributions, signed when its key is set, and check it with the plugin verifier.
package-rustrover: wasm::build (tooling::build "release")
    {{ run }} sh -c 'cd ide/rustrover && gradle signPlugin verifyPlugin'

# Verify the complete publication without uploading.
publish-dry-run: (tooling::build "release") package-vscode package-rustrover
    {{ run }} cargo publish {{ crates }} --dry-run

# Publish, in dependency order, the crates crates.io does not have yet.
publish-crates: (tooling::build "release")
    {{ run }} scripts/release.sh publish crates

# Publish the packaged VS Code extension to the VS Code Marketplace, by trusted publishing from GitHub Actions.
publish-vscode: (tooling::build "release")
    {{ run }} sh -c 'vsce publish --oidc --skip-duplicate --packagePath target/vscode/*.vsix'

# Publish the packaged VS Code extension to Open VSX with the token in OVSX_PAT.
publish-openvsx: (tooling::build "release")
    {{ run }} sh -c 'ovsx publish --skip-duplicate target/vscode/*.vsix'

# Publish the signed RustRover plugin to JetBrains Marketplace, unless it has this version.
publish-rustrover: wasm::build (tooling::build "release")
    {{ run }} scripts/release.sh publish rustrover
