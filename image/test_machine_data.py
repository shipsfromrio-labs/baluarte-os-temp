"""Gives a machine another disk for its files, pulls it out, and takes it to another machine.

Usage: test_machine_data.py <image> [<update> [<test> ...]]. <image> is the one of EDITION=machine, and is only read.
No test here takes <update>. Every test starts from new disks.
"""

import random
import re
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from machine import Machine  # noqa: E402
from test_machine_disk import GIB, WRONG, empty, expect, holds, restart, start_of, stop, written  # noqa: E402

TROUBLE = "journalctl -b -u 'baluarte-disk*' --no-pager; ls -l /dev/mapper; findmnt; baluarte disk list"
# A box as `box create` leaves it, without its system: enough to ask what it would see.
BOX = """mkdir -p /var/lib/baluarte/box/den && cd /var/lib/baluarte/box/den && echo 9 > number && touch reach ports
echo /var/srv/data/work > shares"""


def comes(machine, what, command, seconds=40):
    """Waits until `command` ends well."""
    end = time.monotonic() + seconds
    while (code := machine.run(command)[0]) and time.monotonic() < end:
        time.sleep(1)
    expect(what, code == 0, "" if code == 0 else machine.run(TROUBLE)[1])


def well(machine, what):
    comes(machine, what, "test $(systemctl is-system-running) = running")


def add(machine, disk="nvme0n1", options=""):
    """Makes the disk /srv/data. Returns the key for other machines."""
    code, output = machine.run(f"baluarte disk add {disk} data --erase {disk} {options}", 300)
    key = re.search(r"^recovery-key=(\S+)$", output, re.MULTILINE)
    expect("the disk is added, and shows a key", code == 0 and bool(key), output)
    return key[1] if key else ""


def outlives(image, folder):
    """A disk that is there after a restart, missing at another, pulled out, plugged in, and moved to a new machine."""
    secret = random.Random().randbytes(32).hex()
    disk, data = written(image, folder), empty(folder, 3 * GIB)
    with Machine([(disk, "virtio"), (data, "nvme")]) as machine:
        machine.ready()
        listed = machine.check("baluarte disk list")
        expect("a disk that nobody uses is on the list", re.search(r"^- +nvme0n1 +3G.*not in use$", listed), listed)
        for words, answer in (
            ("vda data --erase vda", "started from it"),
            ("nvme0n1 data --erase sda", "Nothing was changed"),
            ("nvme0n1 ../data --erase nvme0n1", "small letters"),
            ("nvme0n1 data --erase nvme0n1 --for nobody-here", "nobody called"),
        ):
            code, output = machine.run(f"baluarte disk add {words}")
            expect(f"refused: {words}", code == 1 and answer in output, output)
        machine.check("mkdir /srv/full && touch /srv/full/file")
        code, output = machine.run("baluarte disk add nvme0n1 full --erase nvme0n1")
        expect("a folder with files is not hidden", code == 1 and "not empty" in output, output)
        machine.check("sync")
        expect("nothing was written so far", not start_of(data).strip(b"\0"))

        machine.check("echo ana:x:1000:1000::/home/ana:/bin/bash >> /etc/passwd; echo ana:x:1000: >> /etc/group")
        key = add(machine, options="--for ana")
        room = int(machine.check("df --output=size -BM /srv/data | tail -n 1").strip(" M"))
        expect("the folder has the room of the whole disk", room > 2900, f"{room} MiB")
        owner = machine.check("stat -c %U:%a /srv/data")
        expect("it belongs to who it is for, and nobody else gets in", owner == "ana:750", owner)
        part = machine.check("findmnt --noheadings --output FSROOT /srv/data; ls -A /srv/data")
        expect("whose part of the disk is not all of it", part == "/files", part)
        machine.check(f"echo {secret} > /srv/data/kept; mkdir /srv/data/work; chown -R 1000:1000 /srv/data; sync")
        code, output = machine.run("baluarte disk add nvme0n1 data --erase nvme0n1")
        expect("nothing takes the disk while it is in use", code == 1, output)
        machine.check(BOX)
        code, output = machine.run("/usr/lib/baluarte/commands/box mounts den")
        expect("a box can see a folder of the disk", code == 0, output)

        expect("the next start is good", (state := restart(machine)) == "running", state)
        kept = machine.check("cat /srv/data/kept")
        expect("the files are there again", kept == secret, kept)
        shown = machine.check("baluarte status")
        expect("the status has the room on it", re.search(r"^Disk .*data \d+% free", shown, re.MULTILINE), shown)
        machine.check("baluarte disk close data")
        time.sleep(3)
        code, output = machine.run("ls -d /srv/data /dev/mapper/disk-data")
        expect("a closed disk stays closed, and leaves no folder", "cannot access" in output and code, output)
        machine.check("baluarte disk open data")
        # Of the type exec: it is started once the program runs, and so once it is in the folder.
        machine.check("systemd-run --quiet --unit=user --service-type=exec --working-directory=/srv/data sleep 1000")
        code, output = machine.run("baluarte disk close data")
        expect("a disk that is in use stays", code == 1 and "still uses" in output, output)
        expect("with its files", (kept := machine.run("cat /srv/data/kept")[1]) == secret, kept)
        machine.check("systemctl stop user && sync")
        stop(machine)
    expect("the disk does not show the text", not holds(data, secret))

    late = ["-drive", f"if=none,id=late,format=raw,file={data}"]
    with Machine([(disk, "virtio")], extra=late) as machine:
        state = machine.ready()
        shown = machine.check("baluarte status")
        expect("a missing disk is said", state != "running" and "status baluarte-disks" in shown, f"{state}\n{shown}")
        expect("there is no empty folder in its place", machine.run("ls -d /srv/data")[0] != 0)
        code, output = machine.run("/usr/lib/baluarte/commands/box mounts den")
        expect("a box waits for it", code == 1 and "waits for the disk data" in output, output)
        machine.ask("device_add", driver="usb-storage", drive="late", id="late")
        comes(machine, "plugged in, it is there by itself", "mountpoint --quiet /srv/data")
        well(machine, "and the machine is well again")
        expect("a box goes on", machine.run("/usr/lib/baluarte/commands/box mounts den")[0] == 0)
        expect("with the same files", (kept := machine.check("cat /srv/data/kept")) == secret, kept)

        machine.check("sync")
        machine.ask("device_del", id="late")
        time.sleep(3)
        machine.ask("blockdev-add", **{"driver": "raw", "node-name": "again",
                                       "file": {"driver": "file", "filename": str(data)}})  # fmt: skip
        machine.ask("device_add", driver="usb-storage", drive="again", id="again")
        comes(
            machine, "pulled out while open and back, it works", f"grep {secret} /srv/data/kept && touch /srv/data/on"
        )
        well(machine, "and nothing failed")
        machine.check("rm -r /var/lib/baluarte/box/den")
        stop(machine)

    disk.unlink()
    disk = written(image, folder)
    with Machine([(disk, "virtio"), (data, "nvme")]) as machine:
        expect("a new machine starts beside it", (state := machine.ready()) == "running", state)
        code, output = machine.run("baluarte disk open data")
        expect("which does not know it", code == 1 and "has no disk data" in output, output)
        machine.check(f"echo {key[:-1]}x > /run/wrong; echo {key} > /run/key")
        code, output = machine.run("baluarte disk adopt data --key /run/wrong")
        expect("another key opens nothing", code == 1 and "does not open" in output, output)
        machine.check("baluarte disk adopt data --key /run/key")
        kept = machine.check("cat /srv/data/kept; stat -c %u /srv/data/kept")
        expect("with the key the files are there", kept.split() == [secret, "1000"], kept)
        expect("it starts again", (state := restart(machine)) == "running", state)
        expect("and still has them", (kept := machine.run("cat /srv/data/kept")[1]) == secret, kept)
        machine.check("baluarte disk remove data")
        listed = machine.check("baluarte disk list; ls /srv /var/lib/baluarte/disk")
        expect("removed, nothing is left of it here", "data" not in listed, listed)
        # The restart has emptied /run.
        machine.check(f"echo {key} > /run/key && baluarte disk adopt data --key /run/key")
        expect("and its files are as they were", (kept := machine.run("cat /srv/data/kept")[1]) == secret, kept)


def plug(machine, name, file):
    """Puts a disk on USB into the machine."""
    machine.ask("blockdev-add", **{"driver": "raw", "node-name": name,
                                   "file": {"driver": "file", "filename": str(file)}})  # fmt: skip
    machine.ask("device_add", driver="usb-storage", drive=name, id=name)


def whole(machine, what):
    comes(machine, what, "baluarte disk list | grep -q ', on both disks$'", 120)


def mirror(machine, disk):
    code, output = machine.run(f"baluarte disk mirror data {disk} --erase {disk}", 300)
    key = re.search(r"^recovery-key=(\S+)$", output, re.MULTILINE)
    expect(f"{disk} becomes half of a mirror, and shows a key", code == 0 and bool(key), output)
    # All that follows needs it, and would wait for hours.
    if code or not key:
        sys.exit(1)
    return key[1]


def halves(image, folder):
    """Two disks with the same files: one spoils, one is missing, one is pulled out, one is replaced, and they move."""
    disk = written(image, folder)
    one, two, three = (empty(folder / name, 3 * GIB) for name in ("one", "two", "three") if not (folder / name).mkdir())
    # Written before there is a mirror, while there is one half, and so on. Each must be there until the end.
    sums = "cd /srv/data && sha256sum --check --quiet sums"
    more = "cd /srv/data && head -c 40M /dev/urandom > {0} && sha256sum {0} >> sums && sync"

    def right(machine, what):
        code, output = machine.run(sums)
        expect(what, code == 0, output)

    with Machine([(disk, "virtio"), (one, "nvme"), (two, "nvme")]) as machine:
        machine.ready()
        add(machine, "nvme0n1")
        machine.check(more.format("before"))
        code, output = machine.run("baluarte disk mirror data nvme0n1 --erase nvme0n1")
        expect("a disk is no mirror of itself", code == 1 and "in use" in output, output)
        key = mirror(machine, "nvme1n1")
        machine.check(more.format("meanwhile"))
        whole(machine, "both disks get all the files")
        shown = machine.check("btrfs filesystem df /srv/data")
        expect("and nothing is on one alone", "single" not in shown.replace("GlobalReserve, single", ""), shown)
        code, output = machine.run("baluarte disk mirror data nvme1n1 --erase nvme1n1")
        expect("a third half is refused", code == 1 and "has a mirror already" in output, output)
        expect("the next start is good", (state := restart(machine)) == "running", state)
        whole(machine, "with both")
        shown = machine.check("baluarte status")
        expect("the status says it", re.search(r"^Disk .*data \d+% free on two disks$", shown, re.MULTILINE), shown)

        # Writes over one half, below the file system, as a bad disk would. The first 16 MiB are the head of the
        # encryption, and the next one says what file system it is. The files can be anywhere behind those.
        def spoil():
            machine.check("baluarte disk close data")
            machine.check("dd if=/dev/urandom of=/dev/nvme1n1p1 bs=1M seek=18 count=2800 status=none && sync")
            machine.check("baluarte disk open data")

        # Nobody reads the files before the look. One program reads them all from the same half, and what it finds bad
        # is mended at once, so that nothing would be left to find.
        spoil()
        code, output = machine.run("baluarte disk check", 300)
        expect("with one half spoiled, the monthly look mends it", code == 0, output)
        shown = machine.run("btrfs scrub status /srv/data")[1]
        expect("and there was something to mend", re.search(r"[Cc]orrected: +[1-9]", shown), shown)
        shown = machine.check("baluarte status")
        expect("the status says that a disk failed", "ONE OF ITS TWO DISKS FAILS" in shown, shown)
        shown = machine.check("baluarte disk list")
        expect("and the list which", "nvme1n1 gave errors" in shown, shown)
        spoil()
        right(machine, "spoiled again, every file reads right before any look")
        # One look for what the files did not touch, and one that finds nothing.
        machine.check("baluarte disk check && baluarte disk check", 300)
        machine.check("baluarte disk check", 300)
        whole(machine, "after a look without errors that is forgotten")
        right(machine, "and the files are right")
        stop(machine)

    with Machine([(disk, "virtio"), (one, "nvme")]) as machine:
        machine.ready()
        shown = machine.check("baluarte disk list")
        expect("with one disk missing the files are there", "ON ONE DISK OF TWO" in shown, shown)
        right(machine, "all of them")
        shown = machine.check("baluarte status")
        expect("and it is said", "ONE OF ITS TWO DISKS FAILS" in shown, shown)
        machine.check(more.format("alone"))
        stop(machine)

    with Machine([(disk, "virtio"), (two, "nvme")]) as machine:
        machine.ready()
        code, output = machine.run("baluarte disk open data")
        expect("the half that is behind does not open alone", code == 1 and "lacks the newest" in output, output)
        expect("and leaves no folder", machine.run("ls -d /srv/data")[0] != 0)
        stop(machine)

    with Machine([(disk, "virtio"), (one, "nvme")]) as machine:
        machine.ready()
        expect("open with one half", machine.run("mountpoint --quiet /srv/data")[0] == 0)
        plug(machine, "late", two)
        comes(machine, "the other half joins by itself", "baluarte disk list | grep -E 'still copying|on both disks'")
        whole(machine, "and gets what it missed")
        right(machine, "every file is right")
        well(machine, "and the machine is well")

        machine.check("systemd-run --quiet --unit=user --service-type=exec --working-directory=/srv/data sh -c "
                      "'while sleep 0.2; do date > now || exit 1; done'")  # fmt: skip
        machine.ask("device_del", id="late")
        time.sleep(3)
        machine.check(more.format("pulled"))
        expect("pulled out while open, programs go on", machine.run("systemctl is-active user")[0] == 0)
        right(machine, "with every file")
        shown = machine.check("baluarte status")
        expect("the status says it at once", "ONE OF ITS TWO DISKS FAILS" in shown, shown)
        code, output = machine.run("systemctl status baluarte-disks-pulled.service")
        expect("and what to do", "baluarte disk close data" in output, output)
        machine.check("systemctl stop user; baluarte disk close data; baluarte disk open data")
        plug(machine, "new", three)
        comes(machine, "another disk is there", "ls /dev/sd?")
        key = mirror(machine, machine.check("basename /dev/sd?"))
        whole(machine, "and takes the place of the one that is gone")
        right(machine, "with every file")
        well(machine, "and the machine is well again")
        stop(machine)

    disk.unlink()
    disk = written(image, folder)
    with Machine([(disk, "virtio"), (three, "nvme"), (one, "nvme")]) as machine:
        machine.ready()
        machine.check(f"echo {key} > /run/key && baluarte disk adopt data --key /run/key")
        whole(machine, "a new machine takes both with one key")
        right(machine, "and every file is right")
        expect("also after a restart", (state := restart(machine)) == "running", state)
        whole(machine, "with both disks")
        right(machine, "and every file")


TESTS = {test.__name__: test for test in (outlives, halves)}
if __name__ == "__main__":
    for wanted in sys.argv[3:] or TESTS:
        print(f"{wanted}: {TESTS[wanted].__doc__}", flush=True)
        with tempfile.TemporaryDirectory() as place:
            began = time.monotonic()
            TESTS[wanted](Path(sys.argv[1]).resolve(), Path(place))
            print(f"  {time.monotonic() - began:.0f} s", flush=True)
    print(f"{len(WRONG)} wrong", *WRONG, sep="\n  ")
    sys.exit(bool(WRONG))
