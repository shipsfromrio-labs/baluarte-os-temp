"""Why a command in a box does not come back."""

import os
import shutil
import sys
import tempfile
from pathlib import Path

from machine import Machine

STEPS = [
    "systemctl list-jobs --no-pager",
    "baluarte box create a --from alpine",
    "(timeout 25 baluarte box run a -- id; echo code $? > /run/told) > /run/said 2>&1 &",
    "sleep 8; systemctl list-jobs --no-pager; systemctl status baluarte-box@a.service baluarte-box@a.socket --no-pager -l",
    "journalctl -b -u baluarte-box@a.service --no-pager -o short-monotonic | tail -40",
    "for p in /proc/[0-9]*; do echo $p $(tr '\\0' ' ' < $p/cmdline) :: $(cat $p/wchan) :: $(cat $p/stack 2> /dev/null); "
    "done | grep -E 'hatch|nspawn'",
    "ps ax -o pid,ppid,user,stat,wchan:30,args | tail -40",
    "ip addr; networkctl --no-pager; cat /run/systemd/nspawn/a.nspawn",
    "sleep 18; cat /run/said /run/told",
    "SYSTEMD_LOG_LEVEL=debug timeout 15 systemd-nspawn --quiet --register=no --directory=/var/lib/machines/a "
    "--machine=a --private-users=pick /bin/sh -c id 2>&1 | tail -60",
    "journalctl -b --no-pager -p 5 -o short-monotonic | tail -60",
    "journalctl -b -k --no-pager -o short-monotonic | tail -20",
]

with tempfile.TemporaryDirectory(dir=".") as folder:
    disk = Path(folder) / "disk.raw"
    shutil.copy(sys.argv[1], disk)
    os.truncate(disk, 24 << 30)
    with Machine([(disk, "virtio")], network=True, memory=6144, cpus=4) as machine:
        print("=====", machine.ready(), flush=True)
        for step in STEPS:
            code, output = machine.run(step, 90)
            print(f"$ {step}\n{output}\n[{code}]", flush=True)
