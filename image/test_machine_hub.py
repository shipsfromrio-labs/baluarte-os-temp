"""Fills the disk for copies again and again, and shows what the kernel says of it.

Usage: test_machine_hub.py <image> [<update>]
"""

import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from machine import Machine  # noqa: E402
from test_machine_backup import listed, prepare  # noqa: E402
from test_machine_disk import GIB, empty, stop, written  # noqa: E402

ROUNDS = 6


def heard(machine, mark, what):
    """What the kernel said of btrfs since the last time, but for what it says at every mount."""
    said = machine.check("journalctl -k -b --no-pager -o short-monotonic | grep -i -E 'btrfs|I/O error|nvme' || true").splitlines()
    new = [line for line in said[mark:] if not any(word in line for word in (
        "first mount", "using crc32c", "enabling", "using free", "last unmount", "checking UUID", "device fsid"))]
    print(f"    after {what}: {len(new)} lines" + "".join(f"\n      {line[:300]}" for line in new[-40:]), flush=True)
    return len(said)


def once(image, folder, number):
    bad = False
    disk, copies = written(image, folder), empty(folder, 2 * GIB)
    with Machine([(disk, "virtio"), (copies, "nvme")]) as machine:
        machine.ready()
        machine.check("head -c 700M /dev/urandom > /srv/much; sync")
        prepare(machine)
        mark = heard(machine, 0, "the first copy")
        for count in range(2, 4):
            machine.check("head -c 700M /dev/urandom > /srv/much; sync")
            output = machine.run("baluarte backup now", 600)
            print("   ", output, flush=True)
            mark = heard(machine, mark, f"copy {count}")
        machine.check("head -c 2500M /dev/urandom > /srv/much; sync")
        print("   ", machine.run("baluarte backup now", 600), flush=True)
        mark = heard(machine, mark, "the one that does not fit")
        print("   ", listed(machine), flush=True)
        stop(machine)
    with Machine([(disk, "virtio"), (copies, "nvme")]) as machine:
        machine.ready()
        machine.check("rm /srv/much")
        mark = heard(machine, 0, "the start")
        for count in range(6):
            code, output = machine.run("baluarte backup now", 600)
            print(f"    small {count}: {code} {output!r}", flush=True)
            if code:
                bad = True
                mark = heard(machine, mark, f"small {count}")
        stop(machine)
    print(f"round {number}: {'BAD' if bad else 'ok'}", flush=True)
    return bad


def main():
    if len(sys.argv) > 3:
        with tempfile.TemporaryDirectory() as folder:
            sys.exit(once(Path(sys.argv[1]), Path(folder), sys.argv[3]))
    bad = 0
    for number in range(0, ROUNDS, 2):
        pair = [subprocess.Popen([sys.executable, __file__, sys.argv[1], "-", str(number + more)],
                                 stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True) for more in range(2)]
        for process in pair:
            print(process.communicate()[0], flush=True)
            bad += process.returncode != 0
    print(f"{bad} of {ROUNDS} rounds went wrong")
    sys.exit(bool(bad))


if __name__ == "__main__":
    main()
