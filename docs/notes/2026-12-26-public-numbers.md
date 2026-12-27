# The first numbers anyone can check

2026-12-26 and 27. Everything here comes from GitHub's free runners, and each number links to the run that made it. The
[scoreboard](../../scoreboard.toml) holds the ones it asks for, written by `bench/score.py`.

## Against four published systems

[52104370589](https://github.com/cfigueiroa/baluarte-os/actions/runs/52104370589), on an AMD EPYC
7763: 10 rounds, the five systems in a new random order in each, 2 CPUs and 1 GiB each, and 4 GiB for the build and the busy
machine (`bench/work.py`). Medians; in brackets, the 95% interval of the difference to ours.

| | Ours | ubuntu | debian | flatcar | coreos |
| --- | ---: | ---: | ---: | ---: | ---: |
| Power-on until ready, ms | 2,874 | 10,330 (+7,378 to +7,575) | 8,879 (+5,950 to +6,097) | 18,641 (+15,712 to +15,890) | 25,894 (+21,929 to +23,224) |
| CPU time of the whole machine until then, ms | 3,685 | 15,270 (+11,515 to +11,740) | 11,310 (+7,540 to +7,700) | 23,750 (+19,890 to +20,185) | 28,845 (+25,020 to +25,320) |
| Memory in use, MiB | 202 | 328 (+119 to +130) | 270 (+63 to +79) | 411 (+201 to +215) | 466 (+258 to +268) |
| CPU time to start and end a short process, µs | 847 | 1,071 (+208 to +233) | 1,045 (+194 to +212) | 1,081 (+225 to +240) | 1,037 (+177 to +202) |
| Listening sockets, TCP and UDP | 0 | 8 (+8 to +8) | 8 (+8 to +8) | 7 (+7 to +7) | 12 (+12 to +12) |
| Programs that run as somebody else | 0 | 18 (+18 to +18) | 16 (+16 to +16) | 19 (+19 to +19) | 17 (+17 to +17) |
| Files the kernel can load into itself | 0 | 6,903 (+6,903 to +6,903) | 1,138 (+1,138 to +1,138) | 958 (+958 to +958) | 4,788 (+4,788 to +4,788) |
| Build a fixed Rust project, ms | 13,282 | 13,592 (+240 to +351) | 12,977 (-360 to -244) | 13,135 (-231 to +1,469, a tie) | 13,711 (+242 to +785) |
| CPU time of that build, ms | 23,829 | 24,950 (+1,015 to +1,173) | 23,350 (-607 to -364) | 23,878 (-83 to +164, a tie) | 24,890 (+858 to +1,250) |
| Sandboxed command on busy CPUs, slowest 1%, µs | 11,596 | 19,942 (+7,870 to +9,052) | 14,844 (+3,007 to +4,010) | 13,546 (+1,657 to +2,235) | 24,437 (+12,046 to +13,774) |
| Download, MB | 114 | 404 | 342 | 588 | 895 |

Read it with care:

- The rivals are general cloud images. They set up networks, users and disks that ours does not have, and most of
  the difference is that work. A fair rival is one of them trimmed for the same job, and nobody has made it.
- The machines differ from run to run. The [same comparison](https://github.com/cfigueiroa/baluarte-os/actions/runs/52033328648)
  on an Intel Xeon 6975P-C, two changes to the kernel ago, gave 2,340 ms for ours and 8,940 ms for Ubuntu: only
  the systems inside one run can be compared.
- A short process was a tie on the private machines, which were busy. Here the difference holds against all four.
- CachyOS, which the scoreboard names, publishes no disk image that this test can boot, and has no number yet.

### Where ours loses

**A build.** Debian needs 2.0% less CPU for it and 2.3% less time. With Flatcar it is a tie in both, and Ubuntu and
CoreOS need more. [Variants of ours on one machine](https://github.com/cfigueiroa/baluarte-os/actions/runs/52094400955)
say where part of it goes: our kernel spends 0.24 s more on a build of 24 s than Linux 6.12 does.
[The rest is still open](https://github.com/cfigueiroa/baluarte-os/issues/38).

### Where ours lost, and what changed

**A command on busy CPUs.** [The run before this one](https://github.com/cfigueiroa/baluarte-os/actions/runs/52071897321)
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
| Boot until the answer to a first command, ms | 3,638 |
| Clone until the answer to a first command, ms, median | 374 (360 to 395) |
| Memory of one more clone, MiB | 109 |
| Clones that shared random bytes with another | 0 |
| Clock of a clone, at worst | 10 ms wrong |

The clock was 3 s wrong in the first public run, because `clock.service` read it from an emulated chip that counts
whole seconds. It now asks the host through `ptp_kvm`.

## A copy of a repository for every agent

A repository of 28,000 files in 1,400 folders, copied 20 times in each way, taking turns, inside our system and in the
same run (`bench/copies.py`). Every copy had all the files, a clean `git status`, and left the original alone. Medians:

| | Copy, ms | At worst, ms | First `git status`, ms |
| --- | ---: | ---: | ---: |
| `git worktree`, ext4 | 1,261.9 | 1,344.8 | 246.0 |
| `cp --reflink=auto`, ext4 | 1,886.6 | 1,918.3 | 658.2 |
| overlay, ext4 | 2.3 | 29.9 | 108.1 |
| `git worktree`, btrfs | 2,780.0 | 2,960.0 | 214.5 |
| `cp --reflink=auto`, btrfs | 2,800.3 | 2,845.7 | 4,247.5 |
| overlay, btrfs | 2.0 | 2.6 | 136.6 |
| snapshot, btrfs | 3.1 | 6.6 | 143.5 |

A snapshot of btrfs and an overlay both beat the goal of 100 ms by far, because neither touches the files. The first
`git status` in the copy costs more than the copy itself, unless the copy is one that git or `cp` wrote: then every
file looks new, and git reads them all again.

## The same bytes on other machines

Two free runners build the image from the same sources, each by itself, and `bench/same.py` compares every file inside:
[8,295 of 8,295](https://github.com/cfigueiroa/baluarte-os/actions/runs/52020219228) are the same, byte for byte. Every
pull request repeats it.

The packages are taken as Arch publishes them, and other people build them again. Of the 92 in the image,
[86 came out the same, 93.5%](https://github.com/cfigueiroa/baluarte-os/actions/runs/52081190183). The other six are acl,
attr, coreutils, findutils, grep and kmod. The goal is 100.

## Known flaws

Debian's tracker says which flaws each package has. [The first run](https://github.com/cfigueiroa/baluarte-os/actions/runs/52039501246)
found one with a fix that the image did not have: CVE-2025-69720, in the `infocmp` of ncurses, fixed 358 days before.
Nothing in the image needs `infocmp`, so [it is gone](https://github.com/cfigueiroa/baluarte-os/pull/30), and
[the next run](https://github.com/cfigueiroa/baluarte-os/actions/runs/52081190183) counts **0 days**. The goal is 2. 26 of
the 92 packages have no history in that tracker, so nobody was asked about them.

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

## The sandbox

[52003321799](https://github.com/cfigueiroa/baluarte-os/actions/runs/52003321799), 300 calls of each, taking turns, medians:

| | Wall time, ms | CPU, ms |
| --- | ---: | ---: |
| `true` | 0.74 | 0.66 |
| in a cell | 2.70 | 2.69 |
| in [bubblewrap](https://github.com/containers/bubblewrap), with the same namespaces | 3.66 | 1.70 |

bubblewrap does less here: no list of refused system calls, no Landlock, and no report of what was refused. The first
public run had a cell at 10.1 ms. Most of it was the search for refusals, and every program had one, because no cell
could read `/etc/ld.so.cache`.

The same run tries 51 ways out of a cell, and **none of the 51** works.
