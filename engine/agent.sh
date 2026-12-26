#!/usr/bin/env bash
# Starts one agent on the brief in $1, with the key in ANTHROPIC_API_KEY. The result goes to standard output.
set -euo pipefail
cd "$(dirname "$0")/.."
read -r model turns usd < <(python3 engine/guard.py limits)

# The commands the agent runs do not see the key. engine/try_agent.py shows it.
export CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=1
export CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1
export BASH_DEFAULT_TIMEOUT_MS=600000 BASH_MAX_TIMEOUT_MS=3600000

# It takes the place of this shell, which has the key and would go on reading a file the agent can change.
exec claude --bare --model "$model" --max-turns "$turns" --max-budget-usd "$usd" \
  --allowedTools Bash,Read,Edit --permission-prompts none --no-session-persistence --output-format json \
  -p "Your task is in $1. Read AGENTS.md and RULES.md first.
Leave the finished change in the working tree. Do not commit and do not push: a later job takes the
difference, checks it against RULES.md and opens the pull request.
Run \`bash engine/gate.sh\` before you finish. If the task cannot be done as written, change nothing except
a note in docs/notes/ that says what you tried and what stopped you." < /dev/null
