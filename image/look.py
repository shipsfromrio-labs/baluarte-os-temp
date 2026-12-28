"""Scratch: which version starts after a cut, without and with the pattern in loader.conf. Usage: look.py <image> <update>"""

import mmap
import sys
from pathlib import Path

from test_update import CUT, GUEST, LOOK, changed_byte, copy_disk, unfit, update_to
import vm

STAY = """. /etc/os-release
echo "started $IMAGE_VERSION"
[ "{writable}" ] || mount -o remount,ro /efi
grep " /efi vfat" /proc/mounts | cut -c1-60
systemctl start update.service && echo updated || echo "refused: $(journalctl --unit update.service --output cat | tail -n 3)"
sleep 90
echo "up for $(cut -d. -f1 /proc/uptime) s, status $(/usr/lib/systemd/systemd-bless-boot status), stub $(bootctl --print-stub-path)"
""" + LOOK
ALONE = CUT.replace("  sync &&", "  rm baluarte_2*.efi; sync &&")
assert ALONE != CUT
# The same version again is no update, so this only shows that the service gets as far as systemd-sysupdate.
WRITABLE = STAY.replace("{writable}", "yes")
READ_ONLY = STAY.replace("{writable}", "")


def main():
    image, update, before = map(Path, sys.argv[1:])
    copy_disk(image, before)
    pattern = b"preferred baluarte_*"
    with before.open("r+b") as file, mmap.mmap(file.fileno(), 0) as data:
        at = data.find(pattern)
        assert at >= 0 and data.find(pattern, at + 1) < 0
        data[at] = ord("#")
    boot = vm.boot
    vm.boot = lambda *args, **more: boot(*args, **{**more, "timeout": 240})
    cases = [
        ("before", "good", None, CUT + LOOK),
        ("before", "unfit", unfit, CUT + LOOK),
        ("before", "unfit, and then an update", unfit, CUT + GUEST),
        ("before", "changed byte", changed_byte, CUT + LOOK),
        ("after", "good", None, CUT + LOOK),
        ("after", "unfit", unfit, CUT + LOOK),
        ("after", "changed byte", changed_byte, CUT + LOOK),
        ("after", "boot partition read-only", unfit, CUT + READ_ONLY),
        ("after", "nothing else to start", None, ALONE + WRITABLE),
        ("after", "nothing else to start, read-only", None, ALONE + READ_ONLY),
    ]
    for disk, name, spoil, guest in cases:
        print(f"== {disk}: {name}", flush=True)
        try:
            print(update_to(before if disk == "before" else image, update, spoil, guest), flush=True)
        except vm.BootFailed as error:
            print("FAILED", error, flush=True)


main()
