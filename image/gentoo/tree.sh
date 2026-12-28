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
# The host builds these three with one option more than the stage's profile asks for. No other build of them exists.
mkdir -p /etc/portage/{package.use,profile}
printf '%s\n' 'sys-apps/systemd policykit' 'sys-apps/dbus X' 'net-libs/nghttp2 xml' > /etc/portage/package.use/baluarte
# What Gentoo's git and systemd ask for and this system does without. The images from Arch and Debian drop perl too,
# after installing it. Here it would bring the package manager, Python and the compiler with it.
printf '%s\n' dev-lang/perl-5.44.0 app-admin/perl-cleaner-2.31-r3 dev-perl/Error-0.170.300-r1 dev-perl/MailTools-2.220.0 \
  dev-perl/Authen-SASL-2.200.0 virtual/perl-libnet-3.150.0-r3 app-alternatives/gpg-1-r3 sys-auth/polkit-999 \
  > /etc/portage/profile/package.provided
# --usepkgonly: nothing is ever compiled here. A package without a fitting build stops the whole thing. Fitting is
# built with the options of the pinned stage's profile: the host has several builds, some with SELinux.
FEATURES="binpkg-request-signature -ipc-sandbox -network-sandbox -pid-sandbox" PKGDIR=$cache/binpkgs \
  emerge --root="$root" --getbinpkg --usepkgonly --binpkg-respect-use=y --with-bdeps=n --jobs=4 \
  sys-apps/baselayout sys-libs/glibc app-shells/bash sys-apps/coreutils app-misc/ca-certificates sys-fs/dosfstools \
  dev-vcs/git sys-apps/systemd sys-apps/util-linux

# On Gentoo the support library of C comes with the compiler, which no package asks for. Only that file is taken,
# from the pinned stage. glibc opens it by itself, to stop a thread.
cp "$(gcc -print-file-name=libgcc_s.so.1)" "$root/usr/lib64/"

# Leaving packages out must not leave a program without its libraries.
# shellcheck disable=SC2016
chroot "$root" /usr/bin/bash -c '
  missing=0
  for file in /usr/bin/* /usr/sbin/* /usr/libexec/git-core/* /usr/lib/systemd/* /usr/lib/systemd/system-generators/*; do
    [ -f "$file" ] && [ -x "$file" ] && IFS= read -r -n 4 magic < "$file" && [ "$magic" = $'\''\x7fELF'\'' ] || continue
    if found=$(/usr/lib64/ld-linux-x86-64.so.2 --list "$file" 2>&1) && [[ $found != *"not found"* ]]; then continue; fi
    echo "without its libraries: $file: $found"; missing=1
  done
  exit $missing'

(cd "$root/var/db/pkg" && for package in */*; do echo "$package $(cat "$package/BUILD_ID" 2> /dev/null || echo -)"; done) |
  LC_ALL=C sort > "$cache/packages"
cat "$cache/packages"
echo "gentoo: $(wc -l < "$cache/packages") packages"
