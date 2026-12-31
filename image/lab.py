"""Asks a machine what happened to its state, in five first boots and in the boot after each."""

import os
import shutil
import sys
import tempfile
from pathlib import Path

from machine import Machine

LOOK = """cat /run/baluarte/state; df -h /var | tail -1; systemctl --failed --no-legend --plain
systemctl show state.service -p ActiveState,Result,ExecMainStatus,ConditionResult
lsblk; journalctl -b -o short-monotonic --no-pager -u state.service -u state-ready.service
journalctl -b -o short-monotonic --no-pager _COMM=systemd-repart _COMM=mount _COMM=state
journalctl -b -k -p 4 -o short-monotonic --no-pager; grep -rl /root /usr/lib/tmpfiles.d"""

with tempfile.TemporaryDirectory(dir=".") as folder:
    for number in range(5):
        disk = Path(folder) / "disk.raw"
        shutil.copy(sys.argv[1], disk)
        os.truncate(disk, 8 << 30)
        with Machine([(disk, "virtio")]) as machine:
            print(f"===== {number} first boot", machine.ready(), flush=True)
            print(machine.run(LOOK)[1], flush=True)
            machine.run("systemctl --no-block reboot")
            print(f"===== {number} second boot", machine.ready(), flush=True)
            print(machine.run(LOOK)[1], flush=True)
