"""Starts the edition for machines on the disks, cards, screen and keyboard that QEMU has.

Usage: test_machine_hardware.py <image>
"""

import hashlib
import json
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from machine import Machine
from test_machine_disk import restart

# The disk to start from and the part of its path in /sys that names it, and the network card and its driver.
COMPUTERS = [
    ("nvme", r"/nvme/nvme0/", "e1000e", "e1000e"),
    ("sata", r"/ata\d+/host\d+/", "virtio-net-pci", "virtio_net"),
    ("usb", r"/usb\d+/.*/host\d+/", "igb", "igb"),
    ("scsi", r"/virtio\d+/host\d+/", "vmxnet3", "vmxnet3"),
]
SYSTEM = "readlink -f /sys/class/block/$(ls /sys/block/dm-0/slaves | head -n 1)"
CARDS = """for card in /sys/class/net/*; do
  [ ! -e $card/device/driver ] || basename $(readlink $card/device/driver); done"""
ADDRESS = "for i in $(seq 100); do grep -q '10[.]0[.]2[.]15' /proc/net/fib_trie && exit; sleep 0.1; done; exit 1"
# Services that the base turns off, and that a computer needs.
SERVICES = ["systemd-timesyncd.service", "systemd-vconsole-setup.service", "fstrim.timer"]
# A processor or two with nothing to do can run this while the test presses a key: every keyboard gets a listener.
LISTEN = """for file in /dev/input/event*; do
  timeout 30 head -c 24 $file > /run/heard-${file##*/} 2> /dev/null & done; sleep 1"""
# The cards that take a program from the disk: by cable, and for Wi-Fi.
MAKERS = ["rtl_nic/", "iwlwifi-", "ath10k/", "mediatek/", "rtw88/", "rtw89/"]
# Disks that nobody starts from here, each behind another controller. Its size in MiB says which one it is, and what
# lies on it must arrive whole. A memory card has a size that is a power of two.
OTHERS = {
    "pvscsi": (40, ["pvscsi,id=pv", "scsi-hd,bus=pv.0,drive={0}"]),
    "ehci": (56, ["usb-ehci,id=ehci", "usb-storage,bus=ehci.0,drive={0}"]),
    "mmc": (64, ["sdhci-pci", "sd-card,drive={0}"]),
    "uas": (72, ["usb-uas,id=uas", "scsi-hd,bus=uas.0,drive={0}"]),
}
READ = """for i in $(seq 100); do
  for disk in /sys/block/*; do [ $(cat $disk/size) != {sectors} ] || break 2; done; sleep 0.1; done
[ $(cat $disk/size) = {sectors} ] && sha256sum < /dev/${{disk##*/}} | cut -d ' ' -f 1"""

wrong = []


def expect(what, true, seen):
    print(f"{'ok ' if true else 'BAD'} {what}: {seen}")
    if not true:
        wrong.append(what)


def picture(machine, folder):
    """What the screen shows, as QEMU sees it from outside."""
    file = Path(folder, "screen.ppm")
    machine.ask("screendump", filename=str(file))
    return file.read_bytes()


def health(machine, bus):
    """The disk says that it is well. Only the NVMe one of QEMU can be told to fail."""
    name = {"nvme": "/dev/nvme0", "sata": "/dev/sda"}[bus]
    status = json.loads(machine.check("baluarte status --json").splitlines()[-1])
    seen = [(disk["name"], disk["failing"]) for disk in status["disks"] or []]
    expect("health of the disk", seen == [(name, False)], status["disks"])
    if bus == "nvme":
        # The spare room of the disk ran out.
        machine.ask("qom-set", path="/machine/peripheral/nvme-disk0", property="smart_critical_warning", value=1)
        advice = json.loads(machine.check("baluarte status --json").splitlines()[-1])["advice"]
        expect("a failing disk comes first", advice.startswith(f"The disk {name} "), advice)


def look(machine, folder):
    """The state of the machine, its clock, screen, keyboards and spare memory."""
    clock = int(machine.check("date +%s")) - time.time()
    expect("clock", abs(clock) < 5, f"{clock:+.0f} s from the host")
    chip = int(machine.check("cat /sys/class/rtc/rtc0/since_epoch")) - time.time()
    expect("clock on the board", abs(chip) < 5, f"{chip:+.0f} s from the host")
    # The one for the console starts once more for each console that the kernel finds.
    ask = f"systemctl is-active {' '.join(SERVICES)}"
    wait = f"for i in $(seq 100); do {ask} | grep -qv '^active' || break; sleep 0.1; done; "
    states = machine.run(wait + ask)[1].split()
    expect("services", states == ["active"] * len(SERVICES), dict(zip(SERVICES, states)))
    # A quarter of the screen or so turns light. A blinking cursor is far less than that.
    before = picture(machine, folder)
    machine.check(r"printf '\033[2J\033[H\033[7m%2000s\033[0m' > /dev/tty0; sleep 1")
    after = picture(machine, folder)
    changed = sum(old != new for old, new in zip(before, after)) / len(after)
    expect("screen", changed > 0.1, f"{changed:.0%} of it changed; {machine.run('cat /proc/fb')[1]}")
    names = re.findall(r'Name="(.*?)"', machine.check("cat /proc/bus/input/devices"))
    expect("keyboards", any("USB" in name for name in names) and any("AT " in name for name in names), names)
    machine.check(LISTEN)
    machine.press("shift")
    heard = machine.check("sleep 1; stat -c %s /run/heard-*").split()
    expect("a key", "24" in heard, f"bytes from each device: {heard}")
    expect("memory for later", "/dev/zram0" in machine.run("cat /proc/swaps")[1], "/dev/zram0")
    files = machine.check("find /usr/lib/firmware -type f -printf '%P\\n'").split()
    count = {maker: sum(file.startswith(maker) for file in files) for maker in MAKERS}
    expect("firmware", all(count.values()) and sum(count.values()) == len(files), f"{len(files)} files, {count}")
    expect("none of it is packed", not (packed := [file for file in files if file.endswith((".zst", ".xz"))]), packed)
    code, output = machine.run("baluarte wifi")
    expect("no radio", code == 1 and "no card for Wi-Fi" in output, output)
    machine.check("iw reg set BR")
    found = machine.check("for i in $(seq 50); do iw reg get | grep '^country BR' && exit; sleep 0.1; done")
    expect("the channels of each country", found.startswith("country BR"), found)
    aes = set(re.findall(r"^driver +: (\S*xts\S*)$", machine.check("cat /proc/crypto"), re.MULTILINE))
    expect("AES of the processor for disks", any(name.startswith("xts-aes-") for name in aes), sorted(aes))


def keymap(machine):
    """The keyboard of whoever uses the machine, at each start: once in three, systemd did not hear who asked for it."""
    machine.check("echo KEYMAP=br-abnt2 > /etc/vconsole.conf && sync")
    for turn in range(1, 5):
        restart(machine)
        found = "for i in $(seq 50); do dumpkeys | grep -q -E 'ccedilla|U[+]00e7' && exit; sleep 0.1; done; exit 1"
        code, _ = machine.run(found)
        why = machine.run("systemctl status --no-pager systemd-vconsole-setup.service")[1] if code else "br-abnt2"
        expect(f"the keyboard after start {turn}", code == 0, why)


def start(image, folder, bus, path, card, driver):
    disk = Path(folder, "disk.raw")
    subprocess.run(["cp", "--sparse=always", image, disk], check=True)
    print(f"\n{bus} and {card}")
    with Machine([(disk, bus)], card=card) as machine:
        state = machine.ready()
        expect("state", state == "running", state + " " + machine.run("systemctl --failed --no-legend --plain")[1])
        system = machine.check(SYSTEM)
        expect("disk", re.search(path, system), system)
        cards = machine.check(CARDS).split()
        expect("card", cards == [driver], cards)
        expect("address", machine.run(ADDRESS)[0] == 0, "10.0.2.15")
        if bus == "nvme":
            look(machine, folder)
        if bus in ("nvme", "sata"):
            health(machine, bus)
        if bus == "nvme":
            keymap(machine)


def others(image, folder):
    """The controllers that no computer above starts from, and the TPM where the host can play one."""
    disk, extra, sums = Path(folder, "disk.raw"), [], {}
    subprocess.run(["cp", "--sparse=always", image, disk], check=True)
    for name, (size, devices) in OTHERS.items():
        content = (name.encode() * 2**20)[: 2**20] * size
        sums[name] = hashlib.sha256(content).hexdigest()
        Path(folder, name).write_bytes(content)
        extra += ["-drive", f"if=none,id={name},format=raw,file={Path(folder, name)}"]
        extra += [word for device in devices for word in ("-device", device.format(name))]
    stick = Path(folder, "stick")
    with stick.open("wb") as file:
        file.truncate(80 << 20)
    subprocess.run(["mkfs.exfat", "--volume-label=STICK", stick], check=True, stdout=subprocess.DEVNULL)
    extra += ["-drive", f"if=none,id=stick,format=raw,file={stick}", "-device", "usb-storage,drive=stick"]
    tpm = Path(folder, "tpm") if shutil.which("swtpm") else None
    print("\nother controllers")
    with Machine([(disk, "virtio")], card="e1000", tpm=tpm, extra=extra) as machine:
        # With a TPM more services start, and image/mkosi.extra's trial.timer takes back a version in which one fails.
        state = machine.ready()
        expect("state", state == "running", state + " " + machine.run("systemctl --failed --no-legend --plain")[1])
        expect("card", machine.check(CARDS).split() == ["e1000"], "e1000")
        for name, (size, _) in OTHERS.items():
            code, output = machine.run(READ.format(sectors=size * 2048))
            expect(name, code == 0 and output == sums[name], output or "no such disk")
        script = """mount /dev/disk/by-label/STICK /mnt && echo note > '/mnt/Olá.txt' && umount /mnt &&
mount -o ro /dev/disk/by-label/STICK /mnt && ls /mnt && cat /mnt/*; umount /mnt"""
        code, output = machine.run(script)
        expect("a stick with exFAT", (code, output) == (0, "Olá.txt\nnote"), output)
        if tpm:
            version = machine.run("cat /sys/class/tpm/tpm0/tpm_version_major")[1]
            expect("TPM", version == "2", version)
        else:
            print("TPM: not tried, as swtpm is not installed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir=Path(sys.argv[1]).resolve().parent) as folder:
        for computer in COMPUTERS:
            start(sys.argv[1], folder, *computer)
        others(sys.argv[1], folder)
    print("\nwrong:", ", ".join(wrong) or "nothing")
    sys.exit(bool(wrong))
