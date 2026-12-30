#!/usr/bin/env bash
# Prints one line for each file of a built image: what it is, its SHA-256 and its name. Two builds with the same
# lines are the same build, and bench/same.py names the lines that differ. OUT is the folder of the build, and
# KERNEL that of its kernel, out or out-machine.
set -euo pipefail
cd "$(dirname "$0")"

snapshot=$(cat snapshot)
docker run --rm --interactive --volume "$PWD/..:/work:ro" --workdir "/work/image/${OUT:-out}" --env "KERNEL=${KERNEL:-out}" \
  "baluarte-builder:${snapshot//\//-}" bash -s << 'END'
set -euo pipefail
sha256sum "../../kernel/$KERNEL/vmlinuz" baluarte.raw system.root.raw update/* | sed 's/^/whole /'
fsck.erofs --extract=/tmp/system system.root.raw > /dev/null
cd /tmp/system
find . ! -type f -printf '%y:%m:%U:%G %l- %p\n' | LC_ALL=C sort -k 3
find . -type f -printf '%m:%U:%G\n%p\n' | while read -r kind && IFS= read -r name; do
  echo "f:$kind $(sha256sum < "$name" | cut -d' ' -f1) $name"
done | LC_ALL=C sort -k 3
END
