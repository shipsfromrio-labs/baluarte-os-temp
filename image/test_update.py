"""Updates a running system, with good and with broken versions. Usage: test_update.py <image> <update>

`update` is the folder that image/build.sh makes for another version. Every case starts from a new copy of the
image, updates it from the inside, lets it restart as often as it wants, and looks at which version is left.
"""

import mmap
import shutil
import subprocess
import sys
import tempfile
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


def version(update):
    return one(update, ".efi").stem.removeprefix("baluarte_")


def update_to(image, update, spoil=None):
    """Returns the versions the machine went through and its last list of boot entries."""
    with tempfile.TemporaryDirectory() as folder:
        disk, files = Path(folder) / "disk.raw", Path(folder) / "update"
        copy_disk(image, disk)
        shutil.copytree(update, files)
        if spoil:
            spoil(files)
        result = vm.boot(disk, GUEST.format(new=version(update)), files=files, keep=True, timeout=600)
        return result.state + "\n" + result.output


if __name__ == "__main__":
    image, update = sys.argv[1:]
    new = version(update)
    wrong = 0
    for name, spoil, stays in [("good", None, True), ("changed byte", changed_byte, False), ("unfit", unfit, False)]:
        output = update_to(image, update, spoil)
        last = output.strip().splitlines()[-1]
        right = last.startswith(new) == stays and (f"baluarte_{new}.efi" in last) == stays
        wrong += not right
        print(f"{'ok' if right else 'WRONG':<6}{name}: {last}", flush=True)
        if not right:
            print(output)
    sys.exit(wrong > 0)
