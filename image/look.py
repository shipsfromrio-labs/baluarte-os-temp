"""Scratch: what systemd-bless-boot says in each state, and what an update does then. Usage: look.py <image> <update>"""

import shutil
import sys
import tempfile
from pathlib import Path

from test_update import copy_disk, unfit_with_later, version
import vm

STATE = """say() {{ echo "$1: status=$(/usr/lib/systemd/systemd-bless-boot status 2>&1) stub=$(bootctl --print-stub-path)" /efi/EFI/Linux/*; }}
. /etc/os-release
ask() {{ if systemctl start update.service; then echo "$1: updated"; else echo "$1: refused"; journalctl --unit update.service --output cat | tail -n 4; fi; }}
stamp() {{ systemctl show --timestamp=us --property=Id,ExecMainStartTimestampMonotonic,ExecMainExitTimestampMonotonic systemd-bless-boot.service update.service; }}
offer() {{ mkdir -p /run/disk /run/update; mount -o ro /dev/vdb /run/disk; mount --bind /run/disk$1 /run/update; }}
"""
FIRST = STATE + """say "no counter, $IMAGE_VERSION"; offer ""; ask "no counter"; say "after the update"; {more}; sync; echo; """
APPROVED = STATE + """for i in $(seq 90); do [ "$(/usr/lib/systemd/systemd-bless-boot status)" != indeterminate ] && break; sleep 1; done
say "approved, $IMAGE_VERSION"; offer /later; ask approved; say "after the update"; """
SHORT = STATE + """say "short name, $IMAGE_VERSION"; ls /sys/firmware/efi/efivars | grep LoaderBootCount || echo "no counter in the firmware"
offer /later; ask "short name"; say "after the update"; """
EARLY = STATE + """say "early, $IMAGE_VERSION"; offer /later; ask early; say "after the update"; stamp; """


def main():
    image, update = map(Path, sys.argv[1:])
    new = version(update)
    wait = vm.WAIT
    rename = f"mv /efi/EFI/Linux/baluarte_{new}+3-0.efi '/efi/EFI/Linux/BALUAR~2.EFI'"
    for name, more, second, early in [
        ("approved", "true", APPROVED, False),
        ("short name", rename, SHORT, False),
        ("early", "true", EARLY, True),
    ]:
        print(f"== {name}", flush=True)
        with tempfile.TemporaryDirectory() as folder:
            disk, files = Path(folder) / "disk.raw", Path(folder) / "update"
            copy_disk(image, disk)
            shutil.copytree(update, files)
            unfit_with_later(files)
            # This time the version works: only the folder `later` was wanted.
            shutil.copy(next(update.glob("*.efi")), files)
            for command, soon in [(FIRST, False), (second, early)]:
                # Without the wait the command runs while the system still starts.
                vm.WAIT = "echo at once\n" if soon else wait
                try:
                    result = vm.boot(disk, command.format(more=more), files=files, keep=True, timeout=300)
                    print(result.state, result.output, sep="\n", flush=True)
                except vm.BootFailed as error:
                    print("FAILED", error, flush=True)
                vm.WAIT = wait


main()
