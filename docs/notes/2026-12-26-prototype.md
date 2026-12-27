# The first prototype, and what it measured

2026-12-26. Everything here ran on two private machines that were busy with other work. **None of it is a
result for the scoreboard:** those need a public run that anyone can open. It says that the design works, and
roughly where it stands.

## Against three published systems

`bench/compare.py`, 10 rounds, the four systems one after another in each round, 2 CPUs and 1 GiB each.
Medians; in brackets, the 95% interval of the difference to ours.
The raw samples are in [2026-12-26-compare.json](2026-12-26-compare.json).

| | Ours | Debian 13 | Ubuntu 26.04 minimal | Flatcar stable |
| --- | ---: | ---: | ---: | ---: |
| Power-on until ready, ms | 6,241 | 14,759 (+7,230 to +17,088) | 17,427 (+9,553 to +17,689) | 34,511 (+24,522 to +31,417) |
| CPU time of the whole machine until then, ms | 6,320 | 17,990 (+10,785 to +13,810) | 26,965 (+19,360 to +26,230) | 46,870 (+37,070 to +45,930) |
| Memory in use, MiB | 195 | 275 (+75 to +90) | 321 (+123 to +132) | 393 (+194 to +202) |
| Processes | 78 | 118 (+39 to +42) | 117 (+37 to +44) | 169 (+90 to +92) |
| CPU time to start and end a `bash`, µs | 1,284 | 1,412 (-193 to +274, a tie) | 1,741 (+77 to +910) | 1,433 (-132 to +369, a tie) |
| Download, MB | 113 | 342 | 404 | 588 |

Read it with care:

- The rivals are general cloud images. They set up networks, users and disks that ours does not have, and most
  of the difference is that work. A fair rival is one of them trimmed for the same job, and nobody has made it.
- Fedora CoreOS answered in 5 rounds of an earlier run: ready in 35,356 ms where ours took 3,754, with 463 MiB
  where ours used 196. That run stopped in its sixth round, when CoreOS did not start in 300 s
  ([samples](2026-12-26-compare-coreos.json), where `before` is ours one build earlier). CachyOS was not measured.
- Our 113 MB are the system, its hashes and the kernel image, compressed inside the system. The rivals' numbers
  are the files they publish.
- `spawn` is no win: two of the three rivals tie. `build`, `worktree`, `exposure` and `toolcall` with every CPU busy
  have no comparison yet.

## From the memory of a booted machine

`bench/restore.py` freezes one booted machine and starts others from its memory. 20 clones on a busy machine
that is itself virtual:

| | |
| --- | ---: |
| Boot until the answer to a first command, ms | 11,795 |
| Clone until the answer to a first command, ms, median | 896 (679 to 1,168) |
| Memory of one more clone, MiB | 101 |
| Clones that shared random bytes with another | 0 |
| Clock of a clone, at worst | 1 s wrong |

The first try, with 5 clones, had two that drew the same random bytes and a clock 14 s wrong. The kernel now
listens to the machine's generation number (VMGENID) and draws new randomness when it changes, and
`clock.service` sets the hour before the first command runs. The idea is that of Kata's templates and
Firecracker's snapshots.

## Updates and power cuts

`image/test_update.py`: a good version stays; one with a changed byte, or without the service it exists for,
goes back to the old version by itself.

`image/test_powercut.py` cuts the power at a recorded moment and drops some of the writes that no flush
covered. It found four ways to lose an update for ever, none of which a boot test shows:

| What the cut leaves | What happened | Now |
| --- | --- | --- |
| A slot marked as half written | `systemd-sysupdate` 263 refuses to go on ([systemd#42187](https://github.com/systemd/systemd/issues/42187)) | `vacuum` before every update |
| A partial kernel image | The same | The same |
| A kernel image with its final name and nothing in it | It counted as installed | Empty ones are deleted first |
| A file on the boot partition that points past its end | Linux takes the partition read-only at the first deletion | `fsck` before every mount |

In all four the machine still started the old version. Before the last repair 2 of 150 cuts left a
machine that never updated again. With it, **300 of 300** started and then updated: 274 on the old version, 26 on
the new one. [The log](2026-12-26-powercut.txt) has every cut. The kernel of that run did not have VMGENID yet; with
it, `test_boot.py` and `test_update.py` passed again, and the cuts were not repeated.

## The sandbox

`cell` runs one command under Landlock, seccomp, namespaces and a control group of its own.

- 51 escape attempts refused, each shown to work without the sandbox, and 6 legitimate uses allowed.
- 200 calls that left orphans behind: no process and no control group survived.
- Starting and ending `true` takes 0.74 ms alone and 5.24 ms in a cell (CPU 0.68 and 5.12 ms).

## The same bytes twice

Compiled again from nothing in another folder of the same machine, the kernel and `cell` came out with the same
bytes, and so did the disk and the kernel image. `cell` depends on where cargo keeps its downloads, a path that
`image/build.sh` fixes. Later that day free runners made the same bytes too
([the public numbers](2026-12-26-public-numbers.md)). The packages of Arch are taken as they are.

## Small things worth knowing

- systemd reads new mounts at most 5 times a second and then waits for the rest of it. Services with credentials
  reach that at boot: the wait before `/var` fell from 1,011 to 157 ms with a higher limit.
- Masking services that have nothing to do in a virtual machine saved 0.9 s, 0.6 s of CPU and 18 MiB.

## Guizo inside the image

Two small programs built with Guizo 0.1.0-alpha.5 ran in the image as they came, 90 and 150 KB without a libc.
One sets the clock as `clock.service` does, and `guizo prove` gave it a verdict in 34 s. The other answers the
host over vsock, and gets no verdict until [issue 242](https://github.com/cfigueiroa/guizo/issues/242) is closed.
A proved sandbox waits for [243](https://github.com/cfigueiroa/guizo/issues/243). Programs of Guizo need a
processor with AVX2 and die without a word on another one ([247](https://github.com/cfigueiroa/guizo/issues/247)).

## Where the backlog stands

T02, T03, T07, T08, T09 and T11 have working code here, so their issues start from it: run it in public, and
close what the acceptance list still asks for. T12 has the check of known vulnerabilities, `bench/exposure.py`,
and not yet its daily run. T04, T05, T06 and T10 have not started. T01 needs the public repository.
