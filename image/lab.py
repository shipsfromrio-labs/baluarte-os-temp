"""Asks a machine what sshd offers, and what the end of a session with the machine looks like from its console."""

import os
import shutil
import sys
import tempfile
from pathlib import Path

from machine import Machine

STEPS = [
    "echo $PATH; ls -la /etc/ssh /usr/share/empty.sshd",
    "sshd -T; echo code $?",
    "sshd -T -e; echo code $?",
    "/usr/bin/sshd -ddd -t -e 2>&1 | tail -40",
    "ssh-keygen -A; /usr/bin/sshd -T -e | head -5; echo code $?",
    "cat /proc/self/mountinfo",
    "journalctl -b --no-pager -o short-monotonic | grep -i -E 'state|identity|machine-id|reexec' | head -40",
]

with tempfile.TemporaryDirectory(dir=".") as folder:
    disk = Path(folder) / "disk.raw"
    shutil.copy(sys.argv[1], disk)
    os.truncate(disk, 8 << 30)
    with Machine([(disk, "virtio")]) as machine:
        print("=====", machine.ready(), flush=True)
        for step in STEPS:
            code, output = machine.run(step)
            print(f"$ {step}\n{output}\n[{code}]", flush=True)
        machine.run("systemctl log-level debug; systemctl log-target console; systemctl --no-block reboot")
        print("=====", machine.ready(), flush=True)
        text = machine.console.text
        start = text.find("Unmounting")
        print("\n".join(line for line in text[max(start - 2000, 0) :].splitlines() if "mount" in line or "hut" in line))
