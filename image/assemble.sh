#!/usr/bin/env bash
# Joins the kernel and the verified system into one bootable disk, baluarte.raw, and into the files of an
# update, update/. Both go to image/$OUT.
# Runs inside the image builder; see image/build.sh.
#
# The kernel opens the system by itself: its command line carries the dm-verity table, so there is no
# initrd. The command line lives inside the kernel image, so whoever signs that image signs the system.
set -euo pipefail
cd "$(dirname "$0")"

version=$VERSION out=$PWD/$OUT
root=$out/system.root.raw verity=$out/system.verity.raw
hash=$(cat "$out/system.roothash")
uuid() { sed -E 's/(.{8})(.{4})(.{4})(.{4})(.{12})/\1-\2-\3-\4-\5/' <<< "$1"; }
root_uuid=$(uuid "${hash:0:32}")
verity_uuid=$(uuid "${hash:32:32}")
salt=$(veritysetup dump "$verity" | awk '$1 == "Salt:" { print $2 }')
bytes=$(stat -c %s "$root")

target="verity 1 PARTUUID=$root_uuid PARTUUID=$verity_uuid 4096 4096 $((bytes / 4096)) 1 sha256 $hash $salt 1 panic_on_corruption"
cmdline="dm-mod.create=\"root,,,ro,0 $((bytes / 512)) $target\" dm-mod.waitfor=PARTUUID=$root_uuid,PARTUUID=$verity_uuid"
cmdline+=" root=/dev/dm-0 ro rootfstype=erofs init=/usr/lib/systemd/systemd quiet systemd.crash_action=reboot systemd.show_status=error"
# systemd reads new mounts at most 5 times a second, and then pauses for the rest of it. Services with
# credentials alone reach that at boot, and /var waited 0.85 s. The kernel hands unknown words to systemd.
cmdline+=" SYSTEMD_DEFAULT_MOUNT_RATE_LIMIT_BURST=100"
if [ "$EDITION" = guest ]; then
  cmdline+=" console=ttyS0 systemd.volatile=state"
  # systemd asks the console what terminal it is, and then how large, and waits 333 ms for each answer. Nobody
  # sits at a serial port to give one. A terminal called dumb is not asked. And nobody can log in there.
  cmdline+=" TERM=dumb systemd.getty_auto=no"
  # Once ACPI has named the PCI buses, the kernel still looks for a device on each of the other 255 there can be. In a
  # virtual machine that is 8,160 questions to the host, about 0.2 s, for firmware that hides a bus.
  cmdline+=" pci=lastbus=0"
else
  cmdline+=" $(sed '/^#/d' "mkosi.profiles/$EDITION/cmdline" | paste -sd ' ')"
fi
# Memory comes in pieces of 2 MiB where a program has room for one, and otherwise in pieces of 16 to 64 KiB, not of 4.
# The kernel then stops a program less often to give it memory. Only the command line can ask for the smaller sizes.
cmdline+=" thp_anon=16K,32K,64K:always;2M:inherit"

work=$(mktemp -d)
trap 'rm -r "$work"' EXIT
mkdir -p "$work"/{definitions,esp/EFI/BOOT,esp/EFI/Linux,esp/loader}
cp /usr/lib/systemd/boot/efi/systemd-bootx64.efi "$work/esp/EFI/BOOT/BOOTX64.EFI"
# Without a menu nobody can edit the command line, and the loader does not wait 100 ms for a key.
# A power cut while the loader counts an attempt can leave a kernel image with its short name only, BALUAR~2.EFI, and
# so without a counter. It would start as if it had proved itself. The pattern passes over it for as long as a version
# with a whole name can start.
printf '%s\n' "timeout menu-disabled" "preferred baluarte_*" > "$work/esp/loader/loader.conf"
ukify build --linux "$KERNEL/vmlinuz" --uname "$(cat "$KERNEL/release")" --cmdline "$cmdline" \
  --os-release "$(printf 'ID=baluarte\nNAME="Baluarte OS"\nPRETTY_NAME="Baluarte OS %s"\nVERSION_ID=%s\n' "$version" "$version")" \
  --output "$work/esp/EFI/Linux/baluarte_$version.efi" > /dev/null

partition() { printf '[Partition]\n%s\n' "$2" > "$work/definitions/$1.conf"; }
partition 00-esp $'Type=esp\nFormat=vfat\nCopyFiles=/esp:/\nSizeMinBytes=128M\nSizeMaxBytes=128M'
system=$'Type=root\nSizeMinBytes=1G\nSizeMaxBytes=1G'
hashes=$'Type=root-verity\nSizeMinBytes=16M\nSizeMaxBytes=16M'
partition 10-a "$system
Label=baluarte_$version
UUID=$root_uuid
CopyBlocks=$root"
partition 11-a-verity "$hashes
Label=baluarte_$version
UUID=$verity_uuid
CopyBlocks=$verity"
# systemd-sysupdate takes a partition with this label for a free slot.
partition 20-b "$system"$'\nLabel=_empty'
partition 21-b-verity "$hashes"$'\nLabel=_empty'

rm -f "$out/baluarte.raw"
SOURCE_DATE_EPOCH=$(date -ud "$(cat snapshot)" +%s) systemd-repart --empty=create --size=auto --dry-run=no \
  --offline=yes --seed="$root_uuid" --definitions="$work/definitions" --copy-source="$work" "$out/baluarte.raw" > /dev/null
echo "$cmdline" > "$out/cmdline"

# The names tell systemd-sysupdate the version and the partition UUID; see sysupdate.d in mkosi.extra.
rm -rf "$out/update"
mkdir "$out/update"
ln "$root" "$out/update/baluarte_${version}_$root_uuid.root.raw"
ln "$verity" "$out/update/baluarte_${version}_$verity_uuid.verity.raw"
cp "$work/esp/EFI/Linux/baluarte_$version.efi" "$out/update/"
