"""Throwaway: what makes the usual command on busy CPUs later than on Linux 6.12?

Usage: tune.py triage|final <minutes>

`triage` changes one thing at a time on kernels with debugfs. `final` runs bench/work.py's own work on kernels as they
would ship. Both take turns until the minutes are over.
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
# name: kernel (None for a rival), more words for its command line, what to do before the work
TRIAGE = {
    "base": ("dbg", "", ""),
    "s250": ("dbg", "", slices(250_000)),
    "s1000": ("dbg", "", slices(1_000_000)),
    "s2800": ("dbg", "", slices(2_800_000)),
    "full": ("dbg", "preempt=full", ""),
    "full-s250": ("dbg", "preempt=full", slices(250_000)),
    "full-s1000": ("dbg", "preempt=full", slices(1_000_000)),
    "noparity": ("dbg", "", feature("NO_RUN_TO_PARITY")),
    "hrtick-flip": ("dbg", "", FLIP),
    "nextbuddy": ("dbg", "", feature("NEXT_BUDDY")),
    "nodelay": ("dbg", "", feature("NO_DELAY_DEQUEUE")),
    "up": ("dbg", "", f"echo up > {D}/cgroup_mode"),
    "hz1000": ("dbg1000", "", ""),
    "hz1000-full": ("dbg1000", "preempt=full", ""),
    "k612": ("k612", "", ""),
    "k612-s500": ("k612", "", slices(500_000)),
    "debian": (None, "", ""),
    "flatcar": (None, "", ""),
}
FINAL = {
    "main": ("main", "", ""),
    "full": ("full", "", ""),
    "debian": (None, "", ""),
    "flatcar": (None, "", ""),
}
VARIANTS = TRIAGE if mode == "triage" else FINAL
SETUP = f"""mountpoint -q /sys/kernel/debug || mount -t debugfs d /sys/kernel/debug
[ ! -e {D}/cgroup_mode ] || echo smp > {D}/cgroup_mode
"""
STATE = f"echo state $(uname -r) $(cat {D}/cgroup_mode {D}/preempt {D}/base_slice_ns {D}/features 2> /dev/null)\n"
head, tail = work.INSIDE.split("mount -t tmpfs tmpfs /run/build\n")
busy = tail[tail.index("# In a service of its own") :]
CALL = "LD_LIBRARY_PATH=/run/files/libraries /run/files/busy"
call = busy[busy.index(CALL) : busy.index("END-OF-SCRIPT")]
idle = "echo idle $(" + call.strip().replace("time 1000", "time 300") + ")\n"


def script(kernel, before):
    if mode == "final":
        return work.INSIDE
    return head + (SETUP + before + "\n" + STATE if kernel else "") + idle + busy


def measure(name):
    kernel, words, before = VARIANTS[name]
    options = {"memory": 4096, "timeout": 300, "disks": [disk]}
    if kernel:
        start = (f"kernels/{kernel}/vmlinuz", f"{LINE} {words}")
        result = vm.boot(IMAGE, script(kernel, before), kernel=start, **options)
    else:
        result = vm.boot(f"rivals/{name}.qcow2", script(None, ""), disk_format="qcow2", **options)
    said = dict(re.findall(r"^(wall|half|slow) ([\d.]+)$", result.output, re.MULTILINE))
    found = {"half_us": float(said["half"]) * 1000, "slow_us": float(said["slow"]) * 1000} if "slow" in said else {}
    if mode == "final" and "wall" in said:
        found |= {"build_ms": int(said["wall"]) / 1000, "build_cpu_ms": compare.seconds(result.output) * 1000}
    if pair := re.search(r"^idle half ([\d.]+) slow ([\d.]+)$", result.output, re.MULTILINE):
        found |= {"idle_us": float(pair[1]) * 1000, "idleslow_us": float(pair[2]) * 1000}
    if len(found) != 4:
        raise vm.BootFailed(f"{name} did not finish\n{result.output}\n{result.console[-3000:]}")
    if name not in told:
        told.add(name)
        print(name, *re.findall(r"^state .*$", result.output, re.MULTILINE), flush=True)
    return found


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
