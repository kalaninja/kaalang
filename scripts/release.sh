#!/usr/bin/env bash
# The steps of a release: what the release recipes check and publish, in the
# release image, so that publishing again resumes a partial release; and what
# the release workflow reads from the tag and the changelogs, which needs only
# a shell, git, and Node.js.
set -euo pipefail

repository=https://github.com/kalaninja/kaalang

fail() {
  echo "error: $*" >&2
  exit 1
}

# The version a component's manifest sets.
version() {
  case $1 in
    crates) sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' Cargo.toml ;;
    vscode) node -p 'require("./ide/vscode/package.json").version' ;;
    rustrover) sed -n 's/^version = "\(.*\)"$/\1/p' ide/rustrover/build.gradle.kts ;;
  esac
}

changelog() {
  if [[ $1 == crates ]]; then echo CHANGELOG.md; else echo "ide/$1/CHANGELOG.md"; fi
}

# The non-blank lines of a changelog's `## [Unreleased]` section.
unreleased() {
  awk '/^## /{u = $0 == "## [Unreleased]"; next} /^\[[^]]*\]: /{exit} u && NF' "$1"
}

# The component a release's tag names, its version, and the branch whose
# commit the tag is, as lines for GITHUB_OUTPUT.
target() {
  local tag=$1 component prefix version branch
  case ${tag} in
    vscode-v*) component=vscode prefix=vscode-v ;;
    rustrover-v*) component=rustrover prefix=rustrover-v ;;
    v[0-9]*) component=crates prefix=v ;;
    *) fail "${tag} names no component: tag v<version>, vscode-v<version>, or rustrover-v<version>" ;;
  esac
  version=${tag#"${prefix}"}
  [[ ${version} == "$(version "${component}")" ]] ||
    fail "${tag} differs from the ${component} version $(version "${component}")"
  # VS Code Marketplace refuses one, and JetBrains Marketplace would offer it to everyone.
  [[ ${component} == crates || ${version} != *-* ]] || fail "${tag}: a plugin has no pre-release versions"
  branch=$(git branch --remotes --contains HEAD --format='%(refname:lstrip=3)' | grep -xE 'main|release/.+' | head -n 1 || true)
  [[ -n ${branch} ]] || fail "${tag} is on neither main nor a release/ branch"
  printf 'component=%s\nversion=%s\nbranch=%s\n' "${component}" "${version}" "${branch}"
}

check_crates() {
  local version
  version=$(version crates)
  grep -qE "^## \[${version//./\\.}\] - [0-9]{4}-[0-9]{2}-[0-9]{2}$" CHANGELOG.md ||
    fail "CHANGELOG.md has no dated section for ${version}"
}

check_plugin() {
  local changelog version kaalang crates=() pathspecs=()
  changelog=$(changelog "$1")
  version=$(version "$1")
  [[ -n $(unreleased "${changelog}") ]] || fail "${changelog} lists nothing under [Unreleased]"
  ! grep -qF "## [${version}]" "${changelog}" || fail "${changelog} already has a section for ${version}"
  # The bindings report the workspace's version, so the crates they build from
  # must be that release's.
  kaalang=$(version crates)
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

# Turns a plugin's `## [Unreleased]` into its version and the day of the
# release's UTC timestamp, which a re-run shares, and adds the compare links at
# the end. The RustRover plugin's Gradle changelog plugin does the same, so its
# own patchChangelog then finds nothing to do.
date_changelog() {
  local changelog version previous
  changelog=$(changelog "$1")
  version=$(version "$1")
  previous=$(sed -n 's/^## \[\([0-9][^]]*\)\].*/\1/p' "${changelog}" | head -n 1)
  awk -v version="${version}" -v date="${2%%T*}" -v previous="${previous}" \
    -v base="${repository}" -v tag="$1-v" '
    function links() {
      print "[Unreleased]: " base "/compare/" tag version "...HEAD"
      if (previous == "") print "[" version "]: " base "/commits/" tag version
      else print "[" version "]: " base "/compare/" tag previous "..." tag version
      linked = 1
    }
    $0 == "## [Unreleased]" { print; print ""; print "## [" version "] - " date; next }
    /^\[Unreleased\]: / { next }
    /^\[[^]]*\]: / && !linked { links() }
    { print }
    END { if (!linked) { print ""; links() } }
  ' "${changelog}" >"${changelog}.new"
  mv "${changelog}.new" "${changelog}"
}

# A version's section of a component's changelog, as release notes: relative
# links point into the repository, which the release page is not.
notes() {
  local changelog base=${repository}/blob/main/
  changelog=$(changelog "$1")
  [[ $1 == crates ]] || base+="ide/$1/"
  awk -v header="## [$2]" '
    index($0, header) == 1 { s = 1; next }
    s && /^## |^\[[^]]*\]: / { exit }
    s
  ' "${changelog}" | sed '/./,$!d' | sed -E "s#\]\(([^):\#][^):]*)\)#](${base}\1)#g"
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
  # `just release crates-package` verified them, where the token is not.
  cargo publish --no-verify "${packages[@]}"
}

# Runs Gradle tasks on the RustRover plugin's zip that `just release
# rustrover-package` built, without building it again.
packaged_rustrover() {
  local zip
  zip=build/distributions/kaalang-$(version rustrover).zip
  (cd ide/rustrover && gradle "$@" -x buildPlugin -Pdistribution="${zip}")
}

publish_rustrover() {
  local id number version api=https://plugins.jetbrains.com/api/plugins
  id=$(sed -n 's|.*<id>\(.*\)</id>.*|\1|p' ide/rustrover/src/main/resources/META-INF/plugin.xml | head -n 1)
  version=$(version rustrover)
  number=$(curl --silent --fail "${api}/intellij/${id}" | sed -n 's/^{"id":\([0-9]*\),.*/\1/p' || true)
  if [[ -n ${number} ]] &&
    curl --silent --fail "${api}/${number}/updates?version=${version}" | grep -qF "\"version\":\"${version}\""; then
    echo "JetBrains Marketplace has ${id} ${version}"
    return
  fi
  packaged_rustrover publishPlugin
}

case "${1:-} ${2:-}" in
  "target "?*) target "$2" ;;
  "check crates") check_crates ;;
  "check vscode" | "check rustrover") check_plugin "$2" ;;
  "date vscode" | "date rustrover") date_changelog "$2" "${3:?usage: release.sh date <plugin> <published-at>}" ;;
  "notes "?*) notes "$2" "${3:?usage: release.sh notes <component> <version>}" ;;
  "sign rustrover") packaged_rustrover signPlugin ;;
  "publish crates") publish_crates ;;
  "publish rustrover") publish_rustrover ;;
  *) fail "usage: release.sh target <tag> | check <component> | date <plugin> <published-at> | notes <component> <version> | sign rustrover | publish <crates|rustrover>" ;;
esac
