#!/usr/bin/env bash
# Puts the system's tree into image/cache/gentoo/root from Gentoo's binary packages. mkosi takes it from there:
# it cannot install Gentoo's packages itself. Runs inside image/gentoo/Dockerfile; see image/build.sh.
set -euo pipefail
cd "$(dirname "$0")"

host=https://distfiles.gentoo.org/releases/amd64/binpackages/23.0/x86-64-v3
cache=$(cd .. && pwd)/cache/gentoo
root=$cache/root
PYTHONDONTWRITEBYTECODE=1 python3 -m unittest -q test_cut

mkdir -p "$cache"/{binpkgs,index}
# The index is kept beside the packages: a second build of one checkout asks the host nothing.
[ -f "$cache/index/whole" ] || {
  wget --quiet --tries=4 --output-document="$cache/index/part" "$host/Packages"
  mv "$cache/index/part" "$cache/index/whole"
}
PYTHONDONTWRITEBYTECODE=1 python3 cut.py "$cache/index/whole" "$(cat ../snapshot)" "$host" "$cache/index/Packages"

rm -rf /etc/portage/binrepos.conf
printf '[gentoo]\nsync-uri = file://%s\nverify-signature = true\n' "$cache/index" > /etc/portage/binrepos.conf
rm -rf "$root"
mkdir -p "$root"/{etc,usr/{bin,sbin,lib,lib64},var}
ln -s usr/bin "$root/bin"
ln -s usr/sbin "$root/sbin"
ln -s usr/lib "$root/lib"
ln -s usr/lib64 "$root/lib64"
# Only one set of locales: the package would otherwise make every one of them.
echo "C.UTF-8 UTF-8" > "$root/etc/locale.gen"

# The signatures are checked with the keyring of the pinned stage. Left alone, portage makes one inside the new tree,
# with a key of its own that would differ in every build.
printf 'PORTAGE_TRUST_HELPER="true"\nBINPKG_GPG_VERIFY_GPG_HOME="/etc/portage/gnupg"\n' >> /etc/portage/make.conf
# --usepkgonly: nothing is ever compiled here. A package without a fitting build stops the whole thing. Fitting is
# built with the options of the pinned stage's profile: the host has several builds, some with SELinux.
FEATURES="binpkg-request-signature -ipc-sandbox -network-sandbox -pid-sandbox" PKGDIR=$cache/binpkgs \
  emerge --root="$root" --getbinpkg --usepkgonly --binpkg-respect-use=y --with-bdeps=n --jobs=4 \
  sys-apps/baselayout sys-libs/glibc app-shells/bash sys-apps/coreutils app-misc/ca-certificates sys-fs/dosfstools \
  dev-vcs/git sys-apps/systemd sys-apps/util-linux

# On Gentoo the support library of C comes with the compiler, which no package asks for. Only that file is taken,
# from the pinned stage. glibc opens it by itself, to stop a thread.
cp "$(gcc -print-file-name=libgcc_s.so.1)" "$root/usr/lib64/"

(cd "$root/var/db/pkg" && for package in */*; do echo "$package $(cat "$package/BUILD_ID" 2> /dev/null || echo -)"; done) |
  LC_ALL=C sort > "$cache/packages"
cat "$cache/packages"
echo "gentoo: $(wc -l < "$cache/packages") packages"
