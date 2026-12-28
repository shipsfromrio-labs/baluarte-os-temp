#!/usr/bin/env bash
# Makes a disk image of CachyOS from the packages it publishes today: of itself it only publishes installers. Needs
# Docker and qemu-img. Writes <target> and, beside it, <target>.manifest with the version of every package.
# Usage: build.sh <target.qcow2>
set -euo pipefail
target=$(realpath "$1")
cd "$(dirname "$0")/../.."

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp -r bench/cachyos/. "$work"
mkdir -p "$work/out" "$work/mkosi.sandbox/usr/share/pacman/keyrings"
# The keys of its packagers, as of one commit of its own repository.
keys=https://raw.githubusercontent.com/CachyOS/CachyOS-PKGBUILDS/bb5e46a2c4ebf0dc0f1c92a84b603bc71529f3a1/cachyos-keyring
for file in cachyos.gpg cachyos-trusted cachyos-revoked; do
  curl -fsSL --retry 3 -o "$work/mkosi.sandbox/usr/share/pacman/keyrings/$file" "$keys/$file"
done
snapshot=$(cat image/snapshot)
builder=baluarte-builder:${snapshot//\//-}
docker build --quiet --build-arg SNAPSHOT="$snapshot" --tag "$builder" image/builder > /dev/null
docker run --rm --privileged --volume "$work:/work" --workdir /work "$builder" mkosi --force build
# The same format as the images of the others.
qemu-img convert -O qcow2 "$work/out/cachyos.raw" "$target"
cp "$work/out/cachyos.manifest" "$target.manifest"
