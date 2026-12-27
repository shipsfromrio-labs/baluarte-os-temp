"""Throwaway: why a sandboxed command waits longer here than on Linux 6.12. Usage: tune.py <image> <rounds> [rival=image ...]"""

import re
import sys
import tempfile
from pathlib import Path
from types import SimpleNamespace

import compare
import vm
import work

image, rounds, *rest = sys.argv[1:]
rivals = dict(word.split("=", 1) for word in rest)
line = Path(image).with_name("cmdline").read_text().strip()
D = "/sys/kernel/debug/sched"
NEW, OLD = "kernel/out-dbg/vmlinuz", "kernel/out-k612/vmlinuz"
GROUPS = "/sys/fs/cgroup"
FLAT = f"echo -cpu > {GROUPS}/system.slice/cgroup.subtree_control; echo -cpu > {GROUPS}/cgroup.subtree_control"
HEAVY = "systemctl set-property --runtime baluarte-probe.service CPUWeight=1000"
# name: kernel, more words for its command line, what to do before the load, what to do after it started
VARIANTS = {
    "base": (NEW, "", "", ""),
    "again": (NEW, "", "", ""),
    "psi0": (NEW, "psi=0", "", ""),
    "nomemcg": (NEW, "cgroup_disable=memory", "", ""),
    "noalloc": (NEW, "init_on_alloc=0", "", ""),
    "nokstack": (NEW, "randomize_kstack_offset=off", "", ""),
    "nosteal": (NEW, "no-steal-acc", "", ""),
    "full": (NEW, "preempt=full", "", ""),
    "k612": (OLD, "", "", ""),
}
SETUP = "mountpoint -q /sys/kernel/debug || mount -t debugfs d /sys/kernel/debug\n"
STATE = (
    f"echo state $(uname -r) $(cat {D}/cgroup_mode {D}/preempt 2> /dev/null)"
    f" cpu:$(grep -c cpu {GROUPS}/system.slice/cgroup.subtree_control)\n"
)
POLICY = "execute = ['/usr']\\nuid = 1000\\ngid = 1000\\n"
CELL = f"""printf "{POLICY}" > /run/policy.toml
echo cell $(/run/files/busy time 500 /usr/bin/cell --policy /run/policy.toml --cgroup {GROUPS}/cells -- /usr/bin/true)
"""
head, tail = work.INSIDE.split("mount -t tmpfs tmpfs /run/build\n")
CALL = "LD_LIBRARY_PATH=/run/files/libraries /run/files/busy"
load = tail[tail.index("# In a service of its own") : tail.index(CALL)]
call = tail[tail.index(CALL) : tail.index("END-OF-SCRIPT")]
idle = "echo idle $(" + call.strip().replace("time 1000", "time 300") + ")\n"
SHARE = """for n in 8 1; do
systemd-run --quiet --unit=share$n bash -c 'for i in $(seq 2 $0); do while :; do :; done & done; while :; do :; done' $n
done
sleep 4
echo share $(systemctl show --value --property=CPUUsageNSec share1)
"""


BUILD = work.INSIDE[work.INSIDE.index("export HOME") : work.INSIDE.index("# In a service of its own")]
START = work.INSIDE[: work.INSIDE.index("export HOME")]
MORE = "for n in 3 4; do bash -c \"$(declare -f build); build $n && times\"; done\n"


def measure(name):
    inside = START + BUILD + MORE + "END-OF-SCRIPT\n"
    if name in rivals:
        path, _, kind = rivals[name].partition(":")
        result = vm.boot(path, inside, memory=4096, timeout=400, disk_format=kind or "raw", disks=[disk])
    else:
        kernel, words, *_ = VARIANTS[name]
        result = vm.boot(image, inside, memory=4096, timeout=400, disks=[disk], kernel=(kernel, f"{line} {words}"))
    times = re.findall(r"^(\d+)m([\d.]+)s (\d+)m([\d.]+)s$", result.output, re.MULTILINE)
    if len(times) != 6:
        raise vm.BootFailed(f"{name} did not finish\n{result.output}\n{result.console[-3000:]}")
    seconds = [(int(a) * 60 + float(b), int(c) * 60 + float(d)) for a, b, c, d in times]
    user, system = (sum(pair[part] for pair in seconds) * 1000 / 3 for part in (0, 1))
    return {"cpu_ms": user + system, "user_ms": user, "system_ms": system}


with tempfile.TemporaryDirectory() as folder:
    disk = work.make_disk(Path(folder))
    names = []
    for name in [*VARIANTS, *rivals]:
        try:
            print("first", name, measure(name), flush=True)
            names.append(f"{name}={name}")
        except vm.BootFailed as error:
            print("DROPPED", name, error, flush=True)
    compare.take_turns(SimpleNamespace(images=names, pairs=int(rounds), out="results/tune.json"), measure)
