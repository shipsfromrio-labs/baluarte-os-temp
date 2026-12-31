#!/usr/bin/env bash
# Builds the kernel into kernel/out/, or with EDITION=machine the one that also knows hardware, into
# kernel/out-machine/. Runs inside the image builder; see image/build.sh.
set -euo pipefail
cd "$(dirname "$0")"
here=$PWD out=$PWD/out
fragments=("$here/base.config")
if [ "${EDITION:-guest}" != guest ]; then
  # A virtual machine gets the fixes for flaws of the processor from its host, and a computer from its kernel.
  fragments+=("$here/$EDITION.config" /var/tmp/microcode.config)
  out=$here/out-$EDITION
  ./microcode.sh /var/tmp/microcode /var/tmp/microcode.config "$out/licenses"
fi
# What only a test needs, such as radios that are not there: EXTRA=radio. Nobody gets a kernel with this.
[ -z "${EXTRA:-}" ] || fragments+=("$here/$EXTRA.config")
# Of two files that name the same option, the later one counts. So no edition takes back an option of security.
fragments+=("$here/security.config")

read -r version sum < version
source=/var/tmp/linux-$version
mkdir -p cache "$out" "$source"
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
# AMD pays for its fix of SRSO at every return of a function, so the kernel is compiled in one piece and with more of its
# functions inside their callers: fewer returns, and no protection off.
export KCFLAGS="-march=x86-64-v3 -O3"
# Only Clang can build the kernel with checked calls (CONFIG_CFI).
export LLVM=1
cd "$source"
make --silent allnoconfig
scripts/kconfig/merge_config.sh -m .config "${fragments[@]}" > /dev/null
make --silent olddefconfig
python3 "$here/check_config.py" .config "${fragments[@]}"
[ "${1:-}" != --config-only ] || exit 0

make --silent -j "$(nproc)" bzImage
cp arch/x86/boot/bzImage "$out/vmlinuz"
cp .config "$out/config"
make --silent kernelrelease > "$out/release"
# The small programs that its drivers ask for, for the image. Each one names the newest version that it can use.
tr '\0' '\n' < modules.builtin.modinfo | sed -n 's/^[^=]*\.firmware=//p' | sort -u > "$out/firmware"
# Every file that the compiler read, for flaws.py. The tools of the build are not in the kernel.
find . \( -path ./scripts -o -path ./tools \) -prune -o -name '.*.cmd' -exec cat {} + |
  grep -oE '[[:alnum:]_./-]+\.[chS]\b' | sed "s|^$source/||; s|^\./||" | sort -u > "$out/sources"
