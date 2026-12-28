#!/usr/bin/env bash
# Builds the kernel into kernel/out/. Runs inside the image builder; see image/build.sh.
set -euo pipefail
cd "$(dirname "$0")"
here=$PWD
case $KIND in
  lto | cfi | cfi3 | full3 | wide3) export LLVM=1; pacman -S --noconfirm --needed clang lld llvm > /dev/null ;;
  k74) echo "7.4 59e4a4492710120c2bbbb4308a230137d40e5c3addfda656ef443153f02c5db6" > version ;;
esac

read -r version sum < version
source=/var/tmp/linux-$version
mkdir -p cache out "$source"
tarball=cache/linux-$version.tar.xz
[ -f "$tarball" ] || curl -fsSL -o "$tarball" "https://cdn.kernel.org/pub/linux/kernel/v${version%%.*}.x/linux-$version.tar.xz"
echo "$sum  $tarball" | sha256sum --check --quiet
tar xf "$tarball" -C "$source" --strip-components=1

# A program keeps a busy CPU for 0.35 ms on 2 CPUs, and not for 1.4: a short command then waits less for its turn. The
# kernel multiplies this number by 1 + log2(CPUs), and only debugfs could change it later, which this kernel has not.
fair=$source/kernel/sched/fair.c
sed -i 's/^\(\(static \)\?unsigned int \(normalized_\)\?sysctl_sched_base_slice\s*\)= 700000ULL;$/\1= 175000ULL;/' "$fair"
[ "$(grep -c 'sysctl_sched_base_slice\s*= 175000ULL;$' "$fair")" = 2 ] || { echo "$fair has other slices" >&2; exit 1; }

# A service has one share, whatever it does with it. Linux 7 multiplies the share by the CPUs that the service keeps
# busy: a build on two of them then weighs twice as much as the short command that waits for one.
sed -i 's/^\(DEFINE_STATIC_CALL(calc_group_shares, \)calc_concur_shares);$/\1calc_smp_shares);/' "$fair"
grep -q '^DEFINE_STATIC_CALL(calc_group_shares, calc_smp_shares);$' "$fair" ||
  { echo "$fair shares otherwise" >&2; exit 1; }

# Nothing about the machine or the moment of the build may reach the result.
export KBUILD_BUILD_USER=baluarte KBUILD_BUILD_HOST=baluarte KBUILD_BUILD_TIMESTAMP=1970-01-01 KBUILD_BUILD_VERSION=1
export KCFLAGS=-march=x86-64-v3
case $KIND in cfi3 | full3 | wide3) KCFLAGS+=" -O3" ;; esac
[ "$KIND" != wide3 ] || KCFLAGS+=" -mllvm -inline-threshold=600"
cd "$source"
make --silent allnoconfig
scripts/kconfig/merge_config.sh -m .config "$here/base.config" "$here/security.config" "$here/$KIND.config" > /dev/null
make --silent olddefconfig
python3 "$here/check_config.py" .config "$here/base.config" "$here/security.config" || true
python3 "$here/check_config.py" .config "$here/$KIND.config"
[ "${1:-}" != --config-only ] || exit 0

make --silent -j "$(nproc)" bzImage
cp arch/x86/boot/bzImage "$here/out/vmlinuz"
cp .config "$here/out/config"
make --silent kernelrelease > "$here/out/release"
# Every file that the compiler read, for flaws.py. The tools of the build are not in the kernel.
find . \( -path ./scripts -o -path ./tools \) -prune -o -name '.*.cmd' -exec cat {} + |
  grep -oE '[[:alnum:]_./-]+\.[chS]\b' | sed "s|^$source/||; s|^\./||" | sort -u > "$here/out/sources"
