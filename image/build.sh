#!/usr/bin/env bash
# Builds the image into image/out/. Needs only Docker.
# VERSION names the build. Unless given, it is the date of the packages and the number in `again`, for a second version
# with the packages of the same day. OUT is another folder for it.
# EDITION=machine builds the edition for hardware and clouds, where a person can log in. The default, guest, is the
# virtual machine that the scoreboard measures.
# BASE=debian takes the packages of Debian testing instead of Arch, from the same day.
set -euo pipefail
cd "$(dirname "$0")"

snapshot=$(cat snapshot)
case ${BASE:-arch} in
  arch) base=(--snapshot "$snapshot") ;;
  debian) base=(--distribution debian --release forky --snapshot "${snapshot//\//}T000000Z") ;;
  *) echo "BASE is arch or debian" >&2; exit 2 ;;
esac
edition=${EDITION:-guest}
case $edition in
  guest) folder=out kernel=../kernel/out ;;
  machine) folder=out-machine kernel=../kernel/out-machine base+=(--profile machine) ;;
  *) echo "EDITION is guest or machine" >&2; exit 2 ;;
esac
builder=baluarte-builder:${snapshot//\//-}
docker build --quiet --build-arg SNAPSHOT="$snapshot" --tag "$builder" builder > /dev/null
export VERSION=${VERSION:-${snapshot//\//.}.$(cat again)} OUT=${OUT:-$folder} EDITION=$edition KERNEL=$kernel
# The container writes as root. A folder that already exists stays with the user, who also builds in ../target.
mkdir -p "$OUT" cache ../target
run() {
  docker run --rm --privileged --cpus "${BUILD_CPUS:-4}" --volume "$PWD/..:/work" \
    --env VERSION --env OUT --env EDITION --env KERNEL --env EXTRA --env CARGO_HOME=/work/image/cache/cargo --workdir /work/image "$builder" "$@"
}
[ -f "$kernel/vmlinuz" ] || run ../kernel/build.sh
# Packages of ours, for a flaw that Arch has not fixed yet. It stops when Arch has the fix.
if [ "${BASE:-arch}" = arch ]; then
  run python3 ../packages/test_build.py --quiet
  run ../packages/build.sh
  for recipe in ../packages/*/PKGBUILD; do
    [ ! -f "$recipe" ] || base+=(--package-directory "${recipe%/*}/out")
  done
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
