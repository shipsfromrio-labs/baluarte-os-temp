"""Throwaway: do huge pages for every program make a build cheaper? Usage: tune.py <image> <rounds>"""

import re
import sys
import tempfile
from pathlib import Path
from types import SimpleNamespace

import compare
import vm
import work

image, rounds = sys.argv[1:]
line = Path(image).with_name("cmdline").read_text().strip()
SAME, NOCACHE = "kernel/out/vmlinuz", "kernel-nocache/out/vmlinuz"
THP = "transparent_hugepage=always"
MORE_SIZES = "thp_anon=16K,32K,64K:always;2M:always"
# name: kernel (None for a rival), more words for its command line, what to do before the work
VARIANTS = {
    "base": (SAME, "", ""),
    "again": (SAME, "", ""),
    "thp": (SAME, THP, ""),
    "thp-defer": (SAME, THP, "echo defer+madvise > /sys/kernel/mm/transparent_hugepage/defrag"),
    "thp-tmpfs": (SAME, f"{THP} transparent_hugepage_tmpfs=within_size", ""),
    "thp-sizes": (SAME, f"{THP} {MORE_SIZES}", ""),
    "nocache": (NOCACHE, "", ""),
    "nocache-thp": (NOCACHE, THP, ""),
    "debian": (None, "", ""),
    "flatcar": (None, "", ""),
}
cut = work.INSIDE.index("export HOME")
START, BUILD = work.INSIDE[:cut], work.INSIDE[cut : work.INSIDE.index("# In a service of its own")]
BUILD += "for n in 3 4; do bash -c \"$(declare -f build); build $n && times\"; done\n"
PAGES = "/sys/kernel/mm/transparent_hugepage"
STATE = f"echo state $(uname -r) $(cat {PAGES}/enabled {PAGES}/hugepages-*/enabled)\n"


def measure(name):
    kernel, words, before = VARIANTS[name]
    inside = START + STATE + before + "\n" + BUILD + "END-OF-SCRIPT\n"
    options = {"memory": 4096, "timeout": 400, "disks": [disk]}
    if kernel:
        result = vm.boot(image, inside, kernel=(kernel, f"{line} {words}"), **options)
    else:
        result = vm.boot(f"rivals/{name}.qcow2", inside, disk_format="qcow2", **options)
    times = re.findall(r"^(\d+)m([\d.]+)s (\d+)m([\d.]+)s$", result.output, re.MULTILINE)
    # `times` says two lines, the shell and its children: three builds make six.
    if len(times) != 6:
        raise vm.BootFailed(f"{name} did not finish\n{result.output}\n{result.console[-3000:]}")
    if name not in told:
        told.add(name)
        print(name, *re.findall(r"^state .*$", result.output, re.MULTILINE), flush=True)
    seconds = [(int(a) * 60 + float(b), int(c) * 60 + float(d)) for a, b, c, d in times]
    user, system_time = (sum(pair[part] for pair in seconds) * 1000 / 3 for part in (0, 1))
    wall = int(re.search(r"^wall (\d+)$", result.output, re.MULTILINE)[1]) / 1000
    return {"wall_ms": wall, "cpu_ms": user + system_time, "user_ms": user, "system_ms": system_time}


told = set()
with tempfile.TemporaryDirectory() as folder:
    disk = work.make_disk(Path(folder))
    names = []
    for name in VARIANTS:
        try:
            print("first", name, measure(name), flush=True)
            names.append(f"{name}={name}")
        except vm.BootFailed as error:
            print("DROPPED", name, error, flush=True)
    compare.take_turns(SimpleNamespace(images=names, pairs=int(rounds), out="results/tune.json"), measure)
