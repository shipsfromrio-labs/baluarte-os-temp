"""What fails in a boot with a TPM, and a box of each distribution from the real servers."""

import os
import shutil
import sys
import tempfile
import time
from pathlib import Path

from machine import Machine

BRING = {
    "alpine": "apk add ripgrep",
    "debian": "apt-get update -q && apt-get install -y -q --no-install-recommends ripgrep",
    "ubuntu": "apt-get update -q && apt-get install -y -q --no-install-recommends ripgrep",
    "fedora": "dnf install -y -q ripgrep",
    "arch": "pacman -Syu --noconfirm ripgrep",
}
BOX = "/usr/lib/baluarte/commands/box"


def say(machine, command, seconds=600):
    began = time.monotonic()
    code, output = machine.run(command, seconds)
    print(f"$ {command}\n{output[-6000:]}\n[{code}, {time.monotonic() - began:.0f} s]", flush=True)


with tempfile.TemporaryDirectory(dir=".") as folder:
    folder = Path(folder)
    disk = folder / "disk.raw"
    shutil.copy(sys.argv[1], disk)
    os.truncate(disk, 8 << 30)
    with Machine([(disk, "virtio")], tpm=folder / "tpm") as machine:
        for turn in range(2):
            print("===== with a TPM", turn, machine.ready(), flush=True)
            say(machine, "cat /run/baluarte/state; systemctl --failed --no-legend --plain")
            say(machine, "for u in $(systemctl --failed --no-legend --plain | cut -d' ' -f1); do "
                         "systemctl status --no-pager -l $u; journalctl -b --no-pager -u $u; systemctl cat $u; done")
            say(machine, "journalctl -b -p 4 --no-pager -o short-monotonic | tail -40; systemctl list-units '*tpm*' '*pcr*' --all")
            machine.run('sync; systemctl --no-block reboot')
    disk.unlink()
    shutil.copy(sys.argv[1], disk)
    os.truncate(disk, 24 << 30)
    with Machine([(disk, "virtio")], network=True, memory=12288, cpus=4) as machine:
        print("===== boxes", machine.ready(), flush=True)
        say(machine, r"sed 's/Parameters=/Boot=no\\n&/' " + f"{BOX} > /run/box.new; diff {BOX} /run/box.new; "
                     f"chmod 755 /run/box.new; mount --bind /run/box.new {BOX}")
        for name, bring in BRING.items():
            say(machine, f"baluarte box create {name}x --from {name}")
            say(machine, f"baluarte box run {name}x -- sh -c 'id; cat /etc/os-release | head -2; exit 7'", 90)
            say(machine, f"baluarte box run {name}x -- sh -c '{bring}' 2>&1 | tail -15")
            say(machine, f"baluarte box run {name}x -- rg --version", 90)
            say(machine, f"journalctl -b --no-pager -u baluarte-box@{name}x | tail -20; du -sm /var/lib/machines/{name}x")
            say(machine, f"baluarte box remove {name}x --yes")
        say(machine, "baluarte box list; systemctl --failed --no-legend --plain; journalctl -b -p 4 --no-pager | tail -30")
