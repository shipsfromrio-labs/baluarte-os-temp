# What it runs on

The edition for machines starts on a computer, in a virtual machine or in a cloud. It has every driver built in: there
is nothing to install later, and a device that is not named here does not work.

**This is an alpha.** Its test runs in QEMU: disks on NVMe, SATA, USB, SCSI and four controllers more, five network
cards, a screen, two kinds of keyboard. The rest of this page is what we built in and have not tried on a real device.

## What it needs

- A processor of the kind called x86-64-v3: from Intel most since 2013, from AMD all since Ryzen. Some cheaper Pentium,
  Celeron and Atom processors, also newer ones, are not, and it does not start on them.
  To check on another Linux: `/lib64/ld-linux-x86-64.so.2 --help | grep v3`.
- Firmware of the kind called UEFI. There is no way to start it on a computer or a cloud machine with only a BIOS.

## What works

| | |
| --- | --- |
| Disks | NVMe, SATA, USB, SD cards and the eMMC of small computers, also behind Intel's VMD |
| Sticks and cards | FAT and exFAT, as they come from the shop, ext4 and Btrfs: `run0 mount /dev/sdb1 /mnt` |
| Network by cable | Intel from 1 to 10 Gbit/s, Realtek, and USB adapters with a Realtek chip |
| Virtual machines | KVM; VMware with disks on NVMe, SATA, LSI Logic parallel or its own controller; Hyper-V of the second generation |
| Clouds | the disks and network cards of AWS (Nitro), Google Cloud and Azure |
| Screen and keyboard | text on the screen that the firmware set up; USB and built-in keyboards |
| Disks with a key | AES by the processor, and a TPM 2 to hold the key |

The computer keeps its clock in UTC, asks the servers of its network for the time, and `time.cloudflare.com` when the
network names none. Nobody signs those answers. Once a week it tells its disks which blocks are free. When memory runs
out, up to 4 GiB of it hold what was not used for a while, compressed.

## What does not work yet

- **Wi-Fi, Bluetooth, sound, fast graphics and sleep.** A laptop needs a cable or a USB adapter, and closing the lid
  does not save its battery.
- Mellanox network cards. Azure works without them, but slower; a server that has nothing else gets no network.
- The older machines of AWS that run on Xen, and RAID controllers of servers.
- Keyboards of a few laptops that are connected through I2C. A USB keyboard works.
- After a crash of the kernel the computer restarts by itself. Before the system has started, nothing restarts one that
  hangs: hold the power button.

## The processor's own flaws

Intel and AMD publish fixes for flaws of their processors, the microcode. This kernel carries them for every processor
that it runs on, and gives the processor its own at each start, before anything else runs. Two exceptions:

- the servers of Intel called Xeon 6, which get theirs with the firmware of the board;
- the newest fixes for some processors of AMD. The kernel takes only those whose sum it knows, since a flaw of these
  processors lets a false one pass.

**We have not seen it work on a real processor yet**: our tests run in virtual machines, where only the host can do this.
See what your processor lacks:

```
grep . /sys/devices/system/cpu/vulnerabilities/*
grep -m 1 microcode /proc/cpuinfo
```

A line of the first command with `Vulnerable`, and above all with `no microcode`, is an open flaw: look for a newer
firmware of the board. The second is the version you have. Intel lists the current ones in its
[release notes](https://github.com/intel/Intel-Linux-Processor-Microcode-Data-Files/blob/main/releasenote.md).

Other systems hand these files to the kernel in an initrd. This kernel takes none, so they are inside it, as in ChromeOS,
and cost it 10 MB of memory. `kernel/microcode.sh` names the versions.

## How it is made

The list of drivers was checked against the kernel of Talos, another system for one purpose. Talos has all but four of
the options named here, most of them as modules that it loads when it finds the device. Here they are in the kernel
itself, so that nothing can load code into it later. The time server is also the one that Talos asks, and the speed of
the serial port, 115200, the one that Fedora CoreOS sets for AWS.

The drivers start before the disk is open, so it matters when one asks for a file with a small program for its card:

| Driver | Asks for a file |
| --- | --- |
| `r8169`, Realtek on the board | when the network starts. The system is open by then, and the file is there |
| `r8152`, Realtek on USB | when the adapter is found. One that is plugged in before the start may be found too early. It then works without the file until somebody plugs it in again |
| `e1000`, `e1000e`, `igb`, `igc`, `ixgbe`, `ena`, `gve`, `vmxnet3`, `hv_netvsc` | never |

`image/test_machine_hardware.py` is the test, and `kernel/machine.config` the list of drivers.
