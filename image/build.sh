#!/usr/bin/env bash
# Builds the image into image/out/. Needs only Docker.
set -euo pipefail
cd "$(dirname "$0")"

snapshot=$(cat snapshot)
builder=baluarte-builder:${snapshot//\//-}
docker build --quiet --build-arg SNAPSHOT="$snapshot" --tag "$builder" builder > /dev/null
mkdir -p out cache
docker run --rm --privileged --cpus "${BUILD_CPUS:-4}" --volume "$PWD:/work" --workdir /work "$builder" \
  mkosi --snapshot "$snapshot" --output-directory out --package-cache-directory cache --force "$@" build
