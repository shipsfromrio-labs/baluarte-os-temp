"""A computer for the tests of the edition for machines: QEMU with the disk, network card and TPM that a test asks for.

bench/vm.py measures, and boots every system in the same way. This one is for tests alone. It writes to the disk that it
gets, stays on for as many commands as the test has, and survives a restart of the system in it.
"""

import base64
import codecs
import contextlib
import json
import re
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "bench"))
from vm import BootFailed, credential, firmware  # noqa: E402

PORT = "org.baluarte.shell"
HELLO, END = "MACHINE-SHELL", "MACHINE-END"
# A shell for the test on a port of its own, so that no test needs a way to log in unless that is what it tests. Whoever
# starts the machine gives it as a credential. Only one program can open such a port, so all three streams are one.
SHELL = f"""[Unit]
DefaultDependencies=no
[Service]
Type=exec
Restart=always
ExecStart=/bin/bash -c 'until [ -e /dev/virtio-ports/{PORT} ]; do sleep 0.1; done; exec 0<>/dev/virtio-ports/{PORT} \
1>&0 2>&0; echo; echo {HELLO}; while IFS= read -r line; do (eval "$$(echo "$$line" | base64 -d)") < /dev/null; \
code=$$?; echo; echo {END} $$code; done'
"""
BUSES = {
    "virtio": ["virtio-blk-pci,drive={0}"],
    "nvme": ["nvme,drive={0},serial={0},id=nvme-{0}"],
    "sata": ["ide-hd,drive={0}"],
    "scsi": ["virtio-scsi-pci,id=bus-{0}", "scsi-hd,bus=bus-{0}.0,drive={0}"],
    "usb": ["usb-storage,drive={0}"],
}


def connect(path, process, timeout=20):
    """A connection to a socket that QEMU makes when it starts."""
    end = time.monotonic() + timeout
    while time.monotonic() < end and process.poll() is None:
        link = socket.socket(socket.AF_UNIX)
        with contextlib.suppress(OSError):
            link.connect(str(path))
            link.settimeout(0.5)
            return link
        link.close()
        time.sleep(0.05)
    raise BootFailed("QEMU did not start")


# The shell is there before D-Bus is. `is-system-running --wait` then fails, or waits for a message that already came.
VERDICT = """while state=$(timeout 5 systemctl is-system-running 2> /dev/null)
case $state in running | degraded | maintenance | stopping) false ;; esac; do sleep 0.2; done; echo $state"""


class Line:
    """What one serial line said so far, and a way to answer.

    Each line is read all the time. QEMU sends byte by byte, a socket that nobody reads is full after some 280 of them,
    and then the system in the machine stops at its next word to the console.
    """

    def __init__(self, link):
        self.link, self.text, self.seen, self.off = link, "", 0, False
        self.news = threading.Condition()
        link.settimeout(None)
        threading.Thread(target=self.listen, daemon=True).start()

    def listen(self):
        decoder = codecs.getincrementaldecoder("utf-8")(errors="replace")
        with contextlib.suppress(OSError):
            while part := self.link.recv(65536):
                with self.news:
                    self.text += decoder.decode(part).replace("\r", "")
                    self.news.notify_all()
        with self.news:
            self.off = True
            self.news.notify_all()

    def wait(self, pattern, timeout=120):
        """Waits for `pattern` in what was not waited for yet, and returns the match."""
        end, wanted = time.monotonic() + timeout, re.compile(pattern, re.MULTILINE)
        with self.news:
            while not (match := wanted.search(self.text, self.seen)):
                if self.off:
                    raise BootFailed(f"the machine is off, and {pattern!r} did not come:\n{self.text[-3000:]}")
                if (left := end - time.monotonic()) <= 0:
                    raise BootFailed(f"{pattern!r} did not come. The last lines:\n{self.text[-3000:]}")
                self.news.wait(left)
            self.seen = match.end()
        return match

    def send(self, text):
        self.link.sendall(text.encode())


class Machine:
    """One computer, on for as long as the `with` block lasts.

    `disks` are pairs of a raw file and one of BUSES, and the firmware tries them in that order. They are written to.
    `card` is a network card of QEMU. `network` lets it reach the world, and `ssh` is a port of 127.0.0.1 on the host
    that leads to port 22 of the machine. `credentials` are names and texts for systemd. `tpm` is the folder of a TPM,
    which remembers there what it holds; swtpm must be installed. `shell` can be left out to see what a stranger sees.
    `firmware` is a program for the firmware and the file with its settings, which stay there when the machine is off.
    """

    def __init__(
        self, disks, card="virtio-net-pci", network=False, ssh=None, credentials=None, tpm=None, memory=2048, cpus=2,
        shell=True, extra=(), firmware=None,
    ):  # fmt: skip
        self.disks, self.card, self.network, self.ssh, self.tpm = disks, card, network, ssh, tpm
        self.credentials, self.memory, self.cpus = dict(credentials or {}), memory, cpus
        self.with_shell, self.extra, self.firmware = shell, extra, firmware
        self.process = self.chip = None

    def chosen_firmware(self, temp):
        if not self.firmware:
            return firmware(temp)
        code, settings = self.firmware
        return ["-drive", f"if=pflash,format=raw,readonly=on,file={code}",
                "-drive", f"if=pflash,format=raw,file={settings}"]  # fmt: skip

    def arguments(self, temp):
        forward = f",hostfwd=tcp:127.0.0.1:{self.ssh}-:22" if self.ssh else ""
        lines = ["shell", "console"]
        args = [
            "qemu-system-x86_64", "-name", "baluarte-machine", "-machine", "q35,accel=kvm", "-cpu", "host",
            "-m", str(self.memory), "-smp", str(self.cpus), "-nodefaults", "-no-user-config", "-display", "none",
            *self.chosen_firmware(temp), "-vga", "std", "-device", "qemu-xhci", "-device", "usb-kbd",
            "-device", "i6300esb", "-action", "watchdog=reset", "-device", "virtio-rng-pci",
            "-nic", f"user,model={self.card},restrict={'off' if self.network else 'on'}{forward}",
            *(word for name in lines for word in (
                "-chardev", f"socket,id={name},path={temp / name},server=on,wait=off")),
            "-serial", "chardev:console", "-qmp", f"unix:{temp / 'control'},server=on,wait=off",
            "-device", "virtio-serial-pci", "-device", f"virtserialport,chardev=shell,name={PORT}",
        ]  # fmt: skip
        for number, (disk, bus) in enumerate(self.disks):
            name = f"disk{number}"
            args += ["-drive", f"if=none,id={name},format=raw,file={disk}"]
            *before, last = (device.format(name) for device in BUSES[bus])
            for device in [*before, f"{last},bootindex={number + 1}"]:
                args += ["-device", device]
        if self.tpm:
            Path(self.tpm).mkdir(exist_ok=True)
            self.chip = subprocess.Popen(
                ["swtpm", "socket", "--tpm2", "--tpmstate", f"dir={self.tpm}", "--ctrl",
                 f"type=unixio,path={temp / 'tpm'}"])  # fmt: skip
            args += ["-chardev", f"socket,id=chip,path={temp / 'tpm'}", "-tpmdev", "emulator,id=tpm,chardev=chip",
                     "-device", "tpm-crb,tpmdev=tpm"]  # fmt: skip
            time.sleep(0.5)
        given = dict(self.credentials)
        if self.with_shell:
            given["systemd.extra-unit.test-shell.service"] = SHELL
            given["systemd.unit-dropin.sysinit.target"] = "[Unit]\nWants=test-shell.service\n"
        return args + [word for name, text in given.items() for word in credential(name, text)] + list(self.extra)

    def __enter__(self):
        self.folder = tempfile.TemporaryDirectory()
        temp = Path(self.folder.name)
        try:
            self.process = subprocess.Popen(self.arguments(temp), stdin=subprocess.DEVNULL)
            self.console = Line(connect(temp / "console", self.process))
            self.shell = Line(connect(temp / "shell", self.process))
            self.control = temp / "control"
        except BaseException:
            self.__exit__()
            raise
        return self

    def __exit__(self, *_):
        for process in filter(None, (self.process, self.chip)):
            process.kill()
            process.wait()
        self.folder.cleanup()

    def ready(self, timeout=180):
        """Waits for the shell, after a start or a restart, and then for the end of the boot. Returns its verdict."""
        try:
            self.shell.wait(f"^{HELLO}$", timeout)
        except BootFailed as error:
            raise BootFailed(f"{error}\nThe console:\n{self.console.text[-3000:]}") from None
        return self.run(VERDICT, timeout)[1].strip()

    def run(self, command, timeout=120):
        """Runs `command` as root and returns its exit code and what it wrote, errors included."""
        self.shell.send(base64.b64encode(command.encode()).decode() + "\n")
        start = self.shell.seen
        match = self.shell.wait(rf"\n{END} (\d+)\n", timeout)
        return int(match[1]), self.shell.text[start : match.start()].strip("\n")

    def check(self, command, timeout=120):
        """What `command` wrote. A command that fails ends the test."""
        code, output = self.run(command, timeout)
        if code:
            raise SystemExit(f"`{command}` ended with {code}:\n{output}")
        return output

    def press(self, *keys):
        """Presses keys together on the USB keyboard, by QEMU's names for them, like "ctrl", "alt", "f2"."""
        self.ask("send-key", keys=[{"type": "qcode", "data": key} for key in keys])
        time.sleep(0.3)

    def ask(self, command, **arguments):
        """Has QEMU do `command` of its own, and waits until it did. It listens to one connection at a time."""
        with connect(self.control, self.process) as link, link.makefile("rw", encoding="utf-8") as talk:
            link.settimeout(20)
            for words in ({"execute": "qmp_capabilities"}, {"execute": command, "arguments": arguments}):
                talk.write(json.dumps(words) + "\n")
                talk.flush()
                while "return" not in (answer := json.loads(talk.readline())):
                    if "error" in answer:
                        raise BootFailed(f"QEMU did not {command}: {answer['error']}")

    def cut(self):
        """Takes the power away. The disks keep what QEMU had written by then."""
        self.process.send_signal(signal.SIGKILL)
        self.process.wait()
