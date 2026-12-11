#!/usr/bin/env bash
# The steps of a release: what the release recipes check and publish, in the
# release image, so that publishing again resumes a partial release; what the
# release workflow reads from the tag and the changelogs; and the start of a
# release from a clone, which pushes its tag. Reading the tag and the start
# need only a shell, git, and Node.js.
set -euo pipefail
shopt -s inherit_errexit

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

# Whether the README on stdin links main, whose files move on after a release.
links_main() {
  grep -E "${repository#https://github.com/}/((blob|tree)/)?main/" >/dev/null
}

# The plugins a final crates release publishes besides: every one whose version
# has no tag yet, or has it on HEAD, as a re-run of the release that tagged it
# finds.
new_plugins() {
  local plugin tag
  for plugin in vscode rustrover; do
    tag=${plugin}-v$(version "${plugin}")
    ! git rev-parse --quiet --verify "refs/tags/${tag}" >/dev/null ||
      git tag --points-at HEAD | grep -xF "${tag}" >/dev/null || continue
    echo "${plugin}"
  done
}

# The components a release's tag publishes, as a line for GITHUB_OUTPUT.
target() {
  local tag=$1 component prefix version components plugin
  case ${tag} in
    vscode-v*) component=vscode prefix=vscode-v ;;
    rustrover-v*) component=rustrover prefix=rustrover-v ;;
    v[0-9]*) component=crates prefix=v ;;
    *) fail "${tag} names no component: tag v<version>, vscode-v<version>, or rustrover-v<version>" ;;
  esac
  version=${tag#"${prefix}"}
  [[ ${version} == "$(version "${component}")" ]] ||
    fail "${tag} differs from the ${component} version $(version "${component}")"
  # Only that branch's README links into the files the crates were built from.
  git branch --remotes --contains HEAD --format='%(refname:lstrip=3)' | grep -xF "$(line)" >/dev/null ||
    fail "${tag} is not on $(line): delete the tag, then start the release with just release ${component}-start"
  components=${component}
  if [[ ${component} == crates ]]; then
    # A link into main shows other files once main moves on; a fix may bring one from main.
    ! links_main <README.md || fail "README.md links main: point it at $(line)"
    # The marketplaces take no pre-release: the plugins wait for the final.
    if [[ ${version} != *-* ]]; then
      for plugin in $(new_plugins); do components+=" ${plugin}"; done
    fi
  # A plugin tag pushed by hand after the crates release that published it.
  elif git tag --points-at HEAD | grep -xF "v$(version crates)" >/dev/null; then
    components=
  fi
  echo "components=${components}"
}

# Fails unless a component's changelog dates its version's section.
check_dated() {
  local changelog version
  changelog=$(changelog "$1")
  version=$(version "$1")
  grep -qE "^## \[${version//./\\.}\] - [0-9]{4}-[0-9]{2}-[0-9]{2}$" "${changelog}" ||
    fail "${changelog} has no dated section for ${version}"
}

# Fails unless a plugin's version is a final one its changelog dates.
check_plugin_version() {
  local version
  version=$(version "$1")
  # VS Code Marketplace refuses one, and JetBrains Marketplace would offer it to everyone.
  [[ ${version} != *-* ]] || fail "$1 ${version}: a plugin has no pre-release versions"
  check_dated "$1"
}

# Checks the plugins a crates release also publishes, so that its start refuses
# them before the tag is pushed.
check_crates() {
  local plugin
  check_dated crates
  [[ $(version crates) == *-* ]] || for plugin in $(new_plugins); do check_plugin_version "${plugin}"; done
}

check_plugin() {
  local kaalang crates=() pathspecs=() advice="release the crates too"
  check_plugin_version "$1"
  # The bindings report the workspace's version, so the crates they build from
  # must be that release's, and a final one.
  kaalang=$(version crates)
  [[ ${kaalang} != *-* ]] || fail "kaalang ${kaalang} is a pre-release: a plugin waits for the final"
  git rev-parse --quiet --verify "refs/tags/v${kaalang}^{commit}" >/dev/null ||
    fail "kaalang ${kaalang} has no tag v${kaalang}"
  mapfile -t crates < <(
    cargo tree --quiet --locked -p kaalang-js -e normal,build --target wasm32-unknown-unknown \
      --prefix none --format '{p}' | sed -n "s#.* (${PWD}/\([^)]*\)).*#\1#p" | sort -u |
      grep -vx crates/kaalang-js
  )
  for crate in "${crates[@]}"; do pathspecs+=("${crate}" ":(exclude)${crate}/tests"); done
  [[ $(git symbolic-ref --quiet --short HEAD || true) == "$(line)" ]] || advice+=", or the plugin from $(line)"
  git diff --quiet "v${kaalang}" -- "${pathspecs[@]}" ||
    fail "the bindings' crates changed since v${kaalang}: ${advice}"
}

# The release notes: each component's changelog section for its version, under
# its name when the release publishes several. Relative links point into the
# repository, which the release page is not.
notes() {
  local component changelog base
  local -A names=([crates]=kaalang [vscode]="VS Code extension" [rustrover]="RustRover plugin")
  for component; do
    changelog=$(changelog "${component}")
    base=${repository}/blob/$(line)/
    [[ ${component} == crates ]] || base+="ide/${component}/"
    (($# == 1)) || printf '## %s %s\n\n' "${names[${component}]}" "$(version "${component}")"
    awk -v header="## [$(version "${component}")]" '
      index($0, header) == 1 { s = 1; next }
      s && /^## |^\[[^]]*\]: / { exit }
      s
    ' "${changelog}" | sed '/./,$!d' | sed -E "s#\]\(([^):\#][^):]*)\)#](${base}\1)#g"
  done
}

# The branch every release of a line, plugin fixes, and the skill come from:
# the crates version's major and minor number, which Cargo treats as compatible
# below 1.0.
line() {
  local version
  version=$(version crates)
  echo "release/$(cut -d. -f1,2 <<<"${version}").x"
}

# A commit of HEAD's tree with the README's repository links pointing at the
# line's branch, so that a published crate's page and documentation keep
# linking the files it was built from after they move on main. Takes
# commit-tree's parents and message; leaves the working tree alone.
pointed_at_line() {
  local branch blob index tree
  branch=$(line)
  blob=$(git show HEAD:README.md | sed -E \
    -e "s#(${repository}/(blob|tree))/main/#\1/${branch}/#g" \
    -e "s#(raw\.githubusercontent\.com/${repository#https://github.com/})/main/#\1/${branch}/#g" |
    git hash-object -w --stdin)
  index=$(mktemp -d)/index
  GIT_INDEX_FILE=${index} git read-tree HEAD
  GIT_INDEX_FILE=${index} git update-index --cacheinfo "100644,${blob},README.md"
  tree=$(GIT_INDEX_FILE=${index} git write-tree)
  rm -r "$(dirname "${index}")"
  git commit-tree "${tree}" "$@"
}

# Pushes a component's tag on its line's branch, whose workflow checks and
# publishes it, together with the branch HEAD is on, in one push that lands
# whole or not at all, and not over another push: main's README names the
# line's branch only once it exists. From main, the line's branch takes main's
# tree: opened on it for a line's first version, merged with it afterwards. From
# the line's branch, for a fix main has moved past, the tag goes on its head.
start() {
  local component=$1 tag branch commit refs=()
  git diff --quiet HEAD || fail "the tree differs from HEAD"
  tag=${component}-v$(version "${component}")
  [[ ${component} != crates ]] || tag=v$(version crates)
  branch=$(line)
  case $(git symbolic-ref --quiet --short HEAD || true) in
    main)
      # Before the branch is read: a release from another clone moves it to an
      # origin/main this one lacks.
      git merge-base --is-ancestor refs/remotes/origin/main HEAD || fail "main lacks origin/main: pull it first"
      if [[ $(git rev-parse --quiet --verify "refs/remotes/origin/${branch}^" || true) == "$(git rev-parse HEAD)" ]]; then
        # Main has not moved since the branch took it: the tag joins that commit.
        commit=$(git rev-parse "refs/remotes/origin/${branch}")
      elif git rev-parse --quiet --verify "refs/remotes/origin/${branch}" >/dev/null; then
        # Main's tree replaces the branch's, which must hold nothing main lacks.
        # Main is the first parent, the one git's history follows past an
        # earlier such merge.
        [[ -z $(git log --cherry-pick --right-only --format=%h "HEAD...origin/${branch}" -- ':!README.md') ]] ||
          fail "${branch} has changes main lacks: carry them to main, then record them with git merge -s ours origin/${branch}"
        commit=$(pointed_at_line -p HEAD -p "origin/${branch}" -m "chore: merge main into ${branch}")
      else
        commit=$(pointed_at_line -p HEAD -m "docs: point the README at ${branch}")
      fi
      refs=(HEAD:refs/heads/main "${commit}:refs/heads/${branch}")
      ;;
    "${branch}")
      commit=$(git rev-parse HEAD)
      refs=("HEAD:refs/heads/${branch}")
      ;;
    *) fail "HEAD is on neither main nor ${branch}" ;;
  esac
  [[ ${component} != crates ]] || ! git show "${commit}:README.md" | links_main ||
    fail "README.md links main: point it at ${branch}"
  git push --atomic --quiet origin "${refs[@]}" "${commit}:refs/tags/${tag}"
}

# Tags a plugin's version on HEAD, the release's commit, which its changelog
# links: a crates release pushes only its own tag.
tag_plugin() {
  git push --quiet origin "HEAD:refs/tags/$1-v$(version "$1")"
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
  "notes "?*) notes "${@:2}" ;;
  "sign rustrover") packaged_rustrover signPlugin ;;
  "start crates" | "start vscode" | "start rustrover") start "$2" ;;
  "tag vscode" | "tag rustrover") tag_plugin "$2" ;;
  "publish crates") publish_crates ;;
  "publish rustrover") publish_rustrover ;;
  *) fail "usage: release.sh target <tag> | check <component> | notes <component>... | sign rustrover | start <component> | tag <plugin> | publish <crates|rustrover>" ;;
esac
