#!/usr/bin/env bash
# Starts one agent on the brief in $1, with the pass in ANTHROPIC_API_KEY. The result goes to standard output.
set -euo pipefail
cd "$(dirname "$0")/.."
read -r model turns usd < <(python3 engine/guard.py limits)

# The commands the agent runs do not see the pass. engine/try_agent.py shows it.
export CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=1
export CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1
export BASH_DEFAULT_TIMEOUT_MS=600000 BASH_MAX_TIMEOUT_MS=3600000
# Whoever gives the pass refuses a request that asks for more than 32000 tokens or that is larger than 600 KB.
# Without these, Claude Code asks for 128000 and lets the conversation grow past that size.
export CLAUDE_CODE_MAX_OUTPUT_TOKENS=32000 CLAUDE_CODE_AUTO_COMPACT_WINDOW=100000

# What cargo downloads goes to a folder that is in the tree and in no patch: the agent cannot write in its home.
export CARGO_HOME="$PWD/target/cargo"

# Read and Edit do not run in the sandbox, and a command may ask to leave it: these close both. The first also hides
# the home from the commands, and with it the compiler.
settings='{
  "permissions": {"blockReadsOutsideWorkingDirectories": true, "blockWritesOutsideWorkingDirectories": true},
  "sandbox": {"allowUnsandboxedCommands": false, "filesystem": {"allowRead": ["~/.cargo/bin", "~/.rustup"]}}
}'

# It takes the place of this shell, which has the pass and would go on reading a file the agent can change.
exec claude --bare --model "$model" --max-turns "$turns" --max-budget-usd "$usd" --settings "$settings" \
  --allowedTools Bash,Read,Edit --permission-prompts none --no-session-persistence --output-format json \
  -p "Your task is at the end. Read AGENTS.md and RULES.md first.
Leave the finished change in the working tree. Do not commit and do not push: a later job takes the
difference, checks it against RULES.md and opens the pull request.
Run \`bash engine/gate.sh\` before you finish. If the task cannot be done as written, change nothing except
a note in docs/notes/ that says what you tried and what stopped you." < "$1"
