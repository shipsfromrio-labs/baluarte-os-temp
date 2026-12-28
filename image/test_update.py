"""Updates a running system, with good and with broken versions. Usage: test_update.py <image> <update>

`update` is the folder that image/build.sh makes for another version. Every case starts from a new copy of the
image, updates it from the inside, lets it restart as often as it wants, and looks at which version is left.
"""

import mmap
import shutil
import subprocess
import sys
import tempfile
import uuid
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "bench"))
import vm  # noqa: E402

# On the old version: update once and restart. Afterwards: say where the machine ended up, if the new version can look
# for the next one. A version on trial loses the counter in its name when it is kept, and restarts after a minute when
# it is not. An empty list means that the machine is already on its way down.
GUEST = """. /etc/os-release
now() {{ echo "$IMAGE_VERSION: "$(find /efi/EFI/Linux -name "baluarte_*.efi" -not -empty -printf "%f\\n" | sort); }}
now
mkdir /run/update && mount -o ro /dev/vdb /run/update
case $(now) in
  *{new}*)
    for i in $(seq 90); do
      case $(now) in "{new}: "*+* | *": ") sleep 1 ;; *) break ;; esac
    done
    if [ "$IMAGE_VERSION" != {new} ] || systemctl start update.service; then now
    else journalctl --unit update.service --output cat; fi ;;
  *) systemctl start update.service && systemctl reboot && sleep 60
     journalctl --unit update.service --output cat ;;
esac
"""

# On a version that is still on trial: ask for the next one, which `later` holds. The version that works must survive
# that, or there is nothing to go back to. Its entry is the only one without a counter.
IMPATIENT = """. /etc/os-release
if [ "$IMAGE_VERSION" = {new} ]; then
  mkdir /run/disk /run/update && mount -o ro /dev/vdb /run/disk && mount --bind /run/disk/later /run/update
  systemctl start update.service || journalctl --unit update.service --output cat
  umount /run/update /run/disk && rmdir /run/update
fi
kept=
for entry in /efi/EFI/Linux/baluarte_*.efi; do case $entry in *+*) ;; *) kept=$entry ;; esac; done
if [ -z "$kept" ]; then echo "$IMAGE_VERSION: only" /efi/EFI/Linux/*
else
""" + GUEST + """fi
"""

# On the old version: update, and leave the new version as a power cut can leave it, with its short name only. The boot
# loader sees no counter in that name. LOOK then says which version started, and GUEST updates once more.
CUT = """if [ ! -e /efi/cut ]; then
  mkdir /run/update && mount -o ro /dev/vdb /run/update && systemctl start update.service
  touch /efi/cut && cd /efi/EFI/Linux && mv baluarte_{new}+3-0.efi cut.tmp && mv cut.tmp BALUAR~2.EFI
  sync && systemctl reboot && sleep 60
fi
"""
LOOK = """. /etc/os-release
echo "$IMAGE_VERSION:" $(ls /efi/EFI/Linux)
"""


def copy_disk(image, disk):
    # Mostly holes: written out they would take eight times the space.
    subprocess.run(["cp", "--sparse=always", "--reflink=auto", image, disk], check=True)


def one(folder, ending):
    (path,) = Path(folder).glob(f"*{ending}")
    return path


def edit(path, old, new):
    assert len(old) == len(new)
    with path.open("r+b") as file, mmap.mmap(file.fileno(), 0) as data:
        at = data.find(old)
        assert at >= 0, f"{old} is not in {path}"
        data[at : at + len(old)] = new


def changed_byte(update):
    # The first block, which holds the superblock, is the one block that every boot surely reads.
    edit(one(update, ".root.raw"), b"\xe2\xe1\xf5\xe0", b"\xe2\xe1\xf5\xe1")


def unfit(update):
    # Boots like the real thing, but without the service that this system exists for.
    edit(one(update, ".efi"), b"systemd.show_status=error", b"systemd.mask=cell.service")


def unfit_with_later(update):
    unfit(update)
    # The same files under other names are enough for systemd-sysupdate, which knows a version by the name.
    names = {".efi": "", ".root.raw": f"_{uuid.uuid4()}", ".verity.raw": f"_{uuid.uuid4()}"}
    later = update / "later"
    later.mkdir()
    for ending, partition in names.items():
        shutil.copy(one(update, ending), later / f"baluarte_{version(update)}9{partition}{ending}")


def version(update):
    return one(update, ".efi").stem.removeprefix("baluarte_")


def update_to(image, update, spoil=None, guest=GUEST):
    """Returns the versions the machine went through and its last list of boot entries."""
    with tempfile.TemporaryDirectory() as folder:
        disk, files = Path(folder) / "disk.raw", Path(folder) / "update"
        copy_disk(image, disk)
        shutil.copytree(update, files)
        if spoil:
            spoil(files)
        result = vm.boot(disk, guest.format(new=version(update)), files=files, keep=True, timeout=600)
        return result.state + "\n" + result.output


if __name__ == "__main__":
    image, update = sys.argv[1:]
    new = version(update)
    wrong = 0
    for name, spoil, stays, guest in [
        ("good", None, True, GUEST),
        ("changed byte", changed_byte, False, GUEST),
        ("unfit", unfit, False, GUEST),
        ("update during a trial", unfit_with_later, False, IMPATIENT),
        ("short name", None, True, CUT + GUEST),
        ("short name, unfit", unfit, False, CUT + LOOK),
    ]:
        output = update_to(image, update, spoil, guest)
        last = output.strip().splitlines()[-1]
        right = last.startswith(new) == stays and (f"baluarte_{new}.efi" in last) == stays
        wrong += not right
        print(f"{'ok' if right else 'WRONG':<6}{name}: {last}", flush=True)
        if not right:
            print(output)
    sys.exit(wrong > 0)
