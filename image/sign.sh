#!/usr/bin/env bash
# Signs a built image, so that firmware which trusts the certificate starts this system and no other.
# Usage: image/sign.sh <key> <certificate>, both in PEM. OUT is the folder of the build, and gets a folder signed/.
#
# A step apart from the build: what two builders compare has no signature, and the key stays on the machine of
# whoever signs. Two files carry a signature, the boot loader and the kernel image. The command line is inside the
# second, with the root hash of the system in it, so that one covers every block of the system too.
set -euo pipefail
key=$(realpath "$1") certificate=$(realpath "$2")
cd "$(dirname "$0")"

snapshot=$(cat snapshot)
docker run --rm --interactive --network none --volume "$PWD/${OUT:-out}:/out" \
  --volume "$key:/run/key:ro" --volume "$certificate:/run/certificate:ro" \
  "baluarte-builder:${snapshot//\//-}" bash -s << 'END'
set -euo pipefail
sign() { sbsign --key /run/key --cert /run/certificate --output "$1" "$1"; }
rm -rf /out/signed
mkdir -p /out/signed/update
cp --sparse=always /out/baluarte.raw /out/signed/
ln /out/update/*.raw /out/signed/update/
cp /out/update/*.efi /out/signed/update/
# systemd-repart starts the first partition, the one that the firmware reads, at 1 MiB.
boot=/out/signed/baluarte.raw@@1M
mcopy -i "$boot" ::EFI/BOOT/BOOTX64.EFI /tmp/
sign /tmp/BOOTX64.EFI
sign /out/signed/update/*.efi
mcopy -o -i "$boot" /tmp/BOOTX64.EFI ::EFI/BOOT/
mcopy -o -i "$boot" /out/signed/update/*.efi ::EFI/Linux/
END
