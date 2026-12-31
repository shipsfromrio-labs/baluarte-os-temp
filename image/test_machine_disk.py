"""Keeps, installs, encrypts and breaks the state of a machine.

Usage: test_machine_disk.py <image> [<update> [<test> ...]]. <image> is the one of EDITION=machine, and is only read.
No test here takes <update>. Every test starts from new disks. swtpm has to be installed.
"""

import base64
import mmap
import random
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from machine import Machine  # noqa: E402

GIB = 1 << 30
SECRET = "the-text-that-nobody-may-find"
ESP = bytes.fromhex("28732ac11ff8d211ba4b00a0c93ec93b")  # c12a7328-f81f-11d2-ba4b-00a0c93ec93b, as GPT writes it


def key(number):
    """A public key that nobody has the other half of."""
    parts = (b"ssh-ed25519", bytes([number]) * 32)
    return base64.b64encode(b"".join(len(part).to_bytes(4) + part for part in parts)).decode()


ANSWERS = f"""disk=/dev/nvme0n1
erase={{erase}}
encrypt={{encrypt}}
baluarte.user=ana
baluarte.password-hash=$6$salt${"x" * 86}
baluarte.ssh-keys=ssh-ed25519 {key(1)} ana@one
baluarte.ssh-keys=ssh-ed25519 {key(2)} ana@two
baluarte.hostname=nave
baluarte.keymap=br-abnt2
baluarte.timezone=America/Sao_Paulo
"""
MINE = """[Service]
Type=oneshot
ExecStart=/usr/bin/bash -c 'echo %m > /run/mine'
[Install]
WantedBy=multi-user.target
"""
WRONG = []


def expect(what, right, detail=""):
    print(f"  {'ok   ' if right else 'WRONG'} {what}" + ("" if right else f": {detail}"), flush=True)
    if not right:
        WRONG.append(what)


def facts(machine):
    """What /usr/lib/baluarte/state wrote down: a dictionary, with all warnings as one text."""
    found = {"warning": ""}
    for line in machine.check("cat /run/baluarte/state").splitlines():
        name, _, value = line.partition("=")
        found[name] = found["warning"] + value + "\n" if name == "warning" else value
    return found


def written(image, folder, size=8 * GIB):
    """The image on a bigger disk, as dd or a cloud leaves it: the second partition table is in the middle."""
    disk = folder / "written.raw"
    subprocess.run(["cp", "--sparse=always", "--reflink=auto", image, disk], check=True)
    if size:
        with disk.open("r+b") as file:
            file.truncate(size)
    return disk


def empty(folder, size=16 * GIB):
    disk = folder / "empty.raw"
    with disk.open("wb") as file:
        file.truncate(size)
    return disk


def restart(machine):
    machine.run("systemctl --no-block reboot")
    return machine.ready()


def stop(machine):
    machine.run("systemctl --no-block poweroff")
    machine.process.wait(120)


def holds(disk, text):
    """Whether the bytes of `text` are anywhere on `disk`."""
    with disk.open("rb") as file, mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as data:
        return data.find(text.encode()) >= 0


def start_of(disk):
    """The first MiB, where the partition table is."""
    with disk.open("rb") as file:
        return file.read(1 << 20)


def install(machine, encrypt="no", erase="nvme0n1"):
    answers = ANSWERS.format(encrypt=encrypt, erase=erase)
    return machine.run(f"cat > /run/answers <<'END'\n{answers}END\nbaluarte install /run/answers", 600)


def stays(image, folder):
    """The state, the identity, /etc and the journal outlive a restart, and the partition grows with the disk."""
    disk = written(image, folder)
    with Machine([(disk, "virtio")]) as machine:
        expect("the first boot is good", (state := machine.ready()) == "running", state)
        expect("the state is on the disk", (now := facts(machine))["where"] == "disk", now)
        last = int(machine.check("cat /sys/block/vda/size")) - 1
        table = machine.check(f"dd if=/dev/vda bs=512 skip={last} count=1 status=none | head -c 8")
        expect("the second partition table is at the end", table == "EFI PART", table)
        identity = machine.check("cat /etc/machine-id")
        for path in ("/home", "/root", "/srv"):
            machine.check(f"echo {SECRET} > {path}/kept")
        machine.check("printf 'nave\\n' > /etc/hostname")
        # A service that only this machine has. systemd has to find it although it read /etc before the disk was there.
        machine.check(f"cat > /etc/systemd/system/mine.service <<'END'\n{MINE}END\n"
                      "systemctl daemon-reload && systemctl enable mine")  # fmt: skip
        # And one of the system that somebody turns off.
        machine.check("systemctl mask witness.service")
        expect("the second boot is good", (state := restart(machine)) == "running", state)
        expect("the identity stays", (now := machine.check("cat /etc/machine-id")) == identity, f"{identity} {now}")
        expect("files stay", machine.check("cat /home/kept /root/kept /srv/kept").split() == [SECRET] * 3)
        expect("the name is there", (name := machine.check("uname -n")) == "nave", name)
        output = machine.run("cat /run/mine")[1]
        expect("a service of this machine starts, and systemd has the same identity", output == identity, output)
        expect("a service that is off stays off", machine.run("systemctl is-active witness")[1] == "inactive")
        boots = machine.check("journalctl --list-boots")
        expect("the journal has both boots", re.search(r"^ *-1 ", boots, re.MULTILINE), boots)
        expect("no block is damaged", "no errors found" in machine.check("btrfs scrub start -B /var", 300))
        before = int(machine.check("df --output=size -B1 /var | tail -1"))
        stop(machine)
    with disk.open("r+b") as file:
        file.truncate(12 * GIB)
    with Machine([(disk, "virtio")]) as machine:
        expect("a boot on a bigger disk is good", (state := machine.ready()) == "running", state)
        after = int(machine.check("df --output=size -B1 /var | tail -1"))
        expect("the state grew by 4 GiB", abs(after - before - 4 * GIB) < 4 << 20, after - before)


def installs(image, folder):
    """From a stick to an empty disk, which then starts alone."""
    stick, disk = written(image, folder), empty(folder)
    with Machine([(stick, "usb"), (disk, "nvme")]) as machine:
        expect("the stick starts", (state := machine.ready()) == "running", state)
        code, output = install(machine, erase="nvme0n2")
        expect("another word erases nothing", code == 1 and "Nothing was changed" in output, output)
        code, output = machine.run("printf 'disk=sda\\nerase=sda\\n' > /run/a; baluarte install /run/a")
        expect("the disk it started from is refused", code == 1 and "started from it" in output, output)
        machine.check("sync")
        expect("nothing was written so far", not start_of(disk).strip(b"\0"))
        code, output = install(machine)
        expect("the installation ends well", code == 0, output)
        entries = machine.check("cat /sys/firmware/efi/efivars/Boot0* | tr -d '\\0' | tr -c '[:print:]' ' '")
        expect("the firmware has an entry", "Baluarte OS" in entries, entries)
        identity = machine.check("cat /etc/machine-id")
        stop(machine)
    stick.unlink()
    with Machine([(disk, "nvme")]) as machine:
        expect("the disk starts alone", (state := machine.ready()) == "running", state)
        expect("its state is on the disk", (now := facts(machine))["where"] == "disk", now)
        expect("it is another machine", machine.check("cat /etc/machine-id") != identity)
        # Without the subject that makes the person, the answers are still where the installer left them.
        person = machine.run("getent passwd ana || cat /var/lib/baluarte/setup/baluarte.user")[1]
        expect("the person is there", person.startswith("ana"), person)
        keys = machine.run("cat /home/ana/.ssh/authorized_keys /var/lib/baluarte/setup/baluarte.ssh-keys")[1]
        expect("both keys are there", key(1) in keys and key(2) in keys, keys)
        slots = machine.check("lsblk --noheadings --output PARTLABEL /dev/nvme0n1").split()
        expect("the other slot is free", slots.count("_empty") == 2, slots)
        machine.check(f"echo {SECRET} > /home/kept")
        restart(machine)
        expect("files stay", machine.check("cat /home/kept") == SECRET)


def interrupted(image, folder):
    """The power goes at some moment of an installation. The disk then either does not start or is complete."""
    for wait in (1, 3, 6):
        stick, disk = written(image, folder), empty(folder)
        with Machine([(stick, "usb"), (disk, "nvme")]) as machine:
            machine.ready()
            machine.check(f"cat > /run/answers <<'END'\n{ANSWERS.format(encrypt='no', erase='nvme0n1')}END\n"
                          "systemd-run --quiet --unit=install baluarte install /run/answers")  # fmt: skip
            time.sleep(wait)
            machine.cut()
        if ESP not in start_of(disk):
            expect(f"cut after {wait} s: nothing to start", True)
            continue
        with Machine([(disk, "nvme")]) as machine:
            state, now = machine.ready(), facts(machine)
            whole = (state, now["where"]) == ("running", "disk")
            expect(f"cut after {wait} s: it starts, and is whole", whole, f"{state} {now}")


def cuts(image, folder):
    """The power goes while the first boot makes the state, and while programs write to it."""
    chance = random.Random(0)
    for number in range(4):
        disk = written(image, folder)
        with Machine([(disk, "virtio")], shell=False) as machine:
            time.sleep(chance.uniform(2, 12))
            machine.cut()
        with Machine([(disk, "virtio")]) as machine:
            state, now = machine.ready(), facts(machine)
            expect(f"cut {number} of a first boot", (state, now["where"]) == ("running", "disk"), f"{state} {now}")
    disk = written(image, folder)
    count = 0
    for number in range(6):
        with Machine([(disk, "virtio")]) as machine:
            state, now = machine.ready(), facts(machine)
            expect(f"boot {number}, after a cut", (state, now["where"]) == ("running", "disk"), f"{state} {now}")
            kept = machine.run("cat /var/home/kept-* 2> /dev/null | wc -l")[1]
            expect("every line that was synced is there", int(kept) >= count, f"{kept} of {count}")
            expect("no block is damaged", "no errors found" in machine.check("btrfs scrub start -B /var", 300))
            machine.check("systemd-run --quiet bash -c 'while :; do head -c 5M /dev/urandom > /home/$((RANDOM % 50)); "
                          "touch /etc/mine-$((RANDOM % 50)); done'")  # fmt: skip
            time.sleep(chance.uniform(0.5, 4))
            machine.check(f"echo line > /var/home/kept-{number}; sync /var/home/kept-{number}")
            count += 1
            time.sleep(chance.uniform(0, 2))
            machine.cut()


def sealed(image, folder):
    """With a TPM the disk alone says nothing. Without one it does, or this test would prove nothing."""
    for chip in (None, folder / "tpm"):
        disk = written(image, folder)
        with Machine([(disk, "virtio")], tpm=chip) as machine:
            machine.ready()
            now = facts(machine)
            expect(f"encryption is {now['encryption']}", now["encryption"] == ("tpm2" if chip else "none"), now)
            # Compressed, the text would not be found either way.
            machine.check(f"mkdir /home/plain && btrfs property set /home/plain compression none && "
                          f"for i in $(seq 1000); do echo {SECRET}; done > /home/plain/kept && sync")  # fmt: skip
            state, failed = restart(machine), machine.run("systemctl --failed --no-legend --plain")[1]
            expect("no service fails", state == "running", f"{state} {failed}")
            expect("it opens by itself", machine.run("cat /home/plain/kept")[0] == 0)
            stop(machine)
        expect("the disk " + ("hides" if chip else "shows") + " the text", holds(disk, SECRET) != bool(chip))


def recovers(image, folder):
    """An encrypted disk in a machine with another TPM opens with the key that was shown, and no other."""
    stick, disk = written(image, folder), empty(folder)
    with Machine([(stick, "usb"), (disk, "nvme")], tpm=folder / "tpm") as machine:
        machine.ready()
        code, output = install(machine, encrypt="tpm2")
        key = re.search(r"^recovery-key=(\S+)$", output, re.MULTILINE)
        expect("the installation shows a key", code == 0 and bool(key), output)
        stop(machine)
    with Machine([(disk, "nvme")], tpm=folder / "tpm") as machine:
        state, now = machine.ready(), facts(machine)
        right = (state, now["encryption"], now["recovery"]) == ("running", "tpm2", "yes")
        expect("the TPM opens the disk", right, f"{state} {now}")
        machine.check(f"echo {SECRET} > /home/kept")
        stop(machine)
    question = r"(?i)(passphrase|recovery key|password).*:"
    # What asks starts at the same time as much else, and once waited for something that waited for the disk.
    for turn in range(1, 6):
        with Machine([(disk, "nvme")], tpm=folder / "other") as machine:
            machine.console.wait(question, 180)
            expect(f"start {turn} in another machine asks for the key", True)
    with Machine([(disk, "nvme")], tpm=folder / "other") as machine:
        for answer in ("wrong", key[1]):
            machine.console.wait(question, 180)
            machine.console.send(answer + "\r")
        machine.ready()
        expect("the key opens the disk in another machine", machine.run("cat /home/kept")[1] == SECRET)
        code, output = machine.run("baluarte recovery-key < /dev/null")
        expect("without the TPM and the key there is no new key", code != 0, output)
        before = machine.check("systemctl list-dependencies --all --plain --after systemd-ask-password-console.service")
        expect("the question waits for nothing that waits for the disk", "state-ready" not in before, before)


def full(image, folder):
    """A full disk still starts, and can be emptied."""
    disk = written(image, folder, 4 * GIB)
    with Machine([(disk, "virtio")]) as machine:
        machine.ready()
        machine.run("head -c 8G /dev/urandom > /home/much; for i in $(seq 2000); do echo x > /home/$i; done; sync", 600)
        left = int(machine.check("df --output=avail -B1M /var | tail -1"))
        expect("the disk is full", left < 32, f"{left} MiB left")
        restart(machine)
        expect("it starts with its state", (now := facts(machine))["where"] == "disk", now)
        machine.check("rm /home/much && sync")
        expect("with room it is good again", (state := restart(machine)) == "running", state)


def without(image, folder):
    """No room for the state, and a state that is broken: the machine starts both times, and says what is wrong."""
    disk = written(image, folder, 0)
    with Machine([(disk, "virtio")]) as machine:
        state, now = machine.ready(), facts(machine)
        right = state == "running" and now["where"] == "memory" and "no room" in now["warning"]
        expect("a disk without room", right, f"{state} {now}")
        expect("/etc and /home take changes", machine.run("touch /etc/a /home/a /root/a")[0] == 0)
    disk = written(image, folder)
    with Machine([(disk, "virtio")]) as machine:
        machine.ready()
        part = machine.check("source=$(findmnt --noheadings --nofsroot --output SOURCE /var); echo ${source##*/}")
        start = int(machine.check(f"cat /sys/class/block/{part}/start")) * 512
        stop(machine)
    with disk.open("r+b") as file:
        file.seek(start)
        file.write(bytes(80 << 20))
    with Machine([(disk, "virtio")]) as machine:
        state, now = machine.ready(), facts(machine)
        expect("a broken state", (state, now["where"]) == ("degraded", "memory"), f"{state} {now}")
        issue = machine.check("cat /run/issue.d/10-state.issue")
        expect("whoever comes to the console reads it", "in memory" in issue, issue)
        kinds = machine.check("lsblk --noheadings --output PARTLABEL /dev/vda").split()
        expect("nothing took the place of the broken state", kinds.count("baluarte-state") == 1, kinds)


TESTS = {test.__name__: test for test in (stays, installs, interrupted, cuts, sealed, recovers, full, without)}
if __name__ == "__main__":
    for wanted in sys.argv[3:] or TESTS:
        print(f"{wanted}: {TESTS[wanted].__doc__}", flush=True)
        with tempfile.TemporaryDirectory() as place:
            began = time.monotonic()
            TESTS[wanted](Path(sys.argv[1]).resolve(), Path(place))
            print(f"  {time.monotonic() - began:.0f} s", flush=True)
    print(f"{len(WRONG)} wrong", *WRONG, sep="\n  ")
    sys.exit(bool(WRONG))
