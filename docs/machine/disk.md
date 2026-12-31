# The disk: installing, what stays, encryption

## Install

Start the computer from a stick ([install.md](install.md)), log in, and run `baluarte install` as root. It lists the
disks, asks which one, and shows what is on it. Nothing changes before you type the name of that disk. It never offers
the one it started from. The disk needs 4 GB, and everything on it will be gone.

When it is done, turn the computer off, **take out the stick**, and turn it on again. The stick and the disk hold the
same version, and with both present the kernel cannot tell them apart.

If it stops halfway, the disk does not start, and you run it again.

To answer without being asked, write a file and run `baluarte install <file>`:

```ini
disk=/dev/nvme0n1
# The same name again, without /dev/: the disk that you agree to lose.
erase=nvme0n1
# tpm2, password or no. With password also disk-password=
encrypt=tpm2
baluarte.user=ana
# From openssl passwd -6. Leave it out to log in only with a key.
baluarte.password-hash=$6$...
# As many of these as you have keys.
baluarte.ssh-keys=ssh-ed25519 AAAA... ana@laptop
baluarte.hostname=ship
baluarte.keymap=us
baluarte.timezone=America/Sao_Paulo
```

With `encrypt=tpm2` it prints a line `recovery-key=`. Keep that line, and delete the file: it may hold a password.

You can also write the image straight to the disk, with `dd` or as the disk of a cloud machine. The first start then
takes the rest of the disk for your files, and does so again whenever the disk has grown.

## What stays

| Folder | What happens to it |
| --- | --- |
| `/home`, `/root`, `/srv`, `/var` | they are on the disk, and no update touches them |
| `/etc` | it is the one of the system, with your changes on top; the changes are in `/var/lib/overlays/etc` |
| everything else | it belongs to the system, and nobody can write to it |

A file in `/etc` that you changed stays as you left it, also when an update brings a newer one. Delete your copy from
`/var/lib/overlays/etc` and restart to see the one of the system again.

If the disk has no room for your files, or they cannot be read, the machine starts anyway, with empty folders in memory
that are gone after a restart. It says so on the console and when you log in. `/run/baluarte/state` has the details.
It never erases a partition of files that it cannot open.

## Another disk

For more room than the disk of the system has, or for files that should outlive it:

```
run0 baluarte disk list                 # shows those that nobody uses
run0 baluarte disk add sdb data         # erases sdb, shows a key, and makes it /srv/data for you
```

The folder is there again after every start, and `baluarte status` tells how full it is. A [box](programs.md) can have a
folder in it, as in `run0 baluarte box share db /srv/data/db`. The disk is encrypted with a key that lies on the disk of
the system, so it opens by itself, and alone it says nothing. **Write down the key that `add` shows**: with it another
machine takes the disk as it is, with `run0 baluarte disk adopt data --key FILE`.

| To | Command, as root |
| --- | --- |
| unplug it | `baluarte disk close data` |
| have it back | plug it in, or `baluarte disk open data` |
| let this machine forget it, and leave the files on it | `baluarte disk remove data` |

If the disk is not there, the machine starts without it, and `baluarte status` says so. There is no `/srv/data` then, so
that nothing fills the disk of the system by mistake, and a box that shares a folder of it waits instead of starting
from nothing.

`baluarte backup` copies it too, unless you say `baluarte backup skip data`. Ubuntu and Fedora ask you for a partition,
a `crypttab`, an `fstab` and a `nofail` for the same.

### The same files on two disks

One disk that breaks takes its files with it. A second one keeps them, and can come at any time:

```
run0 baluarte disk mirror data sdc      # erases sdc, and copies there what /srv/data has and will have
```

You go on using the folder meanwhile, and `baluarte disk list` says when both disks have everything. `mirror` shows a
new key, which opens both on another machine. There is as much room as on the smaller of the two.

| When | What happens |
| --- | --- |
| one disk is not there at a start | the folder is there with the other one, and `baluarte status` says so |
| one is pulled out or breaks while it is open | programs go on, and `baluarte status` says so |
| it is back | it joins by itself and gets what it missed. While a program uses the folder that waits for `baluarte disk close data` and `open`, or a restart |
| it is not coming back | put another one in, and `baluarte disk mirror data sdd` |
| one gives back something other than what was written | the other has it right, and the wrong one is mended |

Only the disk with the newest files opens alone. The other one waits for it, so that you never have two halves that
each go on by themselves.

A mirror is no copy: a file that you delete is gone from both. For that there is `baluarte backup`.

Once a month the machine reads all that its disks keep and compares it with its checksums, when nobody else needs them.
A mirror mends itself then. With one disk you learn it while your copy still has the file: `baluarte status`. To do it
now: `baluarte disk check`.

## Encryption

On a computer with a TPM 2, the files that you keep are encrypted unless you say no, and open by themselves on that
computer only. The disk alone, taken out, says nothing. Without a TPM they are not encrypted unless you ask for a
password, which the console then wants at every start, as typed on a US keyboard.

The key is bound to whether and how Secure Boot is on (register 7 of the TPM). While it is off, as it is after an
installation, **somebody who has the whole computer** can start another system on it and open the disk.
`baluarte secure-boot on` closes that: [secure-boot.md](secure-boot.md). So does `password`.

The recovery key opens the disk when the TPM does not: in another computer, or after somebody changed Secure Boot in the
settings of the firmware, as some firmware updates do too. Updates of Baluarte OS do not change that register. The console
then asks for the key at every start, until you bind the disk to the TPM as it is now:

```sh
systemd-cryptenroll --wipe-slot=tpm2 --tpm2-device=auto --tpm2-pcrs=7 /dev/disk/by-partlabel/baluarte-state
```

`baluarte recovery-key` makes a new recovery key, and the old one stops working.

A disk that came from `dd` or from a cloud has no recovery key until you run that command, and the machine reminds you.
The credential `baluarte.encrypt=no` of systemd keeps such a disk from being encrypted. Give it to machines whose disk
you want to copy to others.

## Limits of the alpha

- Copies of a disk that has already started have the same machine identity. Copy the image, not a machine.
- An image written with `dd` does not start from a disk with sectors of 4096 bytes. `baluarte install` works there.
- With the disk full to the last block, `/etc` can be read-only until you delete something.

## Why like this

- The state is one btrfs partition. After a power cut it needs no repair, and it notices when a disk gives back
  something other than what was written, where ext4 only checks its own records.
- There is no initrd, so systemd reads `/etc` before the disk is open. The machine starts into a small target that opens
  it, and then reads everything again and starts the rest. That is also how the machine gets its identity: it is the
  UUID of the partition.
- A mirror is one of btrfs, over two encrypted disks. RAID of the kernel (`mdadm`), which most distributions offer, sees
  that two disks differ and not which one is right. TrueNAS does as we do, with ZFS, which is not part of the kernel.
- [Bottlerocket](https://github.com/bottlerocket-os/bottlerocket/blob/develop/SECURITY_FEATURES.md) keeps `/etc` in
  memory, and has settings instead. That is stricter, and a person who edits a file would lose it.
- [Fedora CoreOS](https://docs.fedoraproject.org/en-US/fedora-coreos/storage/) also binds the disk to register 7.
  [ParticleOS](https://github.com/systemd/particleos) binds it to signed measurements of the system. That needs a
  signing key beside the build, and ours must not live in CI. With Secure Boot and a key of the machine we come to the
  same for whoever starts another system.
- systemd has an installer, `systemd-sysinstall`. It hands the answers over through an initrd, which we do not have.
