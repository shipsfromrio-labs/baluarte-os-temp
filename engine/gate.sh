#!/usr/bin/env bash
# The gate every change passes, in CI and before an agent's pull request.
set -euo pipefail
cd "$(dirname "$0")/.."

python3 -m unittest discover -s engine
python3 -m unittest discover -s bench
python3 -m unittest discover -s kernel
python3 engine/guard.py backlog > /dev/null

if [ -f Cargo.toml ]; then
  cargo fmt --all --check
  cargo clippy --workspace --all-targets --locked -- -D warnings
  cargo test --workspace --locked
fi
