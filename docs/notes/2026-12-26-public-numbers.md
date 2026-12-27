# The first numbers anyone can check

2026-12-26 and 27. Everything here comes from GitHub's free runners, and each number links to the run that made it. The
[scoreboard](../../scoreboard.toml) holds the ones it asks for, written by `bench/score.py`.

## Against four published systems

[52071897321](https://github.com/cfigueiroa/baluarte-os/actions/runs/52071897321), on an AMD EPYC
7763: 10 rounds, the five systems in a new random order in each, 2 CPUs and 1 GiB each, and 4 GiB for the build and the busy
machine (`bench/work.py`). Medians; in brackets, the 95% interval of the difference to ours.

| | Ours | ubuntu | debian | flatcar | coreos |
| --- | ---: | ---: | ---: | ---: | ---: |
| Power-on until ready, ms | 2,902 | 10,406 (+7,466 to +7,542) | 8,904 (+5,939 to +6,054) | 18,681 (+15,693 to +15,982) | 26,022 (+22,022 to +23,264) |
| CPU time of the whole machine until then, ms | 3,690 | 15,315 (+11,580 to +11,720) | 11,305 (+7,500 to +7,660) | 23,760 (+19,960 to +20,300) | 28,980 (+25,175 to +25,365) |
| Memory in use, MiB | 202 | 323 (+118 to +126) | 270 (+67 to +76) | 404 (+200 to +208) | 467 (+256 to +272) |
| CPU time to start and end a short process, µs | 850 | 1,068 (+207 to +237) | 1,049 (+189 to +216) | 1,084 (+221 to +244) | 1,033 (+174 to +190) |
| Listening sockets, TCP and UDP | 0 | 8 (+8 to +8) | 8 (+8 to +8) | 7 (+7 to +7) | 12 (+12 to +12) |
| Programs that run as somebody else | 0 | 18 (+18 to +18) | 16 (+16 to +16) | 19 (+19 to +19) | 17 (+17 to +17) |
| Files the kernel can load into itself | 0 | 6,903 (+6,903 to +6,903) | 1,138 (+1,138 to +1,138) | 958 (+958 to +958) | 4,788 (+4,788 to +4,788) |
| Build a fixed Rust project, ms | 13,364 | 13,647 (+122 to +419) | 13,038 (-462 to +1,138, a tie) | 13,161 (-1,730 to +1,301, a tie) | 13,879 (-943 to +598, a tie) |
| CPU time of that build, ms | 23,984 | 24,920 (+657 to +1,172) | 23,454 (-686 to -418) | 23,806 (-360 to -27) | 25,020 (+900 to +1,158) |
| Sandboxed command on busy CPUs, slowest 1%, µs | 17,200 | 20,004 (+2,217 to +3,055) | 14,942 (-2,448 to -2,066) | 13,588 (-3,815 to -3,330) | 24,174 (+5,619 to +7,561) |
| Download, MB | 114 | 404 | 342 | 588 | 895 |

Read it with care:

- The rivals are general cloud images. They set up networks, users and disks that ours does not have, and most of
  the difference is that work. A fair rival is one of them trimmed for the same job, and nobody has made it.
- The machines differ from run to run. The [same comparison](https://github.com/cfigueiroa/baluarte-os/actions/runs/52033328648)
  on an Intel Xeon 6975P-C, before the last change to the kernel, gave 2,340 ms for ours and 8,940 ms for Ubuntu: only
  the systems inside one run can be compared.
- A short process was a tie on the private machines, which were busy. Here the difference holds against all four.
- CachyOS, which the scoreboard names, publishes no disk image that this test can boot, and has no number yet.

### Where ours loses

- **CPU time of the build.** Debian needs 2.2% less and Flatcar 0.7% less. In wall time the three are a tie.
- **A command on busy CPUs.** The slowest 1% takes 17.2 ms here, 14.9 ms on Debian and 13.6 ms on Flatcar. It waits for
  the turn of the program that has the CPU.

On the Xeon, before the last change to the kernel, the build took 3.4% and 2.7% more CPU than on those two, and the
slowest 1% was 1.8 times Flatcar's, now 1.3. Part of that can be the machine. What the change does by itself comes from
[eight systems in turns on one machine](https://github.com/cfigueiroa/baluarte-os/actions/runs/52038096435): with 250
interruptions a second and not 1,000, and turns of 0.5 ms and not 1.4, the slowest 1% went from 13.9 ms to 10.6 and the
build took 3.4% less CPU. It costs 0.3 ms in the slowest 1% of the commands on a free machine.

## From the memory of a booted machine

20 machines, one after another, from the memory of one that had booted, in the same run:

| | |
| --- | ---: |
| Boot until the answer to a first command, ms | 3,729 |
| Clone until the answer to a first command, ms, median | 377 (361 to 393) |
| Memory of one more clone, MiB | 110 |
| Clones that shared random bytes with another | 0 |
| Clock of a clone, at worst | 12 ms wrong |

The clock was 3 s wrong in the first public run, because `clock.service` read it from an emulated chip that counts
whole seconds. It now asks the host through `ptp_kvm`.

## A copy of a repository for every agent

A repository of 28,000 files in 1,400 folders, copied 20 times in each way, taking turns, inside our system and in the
same run (`bench/copies.py`). Every copy had all the files, a clean `git status`, and left the original alone. Medians:

| | Copy, ms | At worst, ms | First `git status`, ms |
| --- | ---: | ---: | ---: |
| `git worktree`, ext4 | 1,273.4 | 1,364.4 | 319.7 |
| `cp --reflink=auto`, ext4 | 1,868.2 | 1,888.6 | 654.9 |
| overlay, ext4 | 2.6 | 51.9 | 106.5 |
| `git worktree`, btrfs | 2,787.3 | 2,928.1 | 127.6 |
| `cp --reflink=auto`, btrfs | 2,771.0 | 2,825.9 | 4,256.3 |
| overlay, btrfs | 2.1 | 2.8 | 134.7 |
| snapshot, btrfs | 3.2 | 4.4 | 140.5 |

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
