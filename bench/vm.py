"""Boots a disk image in a KVM guest and times it from outside.

The guest needs nothing of ours: systemd itself reports over vsock when it has finished booting, and
the command to run arrives as a credential. That way our image and its rivals are timed alike.
"""

import base64
import os
import random
import shutil
import socket
import subprocess
import tempfile
import time
from dataclasses import dataclass, field
from pathlib import Path

FIRMWARE = [
    ("/usr/share/OVMF/OVMF_CODE_4M.fd", "/usr/share/OVMF/OVMF_VARS_4M.fd"),
    ("/usr/share/edk2/x64/OVMF_CODE.4m.fd", "/usr/share/edk2/x64/OVMF_VARS.4m.fd"),
]
HOST_CID = 2
PORT = "org.baluarte.probe"
END = "PROBE-END"

# The command runs once the system is up, so it never delays the moment being timed.
PROBE = """[Unit]
DefaultDependencies=no
After=multi-user.target
[Service]
Type=oneshot
ExecStart=/bin/sh -c 'eval "$(echo {command} | base64 -d)" > /dev/virtio-ports/{port} 2>&1; echo {end} > /dev/virtio-ports/{port}'
"""


class BootFailed(Exception):
    """The guest did not do what was asked in time."""


@dataclass
class Result:
    ready_ms: float
    # CPU time of the whole virtual machine up to that moment: far steadier than the clock on a busy host.
    ready_cpu_ms: float
    output: str = ""
    console: str = field(default="", repr=False)


def cpu_ms(pid):
    fields = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    return (int(fields[11]) + int(fields[12])) * 1000 / os.sysconf("SC_CLK_TCK")


def firmware():
    for code, variables in FIRMWARE:
        if Path(code).exists():
            return code, variables
    raise BootFailed("no UEFI firmware found: install ovmf")


def credential(name, text):
    value = base64.b64encode(text.encode()).decode()
    return ["-smbios", f"type=11,value=io.systemd.credential.binary:{name}={value}"]


def wait_ready(listener, process, start, timeout):
    while time.monotonic() - start < timeout:
        if process.poll() is not None:
            raise BootFailed(f"the virtual machine stopped with code {process.returncode}")
        try:
            peer, _ = listener.accept()
        except TimeoutError:
            continue
        with peer:
            moment = time.monotonic()
            peer.settimeout(5)
            if "READY=1" in peer.recv(4096).decode(errors="replace").split("\n"):
                return moment
    raise BootFailed("the system never reported that it was ready")


def wait_output(port, process, start, timeout):
    while END not in (output := port.read_text(errors="replace")):
        if time.monotonic() - start > timeout or process.poll() is not None:
            raise BootFailed("the command did not finish")
        time.sleep(0.02)
    return output.split(END)[0]


def boot(image, command="true", memory=1024, cpus=2, timeout=120, disk_format="raw", extra=()):
    """Boots a throwaway copy of `image`, runs `command` in it and returns a Result."""
    code, variables = firmware()
    listener = socket.socket(socket.AF_VSOCK, socket.SOCK_STREAM)
    listener.bind((socket.VMADDR_CID_ANY, socket.VMADDR_PORT_ANY))
    listener.listen()
    listener.settimeout(0.5)
    notify = listener.getsockname()[1]
    encoded = base64.b64encode(command.encode()).decode()

    with tempfile.TemporaryDirectory() as folder, listener:
        temp = Path(folder)
        shutil.copy(variables, temp / "vars.fd")
        console, port = temp / "console", temp / "port"
        console.touch()
        port.touch()
        args = [
            "qemu-system-x86_64", "-name", "baluarte-lab", "-machine", "q35,accel=kvm", "-cpu", "host",
            "-m", str(memory), "-smp", str(cpus), "-nodefaults", "-no-user-config", "-display", "none",
            "-drive", f"if=pflash,format=raw,readonly=on,file={code}",
            "-drive", f"if=pflash,format=raw,file={temp / 'vars.fd'}",
            "-drive", f"if=none,id=disk,format={disk_format},snapshot=on,file={image}",
            "-device", "virtio-blk-pci,drive=disk,bootindex=1",
            "-device", "virtio-rng-pci",
            "-device", f"vhost-vsock-pci,guest-cid={random.randrange(10_000, 2**31)}",
            "-serial", f"file:{console}",
            "-device", "virtio-serial-pci",
            "-chardev", f"file,id=probe,path={port}",
            "-device", f"virtserialport,chardev=probe,name={PORT}",
            *credential("vmm.notify_socket", f"vsock-stream:{HOST_CID}:{notify}"),
            *credential("systemd.extra-unit.baluarte-probe.service",
                        PROBE.format(command=encoded, port=PORT, end=END)),
            *credential("systemd.unit-dropin.multi-user.target", "[Unit]\nWants=baluarte-probe.service\n"),
            *extra,
        ]  # fmt: skip
        start = time.monotonic()
        process = subprocess.Popen(args, stdin=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
        try:
            ready = wait_ready(listener, process, start, timeout)
            used = cpu_ms(process.pid)
            output = wait_output(port, process, start, timeout)
            return Result((ready - start) * 1000, used, output, console.read_text(errors="replace"))
        except BootFailed as error:
            detail = process.stderr.read() if process.poll() is not None else ""
            tail = console.read_text(errors="replace")[-3000:]
            raise BootFailed(f"{error}\n{detail}\n{tail}") from None
        finally:
            process.kill()
            process.wait()
