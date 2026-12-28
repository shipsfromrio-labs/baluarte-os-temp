# The first numbers anyone can check

2026-12-26 and 27. Everything here comes from GitHub's free runners, and each number links to the run that made it. The
[scoreboard](../../scoreboard.toml) holds the ones it asks for, written by `bench/score.py`.

## Against four published systems

[52163308488](https://github.com/cfigueiroa/baluarte-os/actions/runs/52163308488), on an Intel Xeon 6973P-C:
10 rounds, the five systems in a new random order in each, 2 CPUs and 1 GiB each, and 4 GiB for the build and the busy
machine (`bench/work.py`). Medians; in brackets, the 95% interval of the difference to ours.

| | Ours | ubuntu | debian | flatcar | coreos |
| --- | ---: | ---: | ---: | ---: | ---: |
| Power-on until ready, ms | 2,670 | 9,283 (+6,562 to +6,695) | 8,305 (+5,607 to +5,734) | 16,629 (+13,827 to +14,095) | 19,127 (+16,347 to +16,925) |
| CPU time of the whole machine until then, ms | 2,930 | 12,435 (+9,460 to +9,595) | 9,520 (+6,510 to +6,680) | 19,085 (+15,880 to +16,450) | 20,515 (+17,250 to +17,750) |
| Memory in use, MiB | 208 | 328 (+116 to +129) | 278 (+64 to +76) | 410 (+194 to +207) | 462 (+250 to +261) |
| CPU time to start and end a short process, µs | 606 | 799 (+186 to +202) | 688 (+63 to +91) | 776 (+159 to +181) | 653 (+36 to +60) |
| Listening sockets, TCP and UDP | 0 | 8 (+8 to +8) | 8 (+8 to +8) | 7 (+7 to +7) | 12 (+12 to +12) |
| Programs that run as somebody else | 0 | 18 (+18 to +18) | 16 (+16 to +16) | 19 (+19 to +19) | 17 (+17 to +17) |
| Files the kernel can load into itself | 0 | 6,903 (+6,903 to +6,903) | 1,138 (+1,138 to +1,138) | 958 (+958 to +958) | 4,788 (+4,788 to +4,788) |
| Build a fixed Rust project, ms | 12,130 | 12,541 (+150 to +1,078) | 11,992 (-247 to +33, a tie) | 12,230 (-73 to +662, a tie) | 12,968 (+505 to +3,429) |
| CPU time of that build, ms | 21,827 | 22,972 (+645 to +1,489) | 21,880 (-214 to +230, a tie) | 22,088 (-45 to +667, a tie) | 22,994 (+590 to +1,432) |
| Sandboxed command on busy CPUs, slowest 1%, µs | 9,035 | 18,040 (+8,370 to +9,862) | 11,990 (+2,727 to +3,686) | 9,062 (-648 to +788, a tie) | 19,279 (+9,226 to +11,408) |
| Download, MB | 114 | 404 | 342 | 588 | 895 |

Read it with care:

- The rivals are general cloud images. They set up networks, users and disks that ours does not have, and most of
  the difference is that work. A fair rival is one of them trimmed for the same job, and nobody has made it.
- The machines differ from run to run. The [comparison before this one](https://github.com/cfigueiroa/baluarte-os/actions/runs/52104370589),
  on an AMD EPYC 7763, gave 2,874 ms for ours and 10,330 ms for Ubuntu: only the systems inside one run can be compared.
- A short process was a tie on the private machines, which were busy. Here the difference holds against all four.
- CachyOS, which the scoreboard names, publishes no disk image that this test can boot, and has no number yet.

### Where ours loses

**The usual command on busy CPUs, on Intel.** Its slowest 1% is in the table: ours beats three and ties with Flatcar. But
half of the commands end within 5.9 ms here, within 5.5 on Debian (-0.7 to -0.3) and within 5.2 on Flatcar (-1.0 to
-0.3). Ubuntu and CoreOS need 9.2 and 9.1. That was one Intel machine.

Twelve more took turns for 35 minutes each, 14 to 26 rounds: [eight with
AMD](https://github.com/cfigueiroa/baluarte-os/actions/runs/52202440354) and [four with
Intel](https://github.com/cfigueiroa/baluarte-os/actions/runs/52217643211). Difference to our kernel, built with debugfs, as
the mean of the machines with its 95% interval. One with AMD is left out: there our system [missed a
start](https://github.com/cfigueiroa/baluarte-os/issues/55).

| | Half, AMD | Half, Intel | Slowest 1%, AMD | Slowest 1%, Intel |
| --- | ---: | ---: | ---: | ---: |
| Debian | +0.6% (-0.8 to +2.2) | +1.5% (-3.9 to +5.0) | +22.3% (+19.2 to +26.7) | +44.2% (+34.7 to +51.0) |
| Flatcar | +4.4% (+0.7 to +7.2) | **-14.2%** (-20.4 to -7.5) | +8.9% (+7.5 to +11.0) | -0.6% (-2.2 to +1.3) |
| Our system on Linux 6.12, also with turns of 0.5 ms | **-14.2%** (-17.0 to -12.1) | **-33.5%** (-40.6 to -25.0) | +10.9% (+8.1 to +14.3) | +26.6% (+18.1 to +32.8) |

On a free machine the command takes 7% to 13% longer on Debian and 23% to 27% longer on Flatcar. So the tie with Debian
holds on both. Flatcar keeps its lead on Intel, where half of its commands end sooner and the slowest 1% as late as
ours. The time comes with the kernel version: Linux 6.12 answers half of the commands sooner and lets the slowest wait
longer, and the slowest are what we tune for.

**Turns of 0.35 ms, and not 0.5, win some of it back.** [Six other
machines](https://github.com/cfigueiroa/baluarte-os/actions/runs/52224042399), four with AMD and two with Intel, compared
four lengths for 45 minutes each. Difference to 0.5 ms:

| Turns | Half of the commands | Slowest 1% | Time of a build | CPU of a build |
| --- | ---: | ---: | ---: | ---: |
| **0.35 ms** | -5.3% (-7.2 to -1.7) | -3.7% (-5.5 to -1.9) | +0.6% (0.0 to +1.0) | +0.2% (-0.3 to +0.5) |
| 0.25 ms | -0.4% (-3.1 to +2.6) | -1.8% (-6.2 to +2.2) | +1.1% (+0.4 to +1.5) | +0.5% (0.0 to +0.8) |
| 0.125 ms | +9.3% (+4.9 to +13.8) | +1.7% (-1.9 to +5.8) | +1.0% (+0.3 to +1.7) | +0.4% (-0.1 to +0.9) |

0.35 ms was better in both columns on each of the six. The kernel has it since then, and the tables above are from
before.

What is not worth trying again: `NEXT_BUDDY` and `NO_RUN_TO_PARITY` made no difference to half of the commands. [Before
that](https://github.com/cfigueiroa/baluarte-os/actions/runs/52191934557), on three machines, 1,000 interruptions a second,
longer turns, a share for each busy CPU and `NO_DELAY_DEQUEUE` each had half of the commands later (+8% to +67% on
average), and `preempt=full` made no difference. Without `HRTICK` they took four times as long.

### Where ours lost, and what changed

**A build.** Debian needed 2.0% less CPU for it and 2.3% less time. Now both are a tie.
[Kernels and programs swapped on one machine](https://github.com/cfigueiroa/baluarte-os/actions/runs/52119672529) say why: with either
set of programs, each kernel cost the same, so it was not the C library. It was one setting. Debian's kernel gives
memory in pieces of 2 MiB to every program, and ours gave them only to programs that ask, which a compiler never does.
[Now every program has them](https://github.com/cfigueiroa/baluarte-os/pull/48), and [where one does not fit](https://github.com/cfigueiroa/baluarte-os/pull/51), pieces of 16 to 64 KiB and not of 4.

[With both](https://github.com/cfigueiroa/baluarte-os/actions/runs/52148934257), 14 rounds on an AMD EPYC 9V45 had the build at 15,317 ms
of CPU here and 15,675 on Debian (+250 to +403), and 0.20 s less of it in the kernel. On the Intel machine of the table
the two tie, so the gain depends on the processor.

**The slowest commands on busy CPUs.** [An earlier run](https://github.com/cfigueiroa/baluarte-os/actions/runs/52071897321)
had the slowest 1% at 17.2 ms here, 14.9 on Debian and 13.6 on Flatcar. The scheduler of Linux 7 gives a service one
share of the CPU for each CPU it keeps busy, so a build on two CPUs counted twice, and the command waited longer for its
turn. [Now a service has one share](https://github.com/cfigueiroa/baluarte-os/pull/36), however many CPUs it uses.

[Variants in turns on one machine](https://github.com/cfigueiroa/baluarte-os/actions/runs/52093006877)
tell what the change does by itself: the slowest 1% went from 14.0 ms to 10.1, the median from 7.7 to 6.6, and on a free
machine the command takes the same time.

The change before that one set 250 interruptions a second and not 1,000, and turns of 0.5 ms and not 1.4.
[By itself](https://github.com/cfigueiroa/baluarte-os/actions/runs/52038096435), on another machine, it took the
slowest 1% from 13.9 ms to 10.6 and 3.4% off the CPU time of the build. It cost 0.3 ms in the slowest 1% of the commands
on a free machine.

## From the memory of a booted machine

20 machines, one after another, from the memory of one that had booted, in the same run:

| | |
| --- | ---: |
| Boot until the answer to a first command, ms | 3,243 |
| Clone until the answer to a first command, ms, median | 358 (336 to 372) |
| Memory of one more clone, MiB | 111 |
| Clones that shared random bytes with another | 0 |
| Clock of a clone, at worst | 10 ms wrong |

The clock was 3 s wrong in the first public run, because `clock.service` read it from an emulated chip that counts
whole seconds. It now asks the host through `ptp_kvm`.

## A copy of a repository for every agent

A repository of 28,000 files in 1,400 folders, copied 20 times in each way, taking turns, inside our system and in the
same run (`bench/copies.py`). Every copy had all the files, a clean `git status`, and left the original alone. Medians:

| | Copy, ms | At worst, ms | First `git status`, ms |
| --- | ---: | ---: | ---: |
| `git worktree`, ext4 | 669.3 | 765.7 | 362.9 |
| `cp --reflink=auto`, ext4 | 831.6 | 1,013.9 | 469.7 |
| overlay, ext4 | 56.5 | 69.3 | 74.8 |
| `git worktree`, btrfs | 1,626.1 | 1,712.6 | 183.6 |
| `cp --reflink=auto`, btrfs | 1,092.2 | 1,117.2 | 2,583.7 |
| overlay, btrfs | 2.2 | 2.8 | 84.8 |
| snapshot, btrfs | 3.5 | 6.9 | 82.1 |

A snapshot of btrfs and an overlay both beat the goal of 100 ms, because neither touches the files. The first
`git status` in the copy costs more than the copy itself, unless the copy is one that git or `cp` wrote: then every
file looks new, and git reads them all again.

## The same bytes on other machines

Two free runners build the image from the same sources, each by itself, and `bench/same.py` compares every file inside:
[8,307 of 8,307](https://github.com/cfigueiroa/baluarte-os/actions/runs/52156656769) are the same, byte for byte. Every
pull request repeats it.

The packages are taken as Arch publishes them, and other people build them again. Of the 92 in the image,
[86 came out the same, 93.5%](https://github.com/cfigueiroa/baluarte-os/actions/runs/52081190183). The other six are acl,
attr, coreutils, findutils, grep and kmod. The goal is 100.

## Known flaws

Debian's tracker says which flaws each package has. [The first run](https://github.com/cfigueiroa/baluarte-os/actions/runs/52039501246)
found one with a fix that the image did not have: CVE-2025-69720, in the `infocmp` of ncurses, fixed 358 days before.
Nothing in the image needs `infocmp`, so [it is gone](https://github.com/cfigueiroa/baluarte-os/pull/30), and
[the count was 0 days](https://github.com/cfigueiroa/baluarte-os/actions/runs/52156681293). The goal is 2. 26 of the 92 packages have no history in that tracker, so
nobody was asked about them.

The kernel is not in that list, so [a second one](https://github.com/cfigueiroa/baluarte-os/pull/43) reads the records of the kernel's own team against the files
that our kernel is made of: **0 known flaws** in 5,182 files. Two records name files that we build, and neither applies:
the code they are about is not in 7.3.

The same system [can be built from Debian's packages](https://github.com/cfigueiroa/baluarte-os/pull/49), and there the count was 139 days: a fix for glibc reached
Debian unstable and not yet testing, where the packages come from.

**Both counts were wrong**, as we found on 2026-12-28. The 139 days began with the archive of the authors, which every
revision of Debian shares. The fix itself was three days old. And the 0 left out what Debian had patched and Arch had
not, which the run only listed for somebody to look at. [Somebody did](2026-12-28-flaws.md): six flaws are open in the
image, the same one of glibc among them. The oldest has had a fix in Debian since 2017.

## Power cuts

[52081063015](https://github.com/cfigueiroa/baluarte-os/actions/runs/52081063015): 300 cuts at random moments of an
update, **300 of 300** started and could then update, 198 on the old version and 102 on the new one.
[The log](2026-12-27-powercut-public.txt) has every cut.

The [first public 300](https://github.com/cfigueiroa/baluarte-os/actions/runs/51991547517) passed too
([log](2026-12-26-powercut-public.txt)), and yet there was a flaw. Every pull request makes 60 more cuts, and
[one of them](https://github.com/cfigueiroa/baluarte-os/actions/runs/52023688329) fell on it: a cut while the new
version gets its final name could leave the boot partition without that name.
[2,000 cuts at that point](https://github.com/cfigueiroa/baluarte-os/actions/runs/52078496015) leave 9 different
states, and after [the repair](https://github.com/cfigueiroa/baluarte-os/pull/34) all 9 start and update.

## Only what was signed starts

[Every pull request](https://github.com/cfigueiroa/baluarte-os/actions/runs/52156656769) signs an image with a key that ends with the machine, and starts it on firmware
that trusts only that key. The signed image starts. With another kernel command line, or another boot loader, the
firmware refuses it. The same two changed images start on firmware that trusts everybody, so it is the signature that
stops them. There is no lasting key yet.

## The sandbox

[52156656769](https://github.com/cfigueiroa/baluarte-os/actions/runs/52156656769), 300 calls of each, taking turns, medians:

| | Wall time, ms | CPU, ms |
| --- | ---: | ---: |
| `true` | 0.77 | 0.69 |
| in a cell | 2.88 | 2.82 |
| in a cell with limits of its own for memory and processes | 3.13 | 3.09 |
| in [bubblewrap](https://github.com/containers/bubblewrap), with the same namespaces | 3.64 | 1.75 |

bubblewrap does less here: no list of refused system calls, no Landlock, and no report of what was refused. The first
public run had a cell at 10.1 ms. Most of it was the search for refusals, and every program had one, because no cell
could read `/etc/ld.so.cache`.

The same run tries 52 ways out of a cell, and **none of the 52** works. It also starts 12 cells that want 100 MiB
each on a machine without room for them: 7 end for memory, and the program outside keeps every byte of its 300 MiB.
