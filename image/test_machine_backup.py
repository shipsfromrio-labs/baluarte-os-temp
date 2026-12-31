"""Copies the files of a machine to another disk, and makes another machine of them.

Usage: test_machine_backup.py <image> [<update> [<test> ...]]. <image> is the one of EDITION=machine, and is only read.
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
from test_machine_disk import GIB, WRONG, empty, expect, facts, holds, restart, start_of, stop, written  # noqa: E402

PLACE = "/run/baluarte/backup"
TROUBLE = "systemctl list-jobs --no-pager; journalctl -b -u 'baluarte-backup*' --no-pager; ps ax -o pid,stat,wchan:20,args | tail"
COPY = r"[\w-]+-[0-9a-f]{8}/\d{4}-\d\d-\d\dT\d{6}Z"


def listed(machine, *options):
    lines = machine.check(" ".join(["baluarte backup list", *options])).splitlines()
    if strange := [line for line in lines if not re.fullmatch(COPY, line)]:
        expect("the list has copies and nothing else", False, strange)
    return lines


def used(machine):
    """MiB on the disk for copies."""
    output = machine.check(f"baluarte backup open > /dev/null && df --output=used -B1M {PLACE} | tail -n 1; "
                           "baluarte backup close")  # fmt: skip
    return int(output)


def same(machine, copy, file):
    """Whether the copy has the file as it is here."""
    sums = machine.check(f"baluarte backup open > /dev/null; sha256sum < {PLACE}/{copy}{file}; sha256sum < {file}; "
                         "baluarte backup close")  # fmt: skip
    first, second = sums.splitlines()
    return first == second


def prepare(machine, disk="nvme0n1"):
    """Makes the disk one for copies, which also makes the first copy. Returns the key for other machines."""
    code, output = machine.run(f"baluarte backup prepare {disk} --erase {disk}", 600)
    key = re.search(r"^recovery-key=(\S+)$", output, re.MULTILINE)
    expect("the disk is prepared, and shows a key", code == 0 and bool(key), output)
    return key[1] if key else ""


def by_itself(machine, what):
    end = time.monotonic() + 120
    while not machine.check("find /var/lib/baluarte/backup/last -mmin -60") and time.monotonic() < end:
        time.sleep(1)
    expect(what, time.monotonic() < end, "" if time.monotonic() < end else machine.run(TROUBLE)[1])


def comes_back(image, folder):
    """Copies of one machine, a power cut in the middle of one, and another machine that becomes the first."""
    secret = random.Random().randbytes(32).hex()
    disk, copies = written(image, folder), empty(folder, 6 * GIB)
    with Machine([(disk, "virtio"), (copies, "nvme")]) as machine:
        machine.ready()
        code, output = machine.run("baluarte backup now")
        expect("without a disk for copies it says what to do", code == 1 and "backup prepare" in output, output)
        code, output = machine.run("baluarte backup prepare vda --erase vda")
        expect("the disk of the system is refused", code == 1 and "started from it" in output, output)
        code, output = machine.run("baluarte backup prepare nvme0n1 --erase sda")
        expect("another word erases nothing", code == 1 and "Nothing was changed" in output, output)
        machine.check("sync")
        expect("nothing was written so far", not start_of(copies).strip(b"\0"))
        # The second one never changes. Blocks of the first one are free later, and the system can write over them.
        machine.check(f"echo {secret} | tee /home/kept > /home/stays; echo nave > /etc/hostname; head -c 300M /dev/urandom > /srv/much; "
                      "echo mine > /srv/mine; chown 1234:4321 /srv/mine; chmod 640 /srv/mine; "
                      "setfattr -n user.note -v text /srv/mine 2> /dev/null; sync")  # fmt: skip
        key = prepare(machine)
        first = listed(machine)[-1]
        before = used(machine)
        machine.check("echo second > /home/kept")
        machine.check("baluarte backup now", 300)
        copied = listed(machine)
        expect("a second copy is there", len(copied) == 2 and copied[0] == first, copied)
        expect("only what changed went to the disk", (more := used(machine) - before) < 40, f"{more} MiB more")
        machine.check("baluarte backup open")
        said = [machine.check(f"cat {PLACE}/{name}/home/kept") for name in copied]
        expect("each copy has the file as it was", said == [secret, "second"], said)
        expect("nobody can change a copy", machine.run(f"touch {PLACE}/{first}/home/a")[0] != 0)
        expect("only root gets in", (mode := machine.check(f"stat -c %a {PLACE}/..  {PLACE}")).endswith("700"), mode)
        machine.check("baluarte backup close && test ! -e /dev/mapper/copies")

        machine.check("touch -d '2 days ago' /var/lib/baluarte/backup/last")
        expect("the next start is good", (state := restart(machine)) == "running", state)
        by_itself(machine, "a disk that was there from the start gets a copy by itself")
        expect("so there are three", len(three := listed(machine)) == 3, three)

        machine.check("head -c 900M /dev/urandom > /srv/more; sync")
        machine.check("systemd-run --quiet --unit=copy baluarte backup now")
        time.sleep(3)
        machine.cut()
    expect("the disk of the machine shows the text", holds(disk, secret))
    expect("the disk for copies hides it", not holds(copies, secret))
    late = ["-drive", f"if=none,id=late,format=raw,file={copies}"]
    with Machine([(disk, "virtio")], extra=late) as machine:
        expect("after a power cut it starts", (state := machine.ready()) == "running", state)
        machine.check("systemctl stop baluarte-backup.timer")
        machine.check("touch -d '2 days ago' /var/lib/baluarte/backup/last")
        machine.ask("device_add", driver="usb-storage", drive="late", id="late")
        by_itself(machine, "a disk that is plugged in gets one too")
        after = listed(machine)
        expect("the copies from before are there", after[:3] == three and len(after) in (4, 5), after)
        expect("with the same file in it", same(machine, after[-1], "/srv/more"))
        failed = machine.check("systemctl --failed --no-legend --plain")
        expect("nothing failed", not failed, failed)
        stop(machine)

    disk.unlink()
    disk = written(image, folder)
    with Machine([(disk, "virtio"), (copies, "nvme")]) as machine:
        expect("a new machine starts beside that disk", (state := machine.ready()) == "running", state)
        machine.check("echo other > /home/other")
        machine.check(f"echo {key[:-1]}x > /run/wrong; echo {key} > /run/key")
        code, output = machine.run("baluarte backup list --key /run/wrong")
        expect("another key opens nothing", code == 1 and "does not open" in output, output)
        found = listed(machine, "--key /run/key")
        expect("the key opens the copies on another machine", found == after, found)
        code, output = machine.run(f"baluarte backup restore {first}x --key /run/key")
        expect("a copy that is not there changes nothing", code == 1 and "no copy" in output, output)
        machine.check(f"baluarte backup restore {first} --key /run/key", 600)
        expect("until the restart nothing is different", machine.check("cat /home/other") == "other")
        expect("the restored machine starts", (state := restart(machine)) == "running", state)
        expect("its state is on the disk", (now := facts(machine))["where"] == "disk", now)
        said = machine.check("cat /home/kept; uname -n; stat -c %u:%g:%a /srv/mine; ls /home/other 2> /dev/null; true")
        expect("it is what the first one was", said.split() == [secret, "nave", "1234:4321:640"], said)
        machine.check("baluarte backup now", 600)
        expect("it goes on with copies, without the key", len(now := listed(machine)) == len(after) + 1, now)
        expect("there is something to forget", machine.run("baluarte backup forget")[0] == 0)
        expect("and nothing of the new one is gone", machine.check("cat /home/kept") == secret)
        expect("it starts once more", (state := restart(machine)) == "running", state)
        expect("the files are there", machine.check("cat /home/kept") == secret)


def full(image, folder):
    """When the disk for copies is full, the oldest one goes. A disk that takes not even one copy says so."""
    disk, copies = written(image, folder), empty(folder, 2 * GIB)
    with Machine([(disk, "virtio"), (copies, "nvme")]) as machine:
        machine.ready()
        machine.check("head -c 700M /dev/urandom > /srv/much; sync")
        prepare(machine)
        first = listed(machine)[-1]
        for number in range(2, 4):
            machine.check("head -c 700M /dev/urandom > /srv/much; sync")
            output = machine.check("baluarte backup now", 600)
            print(f"  copy {number}: {output.splitlines()}", flush=True)
        now = listed(machine)
        expect("the oldest copy made room", first not in now and now, now)
        expect("the newest is whole", same(machine, now[-1], "/srv/much"))
        machine.check("head -c 2500M /dev/urandom > /srv/much; sync")
        code, output = machine.run("baluarte backup now", 600)
        expect("what does not fit is said", code == 1 and "did not work" in output, output)
        expect("and a copy is still there", listed(machine), output)


TESTS = {test.__name__: test for test in (comes_back, full)}
if __name__ == "__main__":
    for wanted in sys.argv[3:] or TESTS:
        print(f"{wanted}: {TESTS[wanted].__doc__}", flush=True)
        with tempfile.TemporaryDirectory() as place:
            began = time.monotonic()
            TESTS[wanted](Path(sys.argv[1]).resolve(), Path(place))
            print(f"  {time.monotonic() - began:.0f} s", flush=True)
    print(f"{len(WRONG)} wrong", *WRONG, sep="\n  ")
    sys.exit(bool(WRONG))
