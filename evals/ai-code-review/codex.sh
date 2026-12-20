#!/bin/sh
# Review one prompt from standard input with Codex and nothing of this machine's setup:
# a Codex home of its own with its own login, an empty HOME that hides the user's skills,
# and no shell, browser, plugins, sub-agents, hooks, memories, rules or web search.
# Code mode has no switch of its own, but fails closed without its host, so the model runs nothing.
# Without a shell Codex cannot open a skill, so run.py puts the skill into the prompt.
# Log in once: CODEX_HOME=~/.cache/kaalang-review-codex codex -c cli_auth_credentials_store='"file"' login
# Usage: codex.sh MODEL EFFORT
set -eu
home="${XDG_CACHE_HOME:-$HOME/.cache}/kaalang-review-codex"
mkdir -p home
off=""
for feature in shell_tool unified_exec unified_exec_tty apps browser_use browser_use_external \
  in_app_browser computer_use image_generation view_image multi_agent plugins remote_plugin \
  hooks memories sleep_tool tool_suggest code_mode_host; do
  off="$off --disable $feature"
done
# shellcheck disable=SC2086
exec env -i HOME="$PWD/home" PATH="$HOME/.local/bin:/usr/bin:/bin" LANG=C.UTF-8 CODEX_HOME="$home" \
  codex exec --json --ephemeral --skip-git-repo-check --ignore-user-config --ignore-rules $off \
  -c cli_auth_credentials_store='"file"' -c agents.enabled=false \
  -c skills.include_instructions=false -c web_search='"disabled"' \
  -c sandbox_mode='"read-only"' -c approval_policy='"never"' \
  -m "$1" -c model_reasoning_effort="$2" -
