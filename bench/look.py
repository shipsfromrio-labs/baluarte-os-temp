"""Throwaway: what each system sets, and which flaws of the CPU it guards against. Usage: look.py NAME=IMAGE[:FORMAT]..."""

import sys
from pathlib import Path

import vm

INSIDE = """uname -r; cat /proc/cmdline
grep . /sys/devices/system/cpu/vulnerabilities/*
grep . /sys/kernel/mm/transparent_hugepage/enabled /sys/kernel/mm/transparent_hugepage/defrag /sys/kernel/mm/lru_gen/enabled
grep -r . /proc/sys/vm /proc/sys/kernel 2> /dev/null
echo CONFIG-FOLLOWS
cat /boot/config-$(uname -r) /usr/lib/modules/$(uname -r)/config 2> /dev/null || zcat /proc/config.gz 2> /dev/null
"""
for argument in sys.argv[1:]:
    name, _, rest = argument.partition("=")
    path, _, kind = rest.partition(":")
    said, _, config = vm.boot(path, INSIDE, memory=2048, disk_format=kind or "raw").output.partition("CONFIG-FOLLOWS")
    Path(f"results/{name}.state").write_text(said)
    Path(f"results/{name}.config").write_text(config)
    print(name, *(line for line in said.splitlines() if "/sys/" in line), sep="\n  ", flush=True)
