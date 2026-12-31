#!/usr/bin/env bash
# Builds our own packages, each into the folder out/ of its recipe. Runs inside the image builder; see image/build.sh.
# A recipe here is Arch's, on a commit of the authors that fixes a flaw Arch still has: docs/adr/0001-base.md. It ends
# when Arch has that version or a newer one, and then this stops. It also stops when Arch has any other package than the
# one in the file `base`, which the recipe came from: Arch can patch a fix into an old version. --check looks only at
# that.
set -euo pipefail
cd "$(dirname "$0")"

for recipe in */PKGBUILD; do
  [ -f "$recipe" ] || continue
  name=${recipe%/*}
  ours=$(source "$recipe" && echo "${epoch:+$epoch:}$pkgver-$pkgrel")
  # The builder has the package lists of the day of the snapshot, which are the ones the image takes.
  base=$(pacman -Sddp --print-format %v "$name")
  if [ "$(vercmp "$base" "$ours")" -ge 0 ]; then
    echo "Arch has $name $base, and ours is $ours: remove packages/$name, which is no longer needed" >&2
    exit 1
  fi
  from=$(cat "$name/base")
  if [ "$base" != "$from" ]; then
    echo "Arch has $name $base, and ours came from $from: look whether it has the fixes. If it has them all, remove" \
      "packages/$name. If not, write $base in packages/$name/base" >&2
    exit 1
  fi
  [ "${1:-}" != --check ] || continue

  package=$name-$ours-x86_64.pkg.tar.zst
  [ ! -f "$name/out/$package" ] || continue
  rm -rf "$name/out"
  # Only this build needs these, so they are not in the builder. The 32-bit half of glibc wants the 32-bit gcc.
  grep -q '^\[multilib\]' /etc/pacman.conf ||
    printf '[multilib]\nInclude = /etc/pacman.d/mirrorlist\n' >> /etc/pacman.conf
  needs=$(source "$recipe" && echo "${makedepends[@]}" "${makedepends_x86_64[@]}")
  # The only server with old packages stops answering at times.
  for pause in 30 90 -; do
    # shellcheck disable=SC2086
    pacman -Sy --noconfirm --needed --disable-download-timeout $needs > /dev/null && break
    [ "$pause" != - ] || exit 1
    sleep "$pause"
  done

  # makepkg refuses root. The place, the user and the date reach the package, so they are always the same.
  id maker > /dev/null 2>&1 || useradd --no-create-home --home-dir /var/tmp/maker maker
  mkdir -p cache /var/tmp/maker
  cp -r "$name" /var/tmp/maker/
  chown -R maker: cache /var/tmp/maker
  (
    export SRCDEST=$PWD/cache MAKEFLAGS=-j$(nproc) SOURCE_DATE_EPOCH
    SOURCE_DATE_EPOCH=$(date -ud "$(cat ../image/snapshot)" +%s)
    cd "/var/tmp/maker/$name"
    # The server of the recipe drops people at times. The file `mirror` names another one with the same commits, and
    # makepkg looks at the commit, wherever it came from.
    from=$(source ./PKGBUILD && echo "${source[0]}")
    from=${from#*git+} from=${from%%#*}
    for pause in 30 90 -; do
      runuser -u maker -- makepkg --verifysource --nodeps --noprogressbar --nocolor > ../log 2>&1 && break
      tail -5 ../log >&2
      [ "$pause" != - ] || exit 1
      rm -rf "${SRCDEST:?}/$name"
      runuser -u maker -- git clone --quiet --mirror "$(< mirror)" "$SRCDEST/$name" &&
        runuser -u maker -- git -C "$SRCDEST/$name" remote set-url origin "$from" || sleep "$pause"
    done
    # The authors' tests take longer than all the rest. ORIGIN.md says which of them ran, and when.
    runuser -u maker -- makepkg --nocheck --noprogressbar --nocolor > ../log 2>&1 || { tail -30 ../log >&2; exit 1; }
  )
  mkdir "$name/out"
  cp "/var/tmp/maker/$name/$package" "$name/out/"
done
