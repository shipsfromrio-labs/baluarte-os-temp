#!/usr/bin/env bash
# Builds the image into image/out/. Needs only Docker.
# VERSION names the build, and is the date of the packages unless given. OUT is another folder for it.
# BASE=debian takes the packages of Debian testing instead of Arch, from the same day. BASE=gentoo takes Gentoo's
# binary packages built before that day.
set -euo pipefail
cd "$(dirname "$0")"

snapshot=$(cat snapshot)
case ${BASE:-arch} in
  arch) base=(--snapshot "$snapshot") ;;
  debian) base=(--distribution debian --release forky --snapshot "${snapshot//\//}T000000Z") ;;
  gentoo) base=(--distribution custom --base-tree cache/gentoo/root) ;;
  *) echo "BASE is arch, debian or gentoo" >&2; exit 2 ;;
esac
builder=baluarte-builder:${snapshot//\//-}
docker build --quiet --build-arg SNAPSHOT="$snapshot" --tag "$builder" builder > /dev/null
export VERSION=${VERSION:-${snapshot//\//.}} OUT=${OUT:-out}
# The container writes as root. A folder that already exists stays with the user, who also builds in ../target.
mkdir -p "$OUT" cache ../target
run() {
  docker run --rm --privileged --cpus "${BUILD_CPUS:-4}" --volume "$PWD/..:/work" \
    --env VERSION --env OUT --env CARGO_HOME=/work/image/cache/cargo --workdir /work/image "$builder" "$@"
}
[ -f ../kernel/out/vmlinuz ] || run ../kernel/build.sh
if [ "${BASE:-arch}" = gentoo ]; then
  docker build --quiet --tag "baluarte-gentoo:${snapshot//\//-}" gentoo > /dev/null
  docker run --rm --privileged --volume "$PWD/..:/work" "baluarte-gentoo:${snapshot//\//-}" /work/image/gentoo/tree.sh
fi
run cargo build --release --locked --target x86_64-unknown-linux-musl --target-dir ../target/image --bins
# Fixed identities and one date for every file: two builds of the same inputs must give the same bytes.
# Of each base only one server keeps old packages, and it stops answering at times.
for pause in 30 90 -; do
  run mkosi "${base[@]}" --output-directory "$OUT" --image-version "$VERSION" --package-cache-directory cache \
    --seed 5f0a1d5e-6f0b-4f43-8a54-0b7a3c1d9e21 --source-date-epoch "$(date -ud "$snapshot" +%s)" --force "$@" \
    build && break
  [ "$pause" != - ] || exit 1
  sleep "$pause"
done
run ./assemble.sh
