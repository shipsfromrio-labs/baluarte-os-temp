# What we borrow

Each system below is the best we know at one thing. We take that thing, and note what we leave behind.
Lines without a link come from general knowledge and must be checked before anyone builds on them.

| System | What we take | What we leave |
| --- | --- | --- |
| ChromeOS, [Flatcar, Bottlerocket](https://alexandre-vazquez.com/talos-vs-bottlerocket-vs-flatcar/) | verified read-only system, two slots, automatic return | the Kubernetes focus |
| [Talos](https://alexandre-vazquez.com/talos-linux-guide/) | administration by a typed interface, no login shell | having no way to debug a broken machine |
| NixOS, Guix | the whole system described in one repository, with pinned inputs | their own file layout |
| [StageX](https://codeberg.org/stagex/stagex) | toolchain built from a tiny seed; more than one signer | the small package set |
| [CachyOS](https://www.phoronix.com/review/cachyos-ubuntu-2604-fedora-44) | packages built for modern CPUs, profile-guided builds, kernel tuning | tuning without a measurement on our workload: it [came last in October's comparison](https://www.phoronix.com/review/cachyos-ubuntu2610-fedora45/8) |
| [AerynOS](https://aerynos.com/) | whole-system updates that happen or do not | a new package format |
| [Fedora's sealed images](https://bootc.dev/bootc/building/bootc-sealed-images.7.html) | signed kernel image tied to the system's hash | OSTree |
| [Chimera](https://chimera-linux.org/news/) | small, coherent base; hardening flags everywhere | musl, for its cost in our builds |
| Alpine | small images, few running services | musl and BusyBox |
| [Gentoo](https://wiki.gentoo.org/wiki/Gentoo_Binary_Host_Quickstart) | removing features at build time, only in the packages we build | compiling everything |
| [Debian](https://nhimg.org/reproducible-builds-guide) | reproducibility as a condition to enter, not a wish | the age of its packages |
| [Kata](https://github.com/kata-containers/kata-containers), Firecracker | machines that start from the memory of a booted one, told by VMGENID to draw new randomness | their own small guest system |
| [ParticleOS](https://github.com/systemd/particleos) | a kernel that runs only programs from a verified, signed disk (IPE); the owner's own signing key | building on each user's machine |
| Qubes | one boundary per activity | a VM for each desktop window |
| Tails | an edition that forgets everything at power-off | not now: only after the first edition |
| openSUSE's openQA | every image is booted and used by a test before release | its size: we start with one script |
| SteamOS, Bazzite | an image people keep for years without learning how it works | the games |
