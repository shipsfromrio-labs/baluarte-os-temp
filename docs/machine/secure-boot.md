# Secure Boot

With Secure Boot, the firmware of a computer starts only programs that somebody it trusts has signed. As it is sold, it
trusts its maker and Microsoft. Baluarte OS has no signature of theirs. Instead, your machine can sign the system
itself, with a key that is made on it and never leaves it. The firmware then starts that and nothing else.

What you get: whoever has your computer cannot start another system on it and have the TPM open the disk. Without Secure
Boot they can: [disk.md](disk.md) says why.

## Turn it on

The system has to be on a disk of the computer: `baluarte install`. Then:

1. `systemctl reboot --firmware-setup` opens the settings of the firmware. Under Secure Boot, look for `Setup Mode`,
   `Clear keys`, `Delete all keys` or `Delete PK`. The words differ, and the firmware has no owner after that. Virtual
   machines often start like that.
2. `run0 baluarte secure-boot on` makes the key, signs the boot loader and both versions of the system, and gives the
   key to the firmware.
3. `systemctl reboot`, and `baluarte secure-boot` says that it is on. Some firmware also has a switch for it: then the
   machine tells you, and `run0 baluarte secure-boot on` once more prepares that step.

You type no recovery key for this. Updates go on as before: the machine checks that a version comes from us, and then
signs it for its own firmware. `baluarte rollback` works too.

`run0 baluarte secure-boot off` takes the key out of the firmware. Do that before you put another system on the
computer: its firmware would not start the stick. Without the machine, the settings of the firmware can do the same.

## Cards with programs of their own

Some cards for graphics, network or disks bring a program that the firmware runs before any system, signed by way of
Microsoft. Without that signature the screen can stay dark. The TPM keeps a list of what ran, so the machine looks
there. If a card has such a program, or there is no TPM to ask, the firmware goes on trusting the certificates it had,
beside the key of the machine, and the command says so. `baluarte secure-boot on --alone` trusts the key of the machine
alone.

The disk is safe in both cases: the TPM also notes with whose certificate the boot loader was accepted.

## What it does not do

- Whoever becomes root on the running machine can use the key, and sign what they like. No key that signs updates by
  itself can avoid that.
- On a disk that is not encrypted, the key can be read by whoever takes the disk out. The command says so.
- Between `on` or `off` and the end of the next start, the disk opens on this TPM whatever starts. BitLocker of Windows
  does the same when it is suspended, and there the key lies open on the disk. Restart soon.
- An older version that this machine once signed still starts. No counter forbids it yet.
- Firmware has flaws of its own. Secure Boot is as good as the one that checks.
- We have tried it in virtual machines, and on no real computer yet.

## How others do it

- [Ubuntu](https://wiki.ubuntu.com/UEFI/SecureBoot), Fedora and Debian start with `shim`, which Microsoft signs. It
  works without touching the firmware, and the firmware then starts every system that Microsoft ever signed.
- [sbctl](https://github.com/Foxboron/sbctl) for Arch Linux makes keys on the machine as we do, and you add what is to
  be signed. It has the same warning about cards.
- [systemd](https://www.freedesktop.org/software/systemd/man/latest/systemd-boot.html) can give the firmware keys from
  the boot loader. On real computers it asks at a menu, which our boot loader does not have.
