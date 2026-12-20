#!/bin/sh
# Carry out one request from standard input in the working directory with Codex and
# nothing of this machine's setup: a Codex home of its own with its own login, an
# empty HOME that hides the user's skills, and no browser, plugins, sub-agents, hooks,
# memories, rules or web search. Its shell runs in a sandbox that writes only to the
# working directory, its own temporary directory there, and ADD_DIR if given, and has
# no network; it may read the machine's files and run its programs. SKILL is "skill" to
# put the kaalang skill in the repository, where Codex finds it.
# Log in once: CODEX_HOME=~/.cache/kaalang-review-codex codex -c cli_auth_credentials_store='"file"' login
# Usage: agent-codex.sh MODEL EFFORT SKILL [ADD_DIR]
set -eu
home="${XDG_CACHE_HOME:-$HOME/.cache}/kaalang-review-codex"
mkdir -p .home .tmp
if [ "$3" = skill ]; then
  mkdir -p .agents/skills
  cp -rL "$(cd "$(dirname "$0")/../.." && pwd)/skills/kaalang" .agents/skills/kaalang
fi
extra=""
[ -z "${4:-}" ] || extra="--add-dir $4"
off=""
for feature in apps browser_use browser_use_external in_app_browser computer_use \
  image_generation view_image multi_agent plugins remote_plugin hooks memories \
  sleep_tool tool_suggest; do
  off="$off --disable $feature"
done
# shellcheck disable=SC2086
exec env -i HOME="$PWD/.home" TMPDIR="$PWD/.tmp" PATH="$HOME/.local/bin:/usr/bin:/bin" LANG=C.UTF-8 CODEX_HOME="$home" \
  codex exec --json --ephemeral --skip-git-repo-check --ignore-user-config --ignore-rules $off $extra \
  --no-subagents -c cli_auth_credentials_store='"file"' -c web_search='"disabled"' \
  -c sandbox_mode='"workspace-write"' -c sandbox_workspace_write.exclude_slash_tmp=true \
  -c approval_policy='"never"' \
  -m "$1" -c model_reasoning_effort="$2" -
