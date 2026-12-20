#!/bin/sh
# Review one prompt from standard input with Claude Code and nothing of this machine's setup:
# no inherited session, settings, plugins, hooks, MCP servers or CLAUDE.md.
# The only skill is kaalang, loaded as a plugin from the empty working directory,
# and Read stays inside that directory. Usage: claude.sh MODEL EFFORT
set -eu
skill="$(cd "$(dirname "$0")/../.." && pwd)/skills/kaalang"
mkdir -p plugin/.claude-plugin plugin/skills
echo '{"name": "kaalang"}' > plugin/.claude-plugin/plugin.json
cp -rL "$skill" plugin/skills/kaalang
exec env -i HOME="$HOME" PATH="$HOME/.local/bin:/usr/bin:/bin" LANG=C.UTF-8 \
  CLAUDE_CODE_DISABLE_CLAUDE_MDS=1 CLAUDE_CODE_DISABLE_AUTO_MEMORY=1 \
  CLAUDE_CODE_DISABLE_BUNDLED_SKILLS=1 CLAUDE_CODE_DISABLE_CLAUDE_CODE_SKILL=1 \
  CLAUDE_CODE_DISABLE_CLAUDE_API_SKILL=1 CLAUDE_CODE_DISABLE_POLICY_SKILLS=1 \
  claude -p --model "$1" --effort "$2" --tools "Skill,Read" --restricted \
  --plugin-dir ./plugin --disallowedTools "Skill(plugin-authoring)" \
  --strict-mcp-config --no-session-persistence --output-format json
