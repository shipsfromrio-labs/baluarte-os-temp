"""Makes a box of each distribution from the real servers, and runs something in it that its package manager brings."""

import os
import shutil
import sys
import tempfile
import time
from pathlib import Path

from machine import Machine

BRING = {
    "debian": "apt-get update -q && apt-get install -y -q --no-install-recommends ripgrep",
    "ubuntu": "apt-get update -q && apt-get install -y -q --no-install-recommends ripgrep",
    "fedora": "dnf install -y -q ripgrep",
    "alpine": "apk add ripgrep",
    "arch": "pacman -Syu --noconfirm ripgrep",
}

with tempfile.TemporaryDirectory(dir=".") as folder:
    disk = Path(folder) / "disk.raw"
    shutil.copy(sys.argv[1], disk)
    os.truncate(disk, 24 << 30)
    with Machine([(disk, "virtio")], network=True, memory=12288, cpus=4) as machine:
        print("=====", machine.ready(), flush=True)
        for name, bring in BRING.items():
            for command in (
                f"baluarte box create {name}x --from {name}",
                f"baluarte box run {name}x -- sh -c '{bring}'",
                f"baluarte box run {name}x -- rg --version",
                f"baluarte box list; du -sm /var/lib/machines/{name}x; df -h /var | tail -1",
                f"baluarte box remove {name}x --yes",
            ):
                began = time.monotonic()
                code, output = machine.run(command, 600)
                print(f"$ {command}\n{output[-1500:]}\n[{code}, {time.monotonic() - began:.0f} s]", flush=True)
        print(machine.run("systemctl --failed --no-legend --plain; journalctl -b -p 4 --no-pager | tail -40")[1])
