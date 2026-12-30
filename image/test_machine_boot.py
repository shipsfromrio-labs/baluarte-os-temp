"""Starts the edition for machines, twice on the same disk. Usage: test_machine_boot.py <image>"""

import os
import shutil
import sys
import tempfile
from pathlib import Path

from machine import Machine

LOOK = """systemctl --failed --no-legend --plain
journalctl --boot --priority err --no-pager --output cat | sort | uniq -c
df -h / /var; free -m | head -2; ls /usr/lib/baluarte/commands 2> /dev/null; uname -r; cat /proc/cmdline"""
SAYS = "Usage: baluarte <command>"

with tempfile.TemporaryDirectory(dir=".") as folder:
    disk = Path(folder) / "disk.raw"
    shutil.copy(sys.argv[1], disk)
    os.truncate(disk, 8 << 30)
    with Machine([(disk, "virtio")]) as machine:
        states = [machine.ready()]
        print(machine.run(LOOK)[1])
        usage = machine.run("baluarte")[1]
        print(usage)
        wrong = machine.run("baluarte no-such-command")[0]
        machine.shell.send("cmVib290Cg==\n")
        states.append(machine.ready())
        print(machine.run(LOOK)[1])
        said = [line for line in machine.console.text.splitlines() if "ailed" in line]
print(f"states {states}, an unknown command ended with {wrong}, and the console told of these failures: {said}")
sys.exit(states != ["running", "running"] or not usage.startswith(SAYS) or wrong != 2 or bool(said))
