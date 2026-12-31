"""Gives the key of a machine to its firmware, and tries to start what the machine did not sign.

Usage: test_machine_secureboot.py <image> [<update>]. Needs swtpm, and virt-fw-vars from python3-virt-firmware.
"""

import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_machine_release as releases  # noqa: E402
import test_signed  # noqa: E402
from machine import Machine  # noqa: E402
from test_machine_disk import SECRET, WRONG, empty, expect, facts, install, restart, stop, written  # noqa: E402
from test_signed import FIRMWARE, OWNER  # noqa: E402
from vm import BootFailed  # noqa: E402

ON = "od -An -tu1 -j4 /sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c"
SLOTS = "systemd-cryptenroll $(blkid --match-token PARTLABEL=baluarte-state --output device)"
CODE, EMPTY = next(pair for pair in FIRMWARE if Path(pair[0]).exists())


def settings(folder, name, *words):
    """The settings of a firmware: as it comes, or with what `words` tell virt-fw-vars to put there."""
    path = folder / name
    shutil.copy(EMPTY, path)
    if words:
        command = ["virt-fw-vars", "--input", EMPTY, "--output", path, *words]
        subprocess.run(command, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return CODE, path


def stranger(folder):
    """A certificate that is not of the machine."""
    path = folder / "stranger.pem"
    command = ["openssl", "req", "-new", "-x509", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=A stranger/"]
    subprocess.run([*command, "-keyout", "/dev/null", "-out", path], check=True, stderr=subprocess.DEVNULL)
    return path


def refused(disk, pair, what, tpm=None):
    """Whether this firmware does not start this disk, and says that it is for the signature."""
    try:
        with Machine([(disk, "nvme")], firmware=pair, tpm=tpm) as machine:
            machine.console.wait(r"(?i)access denied|security violation|security policy", 60)
            expect(what, True)
    except BootFailed as error:
        expect(what, False, error)


def owned(image, update, folder):
    """From a stick to an encrypted disk whose firmware starts nothing else, through an update and back."""
    stick, disk, tpm, mine = written(image, folder), empty(folder), folder / "tpm", settings(folder, "mine.fd")
    with Machine([(stick, "usb"), (disk, "nvme")], tpm=tpm, firmware=mine) as machine:
        machine.ready()
        code, output = install(machine, encrypt="tpm2")
        expect("the installation ends well", code == 0, output)
        stop(machine)

    site, signer = published(image, update, folder)
    server = releases.Server(site.folder)
    with Machine([(disk, "nvme")], tpm=tpm, firmware=mine, network=True, memory=4096) as machine:
        expect("the first start is good", (state := machine.ready()) == "running", state)
        said = machine.check("baluarte secure-boot")
        expect("it is off, and the firmware takes a key", "takes a key" in said, said)
        machine.check(f"echo {SECRET} > /home/kept")
        code, said = machine.run("baluarte secure-boot on")
        expect("the firmware takes the key", code == 0 and "Restart" in said, said)
        said = machine.check("baluarte secure-boot")
        expect("and it waits for a restart", "comes with a restart" in said, said)
        expect(
            "nobody else can read the key", machine.check("stat --format=%a%u /var/lib/baluarte/secure-boot") == "7000"
        )
        state = restart(machine)
        expect("it starts, and the TPM opens the disk", state == "running", state)
        expect("Secure Boot is on", (now := machine.check(ON).strip()) == "1", now)
        said = machine.check("baluarte secure-boot")
        expect("with this key alone", "only what it signed itself" in said and "comes with" not in said, said)
        said = machine.check("baluarte status")
        expect("the status says so", re.search(r"^Secure Boot +on$", said, re.MULTILINE), said)
        expect("one key is in the TPM", (slots := machine.check(SLOTS)).count("tpm2") == 1, slots)
        expect("the state is there", facts(machine)["where"] == "disk" and machine.check("cat /home/kept") == SECRET)
        expect("a second time changes nothing", "on already" in machine.check("baluarte secure-boot on"))
        state = restart(machine)
        expect("bound to Secure Boot, it opens again", state == "running", state)

        machine.check(releases.SETUP.format(signer=signer, port=server.server_address[1]))
        code, said = machine.run("baluarte update", 300)
        expect("an update goes in", code == 0, said)
        state, running = restart(machine), machine.check(releases.RUNNING)
        expect("it starts, signed here", state == "running" and site.version in running, f"{state} {running}")
        expect("with Secure Boot still on", machine.check(ON).strip() == "1")
        for _ in range(90):
            if machine.run(f"test -e /efi/EFI/Linux/baluarte_{site.version}.efi")[0] == 0:
                break
            time.sleep(1)
        said = machine.check("baluarte rollback")
        state, running = restart(machine), machine.check(releases.RUNNING)
        expect("the way back starts too", state == "running" and site.version not in running, f"{said} {running}")
        stop(machine)
    server.shutdown()

    other = folder / "other.raw"
    test_signed.BOOT_PARTITION = 261 << 20  # That of an installed disk is bigger.
    test_signed.change(disk, other, b"LoaderInfo: systemd-boot", b"LoaderInfo: systemd-boop")
    refused(other, mine, "another boot loader does not start")
    other.unlink()
    refused(stick, mine, "another system does not start")
    # What Secure Boot is for: whoever turns it off can start what they want, and the TPM keeps the key of the disk.
    with Machine([(disk, "nvme")], tpm=tpm, firmware=settings(folder, "open.fd")) as machine:
        machine.console.wait(r"(?i)(passphrase|recovery key|password).*:", 180)
        expect("without Secure Boot the TPM does not open the disk", True)

    with Machine([(disk, "nvme")], tpm=tpm, firmware=mine) as machine:
        machine.ready()
        code, said = machine.run("baluarte secure-boot off")
        expect("the firmware lets go of the key", code == 0 and "Restart" in said, said)
        state = restart(machine)
        expect("it starts, and the TPM opens the disk", state == "running", state)
        expect("Secure Boot is off", (now := machine.check(ON).strip()) == "0", now)
        expect("the state is there", machine.check("cat /home/kept") == SECRET)
        code, said = machine.run("baluarte secure-boot on")
        expect("and it takes it again", code == 0, said)
        expect("which starts", (state := restart(machine)) == "running", state)
        expect("with Secure Boot on", machine.check(ON).strip() == "1")
        expect("nothing failed", not (failed := machine.check("systemctl --failed --no-legend --plain")), failed)


def published(image, update, folder):
    """A release of the next version, as test_machine_release.py makes it."""
    place = folder / "release"
    place.mkdir()
    if update is None:
        update = place / "next"
        releases.next_version(image.parent / "update", update)
    # The key is elsewhere: image/release.sh takes none from the folder of the project.
    with tempfile.TemporaryDirectory() as safe:
        key, signers = Path(safe, "key"), Path(safe, "who")
        signer = f'baluarte namespaces="baluarte-release" {releases.new_key(key)}'
        signers.write_text(signer + "\n")
        site = releases.Site(place / "site", releases.release(image, Path(update), place, key, signers), key)
        site.restore()
    return site, signer


def belongs(image, update, folder):
    """Firmware with an owner takes no key, and what it trusted before stays only when a card may need it."""
    disk, certificate = written(image, folder), stranger(folder)
    trust = ["--add-kek", OWNER, certificate, "--add-db", OWNER, certificate]
    # With an owner, Secure Boot is on until somebody turns it off.
    off = ["--set-false", "SecureBootEnable"]
    full = settings(folder, "full.fd", "--set-pk", OWNER, certificate, *trust, *off)
    with Machine([(disk, "virtio")], firmware=full) as machine:
        machine.ready()
        code, said = machine.run("baluarte secure-boot on")
        expect("firmware with an owner is left alone", code == 1 and "Setup Mode" in said, said)
        expect("and no key was made", machine.run("ls /var/lib/baluarte/secure-boot/key")[0] != 0)
        stop(machine)
    with Machine([(disk, "virtio")], firmware=settings(folder, "half.fd", *trust)) as machine:
        machine.ready()
        # A real computer, for the program that asks: in a virtual machine no card is real.
        machine.check("printf '#!/bin/sh\nexit 1\n' > /run/no; chmod +x /run/no; "
                      "mount --bind /run/no /usr/bin/systemd-detect-virt")  # fmt: skip
        code, said = machine.run("baluarte secure-boot on")
        expect("without a TPM the makers of cards stay trusted", code == 0 and "makers of its cards" in said, said)
        expect("and the open disk is said", "not encrypted" in said, said)
        machine.check("umount /usr/bin/systemd-detect-virt")
        expect("it starts", (state := restart(machine)) == "running", state)
        said = machine.check("baluarte secure-boot")
        expect("and says whom it trusts", "makers of its cards" in said and "is on" in said, said)


if __name__ == "__main__":
    IMAGE, UPDATE = Path(sys.argv[1]).resolve(), sys.argv[2] if len(sys.argv) > 2 else None
    for test in (owned, belongs):
        print(f"{test.__name__}: {test.__doc__.splitlines()[0]}", flush=True)
        begin = time.monotonic()
        # Beside the image, because that is where there is room.
        with tempfile.TemporaryDirectory(dir=IMAGE.parent) as temp:
            test(IMAGE, UPDATE, Path(temp))
        print(f"  {time.monotonic() - begin:.0f} s", flush=True)
    print("all well" if not WRONG else f"{len(WRONG)} wrong\n  " + "\n  ".join(WRONG))
    sys.exit(bool(WRONG))
