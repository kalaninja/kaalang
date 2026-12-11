#!/usr/bin/env bash
# Checks release.sh's tag reading, changelog checks, release notes, and release
# start in a scratch repository with a bare origin, so that a change to their
# awk and sed fails here rather than in a published crate or release.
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
cat >CHANGELOG.md <<'EOF'
# Changelog

## [Unreleased]

## [0.4.0] - 2026-12-11

Cycles.
EOF
cat >ide/vscode/CHANGELOG.md <<'EOF'
# Changelog

## [Unreleased]

## [0.2.0] - 2026-12-11

- Draws [cycles](../../docs/rfcs/0006-cycles.md#3-1) as [VS Code](https://code.visualstudio.com) shows [them](#top).

## [0.1.0] - 2026-12-07

Initial release.

[Unreleased]: https://github.com/kalaninja/kaalang/compare/vscode-v0.2.0...HEAD
[0.2.0]: https://github.com/kalaninja/kaalang/compare/vscode-v0.1.0...vscode-v0.2.0
[0.1.0]: https://github.com/kalaninja/kaalang/commits/vscode-v0.1.0
EOF
cat >ide/rustrover/CHANGELOG.md <<'EOF'
# Changelog

## [Unreleased]

## [0.1.0] - 2026-12-11

Initial release.

[Unreleased]: https://github.com/kalaninja/kaalang/compare/rustrover-v0.1.0...HEAD
[0.1.0]: https://github.com/kalaninja/kaalang/commits/rustrover-v0.1.0
EOF
cat >README.md <<'EOF'
[Source](https://github.com/kalaninja/kaalang/blob/main/crates/kaalang/src/lib.rs)
[Gallery](https://github.com/kalaninja/kaalang/tree/main/crates/kaalang/examples/gallery)
![Diagram](https://raw.githubusercontent.com/kalaninja/kaalang/main/fizzbuzz.svg)
[CI](https://github.com/kalaninja/kaalang/actions/workflows/ci.yml)
npx skills add kalaninja/kaalang#release/0.4.x
EOF
git init --quiet --initial-branch=main
git config user.name test
git config user.email test
git add .
git commit --quiet --message test
origin=$(mktemp -d)/origin.git
git init --quiet --bare "${origin}"
git remote add origin "${origin}"
git push --quiet origin main

bash "${release}" check crates
sed -i 's/0.4.0/0.4.1/' Cargo.toml
refuses bash "${release}" check crates
git checkout --quiet Cargo.toml
sed -i 's/^## \[0.4.0\] - .*/## [0.4.0]/' CHANGELOG.md
refuses bash "${release}" check crates
git checkout --quiet CHANGELOG.md
# The crates check reads the plugins the release publishes besides, unless a
# pre-release publishes none.
sed -i 's/0.1.0/0.1.1/' ide/rustrover/build.gradle.kts
refuses bash "${release}" check crates
git tag rustrover-v0.1.1
git commit --quiet --allow-empty --message later
bash "${release}" check crates
git reset --quiet --hard HEAD^
git tag --delete rustrover-v0.1.1 >/dev/null
sed -i 's/0.1.0/0.1.1/' ide/rustrover/build.gradle.kts
sed -i 's/0.4.0/0.4.0-rc.1/' Cargo.toml
sed -i 's/\[0.4.0\]/[0.4.0-rc.1]/' CHANGELOG.md
bash "${release}" check crates
git checkout --quiet .
sed -i 's/0.1.0/0.1.0-rc.1/' ide/rustrover/build.gradle.kts
[[ $(bash "${release}" check rustrover 2>&1) == *"no pre-release"* ]] || fail "check rustrover took a pre-release"
sed -i 's/\[0.1.0\]/[0.1.0-rc.1]/' ide/rustrover/CHANGELOG.md
[[ $(bash "${release}" check crates 2>&1) == *"no pre-release"* ]] || fail "check crates took a plugin pre-release"
git checkout --quiet ide
sed -i 's/0.4.0/0.4.0-rc.1/' Cargo.toml
[[ $(bash "${release}" check vscode 2>&1) == *"waits for the final"* ]] || fail "check vscode took a kaalang pre-release"
git checkout --quiet Cargo.toml

expect bash "${release}" notes vscode <<'EOF'
- Draws [cycles](https://github.com/kalaninja/kaalang/blob/release/0.4.x/ide/vscode/../../docs/rfcs/0006-cycles.md#3-1) as [VS Code](https://code.visualstudio.com) shows [them](#top).
EOF
expect bash "${release}" notes vscode rustrover <<'EOF'
## VS Code extension 0.2.0

- Draws [cycles](https://github.com/kalaninja/kaalang/blob/release/0.4.x/ide/vscode/../../docs/rfcs/0006-cycles.md#3-1) as [VS Code](https://code.visualstudio.com) shows [them](#top).

## RustRover plugin 0.1.0

Initial release.
EOF

# Every release is made on its line's branch.
refuses bash "${release}" target v0.4.0
refuses bash "${release}" target vscode-v0.2.0
refuses bash "${release}" target kaalang-0.4.0

sed -i 's/0.4.0/0.4.1/' Cargo.toml
refuses bash "${release}" start crates
git add Cargo.toml
refuses bash "${release}" start crates
git reset --quiet --hard
git switch --quiet --create feature
refuses bash "${release}" start vscode
git switch --quiet main
# A line's first version pushes main and opens its branch on it.
git commit --quiet --allow-empty --message 0.4.0
bash "${release}" start crates
git fetch --quiet --tags origin
[[ $(git rev-parse origin/main) == $(git rev-parse HEAD) ]] || fail "start crates did not push main"
[[ $(git rev-parse v0.4.0) == $(git rev-parse origin/release/0.4.x) ]] || fail "start crates tagged another commit"
[[ $(git rev-parse origin/release/0.4.x^) == $(git rev-parse HEAD) ]] || fail "the branch does not start on main"
[[ -z $(git diff --name-only HEAD origin/release/0.4.x -- ':!README.md') ]] || fail "the branch changed more than README.md"
expect git show origin/release/0.4.x:README.md <<'EOF'
[Source](https://github.com/kalaninja/kaalang/blob/release/0.4.x/crates/kaalang/src/lib.rs)
[Gallery](https://github.com/kalaninja/kaalang/tree/release/0.4.x/crates/kaalang/examples/gallery)
![Diagram](https://raw.githubusercontent.com/kalaninja/kaalang/release/0.4.x/fizzbuzz.svg)
[CI](https://github.com/kalaninja/kaalang/actions/workflows/ci.yml)
npx skills add kalaninja/kaalang#release/0.4.x
EOF
grep -qF blob/main/ README.md || fail "start crates changed the working tree"
# A plugin started on the same main goes on that commit, not on a new one.
bash "${release}" start vscode
git fetch --quiet --tags origin
[[ $(git rev-parse vscode-v0.2.0) == $(git rev-parse v0.4.0) ]] || fail "start vscode made another commit for the same main"
git push --quiet --delete origin vscode-v0.2.0
git tag --delete vscode-v0.2.0 >/dev/null

# A later version from main merges main into the branch.
sed -i 's/0.4.0/0.4.1/' Cargo.toml
git commit --quiet --all --message 0.4.1
bash "${release}" start crates
git fetch --quiet --tags origin
[[ $(git rev-parse v0.4.1) == $(git rev-parse origin/release/0.4.x) ]] || fail "start crates tagged another commit"
[[ $(git rev-parse v0.4.1^1) == $(git rev-parse HEAD) && $(git rev-parse v0.4.1^2) == $(git rev-parse v0.4.0) ]] ||
  fail "start crates did not merge main into the branch"
[[ -z $(git diff --name-only HEAD v0.4.1 -- ':!README.md') ]] || fail "the merge differs from main"
[[ $(git show v0.4.1:README.md) == "$(git show v0.4.0:README.md)" ]] || fail "the merge did not point the README at the branch"
# A branch this clone has not fetched is not replaced.
sed -i 's/0.4.1/0.4.2/' Cargo.toml
git commit --quiet --all --message 0.4.2
git update-ref -d refs/remotes/origin/release/0.4.x
refuses bash "${release}" start crates
git fetch --quiet origin
[[ $(git --git-dir="${origin}" rev-parse release/0.4.x) == $(git rev-parse v0.4.1) ]] || fail "start crates replaced origin's branch"
git reset --quiet --hard origin/main
# A main that lacks origin's, which another clone released onto the branch, is
# told to pull before the branch is read.
git reset --quiet --hard HEAD^
git commit --quiet --allow-empty --message here
[[ $(bash "${release}" start crates 2>&1) == *"pull it first"* ]] || fail "start crates took a main that lacks origin's"
git reset --quiet --hard origin/main
# A refused push pushes nothing.
git commit --quiet --allow-empty --message more
refuses bash "${release}" start crates
[[ $(git --git-dir="${origin}" rev-parse main) == $(git rev-parse HEAD^) ]] || fail "a refused start pushed main"
[[ $(git --git-dir="${origin}" rev-parse release/0.4.x) == $(git rev-parse v0.4.1) ]] || fail "a refused start moved the branch"

# The branch's own change stops main from replacing it, until main has it too.
git switch --quiet --create release/0.4.x origin/release/0.4.x
echo fix >fix
git add fix
git commit --quiet --message fix
git push --quiet origin release/0.4.x
git switch --quiet main
sed -i 's/0.4.1/0.4.2/' Cargo.toml
git commit --quiet --all --message 0.4.2
refuses bash "${release}" start crates
git cherry-pick release/0.4.x >/dev/null
bash "${release}" start crates
git fetch --quiet --tags origin
# A change carried to main by hand is recorded there by an ours merge.
git switch --quiet release/0.4.x
git reset --quiet --hard origin/release/0.4.x
echo more >>fix
git commit --quiet --all --message "fix again"
git push --quiet origin release/0.4.x
git switch --quiet main
echo more >>fix
sed -i 's/0.4.2/0.4.3/' Cargo.toml
git commit --quiet --all --message "0.4.3 with the fix"
refuses bash "${release}" start crates
git merge --quiet --strategy ours --no-edit origin/release/0.4.x
bash "${release}" start crates
git fetch --quiet --tags origin

# A fix main has moved past is released from the branch, which goes along.
git switch --quiet release/0.4.x
git reset --quiet --hard origin/release/0.4.x
# A link into main a fix brings is refused before anything is pushed.
echo '[Guide](https://github.com/kalaninja/kaalang/blob/main/docs/guide.md)' >>README.md
sed -i 's/0.4.3/0.4.4/' Cargo.toml
git commit --quiet --all --message "0.4.4 links main"
refuses bash "${release}" start crates
git reset --quiet --hard origin/release/0.4.x
git commit --quiet --allow-empty --message fix
bash "${release}" start vscode
git fetch --quiet --tags origin
[[ $(git rev-parse vscode-v0.2.0) == $(git rev-parse HEAD) && $(git rev-parse origin/release/0.4.x) == $(git rev-parse HEAD) ]] ||
  fail "start vscode did not push the branch with its tag"

# A crates tag publishes the plugins whose version has no tag, and those a re-run
# of it tagged on HEAD.
expect bash "${release}" target v0.4.3 <<'EOF'
components=crates vscode rustrover
EOF
git tag --force vscode-v0.2.0 HEAD^ >/dev/null
expect bash "${release}" target v0.4.3 <<'EOF'
components=crates rustrover
EOF
sed -i 's/0.4.3/0.4.3-rc.1/' Cargo.toml
expect bash "${release}" target v0.4.3-rc.1 <<'EOF'
components=crates
EOF
echo '[Guide](https://github.com/kalaninja/kaalang/tree/main/docs)' >>README.md
refuses bash "${release}" target v0.4.3-rc.1
git checkout --quiet README.md
# Another line's version is refused on this line's branch.
sed -i 's/0.4.3-rc.1/0.5.0/' Cargo.toml
refuses bash "${release}" target v0.5.0
git checkout --quiet Cargo.toml
expect bash "${release}" target rustrover-v0.1.0 <<'EOF'
components=rustrover
EOF
refuses bash "${release}" target vscode-v0.1.9
# A plugin tag pushed by hand after the crates release that published it
# publishes nothing again.
git switch --quiet --detach v0.4.3
expect bash "${release}" target rustrover-v0.1.0 <<'EOF'
components=
EOF
git switch --quiet release/0.4.x
echo '[Guide](https://github.com/kalaninja/kaalang/tree/main/docs)' >>README.md
refuses bash "${release}" target v0.4.3
git checkout --quiet README.md
echo '![Guide](https://raw.githubusercontent.com/kalaninja/kaalang/main/guide.svg)' >>README.md
refuses bash "${release}" target v0.4.3
git checkout --quiet README.md

# A crates release tags each plugin it published, again on a re-run.
bash "${release}" tag rustrover
bash "${release}" tag rustrover
[[ $(git --git-dir="${origin}" rev-parse rustrover-v0.1.0) == $(git rev-parse HEAD) ]] || fail "tag rustrover tagged another commit"
