"""What the console says when a machine with its state on the disk stops."""

import os
import shutil
import sys
import tempfile
from pathlib import Path

from machine import Machine

OPEN = """for p in /proc/[0-9]*; do
  ls -l $p/fd $p/cwd 2> /dev/null | grep -E ' /(var|etc)' | sed "s|^|$(tr '\\0' ' ' < $p/cmdline) |"
done"""

with tempfile.TemporaryDirectory(dir=".") as folder:
    disk = Path(folder) / "disk.raw"
    shutil.copy(sys.argv[1], disk)
    os.truncate(disk, 8 << 30)
    with Machine([(disk, "virtio")]) as machine:
        print("=====", machine.ready(), flush=True)
        machine.run("systemctl log-level debug; echo 8 > /proc/sys/kernel/printk")
        machine.run("echo on > /proc/sys/kernel/printk_devkmsg")
        print(machine.run(OPEN)[1])
        machine.run("systemctl --no-block reboot")
        print("=====", machine.ready(), flush=True)
        text = machine.console.text
        start = text.find("systemd-shutdown")
        print(text[max(start - 3000, 0) : start + 12000])
