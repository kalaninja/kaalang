#!/usr/bin/env bash
# The release recipes' checks, and publication of what a registry does not have
# yet, so that publishing again resumes a partial release. Runs in the release
# image.
set -euo pipefail

fail() {
  echo "error: $*" >&2
  exit 1
}

workspace_version() { cargo pkgid --quiet -p kaalang | sed 's/.*[#@]//'; }

plugin_version() {
  case $1 in
    vscode) node -p 'require("./ide/vscode/package.json").version' ;;
    rustrover) sed -n 's/^version = "\(.*\)"$/\1/p' ide/rustrover/build.gradle.kts ;;
  esac
}

# The non-blank lines of a changelog's `## [Unreleased]` section.
unreleased() {
  awk '/^## /{u = $0 == "## [Unreleased]"; next} /^\[[^]]*\]: /{exit} u && NF' "$1"
}

check_crates() {
  local version
  version=$(workspace_version)
  grep -qE "^## \[${version//./\\.}\] - [0-9]{4}-[0-9]{2}-[0-9]{2}$" CHANGELOG.md ||
    fail "CHANGELOG.md has no dated section for ${version}"
}

check_plugin() {
  local changelog=ide/$1/CHANGELOG.md version kaalang crates=() pathspecs=()
  version=$(plugin_version "$1")
  [[ -n $(unreleased "${changelog}") ]] || fail "${changelog} lists nothing under [Unreleased]"
  ! grep -qF "## [${version}]" "${changelog}" || fail "${changelog} already has a section for ${version}"
  # The bindings report the workspace's version, so the crates they build from
  # must be that release's.
  kaalang=$(workspace_version)
  git rev-parse --quiet --verify "refs/tags/v${kaalang}^{commit}" >/dev/null ||
    fail "kaalang ${kaalang} has no tag v${kaalang}"
  mapfile -t crates < <(
    cargo tree --quiet --locked -p kaalang-js -e normal,build --target wasm32-unknown-unknown \
      --prefix none --format '{p}' | sed -n "s#.* (${PWD}/\([^)]*\)).*#\1#p" | sort -u |
      grep -vx crates/kaalang-js
  )
  for crate in "${crates[@]}"; do pathspecs+=("${crate}" ":(exclude)${crate}/tests"); done
  git diff --quiet "v${kaalang}" -- "${pathspecs[@]}" ||
    fail "the bindings' crates changed since v${kaalang}: release from a release/ branch"
}

on_crates_io() {
  curl --silent --fail "https://index.crates.io/${1:0:2}/${1:2:2}/$1" | grep -qF "\"vers\":\"$2\""
}

publish_crates() {
  local name version packages=()
  while read -r name version; do
    on_crates_io "${name}" "${version}" || packages+=(-p "${name}")
  done < <(cargo metadata --no-deps --format-version 1 --locked | node -e '
    for (const p of JSON.parse(require("fs").readFileSync(0, "utf8")).packages)
      if (p.publish === null) console.log(p.name, p.version);')
  if ((${#packages[@]} == 0)); then
    echo "crates.io has every crate at this version"
    return
  fi
  cargo publish "${packages[@]}"
}

publish_rustrover() {
  local id number version api=https://plugins.jetbrains.com/api/plugins
  id=$(sed -n 's|.*<id>\(.*\)</id>.*|\1|p' ide/rustrover/src/main/resources/META-INF/plugin.xml | head -n 1)
  version=$(plugin_version rustrover)
  number=$(curl --silent --fail "${api}/intellij/${id}" | sed -n 's/^{"id":\([0-9]*\),.*/\1/p' || true)
  if [[ -n ${number} ]] &&
    curl --silent --fail "${api}/${number}/updates?version=${version}" | grep -qF "\"version\":\"${version}\""; then
    echo "JetBrains Marketplace has ${id} ${version}"
    return
  fi
  (cd ide/rustrover && gradle publishPlugin)
}

case "${1:-} ${2:-}" in
  "check crates") check_crates ;;
  "check vscode" | "check rustrover") check_plugin "$2" ;;
  "publish crates") publish_crates ;;
  "publish rustrover") publish_rustrover ;;
  *) fail "usage: release.sh check <crates|vscode|rustrover> | publish <crates|rustrover>" ;;
esac
