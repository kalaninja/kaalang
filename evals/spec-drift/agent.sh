#!/bin/sh
# Carry out one request from standard input in the working directory with Claude Code
# and nothing of this machine's setup. The agent reads, searches and edits files there,
# and in ADD_DIR if given, and runs nothing. SKILL is "skill" to give it the kaalang skill.
# Usage: agent.sh MODEL EFFORT SKILL [ADD_DIR]
set -eu
tools="Read,Edit,Write,Grep,Glob"
plugin=""
[ -z "${4:-}" ] || plugin="--add-dir $4"
if [ "$3" = skill ]; then
  skill="$(cd "$(dirname "$0")/../.." && pwd)/skills/kaalang"
  mkdir -p .skill/.claude-plugin .skill/skills
  echo '{"name": "kaalang"}' > .skill/.claude-plugin/plugin.json
  cp -rL "$skill" .skill/skills/kaalang
  tools="Skill,$tools"
  plugin="$plugin --plugin-dir ./.skill"
fi
# shellcheck disable=SC2086
exec env -i HOME="$HOME" PATH="$HOME/.local/bin:/usr/bin:/bin" LANG=C.UTF-8 \
  CLAUDE_CODE_DISABLE_CLAUDE_MDS=1 CLAUDE_CODE_DISABLE_AUTO_MEMORY=1 \
  CLAUDE_CODE_DISABLE_BUNDLED_SKILLS=1 CLAUDE_CODE_DISABLE_CLAUDE_CODE_SKILL=1 \
  CLAUDE_CODE_DISABLE_CLAUDE_API_SKILL=1 CLAUDE_CODE_DISABLE_POLICY_SKILLS=1 \
  claude -p --model "$1" --effort "$2" --tools "$tools" --restricted \
  --permission-mode acceptEdits $plugin --disallowedTools "Skill(plugin-authoring)" \
  --strict-mcp-config --no-session-persistence --output-format stream-json --verbose
