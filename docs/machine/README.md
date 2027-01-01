# The edition for machines

A Linux system for a computer, a virtual machine or a cloud, on which people and their coding agents work. This is an
**alpha**: try it on a machine and a disk that you can lose.

[Get it and start it](install.md), and then:

| To | Command | More |
| --- | --- | --- |
| put it on a disk of the computer | `baluarte install` | [disk.md](disk.md) |
| have more room on another disk | `baluarte disk` | [disk.md](disk.md) |
| get in, and become administrator | `ssh`, `run0` | [login.md](login.md) |
| bring programs of Debian, Ubuntu, Fedora, Arch, Alpine or Docker Hub | `baluarte box` | [programs.md](programs.md) |
| join a network of Wi-Fi | `baluarte wifi` | [wifi.md](wifi.md) |
| join a private network, or give the machine a fixed address | `baluarte vpn` | [network.md](network.md) |
| keep copies of your files on another disk | `baluarte backup` | [backup.md](backup.md) |
| run a service from an image, with its database | `baluarte box service`, `reach`, `publish` | [programs.md](programs.md) |
| make a box from a `Dockerfile` | `baluarte box create app --from .` | [programs.md](programs.md#a-dockerfile) |
| run all that a `compose.yaml` describes | `baluarte compose` | [programs.md](programs.md) |
| let an agent work with those programs and nothing else of yours | `baluarte box agent` | [programs.md](programs.md) |
| let it go on by itself, also after a restart | `baluarte box job` | [programs.md](programs.md) |
| give a box a newer system, and keep its data | `baluarte box renew` | [programs.md](programs.md) |
| do what you do on other systems: name, time zone, timers, people | `hostnamectl` and others | [everyday.md](everyday.md) |
| get the next version, or go back to the one before | `baluarte update`, `baluarte rollback` | [release.md](release.md) |
| see how the machine is, and what ran on it | `baluarte status`, `baluarte history` | [watch.md](watch.md) |
| hear of it elsewhere when something goes wrong | `baluarte tell` | [watch.md](watch.md#somebody-elsewhere) |

## What is different here

- The system is read-only, and the kernel checks every block of it as it reads. A changed one stops the machine.
- An update goes beside the version that runs. If the new one does not prove itself, the old one comes back by itself.
- No program in the system can make whoever starts it an administrator (set-user-id): there is none.
- No password is there from the start, and SSH is off until somebody gives a key.
- A program of another distribution lives in a box, whose root is nobody outside, and sees only the folders you share.
- With a TPM, what you keep is encrypted, and the disk alone does not give it away.

## What this alpha does not do

Security, first:

- There is no signature that the firmware of a computer you bought knows, so Secure Boot has to be off to install. Until
  you turn it on with a key of the machine, somebody who has the whole computer, and not just its disk, can start
  another system on it and read the encrypted disk: [secure-boot.md](secure-boot.md).
- Updates are signed with a key that is only for the alphas. A later release brings the one that stays.
- The fixes for flaws of the processor, the microcode, are in the kernel, and no real processor has taken them from it
  yet. `baluarte status` names the flaws that stay open. In a virtual machine this is up to the host.
- Somebody who writes to the disk from another system can put an older version there: no counter in the TPM forbids it.
- The kernel is shared with every box, as with all containers. A flaw in it is a way out.

Hardware: it needs UEFI and a processor with x86-64-v3 (from Intel most since 2013, from AMD all since Ryzen). There is
no Bluetooth, sound, fast graphics or suspend, and no desktop. [hardware.md](hardware.md) has the list.

Programs: there are no windows and no GPU in a box, and no containers in it either.

Clouds: we have not started it in a real one yet, nor on a real computer. What runs in public on every change are the
tests `image/test_machine_*.py`, in virtual machines.
