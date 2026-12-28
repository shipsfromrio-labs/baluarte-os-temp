"""Throwaway: changes to the scheduler that a feature or a file in debugfs switches on."""

import pathlib
import subprocess
import sys

source, kind = pathlib.Path(sys.argv[1]), sys.argv[2]


def change(name, before, after):
    path = source / "kernel/sched" / name
    text = path.read_text()
    assert text.count(before) == 1, (name, before, text.count(before))
    path.write_text(text.replace(before, after))


if kind == "bore":
    subprocess.run(["patch", "-p1", "-d", str(source), "-i", str(pathlib.Path("bore.patch").resolve())], check=True)
    # Turns as long as asked for, and not rounded up to the 4 ms between two ticks: HRTICK ends them on time.
    rounded = "nsecs_per_tick *\n\t\tmax(1UL, DIV_ROUND_UP(sysctl_sched_min_base_slice, nsecs_per_tick));"
    change("fair.c", rounded, "sysctl_sched_min_base_slice;")
else:
    short = "SCHED_FEAT(PREEMPT_SHORT, true)\n"
    change("features.h", short, short + "SCHED_FEAT(PREEMPT_HEAVY, false)\nSCHED_FEAT(PREEMPT_FORK, false)\n")
    change(
        "fair.c",
        "\tif (sched_feat(PREEMPT_SHORT) && (pse->slice < se->slice)) {",
        "\tif ((sched_feat(PREEMPT_SHORT) && pse->slice < se->slice) ||\n"
        "\t    (sched_feat(PREEMPT_HEAVY) && pse->h_load.weight > se->h_load.weight)) {",
    )
    change(
        "fair.c",
        "\tif (wake_flags & WF_FORK)\n\t\tgoto update;",
        "\tif ((wake_flags & WF_FORK) && !sched_feat(PREEMPT_FORK))\n\t\tgoto update;",
    )
