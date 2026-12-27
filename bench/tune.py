"""Throwaway: is it the kernel or the programs of Debian that need less CPU for a build? Usage: tune.py <image> <rounds>

Each system builds as it is, and then from inside the files of the other, over its own kernel. `self` does the same with
its own files, and shows what the detour costs.
"""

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
KERNEL = "kernel/out/vmlinuz"
DEBIAN = "rivals/debian.qcow2"
# name: the system that starts, more words for its command line, whose files the build sees
VARIANTS = {
    "base": ("ours", "", None),
    "again": ("ours", "", None),
    "ours-self": ("ours", "", "self"),
    "ours-debian": ("ours", "", "rivals/debian.raw"),
    "ours-ubuntu": ("ours", "", "rivals/ubuntu.raw"),
    "thp": ("ours", "transparent_hugepage=always", None),
    "mthp": ("ours", "thp_anon=16K,32K,64K:always", None),
    "debian": ("debian", "", None),
    "debian-self": ("debian", "", "self"),
    "debian-ours": ("debian", "", "rivals/ours.raw"),
}
cut = work.INSIDE.index("export HOME")
START, BUILD = work.INSIDE[:cut], work.INSIDE[cut : work.INSIDE.index("# In a service of its own")]
BUILD += "for n in 3 4; do bash -c \"$(declare -f build); build $n && times\"; done\n"
STATE = "echo state $(uname -r) $(cat /sys/kernel/mm/transparent_hugepage/enabled) $(ldd --version | head -n 1)\n"
OTHER = """mkdir /run/other
if [ -b /dev/vdc ]; then
  for part in /dev/vdc /dev/vdc?*; do
    mount -o ro "$part" /run/other 2> /dev/null || continue
    [ ! -x /run/other/usr/bin/bash ] || break
    umount /run/other
  done
else mount --bind / /run/other; fi
[ -x /run/other/usr/bin/bash ]
mount --make-private /run/other
mount -t tmpfs tmpfs /run/other/run
mount -t tmpfs tmpfs /run/other/tmp
mkdir /run/other/run/files /run/other/run/build
for at in run/files run/build proc dev sys; do mount --bind /$at /run/other/$at; done
chroot /run/other /usr/bin/bash <<'INSIDE-OTHER'
set -e
"""


def measure(name):
    system, words, files = VARIANTS[name]
    if files:
        inside = START + OTHER + STATE + BUILD + "INSIDE-OTHER\nEND-OF-SCRIPT\n"
    else:
        inside = START + STATE + BUILD + "END-OF-SCRIPT\n"
    disks = [disk] if files in (None, "self") else [disk, files]
    options = {"memory": 4096, "timeout": 400, "disks": disks}
    if system == "ours":
        result = vm.boot(image, inside, kernel=(KERNEL, f"{line} {words}"), **options)
    else:
        result = vm.boot(DEBIAN, inside, disk_format="qcow2", **options)
    times = re.findall(r"^(\d+)m([\d.]+)s (\d+)m([\d.]+)s$", result.output, re.MULTILINE)
    # `times` says two lines, the shell and its children: three builds make six.
    if len(times) != 6:
        raise vm.BootFailed(f"{name} did not finish\n{result.output}\n{result.console[-3000:]}")
    if name not in told:
        told.add(name)
        print(name, *re.findall(r"^state .*$", result.output, re.MULTILINE), flush=True)
    seconds = [(int(a) * 60 + float(b), int(c) * 60 + float(d)) for a, b, c, d in times]
    user, system_time = (sum(pair[part] for pair in seconds) * 1000 / 3 for part in (0, 1))
    return {"cpu_ms": user + system_time, "user_ms": user, "system_ms": system_time}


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
