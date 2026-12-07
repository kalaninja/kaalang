#!/usr/bin/env bash
# Checks release.sh's tag reading, changelog dating, and release notes in a
# scratch repository, so that a change to their awk and sed fails here rather
# than in a published changelog.
set -euo pipefail

release=${PWD}/scripts/release.sh
cd "$(mktemp -d)"

fail() {
  echo "error: $*" >&2
  exit 1
}

# Compares a command's output with the text on stdin.
expect() {
  local expected actual
  expected=$(cat)
  actual=$("$@")
  [[ ${actual} == "${expected}" ]] || {
    diff <(echo "${expected}") <(echo "${actual}") >&2 || true
    fail "$* printed something else"
  }
}

refuses() {
  ! "$@" 2>/dev/null || fail "$* succeeded"
}

mkdir -p ide/vscode ide/rustrover
printf '[workspace.package]\nversion = "0.4.0"\n' >Cargo.toml
printf '{ "version": "0.2.0" }\n' >ide/vscode/package.json
printf 'version = "0.1.0"\n' >ide/rustrover/build.gradle.kts
cat >ide/vscode/CHANGELOG.md <<'EOF'
# Changelog

## [Unreleased]

- Draws [cycles](../../docs/rfcs/0006-cycles.md#3-1) as [VS Code](https://code.visualstudio.com) shows [them](#top).

## [0.1.0] - 2026-12-07

Initial release.

[Unreleased]: https://github.com/kalaninja/kaalang/compare/vscode-v0.1.0...HEAD
[0.1.0]: https://github.com/kalaninja/kaalang/commits/vscode-v0.1.0
EOF
cat >ide/rustrover/CHANGELOG.md <<'EOF'
# Changelog

## [Unreleased]

Initial release.
EOF
git init --quiet
git add .
git -c user.name=test -c user.email=test commit --quiet --message test
git update-ref refs/remotes/origin/main HEAD

expect bash "${release}" target vscode-v0.2.0 <<'EOF'
component=vscode
version=0.2.0
branch=main
EOF
expect bash "${release}" target v0.4.0 <<'EOF'
component=crates
version=0.4.0
branch=main
EOF
refuses bash "${release}" target vscode-v0.1.9
refuses bash "${release}" target kaalang-0.4.0
sed -i 's/0.1.0/0.1.0-rc.1/' ide/rustrover/build.gradle.kts
refuses bash "${release}" target rustrover-v0.1.0-rc.1
sed -i 's/0.1.0-rc.1/0.1.0/' ide/rustrover/build.gradle.kts
git -c user.name=test -c user.email=test commit --quiet --allow-empty --message off-main
refuses bash "${release}" target vscode-v0.2.0

bash "${release}" date vscode 2026-12-08T23:59:59Z
expect cat ide/vscode/CHANGELOG.md <<'EOF'
# Changelog

## [Unreleased]

## [0.2.0] - 2026-12-08

- Draws [cycles](../../docs/rfcs/0006-cycles.md#3-1) as [VS Code](https://code.visualstudio.com) shows [them](#top).

## [0.1.0] - 2026-12-07

Initial release.

[Unreleased]: https://github.com/kalaninja/kaalang/compare/vscode-v0.2.0...HEAD
[0.2.0]: https://github.com/kalaninja/kaalang/compare/vscode-v0.1.0...vscode-v0.2.0
[0.1.0]: https://github.com/kalaninja/kaalang/commits/vscode-v0.1.0
EOF

bash "${release}" date rustrover 2026-12-08T00:00:00Z
expect cat ide/rustrover/CHANGELOG.md <<'EOF'
# Changelog

## [Unreleased]

## [0.1.0] - 2026-12-08

Initial release.

[Unreleased]: https://github.com/kalaninja/kaalang/compare/rustrover-v0.1.0...HEAD
[0.1.0]: https://github.com/kalaninja/kaalang/commits/rustrover-v0.1.0
EOF

expect bash "${release}" notes vscode 0.2.0 <<'EOF'
- Draws [cycles](https://github.com/kalaninja/kaalang/blob/main/ide/vscode/../../docs/rfcs/0006-cycles.md#3-1) as [VS Code](https://code.visualstudio.com) shows [them](#top).
EOF
