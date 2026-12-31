"""Secure Boot off after a start with other firmware: what the TPM said when the disk asks for the key."""

import re
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from machine import Machine  # noqa: E402
from test_machine_disk import empty, install, stop, written  # noqa: E402
from test_machine_secureboot import ON, settings  # noqa: E402
from vm import BootFailed  # noqa: E402

PART = "$(blkid --match-token PARTLABEL=baluarte-state --output device)"
# What holds the key, and nothing of the key.
TOKENS = (
    f"dd if={PART} bs=4096 skip=1 count=3 status=none | tr -d '\\0' | "
    "grep -o -E '\"(type|keyslots|tpm2-pcrs|tpm2-pcr-bank|tpm2-policy-hash|tpm2-primary-alg)\":[^,]*' | tr '\\n' ' '"
)
IMAGE = Path(sys.argv[1]).resolve()


TPM = "journalctl -b --no-pager -o short-monotonic | grep -i -E 'tpm|cryptsetup|luks|pcr' | tail -n 40"


def show(machine, name):
    print(name, "|", machine.check(TOKENS), flush=True)


with tempfile.TemporaryDirectory(dir=IMAGE.parent) as temp:
    folder = Path(temp)
    stick, disk, tpm, mine = written(IMAGE, folder), empty(folder), folder / "tpm", settings(folder, "mine.fd")
    with Machine([(stick, "usb"), (disk, "nvme")], tpm=tpm, firmware=mine) as machine:
        machine.ready()
        code, output = install(machine, encrypt="tpm2")
        key = re.search(r"^recovery-key=(\S+)$", output, re.MULTILINE)[1]
        stop(machine)
    with Machine([(disk, "nvme")], tpm=tpm, firmware=mine) as machine:
        print(machine.ready(), machine.run("baluarte secure-boot on"), flush=True)
        machine.run("systemctl --no-block reboot")
        print(machine.ready(), flush=True)
        time.sleep(5)
        show(machine, "bound")
        stop(machine)
    for other in (False, True):
        if other:
            with Machine([(disk, "nvme")], tpm=tpm, firmware=settings(folder, "open.fd")) as machine:
                machine.console.wait(r"(?i)(passphrase|recovery key|password).*:", 180)
                print("other firmware asks", flush=True)
        with Machine([(disk, "nvme")], tpm=tpm, firmware=mine) as machine:
            print("other firmware before:", other, machine.ready(), flush=True)
            show(machine, "before")
            print(machine.run("baluarte secure-boot off"), flush=True)
            show(machine, "after off")
            print(machine.check(TPM), flush=True)
            machine.run("systemctl --no-block reboot")
            try:
                machine.ready(60)
                print("OPENED", flush=True)
            except BootFailed:
                print("ASKED", flush=True)
                machine.console.send(key + "\n")
                machine.ready()
            print(machine.check(TPM), flush=True)
            time.sleep(5)
            show(machine, "next")
            print(machine.run("cat /var/lib/baluarte/secure-boot/restart; baluarte secure-boot on"), flush=True)
            machine.run("systemctl --no-block reboot")
            try:
                machine.ready(60)
            except BootFailed:
                print("ASKED again", flush=True)
                machine.console.send(key + "\n")
                machine.ready()
            time.sleep(5)
            stop(machine)
