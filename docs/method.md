# How a number gets to be true here

A number counts when anybody can see the machine that made it, the plan that asked for it, and the numbers that did
not make it. That means a run of GitHub Actions. What we measure on our own machines helps to choose what to ask,
and is never the answer.

## The steps

1. **The plan comes first.** A file in `bench/plans/` says the question, the two commits, how many machines, the one
   number that decides, the smallest gain worth having, how much worse the others may get, and what happens for each
   answer. It is committed before the run. A new question is a new file.
2. **The machine is the unit.** Rounds on one machine agree with each other because they share a processor. Each
   machine gives one number, the median of its rounds, and the interval comes from how much machines disagree.
3. **Every machine measures all systems, in an order drawn again for every round.** So a slow machine, or a slow
   minute, hurts all of them alike.
4. **The old system runs twice, under two names.** If the bench finds a difference between a system and itself, the
   bench is wrong, and the experiment is void.
5. **"No difference found" is not "no difference".** To say that a change costs nothing, the bad end of the interval
   has to stay inside the margin of the plan.
6. **Data that gave the idea does not confirm it.** The confirming run is new, and it runs once.
7. **Nobody picks results.** `bench/judge.py` decides by the plan. The machines that failed are counted, and runs that
   found nothing are kept beside the ones that did.

Start one with the workflow `experiment` and the name of the plan. To judge the same files again:

    python3 bench/judge.py bench/plans/<plan>.toml <folder with the artifacts of the run>

## What the comparison with the rivals does not say

- **boot** ends when the system says that it has finished starting, with the image as it is published. Ours set up no
  network until 2026-12-30 and the rivals do, and every number on the scoreboard is from before. Now ours asks for an
  address as well, and no run has measured what that costs. Its start does not wait for the answer. Our kernel starts
  with `quiet`, and Debian's writes its log to the serial port. How much of the distance the two explain was not
  measured. The scoreboard says until the first command, and its row holds the end of the boot. `first_command_ms` is
  nearer to those words.
- `first_command_ms` ends when the host sees the first line of a shell in the guest. systemd starts that shell without
  waiting for the network or for another service, but the line waits until udev has named the port that it goes to. So
  part of the number is the start of udev, and a system with an initrd may have that behind it. It is the same line on
  every system, and says when a command can run and not when the system is whole. The host looks every 5 ms. The shell
  looks for the port that it writes to every 0.1 s, so the line can be about that much late, on any of them.
  `first_command_waits` counts those pauses: with none, the number holds no such delay, and with some, a distance below
  100 ms says nothing.
- **memory** is read three seconds after the end of the boot, and the scoreboard says one minute. To wait for the minute
  would take 57 seconds more for each start: 48 minutes more on each machine, with five systems and ten rounds.
- **toolcall** has two rows, the middle command and the slowest 1%. The kernel was tuned with this very load, one busy
  neighbour on two CPUs.
- `toolcall_crowd_half_us` and `toolcall_starts_half_us` time the same command beside loads that the kernel was not
  tuned with, and no run has measured them yet. In the first, each of the four programs that count is a service of its
  own. Our system gives every service one share, so the command has one of five there, and not one of two. In the
  second, one service runs four programs, and each starts a short one, waits for it, sleeps 1 ms and begins again. A
  system that starts programs faster has more of them beside the command, and the CPUs are not always busy. Both rows
  hold the middle of 300 commands and say nothing about the slowest. From the day that somebody tunes with these two,
  they stop being an independent check.
- **spawn** starts each system's own `true` and `bash`, so it times those programs too.
- `spawn_same_wall_us` starts the same small program on every system, a thousand times, and is the time by the clock of
  the median one. The program is ours, and so is its launcher, but both load the C library of the system they run on. So
  it compares the kernel, that library and whatever else the system runs meanwhile, and not the kernel alone. It is
  measured after the build and before the load.
- **size** is the whole disk that we download from each rival, and for ours the files of an update, which are not a disk
  that starts by itself. Debian also publishes a smaller one.
- The times of CPU come from each guest. `spawn_stolen_us` and `build_stolen_ms` say how much the host kept from it,
  which our kernel takes off, as Flatcar's and CoreOS's do. Debian's and Ubuntu's leave it in, so on a host that steals
  much their programs seem to cost more.
- An interval that holds zero means that this run did not tell the two apart. It does not mean that they are the same.
- A run compares many numbers and corrects for none of that. An interval that ends near zero is weak evidence.
- CachyOS is on the scoreboard and not in the usual run, because its image has to be made first.

## What has to be measured again

The account that held the public runs was suspended on 2026-12-28, and their links are dead. Until a new run replaces
it, each number below is one that nobody can check.

| What | Old run | What was weak | How it is repeated |
|---|---|---|---|
| boot, memory, spawn, build, toolcall against rivals | 52282111840 | one machine, 10 rounds | `compare`, on eight machines |
| ports, setuid, modules, surface, size | 52282111840 | nothing: they are counts | once, on any machine |
| worktree | 52282111840 | one machine, 20 rounds | several machines |
| update, 300 power cuts | 52081063015 | an image from before the last changes | `ci` with 300 cuts |
| containment | 52156656769 | an image from before the last changes | `ci` |
| reproducible, exposure | 52282442255 | they change with the date | `packages` |

`compare` measures on eight machines, and `bench/together.py` counts each of them once. The rows of the scoreboard that
have no `machines` are from before that, and their intervals are about one machine only.

## What was measured this way

The runs are of 2026-12-30, on twelve machines each and the last on twenty, and none of them failed. The interval
is of 95%.

| Plan | Run | Answer |
|---|---|---|
| `2026-12-29-one-piece` | [52693188567](https://github.com/shipsfromrio-labs/baluarte-os-temp/actions/runs/52693188567) | A gain: the median sandboxed command, with every CPU busy, takes 5.6% less time (3.1 to 8.2). |
| `2026-12-29-five-doors` | [52707891750](https://github.com/shipsfromrio-labs/baluarte-os-temp/actions/runs/52707891750) | It costs nothing by the margins of the plan: a build takes 0.3% more time (-0.1 to 0.7). |
| `2026-12-30-wake-at-once` | [52803406154](https://github.com/shipsfromrio-labs/baluarte-os-temp/actions/runs/52803406154) | No gain, and a loss: with `PREEMPT` and without `RUN_TO_PARITY`, the median sandboxed command takes 12.3% more time (8.8 to 16.0), and the slowest 1% 5.4% more (4.4 to 6.5). A build takes the same. |
| `2026-12-30-longer-turns` | [52825899732](https://github.com/shipsfromrio-labs/baluarte-os-temp/actions/runs/52825899732) | No gain: with longer turns for work that has run for 10 ms, a build takes 1.0% less time (0.7 to 1.2), but the median sandboxed command 27% more (23 to 31), and the slowest 1% 53% more (48 to 58). The plan allowed 5%. |

The gain of `one-piece` is an average of what the runners happen to be. Each of the eight AMD machines gained, by 5.4%
to 9.0%. The four of Intel were between 3.2% less and 1.3% more, which are too few to say anything. The plan did not ask
about processors, so this gives an idea and is not a result.

We expected `wake-at-once` to win, because a command that wakes up would no longer wait for the turn of another program.
Its median was slower on each of the twelve machines, by 0.8% to 27.9%. Why was not measured. The system stays as it
was, and the change is kept in the branch `kernel/wake-at-once`.

`longer-turns` did what it was made for: the build ended sooner on each of the twenty machines. The price was
paid by the commands, also on each of the twenty, whatever the processor. An agent waits for commands far more
often than for builds, so the system stays as it was. The change is kept in the branch `kernel/longer-turns`.
