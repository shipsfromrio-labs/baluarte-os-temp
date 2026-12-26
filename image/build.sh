#!/usr/bin/env bash
# Builds the image into image/out/. Needs only Docker.
set -euo pipefail
cd "$(dirname "$0")"

snapshot=$(cat snapshot)
builder=baluarte-builder:${snapshot//\//-}
docker build --quiet --build-arg SNAPSHOT="$snapshot" --tag "$builder" builder > /dev/null
mkdir -p out cache
run() {
  docker run --rm --privileged --cpus "${BUILD_CPUS:-4}" --volume "$PWD/..:/work" \
    --env CARGO_HOME=/work/image/cache/cargo --workdir /work/image "$builder" "$@"
}
[ -f ../kernel/out/vmlinuz ] || run ../kernel/build.sh
run cargo build --release --locked --target x86_64-unknown-linux-musl --target-dir ../target/image --bins
run mkosi --snapshot "$snapshot" --output-directory out --package-cache-directory cache --force "$@" build
run ./assemble.sh
