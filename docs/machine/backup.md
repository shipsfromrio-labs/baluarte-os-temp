# Copies of your files

A disk ends, a laptop gets lost, and an agent deletes the wrong folder. Take another disk, one that you can erase:

```
run0 baluarte backup prepare sdb        # once: erases sdb, shows a key, makes the first copy
```

**Write the key down, and not only on this machine.** It is the one thing that opens the copies when this machine is
gone. From then on the machine makes a copy by itself whenever that disk is plugged in, and every day while it stays.
`run0 baluarte backup now` makes one at once, and says when you can unplug the disk. `baluarte status` tells how old the
last one is, and reminds you after two weeks.

| To | Command, as root |
| --- | --- |
| see which copies there are | `baluarte backup list` |
| get a file back | `baluarte backup open`, copy it from `/run/baluarte/backup`, `baluarte backup close` |
| make this machine what it was | `baluarte backup restore COPY`, and restart |
| delete what was there before the restore | `baluarte backup forget` |
| leave out a disk that you added, or not any more | `baluarte backup skip data`, `baluarte backup take data` |

## A new machine from a copy

[Install](disk.md) the system, plug in the disk for copies, put the key in a file, and:

```
run0 baluarte backup list --key FILE
run0 baluarte backup restore ship-0a1b2c3d/2026-12-31T031500Z --key FILE
run0 systemctl reboot
```

It has the people, the settings, the files and the boxes of the old one, and goes on with copies to the same disk. Until
the restart nothing changes, and after it the files from before are still on the disk until you `forget` them.

A disk that you had [added](disk.md#another-disk) comes by itself if you still have it. If not, take a new one for its
files:

```
run0 baluarte disk remove data          # the one that is gone
run0 baluarte disk add sdc data
run0 baluarte backup restore ship-0a1b2c3d.data/2026-12-31T031500Z
```

## What is in a copy

All that is not the system: `/home`, `/root`, `/srv`, `/etc` as you changed it, `/var` with the boxes and the logs. The
disks that you [added](disk.md#another-disk) and that are open get a copy each, called `ship-0a1b2c3d.data`. A copy is
of one moment, although programs go on writing. A database in it looks like after a power cut, which databases
are made for.

The first one takes as long as your files are big. After that only what changed goes over, and still each copy is
complete, so that no old one is needed to read a new one. All copies of the last month stay, and before that the first
one of each month. When the disk is full, the oldest goes. Several machines can use one disk, and one machine several
disks.

## What it does not do

- The disk has to be here. For a copy in another place, take a second disk there, or run a program for that in a
  [box](programs.md): `baluarte box create backup --from docker.io/restic/restic`, with the folders that you share.
- Whoever is root on this machine can also erase the copies on a disk that is plugged in. Unplug it: that is what helps
  against a program that encrypts your files for ransom.
- Subvolumes of btrfs that you made yourself, and an added disk that is closed, are left out, and `now` names them.
- A copy has the logins and keys of the machine. After a restore, do not let both machines run.
- It needs the files on a disk, and not in memory as on the stick.

## How others do it

- [Time Machine](https://support.apple.com/en-us/104984) of macOS copies whenever its disk is there, and makes a new
  computer from it. That is what we took. It keeps every hour of a day too.
- [btrbk](https://github.com/digint/btrbk) and [Snapper](http://snapper.io) use the same `btrfs send` and leave the disk,
  its encryption and the plan to you.
- [restic](https://restic.net) and [Borg](https://www.borgbackup.org) copy to a server that may read nothing. They look
  at every file to find what changed, where btrfs already knows.
- Fedora CoreOS, Flatcar and Bottlerocket bring nothing for this: their machines are made to be thrown away.
