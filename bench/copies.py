"""Times every way to give an agent its own copy of a repository, inside our own system.

Usage: copies.py <image> [rounds]

Build first: image/build.sh, and cargo build --release --examples
Each filesystem gets a new disk of its own. cell/examples/copies.rs does the timing and checks every copy.
"""

import subprocess
import sys
import tempfile
from pathlib import Path

import vm

PROGRAM = Path(__file__).resolve().parent.parent / "target/release/examples/copies"
MAKERS = {
    "ext4": ("mke2fs", "-q", "-t", "ext4", "-E", "lazy_itable_init=0,lazy_journal_init=0"),
    "btrfs": ("mkfs.btrfs", "--quiet"),
}

image, *rest = sys.argv[1:]
rounds = int(rest[0]) if rest else 20

with tempfile.TemporaryDirectory() as folder:
    files = Path(folder) / "files"
    files.mkdir()
    (files / "copies").write_bytes(PROGRAM.read_bytes())
    (files / "copies").chmod(0o755)
    disks = []
    commands = ["mkdir -p /run/files /run/disk && mount -o ro /dev/vdb /run/files"]
    for letter, (name, maker) in zip("cd", MAKERS.items(), strict=True):
        disk = Path(folder) / f"{name}.img"
        with disk.open("wb") as file:
            file.truncate(8 * 2**30)
        subprocess.run([*maker, disk], check=True, stdout=subprocess.DEVNULL)
        disks.append(disk)
        commands.append(
            f"echo '{name}'; mount /dev/vd{letter} /run/disk && "
            f"/run/files/copies /run/disk {rounds} 2>&1 || echo FAILED; umount /run/disk"
        )
    result = vm.boot(image, "; ".join(commands), memory=2048, files=files, disks=disks, timeout=1800)
print(result.output)
sys.exit("FAILED" in result.output)
