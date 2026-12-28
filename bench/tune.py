"""Throwaway: what makes the usual command on busy CPUs later than on Linux 6.12?

Usage: tune.py triage|final <minutes>

`triage` changes one thing at a time on kernels with debugfs. `final` takes the
changes that won on one machine and lost on another. Both take turns until the minutes are over.
"""

import json
import random
import re
import sys
import tempfile
import time
from pathlib import Path

import compare
import vm
import work

mode, minutes = sys.argv[1], float(sys.argv[2])
IMAGE = "image/out/baluarte.raw"
LINE = Path("image/out/cmdline").read_text().strip()
D = "/sys/kernel/debug/sched"
slices = f"echo %d > {D}/base_slice_ns".__mod__
feature = f"echo %s > {D}/features".__mod__
FLIP = f"if grep -qw HRTICK {D}/features; then echo NO_HRTICK > {D}/features; else echo HRTICK > {D}/features; fi"
VARIANTS = {
    "base": ("dbg", "", ""),
    "heavy": ("dbg", "", feature("PREEMPT_HEAVY")),
    "fork": ("dbg", "", feature("PREEMPT_FORK")),
    "bore350": ("bore", "", f"echo 350000 > {D}/min_base_slice_ns"),
    "bore2000": ("bore", "", f"echo 2000000 > {D}/min_base_slice_ns"),
    "k612": ("k612", "", slices(500_000)),
    "flatcar": (None, "", ""),
}
SETUP = f"""mountpoint -q /sys/kernel/debug || mount -t debugfs d /sys/kernel/debug
[ ! -e {D}/cgroup_mode ] || echo smp > {D}/cgroup_mode
"""
STATE = f"echo state $(uname -r) $(cat {D}/min_base_slice_ns {D}/cgroup_mode {D}/preempt {D}/base_slice_ns {D}/features 2> /dev/null)\n"


def measure(name):
    kernel, words, before = VARIANTS[name]
    options = {"memory": 4096, "timeout": 600, "disks": [disk]}
    if kernel:
        start = (f"kernels/{kernel}/vmlinuz", f"{LINE} {words}")
        result = vm.boot(IMAGE, SETUP + before + "\n" + STATE + work.INSIDE, kernel=start, **options)
    else:
        result = vm.boot(f"rivals/{name}.qcow2", work.INSIDE, disk_format="qcow2", **options)
    said = dict(re.findall(r"^(wall|half|slow) ([\d.]+)$", result.output, re.MULTILINE))
    if len(said) != 3:
        raise vm.BootFailed(f"{name} did not finish\n{result.output}\n{result.console[-3000:]}")
    if name not in told:
        told.add(name)
        print(name, *re.findall(r"^state .*$", result.output, re.MULTILINE), flush=True)
    return {
        "build_ms": int(said["wall"]) / 1000,
        "build_cpu_ms": compare.seconds(result.output) * 1000,
        "half_us": float(said["half"]) * 1000,
        "slow_us": float(said["slow"]) * 1000,
    }


told = set()
rounds, names = [], list(VARIANTS)
end = time.monotonic() + minutes * 60
longest = 0
with tempfile.TemporaryDirectory() as folder:
    disk = work.make_disk(Path(folder))
    while time.monotonic() + longest < end:
        start, this = time.monotonic(), {}
        for name in random.sample(names, len(names)):
            try:
                this[name] = measure(name)
            except vm.BootFailed as error:
                print("DROPPED", name, error, flush=True)
                names.remove(name)
        longest = max(longest, time.monotonic() - start)
        rounds.append(this)
        Path("results/rounds.json").write_text(json.dumps(rounds))
        print("round", len(rounds), json.dumps(this), flush=True)
complete = [{name: this[name] for name in names} for this in rounds]
for line in compare.summary(complete, names):
    extra = f"  {line['low']:+9.0f} .. {line['high']:+9.0f}  {line['verdict']}" if "verdict" in line else ""
    print(f"{line['metric']:<14}{line['name']:<16}{line['median']:>9.0f}{extra}")
