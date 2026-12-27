#!/usr/bin/env bash
# Builds the kernel into kernel/out/. Runs inside the image builder; see image/build.sh.
set -euo pipefail
cd "$(dirname "$0")"
here=$PWD

read -r version sum < "version${KVER:+-$KVER}"
out=${KERNEL_OUT:-out}
source=/var/tmp/linux-$version
mkdir -p cache "$out" "$source"
tarball=cache/linux-$version.tar.xz
[ -f "$tarball" ] || curl -fsSL -o "$tarball" "https://cdn.kernel.org/pub/linux/kernel/v${version%%.*}.x/linux-$version.tar.xz"
echo "$sum  $tarball" | sha256sum --check --quiet
tar xf "$tarball" -C "$source" --strip-components=1

# A program keeps a busy CPU for 0.5 ms on 2 CPUs, and not for 1.4: a short command then waits less for its turn. The
# kernel multiplies this number by 1 + log2(CPUs), and only debugfs could change it later, which this kernel has not.
fair=$source/kernel/sched/fair.c
[ -n "${KVER:-}" ] || sed -i 's/^\(\(static \)\?unsigned int \(normalized_\)\?sysctl_sched_base_slice\s*\)= 700000ULL;$/\1= 250000ULL;/' "$fair"
[ -n "${KVER:-}" ] || [ "$(grep -c 'sysctl_sched_base_slice\s*= 250000ULL;$' "$fair")" = 2 ] || { echo "$fair has other slices" >&2; exit 1; }

# Nothing about the machine or the moment of the build may reach the result.
export KBUILD_BUILD_USER=baluarte KBUILD_BUILD_HOST=baluarte KBUILD_BUILD_TIMESTAMP=1970-01-01 KBUILD_BUILD_VERSION=1
export KCFLAGS=-march=x86-64-v3
cd "$source"
make --silent allnoconfig
scripts/kconfig/merge_config.sh -m .config "$here/base.config" "$here/security.config" ${EXTRA:+"$here/$EXTRA"} > /dev/null
make --silent olddefconfig
if [ -n "${EXTRA:-}" ]; then python3 "$here/check_config.py" .config "$here/$EXTRA"
else python3 "$here/check_config.py" .config "$here/base.config" "$here/security.config"; fi
[ "${1:-}" != --config-only ] || exit 0

make --silent -j "$(nproc)" bzImage
cp arch/x86/boot/bzImage "$here/$out/vmlinuz"
cp .config "$here/$out/config"
make --silent kernelrelease > "$here/$out/release"
