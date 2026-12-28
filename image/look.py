"""Scratch: a disk that takes no write at all, with a short name on it. Usage: look.py <image> <update>"""

import shutil
import sys
import tempfile
from pathlib import Path

from test_update import copy_disk, unfit, version
import vm

FIRST = """mkdir /run/update && mount -o ro /dev/vdb /run/update && systemctl start update.service
cd /efi/EFI/Linux && mv baluarte_{new}+3-0.efi cut.tmp && mv cut.tmp BALUAR~2.EFI; {more} cd /; ls /efi/EFI/Linux; sync
"""
THEN = """. /etc/os-release
echo "started $IMAGE_VERSION"
ls /efi/EFI/Linux
grep " /efi vfat" /proc/mounts | cut -c1-40
touch /efi/x || :
mkdir /run/update && mount -o ro /dev/vdb /run/update
systemctl start update.service && echo updated || journalctl --unit update.service --output cat | tail -n 4
sleep 100
echo "up for $(cut -d. -f1 /proc/uptime) s, status $(/usr/lib/systemd/systemd-bless-boot status), stub $(bootctl --print-stub-path)"
ls /efi/EFI/Linux
"""

image, update = map(Path, sys.argv[1:])
new = version(update)
writable = vm.written_disk


def refuses(disk, log):
    return [word.replace("node-name=file,", "node-name=file,read-only=on,").replace("node-name=disk,", "node-name=disk,read-only=on,")
            for word in writable(disk, log)]  # fmt: skip


for name, spoil, more in [
    ("beside the version that works", unfit, ""),
    ("alone", None, "rm baluarte_2*.efi;"),
]:
    print(f"== {name}", flush=True)
    with tempfile.TemporaryDirectory() as folder:
        disk, files = Path(folder) / "disk.raw", Path(folder) / "update"
        copy_disk(image, disk)
        shutil.copytree(update, files)
        if spoil:
            spoil(files)
        for command, nodes in [(FIRST.format(new=new, more=more), writable), (THEN, refuses)]:
            vm.written_disk = nodes
            try:
                result = vm.boot(disk, command, files=files, keep=True, timeout=300)
                print(result.state, result.output, sep="\n", flush=True)
            except vm.BootFailed as error:
                print("FAILED", error, flush=True)
