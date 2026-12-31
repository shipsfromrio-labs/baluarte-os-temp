# Get Baluarte OS and start it

This is an alpha. Try it on a machine and a disk that you can lose.

You need a 64-bit Intel or AMD computer, or a virtual machine, that starts with UEFI. Each version is a
[release on GitHub](https://github.com/shipsfromrio-labs/baluarte-os-temp/releases) with these files:

| File | For |
| --- | --- |
| `baluarte-machine_<version>.raw.zst` | a USB stick or a disk; compressed |
| `baluarte-machine_<version>.qcow2` | QEMU and clouds that take this format |
| `baluarte-machine_<version>.cdx.json` | the list of packages in it, in the format CycloneDX |
| `SHA256SUMS`, `SHA256SUMS.sig` | checking that you got what we made |
| `baluarte_<version>…` | updates; a machine gets them by itself |

## Check what you downloaded

Put the files in one folder, with
[`release.pub`](../../image/mkosi.profiles/machine/mkosi.conf.d/release/mkosi.extra/usr/lib/baluarte/release.pub)
from this repository, which names who may sign. The first command below checks the signature of the list, and has to
say `Good "baluarte-release" signature for baluarte`. The second one compares your files with the list.

Linux:

```sh
ssh-keygen -Y verify -f release.pub -I baluarte -n baluarte-release -s SHA256SUMS.sig < SHA256SUMS
sha256sum --ignore-missing --check SHA256SUMS
```

macOS:

```sh
ssh-keygen -Y verify -f release.pub -I baluarte -n baluarte-release -s SHA256SUMS.sig < SHA256SUMS
shasum -a 256 --ignore-missing --check SHA256SUMS
```

Windows, in PowerShell. The second command prints the line of the list that fits your file, or nothing if none does:

```powershell
cmd /c "ssh-keygen -Y verify -f release.pub -I baluarte -n baluarte-release -s SHA256SUMS.sig < SHA256SUMS"
Select-String (Get-FileHash baluarte-machine_<version>.raw.zst).Hash SHA256SUMS
```

If either check fails, do not start the file. Download it again, and if it fails again, tell us.

## Write it to a USB stick

This erases the whole stick. Look twice at its name.

- Linux: find the stick with `lsblk`, then
  `zstd --decompress --stdout baluarte-machine_<version>.raw.zst | sudo dd of=/dev/sdX bs=4M conv=fsync status=progress`
- macOS: find it with `diskutil list`, run `diskutil unmountDisk /dev/diskN`, then
  `zstd --decompress --stdout baluarte-machine_<version>.raw.zst | sudo dd of=/dev/rdiskN bs=4m`. `zstd` comes from
  Homebrew.
- Windows: [Rufus](https://rufus.ie) 4.7 or later opens the `.raw.zst` as it is. 7-Zip 24.01 or later unpacks it, for
  other programs.

Then start the computer from the stick. The image has no signature that the firmware of a computer you bought knows, so
turn Secure Boot off in its settings first. `baluarte install` puts the system on a disk of the computer. After that
[Secure Boot can be on](secure-boot.md), with a key of your machine.

## Start it in QEMU

On Linux with KVM and the firmware OVMF, whose path differs from one distribution to another:

```sh
cp /usr/share/OVMF/OVMF_VARS_4M.fd vars.fd
qemu-system-x86_64 -machine q35,accel=kvm -cpu host -m 4G -smp 2 \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
  -drive if=pflash,format=raw,file=vars.fd \
  -drive if=virtio,format=qcow2,file=baluarte-machine_<version>.qcow2 \
  -nic user,model=virtio-net-pci
```

`qemu-img resize baluarte-machine_<version>.qcow2 20G` before the first start gives it room for your files.

## Start it in a cloud

The cloud has to let you bring an image of your own and start it with UEFI.

- OpenStack: `openstack image create --disk-format qcow2 --property hw_firmware_type=uefi --file
  baluarte-machine_<version>.qcow2 baluarte`
- AWS: unpack the `.raw.zst`, put it in S3, turn it into a snapshot with `aws ec2 import-snapshot`, and register that
  with `aws ec2 register-image --boot-mode uefi --architecture x86_64 --virtualization-type hvm --ena-support`.
- Google Cloud: unpack it to a file called `disk.raw`, pack that with `tar --format=oldgnu -Sczf`, and create an image
  from it with `--guest-os-features=UEFI_COMPATIBLE`.

We have not started the alpha in any of these clouds yet. Tell us what happens.

Updates come later by themselves: see [release.md](release.md).
