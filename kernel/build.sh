#!/usr/bin/env bash
# Builds the kernel into kernel/out/. Runs inside the image builder; see image/build.sh.
set -euo pipefail
cd "$(dirname "$0")"
here=$PWD

read -r version sum < version
source=/var/tmp/linux-$version
mkdir -p cache out "$source"
tarball=cache/linux-$version.tar.xz
[ -f "$tarball" ] || curl -fsSL -o "$tarball" "https://cdn.kernel.org/pub/linux/kernel/v${version%%.*}.x/linux-$version.tar.xz"
echo "$sum  $tarball" | sha256sum --check --quiet
tar xf "$tarball" -C "$source" --strip-components=1

# Nothing about the machine or the moment of the build may reach the result.
export KBUILD_BUILD_USER=baluarte KBUILD_BUILD_HOST=baluarte KBUILD_BUILD_TIMESTAMP=1970-01-01 KBUILD_BUILD_VERSION=1
export KCFLAGS=-march=x86-64-v3
cd "$source"
make --silent allnoconfig
scripts/kconfig/merge_config.sh -m .config "$here/base.config" "$here/security.config" > /dev/null
make --silent olddefconfig
python3 "$here/check_config.py" .config "$here/base.config" "$here/security.config"
[ "${1:-}" != --config-only ] || exit 0

make --silent -j "$(nproc)" bzImage
cp arch/x86/boot/bzImage "$here/out/vmlinuz"
cp .config "$here/out/config"
make --silent kernelrelease > "$here/out/release"
