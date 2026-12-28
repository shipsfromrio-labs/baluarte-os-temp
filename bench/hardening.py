"""Throwaway: asks every system for its kernel's options, command line and sysctls, and writes them into results/."""

import sys
from pathlib import Path

import vm

ASK = """echo @config; { zcat /proc/config.gz || cat /boot/config-$(uname -r) || cat /usr/lib/modules/$(uname -r)/config \\
  || cat /usr/boot/config-$(uname -r) || cat /usr/lib/ostree-boot/config-$(uname -r); } 2> /dev/null
echo @cmdline; cat /proc/cmdline
echo @sysctl; sysctl -a 2> /dev/null || find /proc/sys -type f -perm -400 -printf '%P\\n' |
  while read -r f; do v=$(cat /proc/sys/$f 2> /dev/null) && echo "${f//\\//.} = ${v//$'\\n'/ }"; done
echo @flaws; grep . /sys/devices/system/cpu/vulnerabilities/*
echo @release; uname -r
"""
for word in sys.argv[1:]:
    name, path = word.split("=")
    result = vm.boot(path, ASK, disk_format="raw" if path.endswith("raw") else "qcow2", timeout=300)
    for part in result.output.split("\n@"):
        kind, _, text = part.lstrip("@").partition("\n")
        Path(f"results/{name}.{kind}").write_text(text)
        print(name, kind, len(text))
