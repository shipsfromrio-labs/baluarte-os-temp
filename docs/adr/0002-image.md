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

## How it is built

- **No initrd.** The kernel opens the system itself: its command line carries the dm-verity table
  (`dm-mod.create=`). The command line is inside the kernel image, so one signature covers the kernel and,
  through the root hash, every block of the system. There is no second system to build, sign and update.
- **A changed block stops the machine.** dm-verity panics, the kernel restarts after 5 seconds, and the
  attempt counts against that version.
- **systemd-sysupdate writes the free slot**, the kernel image last. systemd-boot counts three attempts.
  A version is kept when the whole system came up without a failed service; `trial.timer` restarts a
  version that has not proved itself after one minute, because systemd alone does nothing in that case.
- Two watchdogs of QEMU restart a machine that hangs after systemd has started. Between the boot loader
  and that moment nothing watches: a kernel that hangs there needs the host.
- **The boot partition is the weak spot.** UEFI reads only FAT, which has no journal and no checksum. Every
  update clears what an interrupted one left, and `fsck` repairs the partition before each mount.
  `image/test_powercut.py` found each of these needs, listed in
  [the notes](../notes/2026-12-26-prototype.md#updates-and-power-cuts).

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
