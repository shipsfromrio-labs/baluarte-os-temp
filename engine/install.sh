#!/bin/sh
# What the job of an agent needs, beyond what the runner has.
set -eu
npm install --global --no-fund --no-audit @anthropic-ai/claude-code@2.1.354
# With these Claude Code keeps the key from the commands of the agent. It does not start without them.
sudo apt-get update -q
sudo apt-get install -y -q --no-install-recommends bubblewrap socat
# Ubuntu keeps ordinary users from making the namespaces that the isolation is made of.
sudo sysctl -q -w kernel.apparmor_restrict_unprivileged_userns=0
