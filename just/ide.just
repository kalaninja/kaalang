set working-directory := '..'

mod tooling
mod wasm

port := '8080'
rustrover := env('RUSTROVER', 'rustrover')
web := "'ide/**/*.{js,mjs,css,html,ts}'"
ktfmt := 'java -jar "$(mise where aqua:facebook/ktfmt)/ktfmt" --kotlinlang-style'

# List the available recipes.
[default]
list:
    @just --list ide

# Format the page's and the hosts' web sources and the RustRover plugin's Kotlin in place.
fmt: (tooling::build "fmt")
    ./scripts/docker/run-tooling.sh kaalang-fmt prettier --write {{ web }}
    ./scripts/docker/run-tooling.sh kaalang-fmt sh -c '{{ ktfmt }} ide/rustrover/src ide/rustrover/*.kts'

# Check the formatting of the page's and the hosts' web sources and the RustRover plugin's Kotlin.
fmt-check: (tooling::build "fmt")
    ./scripts/docker/run-tooling.sh kaalang-fmt prettier --check {{ web }}
    ./scripts/docker/run-tooling.sh kaalang-fmt sh -c '{{ ktfmt }} --dry-run --set-exit-if-changed ide/rustrover/src ide/rustrover/*.kts'

# Run every check of the page, the VS Code extension, and the sample workspace.
test: page-test vscode-test sample-check

# Run the page's tests in Node.
page-test: (tooling::build "rust")
    ./scripts/docker/run-tooling.sh kaalang-rust node --test 'ide/page/tests/*.test.mjs'

# Show the page in a browser with a stub host at http://127.0.0.1:8080/ide/page/bench/, and its race checks at http://127.0.0.1:8080/ide/page/bench/checks.html.
page-open: wasm::build
    TOOLING_PORT={{ port }} ./scripts/docker/run-tooling.sh kaalang-rust node ide/page/bench/serve.mjs . {{ port }}

# Type-check the VS Code extension and run its Node and Cargo integration tests.
vscode-test: (tooling::build "rust")
    ./scripts/docker/run-tooling.sh kaalang-rust sh -c 'cd ide/vscode && npm ci --cache ../../.cache/npm && npx tsc && node --test tests/*.test.mjs'

# Build the VS Code extension into ide/vscode/out, with the page and the bindings.
vscode-build: wasm::build (tooling::build "fmt")
    rm -rf ide/vscode/out
    ./scripts/docker/run-tooling.sh kaalang-fmt sh -c 'cd ide/vscode && npm ci --cache ../../.cache/npm && npx tsc'
    mkdir -p ide/vscode/out/page ide/vscode/out/wasm
    cp ide/page/*.js ide/page/*.mjs ide/page/page.css ide/vscode/out/page/
    cp ide/vscode/src/webview.js ide/vscode/out/
    cp target/wasm/web/kaalang_js.js ide/vscode/out/wasm/kaalang_js.mjs
    cp target/wasm/web/kaalang_js_bg.wasm ide/vscode/out/wasm/
    # VS Code draws an icon as it is drawn: one in each theme's icon grey.
    sed 's/#6C707E/#424242/' ide/assets/diagram-icon.svg > ide/vscode/out/icon-light.svg
    sed 's/#6C707E/#C5C5C5/' ide/assets/diagram-icon.svg > ide/vscode/out/icon-dark.svg

# Open the sample workspace in VS Code with the extension from ide/vscode.
vscode-open: vscode-build
    code --extensionDevelopmentPath="$PWD/ide/vscode" ide/sample

# Build the RustRover plugin into ide/rustrover/build/distributions, with the page and the bindings.
rustrover-build: wasm::build (tooling::build "jvm")
    ./scripts/docker/run-tooling.sh kaalang-jvm sh -c 'cd ide/rustrover && gradle buildPlugin'

# Run the RustRover plugin's tests and check it against RustRover with the plugin verifier.
rustrover-test: wasm::build (tooling::build "jvm")
    ./scripts/docker/run-tooling.sh kaalang-jvm sh -c 'cd ide/rustrover && gradle test verifyPlugin'

# Open the sample workspace in RustRover 2026.3, the only release the plugin loads in, with the plugin, in a profile of its own under .cache/rustrover; RUSTROVER names the launcher when `rustrover` is not on PATH.
rustrover-open: rustrover-build
    rm -rf .cache/rustrover/plugins
    mkdir -p .cache/rustrover/plugins
    ./scripts/docker/run-tooling.sh kaalang-jvm sh -c 'cd .cache/rustrover/plugins && jar xf "$(ls -t ../../../ide/rustrover/build/distributions/*.zip | head -1)"'
    printf 'idea.%s.path=%s\n' config "$PWD/.cache/rustrover/config" system "$PWD/.cache/rustrover/system" plugins "$PWD/.cache/rustrover/plugins" log "$PWD/.cache/rustrover/log" > .cache/rustrover/idea.properties
    RUSTROVER_PROPERTIES="$PWD/.cache/rustrover/idea.properties" {{ rustrover }} "$PWD/ide/sample"

# Check that the sample workspace builds with each feature set its cases use.
sample-check: (tooling::build "rust")
    ./scripts/docker/run-tooling.sh kaalang-rust cargo check --manifest-path ide/sample/Cargo.toml --workspace --all-targets
    ./scripts/docker/run-tooling.sh kaalang-rust cargo check --manifest-path ide/sample/Cargo.toml --workspace --all-targets --all-features
    ./scripts/docker/run-tooling.sh kaalang-rust cargo check --manifest-path ide/sample/Cargo.toml --workspace --all-targets --no-default-features
