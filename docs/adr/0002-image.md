# 0002: One signed, read-only image with two slots

Status: proposed.

## Decision

1. The first edition is a **KVM guest that hosts coding agents**. It is the edition CI can boot and
   measure on every change. Desktop, live USB and router editions wait until it leads the scoreboard.
2. UEFI boot, systemd-boot, and one signed kernel image that carries its command line.
3. The system lives in a read-only partition checked by dm-verity. State lives apart, and a machine
   without its state still boots.
4. Two slots. An update is written to the idle one, tried once, and kept only after the new system
   reports that it works. Otherwise the next boot returns to the old one.
5. No shell login by default. Administration goes through a typed interface (0004); a debugging image
   with a shell is a separate build.
6. systemd is the init. Its boot counting, sysupdate and unit sandboxing are the parts we would
   otherwise have to write.

## Lessons kept

On a cloud machine with a legacy BIOS, GRUB saw only the boot disk, so a second slot on another disk
never started. Both slots therefore live on the same disk.

## Alternatives

- bootc with sealed images: close to this design and moving fast, but its sealed desktop images are
  [still test images](https://planet.kde.org/siosms-blog-2026-04-27-sealed-fedora-atomic-desktop-bootable-container-images/).
  Reviewed again when T07 starts.
- AerynOS's moss: replaces `/usr` in one atomic step without a second slot. Elegant, but the project
  is [still described as alpha](https://www.linuxpromagazine.com/index.php/Issues/2026/307/AerynOS), and the
  running system is not verified by dm-verity.
- Snapshots of a writable system: easier to change in place, and that is the property we want to lose.
