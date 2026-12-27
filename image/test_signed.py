"""Starts an image on firmware that trusts one certificate. Usage: test_signed.py <signed image> <certificate>

What image/sign.sh made must start there. The same image with one letter changed must not, neither in the command
line of the kernel nor in the boot loader; and both must start on firmware that trusts everybody, or the refusal
would prove nothing about the signature. Needs virt-fw-vars, from the package python3-virt-firmware.
"""

import mmap
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "bench"))
import vm  # noqa: E402

OWNER = "7ae5e1f4-3e0f-4b4f-9d0c-6d5a1c0f2b11"
SECURE = "od -An -tu1 -j4 /sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c"
# The firmware of bench/vm.py ignores signatures. The same packages have this one, which reads them.
FIRMWARE = [
    ("/usr/share/OVMF/OVMF_CODE_4M.secboot.fd", "/usr/share/OVMF/OVMF_VARS_4M.fd"),
    ("/usr/share/edk2/x64/OVMF_CODE.secboot.4m.fd", "/usr/share/edk2/x64/OVMF_VARS.4m.fd"),
]
# Both are read only by whoever looks for them: the system works the same with the other letter.
CHANGES = {
    "another command line": (b" pci=lastbus=0", b" pci=lastbus=1"),
    "another boot loader": (b"LoaderInfo: systemd-boot", b"LoaderInfo: systemd-boop"),
}
BOOT_PARTITION = 129 << 20  # where it ends
REFUSED = ("access denied", "security violation", "security policy")


def firmware(certificate, folder):
    """Firmware that trusts only this certificate, and firmware as it comes, which trusts everybody."""
    code, empty = next(pair for pair in FIRMWARE if Path(pair[0]).exists())
    trusting = Path(folder, "vars.fd")
    keys = [word for name in ("--set-pk", "--add-kek", "--add-db") for word in (name, OWNER, certificate)]
    command = ["virt-fw-vars", "--input", empty, "--output", trusting, *keys, "--secure-boot"]
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return (code, trusting), (code, empty)


def change(image, disk, old, new):
    # Mostly holes: written out they would take eight times the space.
    subprocess.run(["cp", "--sparse=always", "--reflink=auto", image, disk], check=True)
    with disk.open("r+b") as file, mmap.mmap(file.fileno(), 0) as data:
        # Every copy: signing wrote the files again, and what they were before is still on the disk, in free space.
        at, times = data.find(old, 0, BOOT_PARTITION), 0
        while at >= 0:
            data[at : at + len(old)] = new
            at, times = data.find(old, at, BOOT_PARTITION), times + 1
        assert times, f"{old} is not in {image}"


def start(image, pair):
    """What the machine says about secure boot, or why it did not start."""
    vm.FIRMWARE[:] = [pair]
    try:
        result = vm.boot(image, SECURE, timeout=60)
    except vm.BootFailed as error:
        reason = [line.strip() for line in str(error).splitlines() if any(word in line.lower() for word in REFUSED)]
        return f"refused: {reason[-1]}" if reason else f"DID NOT START, and not for its signature:\n{error}"
    return f"{result.state}, secure boot {'on' if result.output.strip() == '1' else 'off'}"


def main(image, certificate):
    wrong = 0

    def check(name, got, wanted):
        nonlocal wrong
        good = got.startswith(wanted)
        wrong += not good
        print(f"{'ok' if good else 'WRONG':<6} {name}: {got}", flush=True)

    with tempfile.TemporaryDirectory() as folder:
        trusting, open_to_all = firmware(certificate, folder)
        check("as signed", start(image, trusting), "running, secure boot on")
        for name, (old, new) in CHANGES.items():
            disk = Path(folder, "disk.raw")
            change(image, disk, old, new)
            check(name, start(disk, trusting), "refused")
            check(f"{name}, on firmware that trusts everybody", start(disk, open_to_all), "running, secure boot off")
    return wrong


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
