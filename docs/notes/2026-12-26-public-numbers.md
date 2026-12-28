# The first numbers anyone can check

2026-12-26 to 28. Everything here comes from GitHub's free runners, and each number links to the run that made it. The
[scoreboard](../../scoreboard.toml) holds the ones it asks for, written by `bench/score.py`.

## Against four published systems

[52282111840](https://github.com/cfigueiroa/baluarte-os/actions/runs/52282111840), on an Intel Xeon Platinum 8573C:
10 rounds, the five systems in a new random order in each, 2 CPUs and 1 GiB each, and 4 GiB for the build and the busy
machine (`bench/work.py`). Medians; in brackets, the 95% interval of the difference to ours.

| | Ours | ubuntu | debian | flatcar | coreos |
| --- | ---: | ---: | ---: | ---: | ---: |
| Power-on until ready, ms | 2,639 | 9,510 (+6,808 to +6,927) | 8,348 (+5,597 to +5,803) | 17,096 (+14,323 to +14,638) | 20,352 (+17,109 to +18,445) |
| CPU time of the whole machine until then, ms | 3,075 | 13,280 (+10,045 to +10,330) | 9,990 (+6,790 to +6,965) | 20,230 (+16,940 to +17,520) | 21,600 (+18,335 to +18,600) |
| Memory in use, MiB | 206 | 330 (+117 to +125) | 272 (+64 to +69) | 417 (+197 to +215) | 462 (+250 to +261) |
| CPU time to start and end a short process, µs | 591 | 776 (+174 to +188) | 687 (+80 to +126) | 754 (+146 to +179) | 647 (+43 to +66) |
| Listening sockets, TCP and UDP | 0 | 8 (+8 to +8) | 8 (+8 to +8) | 7 (+7 to +7) | 12 (+12 to +12) |
| Programs that run as somebody else | 0 | 18 (+18 to +18) | 16 (+16 to +16) | 19 (+19 to +19) | 17 (+17 to +17) |
| Files the kernel can load into itself | 0 | 6,903 (+6,903 to +6,903) | 1,138 (+1,138 to +1,138) | 958 (+958 to +958) | 4,788 (+4,788 to +4,788) |
| Build a fixed Rust project, ms | 12,941 | 13,371 (+321 to +572) | 12,820 (-247 to +87, a tie) | 12,987 (-189 to +149, a tie) | 13,460 (+275 to +852) |
| CPU time of that build, ms | 23,269 | 24,642 (+1,170 to +1,567) | 23,488 (-37 to +364, a tie) | 23,622 (+15 to +452) | 24,444 (+976 to +1,380) |
| Sandboxed command on busy CPUs, slowest 1%, µs | 7,984 | 17,129 (+8,949 to +10,085) | 11,917 (+3,545 to +4,183) | 8,906 (+495 to +1,207) | 17,988 (+9,368 to +10,472) |
| Download, MB | 95 | 404 | 342 | 588 | 895 |

Read it with care:

- The rivals are general cloud images. They set up networks, users and disks that ours does not have, and most of
  the difference is that work. A fair rival is one of them trimmed for the same job, and nobody has made it.
- The machines differ from run to run. The [comparison before this one](https://github.com/cfigueiroa/baluarte-os/actions/runs/52104370589),
  on an AMD EPYC 7763, gave 2,874 ms for ours and 10,330 ms for Ubuntu: only the systems inside one run can be compared.
- A short process was a tie on the private machines, which were busy. Here the difference holds against all four.
- CachyOS, which the scoreboard names, publishes no disk image. It has [its own table](#against-cachyos).

### Against four more

[52308862881](https://github.com/cfigueiroa/baluarte-os/actions/runs/52308862881), on an Intel Xeon 6973P-C, 10 rounds in
the same way: Fedora Cloud 45, AlmaLinux 10, Gentoo's cloud image of 2026-12-20 and openSUSE MicroOS. Ours is ahead or
ties in every line.

| | Ours | fedora | alma | gentoo | microos |
| --- | ---: | ---: | ---: | ---: | ---: |
| Power-on until ready, ms | 2,692 | 10,971 (+8,162 to +8,519) | 9,922 (+6,955 to +7,369) | 16,550 (+13,775 to +13,888) | 20,931 (+18,145 to +18,550) |
| CPU time of the whole machine until then, ms | 2,960 | 10,430 (+7,215 to +7,750) | 12,045 (+8,895 to +9,175) | 16,625 (+13,545 to +13,770) | 23,930 (+20,800 to +21,230) |
| Memory in use, MiB | 207 | 468 (+255 to +263) | 399 (+185 to +198) | 314 (+102 to +110) | 416 (+206 to +216) |
| CPU time to start and end a short process, µs | 601 | 640 (+33 to +50) | 707 (+99 to +112) | 632 (+21 to +41) | 634 (+24 to +41) |
| Listening sockets, TCP and UDP | 0 | 12 | 4 | 10 | 4 |
| Programs that run as somebody else | 0 | 14 | 19 | 20 | 13 |
| Files the kernel can load into itself | 0 | 2,260 | 2,270 | 4,809 | 5,450 |
| Build a fixed Rust project, ms | 12,290 | 12,603 (+164 to +503) | 12,319 (-129 to +137, a tie) | 12,315 (-166 to +118, a tie) | 12,262 (-210 to +1,508, a tie) |
| CPU time of that build, ms | 21,968 | 22,993 (+773 to +1,305) | 22,332 (+93 to +532) | 22,218 (+92 to +524) | 22,462 (+329 to +755) |
| Sandboxed command on busy CPUs, half of them, µs | 5,050 | 7,211 (+1,664 to +2,383) | 5,164 (-302 to +233, a tie) | 23,401 (+17,970 to +18,481) | 8,857 (+2,854 to +4,073) |
| The same, slowest 1%, µs | 7,948 | 12,724 (+4,036 to +5,243) | 8,547 (+26 to +1,192) | 46,696 (+37,892 to +41,297) | 13,799 (+5,450 to +6,524) |
| Download, MB | 95 | 607 | 521 | 1,208 | 538 |

### Against CachyOS

It only publishes installers, so `bench/cachyos/` makes an image from the packages of the day: its default kernel, its
packages for x86-64-v3 and its settings. This was its kernel 7.4.0-6. [52328520701](https://github.com/cfigueiroa/baluarte-os/actions/runs/52328520701),
on an AMD EPYC 7763, 10 rounds, with three of the others beside it. The machine was busier than most, so read the ties
as "could not tell". Ours is ahead or ties in every line.

| | Ours | cachyos | ubuntu | debian | flatcar |
| --- | ---: | ---: | ---: | ---: | ---: |
| Power-on until ready, ms | 3,130 | 9,591 (+6,443 to +6,644) | 10,935 (+7,714 to +7,974) | 9,204 (+6,013 to +6,185) | 19,657 (+16,423 to +16,674) |
| CPU time of the whole machine until then, ms | 4,015 | 9,885 (+5,750 to +6,070) | 16,340 (+12,170 to +12,660) | 11,850 (+7,780 to +7,970) | 25,760 (+21,380 to +22,020) |
| Memory in use, MiB | 206 | 309 (+96 to +109) | 322 (+113 to +120) | 272 (+61 to +70) | 403 (+195 to +200) |
| CPU time to start and end a short process, µs | 900 | 896 (-46 to +20, a tie) | 1,132 (+216 to +250) | 1,078 (+156 to +187) | 1,151 (+209 to +259) |
| Build a fixed Rust project, ms | 14,228 | 14,240 (-1,004 to +785, a tie) | 15,445 (+830 to +2,025) | 14,566 (-201 to +798, a tie) | 14,782 (-419 to +1,428, a tie) |
| CPU time of that build, ms | 25,538 | 26,212 (-1,242 to +1,990, a tie) | 27,902 (+1,504 to +3,093) | 26,106 (-477 to +1,440, a tie) | 26,626 (-573 to +2,566, a tie) |
| Sandboxed command on busy CPUs, half of them, µs | 9,758 | 15,025 (+4,914 to +7,082) | 14,070 (+3,898 to +5,124) | 10,073 (-399 to +1,777, a tie) | 10,406 (-209 to +1,750, a tie) |
| The same, slowest 1%, µs | 14,804 | 21,314 (+5,189 to +9,333) | 22,418 (+7,092 to +8,274) | 17,480 (+1,870 to +3,810) | 15,839 (-42 to +2,490, a tie) |
| Download, MB | 95 | none | 404 | 342 | 588 |

It also had 10 listening sockets, 15 programs that run as somebody else and 6,625 files that the kernel can load. Ours
has none of the three.

### Where ours loses

**The usual command on busy CPUs, on Intel.** Its slowest 1% is in the table, and there ours beats all four. Half of the
commands end within 5.2 ms here, and Debian (-0.2 to +0.2) and Flatcar (-0.3 to +0.1) tie. Ubuntu and CoreOS need 9.1
and 9.0. That is one Intel machine. On [the one before it](https://github.com/cfigueiroa/baluarte-os/actions/runs/52163308488), with turns of 0.5 ms,
Debian and Flatcar had half of the commands sooner, and Flatcar tied in the slowest 1%.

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

0.35 ms was better in both columns on each of the six. The kernel has it since then. The first table above is from after
that, and the second from before.

What is not worth trying again: `NEXT_BUDDY` and `NO_RUN_TO_PARITY` made no difference to half of the commands. [Before
that](https://github.com/cfigueiroa/baluarte-os/actions/runs/52191934557), on three machines, 1,000 interruptions a second,
longer turns, a share for each busy CPU and `NO_DELAY_DEQUEUE` each had half of the commands later (+8% to +67% on
average), and `preempt=full` made no difference. Without `HRTICK` they took four times as long.

Nor these, on [four machines with AMD and two with
Intel](https://github.com/cfigueiroa/baluarte-os/actions/runs/52281241935), 10 to 12 rounds each. Difference to our kernel:

| | Half, AMD | Half, Intel | Slowest 1%, AMD | Slowest 1%, Intel |
| --- | ---: | ---: | ---: | ---: |
| [BORE](https://github.com/firelzrd/bore-scheduler) 7.0.6, turns of 0.35 ms | +8.8% (+6.1 to +12.9) | +19.4% (+14.5 to +24.3) | +6.2% (+3.2 to +8.2) | +9.2% (+8.0 to +10.4) |
| BORE with its own turns, 2 ms | +64.1% (+61.8 to +66.4) | +35.7% (+32.9 to +38.5) | +80.2% (+77.2 to +83.2) | +75.5% (+71.4 to +79.6) |
| Who weighs more interrupts at once | -0.9% (-1.7 to -0.1) | +0.2% (-2.4 to +2.8) | -0.4% (-3.5 to +2.9) | -0.5% (-0.8 to -0.3) |
| A new process may interrupt at once | -0.3% (-2.3 to +1.4) | +3.4% (+2.7 to +4.2) | -1.1% (-2.9 to +0.1) | +1.4% (+0.4 to +2.3) |
| Flatcar, on the same machines | +13.2% (+4.3 to +27.8) | **-26.0%** (-30.7 to -21.3) | +20.0% (+7.6 to +43.4) | -0.9% (-6.0 to +4.2) |

BORE gives an advantage to whoever slept, and lost here on every machine. In return its builds
took 1.7% less time on AMD with short turns, and 2% to 3% less with long ones. The two others are changes of ours to the
kernel's own scheduler, and neither is worth keeping. Two machines are few for an interval, so read the Intel columns as
a direction.

**Nor is it the compiler, the version or what we clear.** [Eight machines](https://github.com/cfigueiroa/baluarte-os/actions/runs/52301106826),
three with AMD and five with Intel, 12 to 16 rounds each. Difference to our kernel:

| | Half, AMD | Half, Intel | Slowest 1%, AMD | Slowest 1%, Intel |
| --- | ---: | ---: | ---: | ---: |
| Linux 7.4 | +2.8% (-0.8 to +5.3) | +3.0% (+1.0 to +4.9) | -0.1% (-1.7 to +1.4) | +0.6% (-1.0 to +1.8) |
| Clang with ThinLTO | -6.3% (-7.4 to -4.8) | 0.0% (-2.5 to +2.1) | -6.1% (-6.8 to -5.3) | -0.1% (-0.8 to +0.8) |
| The same, and every call through a pointer checked | -5.3% (-7.8 to -1.4) | +0.3% (-2.0 to +2.4) | -3.1% (-5.4 to -1.7) | +0.6% (-0.8 to +1.8) |
| Memory not cleared when it is given out | -1.9% (-6.5 to +0.5) | -1.8% (-3.3 to -0.3) | -0.7% (-2.7 to +3.1) | -0.2% (-2.0 to +1.7) |
| No protection of memory at all | -4.6% (-6.0 to -2.7) | -4.8% (-6.5 to -3.1) | -4.7% (-5.7 to -3.3) | -3.8% (-4.6 to -3.0) |
| No protection against flaws of the processor | **-32.4%** (-36.2 to -30.2) | -1.8% (-6.2 to +2.0) | **-32.0%** (-34.7 to -30.5) | -0.7% (-2.4 to +1.0) |
| Flatcar, on the same machines | +8.0% (+2.2 to +11.9) | **-13.5%** (-21.2 to -5.6) | +13.4% (+10.2 to +15.5) | +5.8% (+2.0 to +9.6) |

The time of a build changed by less than 1.2% in every line of ours. So:

- What Flatcar does better on Intel comes with Linux 6.12, as the table with that version above says. It answers
  half of the commands sooner, and on Intel its slowest 1% now comes later than ours.
- The protections of memory cost 4% to 5% of a command, on all eight. They stay: that is what this system is for.
- The checked calls, with ThinLTO, save time on AMD in all three runs that have them. On Intel the runs disagree: 0.3%
  more here, 2.4% less in [a second](https://github.com/cfigueiroa/baluarte-os/actions/runs/52329130204) and 2.4% more
  in a third, the one with six machines below. Two machines in each of those two are too few to say which.
- On AMD a third of the command is the price of one protection, against
  [SRSO](https://docs.kernel.org/admin-guide/hw-vuln/srso.html). [Turned off one at a
  time](https://github.com/cfigueiroa/baluarte-os/actions/runs/52316523212), on three machines with AMD, that one gave
  -29.3% and -29.6%, and each of the six others less than 2%. It makes every return from a function of the kernel
  dearer. It stays, and the others pay it too. ThinLTO probably wins there because it leaves fewer functions to return
  from. [Six more machines](https://github.com/cfigueiroa/baluarte-os/actions/runs/52330260350) agree: optimised as one
  whole, with `-O3`, the kernel answers half of the commands 13.0% sooner on four with AMD (-14.5 to -11.4), and the
  slowest 1% 12.9% sooner. On the two with Intel it is +1.0% and -2.4%. It has every protection, and is 16% larger.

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

## Read by a checker that is not ours

[kernel-hardening-checker](https://github.com/a13xp0p0v/kernel-hardening-checker), at its commit `b2acfd4`, reads the
options, the command line and the sysctls of a running system. [Run
52321134421](https://github.com/cfigueiroa/baluarte-os/actions/runs/52321134421) asked six systems, each started once:

| | Ours | coreos | fedora | debian | ubuntu | flatcar |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Passed, of 366 | 251 | 217 | 200 | 196 | 195 | 188 |

The count says less than the list, because every line weighs the same. Many of the 115 that ours fails are defaults that
the checker wants spelled out, or concern hardware that a virtual machine does not have. Some are choices: programs here
may make user namespaces, because the sandbox is made of them. But at least four of the five others have these, and ours
did not: `MITIGATION_SLS`, `SLAB_BUCKETS`, `DEBUG_WX`, `KFENCE` and nothing mapped below 64 KiB.

[Taking them](https://github.com/cfigueiroa/baluarte-os/pull/72), with a check of the bounds of arrays and without two
old calls, changed this on [six machines](https://github.com/cfigueiroa/baluarte-os/actions/runs/52329130204), 20 to 29
rounds each. With the checked calls as well, the checker passes
[271 lines](https://github.com/cfigueiroa/baluarte-os/actions/runs/52335434936) and not 251.

| Difference to the kernel before | AMD, 4 machines | Intel, 2 machines |
| --- | ---: | ---: |
| Half of the commands on busy CPUs | +0.5% (-1.1 to +2.1) | -2.6% (-3.3 to -2.0) |
| Slowest 1% | +0.5% (-1.2 to +1.8) | -1.6% (-2.3 to -0.9) |
| Time of a build | +0.3% (0.0 to +0.6) | +0.3% (+0.1 to +0.4) |

We know no reason why more checks would make Intel faster, so read that column as the noise of two machines.

## From the memory of a booted machine

20 machines, one after another, from the memory of one that had booted, in the same run:

| | |
| --- | ---: |
| Boot until the answer to a first command, ms | 3,323 |
| Clone until the answer to a first command, ms, median | 370 (355 to 852) |
| Memory of one more clone, MiB | 110 |
| Clones that shared random bytes with another | 0 |
| Clock of a clone, at worst | 13 ms wrong |

The clock was 3 s wrong in the first public run, because `clock.service` read it from an emulated chip that counts
whole seconds. It now asks the host through `ptp_kvm`.

## A copy of a repository for every agent

A repository of 28,000 files in 1,400 folders, copied 20 times in each way, taking turns, inside our system and in the
same run (`bench/copies.py`). Every copy had all the files, a clean `git status`, and left the original alone. Medians:

| | Copy, ms | At worst, ms | First `git status`, ms |
| --- | ---: | ---: | ---: |
| `git worktree`, ext4 | 691.6 | 879.3 | 434.4 |
| `cp --reflink=auto`, ext4 | 921.2 | 1,516.7 | 537.7 |
| overlay, ext4 | 56.6 | 64.9 | 75.7 |
| `git worktree`, btrfs | 1,650.1 | 1,768.1 | 154.9 |
| `cp --reflink=auto`, btrfs | 1,184.8 | 1,258.0 | 2,771.7 |
| overlay, btrfs | 1.9 | 2.3 | 85.2 |
| snapshot, btrfs | 4.0 | 8.2 | 82.7 |

A snapshot of btrfs and an overlay both beat the goal of 100 ms, because neither touches the files. The first
`git status` in the copy costs more than the copy itself, unless the copy is one that git or `cp` wrote: then every
file looks new, and git reads them all again.

## The same bytes on other machines

Two free runners build the image from the same sources, each by itself, and `bench/same.py` compares every file inside:
[8,307 of 8,307](https://github.com/cfigueiroa/baluarte-os/actions/runs/52156656769) are the same, byte for byte. Every
pull request repeats it.

The packages are taken as Arch publishes them, and other people build them again. Of the 92 in the image,
[91 came out the same, 98.9%](https://github.com/cfigueiroa/baluarte-os/actions/runs/52282442255). The other one is kmod. On
2026-12-27 it was [86](https://github.com/cfigueiroa/baluarte-os/actions/runs/52081190183): acl, attr, coreutils, findutils and grep differed too. The goal is 100.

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

Nothing needed the other five, so [they are gone](https://github.com/cfigueiroa/baluarte-os/pull/64). The one of
glibc is still there, and [the count is 3 days](https://github.com/cfigueiroa/baluarte-os/actions/runs/52282442255),
on the packages of Arch and on those of Debian: only Debian unstable has the fix.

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
