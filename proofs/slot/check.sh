#!/usr/bin/env bash
# Proves the model, compares it with its Rust twin, and shows that both would notice a mistake.
# Needs `guizo` and `cargo`. Usage: proofs/slot/check.sh [cases]
set -euo pipefail
cd "$(dirname "$0")/../.."
cases=${1:-20000}
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT

echo "== the proof"
guizo prove -o "$work/slot" proofs/slot

echo "== the twin"
cargo build --quiet --locked --release --package slot
python3 proofs/slot/compare.py "$work/slot" target/release/slot --cases "$cases"

# mistake NAME WANTED FILE OLD NEW [FILE OLD NEW]...: the proof must fail, and say the wanted words.
mistake() {
  local name=$1 wanted=$2 copy=$work/$1/slot
  shift 2
  mkdir "$work/$name"
  cp -r proofs/slot "$copy"
  while [ $# -gt 0 ]; do
    python3 - "$copy/$1" "$2" "$3" <<'E'
import sys
from pathlib import Path
path, old, new = Path(sys.argv[1]), *sys.argv[2:]
text = path.read_text()
assert text.count(old) == 1, f"{old!r} is there {text.count(old)} times"
path.write_text(text.replace(old, new))
E
    shift 3
  done
  if guizo prove -o "$work/$name/out" "$copy" > "$work/$name/log" 2>&1; then
    echo "WRONG: $name was proved"
    exit 1
  fi
  if ! grep -q "$wanted" "$work/$name/log"; then
    head -n 60 "$work/$name/log"
    echo "WRONG: $name was refused for another reason"
    exit 1
  fi
  echo "refused, as it must be: $name"
  grep -m 1 -A 4 "^error" "$work/$name/log"
}

echo "== mistakes in the design: the program and its description agree, and the theorem fails"
mistake kernel-before-its-slot "step_safe d Full" \
  src/main.rt "if disk.hashes && disk.system { Disk { pending" "if disk.hashes { Disk { pending" \
  specs/Lib.antt "step d Full = cond (d.hashes && d.system)" "step d Full = cond d.hashes"
mistake spent-entries-come-first "Safety.antt" \
  src/main.rt "if a.spent { b.spent && b.version < a.version } else { b.spent || b.version < a.version }" \
  "b.version < a.version" \
  specs/Lib.antt "cond a.spent (b.spent && ltb b.version a.version) (b.spent || ltb b.version a.version)" \
  "ltb b.version a.version"

echo "== a mistake in the program alone"
mistake wrong-counter "goal" src/main.rt "disk.left.saturating_sub(1)" "disk.left"

echo "== a mistake in the twin"
cp -r slot "$work/twin"
sed -i 's/self.left -= 1/self.left -= 0/' "$work/twin/src/main.rs"
rustc --edition 2024 -O -o "$work/broken" "$work/twin/src/main.rs"
if python3 proofs/slot/compare.py "$work/slot" "$work/broken" --cases "$cases" 2> "$work/said"; then
  echo "WRONG: the comparison did not notice"
  exit 1
fi
cat "$work/said"
