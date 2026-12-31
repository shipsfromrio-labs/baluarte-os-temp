"""Starts the published alpha as a stranger would: downloads it, checks it, boots it and asks it for updates."""

import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from machine import Machine

BASE = "https://github.com/shipsfromrio-labs/baluarte-os-temp/releases/download"
VERSION = sys.argv[3] if len(sys.argv) > 3 else "2026.12.24"
PUB = Path(__file__).with_name("mkosi.profiles") / "machine/mkosi.conf.d/release/mkosi.extra/usr/lib/baluarte/release.pub"


def run(command, folder):
    print("$", command, flush=True)
    done = subprocess.run(["bash", "-euo", "pipefail", "-c", command], cwd=folder, capture_output=True, text=True)
    print(done.stdout[-1500:] + done.stderr[-1500:], f"[{done.returncode}]", flush=True)
    if done.returncode:
        sys.exit(1)


with tempfile.TemporaryDirectory(dir=".") as folder:
    folder = Path(folder).resolve()
    shutil.copy(PUB, folder / "release.pub")
    name = f"baluarte-machine_{VERSION}"
    for file in (f"v{VERSION}/{name}.qcow2", f"v{VERSION}/{name}.raw.zst", f"v{VERSION}/SHA256SUMS", f"v{VERSION}/SHA256SUMS.sig"):
        run(f"curl --fail --silent --show-error --location --remote-name {BASE}/{file}", folder)
    run("ssh-keygen -Y verify -f release.pub -I baluarte -n baluarte-release -s SHA256SUMS.sig < SHA256SUMS", folder)
    run("sha256sum --ignore-missing --check SHA256SUMS", folder)
    run(f"for f in SHA256SUMS SHA256SUMS.sig; do curl -fsSL {BASE}/alpha/$f | cmp - $f; done; echo the channel is the same", folder)
    run(f"zstd -q -d {name}.raw.zst -o stick.raw; qemu-img convert -O raw {name}.qcow2 disk.raw; cmp stick.raw disk.raw; "
        "truncate -s 16G disk.raw; ls -ls", folder)
    with Machine([(folder / "disk.raw", "virtio")], network=True, memory=4096, cpus=4) as machine:
        print("=====", machine.ready(), flush=True)
        for command in ("baluarte status", "baluarte update; echo code $?", "baluarte box create a --from alpine",
                        "baluarte box run a -- sh -c 'apk add ripgrep && rg --version'",
                        "systemctl --failed --no-legend --plain; cat /run/baluarte/state"):
            code, output = machine.run(command, 300)
            print(f"$ {command}\n{output}\n[{code}]", flush=True)
