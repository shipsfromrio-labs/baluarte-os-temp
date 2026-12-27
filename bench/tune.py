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
    "up": (NEW, "", f"echo up > {D}/cgroup_mode", ""),
    "smp": (NEW, "", f"echo smp > {D}/cgroup_mode", ""),
    "full": (NEW, "preempt=full", "", ""),
    "upfull": (NEW, "preempt=full", f"echo up > {D}/cgroup_mode", ""),
    "flat": (NEW, "", "", FLAT),
    "nolag": (NEW, "", f"echo NO_PLACE_LAG > {D}/features", ""),
    "noni": (NEW, "", f"echo NO_NI_RANDOM > {D}/features; echo NO_NI_RATE > {D}/features", ""),
    "heavy": (NEW, "", HEAVY, ""),
    "k612": (OLD, "", "", ""),
    "k612flat": (OLD, "", "", FLAT),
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


def script(before, after, ours):
    started = load.replace("--quiet", "--quiet --unit=busyload")
    body = idle + started + after + "\n" + (STATE if ours else "") + call
    if ours:
        body += CELL + "systemctl stop busyload\n" + SHARE
    return head + (SETUP + before + "\n" if ours else "") + body + "END-OF-SCRIPT\n"


def measure(name):
    if name in rivals:
        path, _, kind = rivals[name].partition(":")
        result = vm.boot(path, script("", "", False), memory=4096, timeout=300, disk_format=kind or "raw", disks=[disk])
    else:
        kernel, words, before, after = VARIANTS[name]
        inside = script(before, after, True)
        result = vm.boot(image, inside, memory=4096, timeout=300, disks=[disk], kernel=(kernel, f"{line} {words}"))
    said = dict(re.findall(r"^(half|slow) ([\d.]+)$", result.output, re.MULTILINE))
    found = re.findall(r"^(idle|cell) half ([\d.]+) slow ([\d.]+)$", result.output, re.MULTILINE)
    pairs = {kind: values for kind, *values in found}
    share = re.search(r"^share (\d+)$", result.output, re.MULTILINE)
    print(name, *re.findall(r"^state .*$", result.output, re.MULTILINE), flush=True)
    if len(said) < 2 or "idle" not in pairs:
        raise vm.BootFailed(f"{name} did not finish\n{result.output}\n{result.console[-3000:]}")
    cell = pairs.get("cell", ("0", "0"))
    return {
        "half_us": float(said["half"]) * 1000,
        "slow_us": float(said["slow"]) * 1000,
        "idle_us": float(pairs["idle"][0]) * 1000,
        "idleslow_us": float(pairs["idle"][1]) * 1000,
        "cell_us": float(cell[0]) * 1000,
        "cellslow_us": float(cell[1]) * 1000,
        "share_pc": int(share[1]) / 4e7 if share else 0,
    }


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
