#!/usr/bin/env bash
# Makes the files of a release from a build of the edition for machines, and signs the list of them.
# Usage: image/release.sh <build> <key>
#
# <build> is the folder of the build, image/out-machine, or its folder signed/ if image/sign.sh has been there. The
# release goes to image/out-machine/release. Given a finished release instead of a build, this only signs its list
# again with new dates: machines stop trusting a list after DAYS days, 90 unless given.
# <key> is a key of ssh-keygen that image/mkosi.profiles/machine/mkosi.conf.d/release names in release.pub: a private
# one, or the public half of one that ssh-agent or a hardware key holds. SIGNERS is another file with such names.
#
# This runs where the key is, and never in CI. It publishes nothing. Before a release is signed, two builders have to
# agree on it (docs/adr/0005-security.md): bench/same.py compares two builds.
# Needs python3, qemu-img, ssh-keygen and zstd.
set -euo pipefail
[ $# -eq 2 ] || { sed -n '3s/^# //p' "$0" >&2; exit 2; }
build=$(realpath "$1") key=$(realpath "$2")
[ -z "${SIGNERS:-}" ] || SIGNERS=$(realpath "$SIGNERS")
cd "$(dirname "$0")"
here=mkosi.profiles/machine/mkosi.conf.d/release/mkosi.extra/usr/lib/baluarte
signers=${SIGNERS:-$here/release.pub} product=baluarte-machine
fail() { echo "$1" >&2; exit 1; }
case $key in "$(realpath ..)"/*) fail "The key is in the folder of the project, where one mistake publishes it" ;; esac

# Prints whether the list in this folder has a signature that a machine will take.
verify() {
  ssh-keygen -Y verify -f "$signers" -I baluarte -n baluarte-release -s "$1/SHA256SUMS.sig" < "$1/SHA256SUMS"
}
# Signs a list of these lines of sha256sum, in this folder.
sign() {
  local folder=$1 version=$2 files=$3 list
  list=$folder/SHA256SUMS
  # The program that reads this is update/src/main.rs.
  printf '# %s\n' "product: $product" "version: $version" "signed: $(date --utc +%F)" \
    "expires: $(date --utc --date "+${DAYS:-90} days" +%F)" > "$list"
  printf '%s\n' "$files" >> "$list"
  rm -f "$list.sig"
  ssh-keygen -Y sign -f "$key" -n baluarte-release "$list"
  verify "$folder" || { rm "$list.sig"; fail "$signers does not name this key, so no machine would take this release"; }
}

if [ -f "$build/SHA256SUMS" ]; then
  # Only what was signed before is signed again.
  verify "$build"
  (cd "$build" && sha256sum --quiet --check SHA256SUMS)
  version=$(sed -n 's/^# version: //p' "$build/SHA256SUMS")
  sign "$build" "$version" "$(grep -v '^#' "$build/SHA256SUMS")"
  echo "Upload SHA256SUMS and SHA256SUMS.sig to the channel again."
  exit
fi

# image/sign.sh copies only what it signs.
about=$build
[ -f "$about/system.manifest" ] || about=$(dirname "$build")
kernels=("$build"/update/baluarte_*.efi)
version=${kernels[0]##*/baluarte_}
version=${version%.efi}
[ ${#kernels[@]} -eq 1 ] && [[ $version =~ ^[0-9]+(\.[0-9]+)*$ ]] ||
  fail "$build has no update of one version, in numbers with dots between them"
# The files of both editions have the same names. What the kernel is told differs.
while read -r word; do
  grep -qwF -- "$word" "$about/cmdline" || fail "$build is not of the edition for machines: no $word"
done < <(grep -v '^#' mkosi.profiles/machine/cmdline)

release=$about/release
rm -rf "$release"
mkdir "$release"
cp "$build"/update/baluarte_"$version"* "$release/"
zstd --quiet -T0 "$build/baluarte.raw" -o "$release/${product}_$version.raw.zst"
# For virtual machines, ready to start: neither QEMU nor a cloud reads the file above.
qemu-img convert -c -O qcow2 "$build/baluarte.raw" "$release/${product}_$version.qcow2"
# What the image is made of, in the format of https://cyclonedx.org, which the programs that look for flaws read.
kernel=$(cat ../kernel/out-machine/release 2> /dev/null || true)
python3 - "$about/system.manifest" ../Cargo.lock "$version" "$kernel" "$release/${product}_$version.cdx.json" << 'END'
import json
import sys
import tomllib
from datetime import datetime, timezone
from pathlib import Path

manifest, lock, version, kernel, target = sys.argv[1:]
manifest = json.loads(Path(manifest).read_text(encoding="utf-8"))
kind = {"arch": "alpm/arch", "debian": "deb/debian"}[manifest["config"]["distribution"]]
parts = [
    (package["name"], package["version"], f"pkg:{kind}/{package['name']}@{package['version']}")
    for package in manifest["packages"]
]
if not parts:
    sys.exit("the manifest of the build names no package")
crates = tomllib.loads(Path(lock).read_text(encoding="utf-8"))["package"]
parts += [(crate["name"], crate["version"], f"pkg:cargo/{crate['name']}@{crate['version']}")
          for crate in crates if "source" in crate]  # fmt: skip
if kernel:
    parts.append(("linux", kernel.strip(), f"pkg:generic/linux@{kernel.strip()}"))
name = {"type": "operating-system", "name": "Baluarte OS", "version": version}
bill = {
    "bomFormat": "CycloneDX",
    "specVersion": "1.6",
    "version": 1,
    "metadata": {"timestamp": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"), "component": name},
    "components": [{"type": "library", "name": n, "version": v, "purl": p, "bom-ref": p} for n, v, p in parts],
}
Path(target).write_text(json.dumps(bill, indent=1) + "\n", encoding="utf-8")
END
sign "$release" "$version" "$(cd "$release" && sha256sum -- *)"

cat << END
$release is ready. Nothing is published. In this order, so that no machine sees a version before its files:
1. a release with the tag v$version, with every file of that folder;
2. SHA256SUMS and SHA256SUMS.sig also in the release with the tag of the channel, alpha, over the old ones.
Before $(sed -n 's/^# expires: //p' "$release/SHA256SUMS"), sign again: image/release.sh $release <key>, and step 2.
END
