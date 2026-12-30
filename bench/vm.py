"""Boots a disk image in a KVM guest and times it from outside.

The guest needs nothing of ours: systemd itself reports over vsock when it has finished booting, and
the command to run arrives as a credential. That way our image and its rivals are timed alike.
"""

import base64
import contextlib
import os
import random
import re
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
from dataclasses import dataclass, field
from pathlib import Path

FIRMWARE = [
    ("/usr/share/OVMF/OVMF_CODE_4M.fd", "/usr/share/OVMF/OVMF_VARS_4M.fd"),
    ("/usr/share/edk2/x64/OVMF_CODE.4m.fd", "/usr/share/edk2/x64/OVMF_VARS.4m.fd"),
]
# Being told to stop must not leave a virtual machine running or its disks behind.
signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
HOST_CID = 2
PORT = "org.baluarte.probe"
START, END = "PROBE-START", "PROBE-END"

# The command waits for the boot to end, and the boot does not wait for the command (Type=exec): with a
# oneshot service, the time measured would include the command itself.
# The first line waits only for udev to name the port, and says how often the loop slept before it could be written.
PROBE = """[Unit]
DefaultDependencies=no
[Service]
Type=exec
StandardError=journal+console
ExecStart=/bin/sh -c 'n=0; until [ -e /dev/virtio-ports/{port} ]; do sleep 0.1; n=$((n+1)); done; {{ echo {start} $$n; eval "$(echo {command} | base64 -d)"; echo {end}; }} > /dev/virtio-ports/{port} 2>&1'
"""
WAIT = """until [ "$(systemctl show --property=FinishTimestampMonotonic --value)" != 0 ]; do sleep 0.2; done
systemctl is-system-running
"""


class BootFailed(Exception):
    """The guest did not do what was asked in time."""


@dataclass
class Result:
    ready_ms: float
    # CPU time of the whole virtual machine up to that moment: far steadier than the clock on a busy host.
    ready_cpu_ms: float
    # Until the first line that a shell in the guest wrote reached us, and how many times 0.1 s it had slept by then.
    first_command_ms: float
    first_command_waits: int
    state: str = ""
    output: str = ""
    console: str = field(default="", repr=False)


def cpu_ms(pid):
    fields = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    return (int(fields[11]) + int(fields[12])) * 1000 / os.sysconf("SC_CLK_TCK")


def firmware(temp):
    for code, variables in FIRMWARE:
        if Path(code).exists():
            shutil.copy(variables, temp / "vars.fd")
            return ["-drive", f"if=pflash,format=raw,readonly=on,file={code}",
                    "-drive", f"if=pflash,format=raw,file={temp / 'vars.fd'}"]  # fmt: skip
    raise BootFailed("no UEFI firmware found: install ovmf")


def second_disk(files, temp):
    disk = temp / "files.img"
    size = sum(file.stat().st_size for file in Path(files).rglob("*")) // 2**20 + 64
    subprocess.run(["mke2fs", "-q", "-t", "ext4", "-d", files, disk, f"{size}M"], check=True, stdout=subprocess.DEVNULL)
    return ["-drive", f"if=none,id=files,format=raw,readonly=on,file={disk}", "-device", "virtio-blk-pci,drive=files"]


def credential(name, text):
    value = base64.b64encode(text.encode()).decode()
    return ["-smbios", f"type=11,value=io.systemd.credential.binary:{name}={value}"]


def report(peer):
    """The lines of one report from systemd.

    It sends each report once, over a new connection from the same port, and waits for us to hang up. Whoever hangs
    up before it has finished can lose the next one, so this reads until the end.
    """
    peer.settimeout(5)
    text = b""
    with contextlib.suppress(OSError):
        while part := peer.recv(4096):
            text += part
    return text.decode(errors="replace").split("\n")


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
            if "READY=1" in report(peer):
                return moment
    raise BootFailed("the system never reported that it was ready")


def wait_output(port, process, start, timeout):
    while END not in (output := port.read_text(errors="replace")):
        if time.monotonic() - start > timeout or process.poll() is not None:
            raise BootFailed(f"the command did not finish; so far it wrote:\n{output}")
        time.sleep(0.02)
    return output.split(END)[0]


def first_write(port, moments):
    """Notes when the guest first wrote to `port`. Ends without that when the file goes away."""
    with contextlib.suppress(OSError):
        while not port.stat().st_size:
            time.sleep(0.005)
        moments.append(time.monotonic())


def without_marks(output):
    """How often the probe slept before its first line, and what the command wrote, in every run of it."""
    mark = re.compile(rf"{START} (\d+)\n")
    return int(mark.search(output)[1]), mark.sub("", output)


def written_disk(image, log):
    """A disk that keeps what the guest writes, and with `log` also records every write and flush in order."""
    disk = "disk"
    nodes = ["-blockdev", f"driver=file,node-name=file,filename={image}",
             "-blockdev", f"driver=raw,node-name={disk},file=file"]  # fmt: skip
    if log:
        disk = "logged"
        nodes += ["-blockdev", f"driver=file,node-name=log,filename={log}",
                  "-blockdev", f"driver=blklogwrites,node-name={disk},file=disk,log=log"]  # fmt: skip
    return [*nodes, "-device", f"virtio-blk-pci,drive={disk},bootindex=1"]


def boot(
    image, command="true", memory=1024, cpus=2, timeout=120, disk_format="raw", kernel=None, files=None,
    disks=(), keep=False, log=None,
):  # fmt: skip
    """Boots a throwaway copy of `image`, runs `command` in it and returns a Result.

    With `keep`, the raw image itself is written to. The command runs again after every restart of the guest,
    and the machine is only taken away when one of its runs comes to the end.

    `files` is a folder that the guest finds, read-only and without its mount, on its second disk, /dev/vdb.
    `disks` are raw files that it may write to; they come after that one.
    With `kernel`, a pair of file and command line, QEMU loads that kernel itself and there is no firmware.
    """
    listener = socket.socket(socket.AF_VSOCK, socket.SOCK_STREAM)
    listener.bind((socket.VMADDR_CID_ANY, socket.VMADDR_PORT_ANY))
    listener.listen()
    listener.settimeout(0.5)
    notify = listener.getsockname()[1]
    encoded = base64.b64encode((WAIT + command).encode()).decode()

    with tempfile.TemporaryDirectory() as folder, listener:
        temp = Path(folder)
        start_from = ["-kernel", str(kernel[0]), "-append", kernel[1]] if kernel else firmware(temp)
        console, port = temp / "console", temp / "port"
        console.touch()
        port.touch()
        args = [
            "qemu-system-x86_64", "-name", "baluarte-lab", "-machine", "q35,accel=kvm", "-cpu", "host",
            "-m", str(memory), "-smp", str(cpus), "-nodefaults", "-no-user-config", "-display", "none",
            *start_from,
            *(written_disk(image, log) if keep else
              ("-drive", f"if=none,id=disk,format={disk_format},snapshot=on,file={image}",
               "-device", "virtio-blk-pci,drive=disk,bootindex=1")),
            "-device", "i6300esb", "-action", "watchdog=reset",
            "-device", "virtio-rng-pci",
            # A network that answers DHCP and leads nowhere: without one, some systems wait minutes for it.
            "-nic", "user,model=virtio-net-pci,restrict=on",
            "-device", f"vhost-vsock-pci,guest-cid={random.randrange(10_000, 2**31)}",
            "-serial", f"file:{console}",
            "-device", "virtio-serial-pci",
            "-chardev", f"file,id=probe,path={port}",
            "-device", f"virtserialport,chardev=probe,name={PORT}",
            *credential("vmm.notify_socket", f"vsock-stream:{HOST_CID}:{notify}"),
            *credential("systemd.extra-unit.baluarte-probe.service",
                        PROBE.format(command=encoded, port=PORT, start=START, end=END)),
            *credential("systemd.unit-dropin.multi-user.target", "[Unit]\nWants=baluarte-probe.service\n"),
            *(second_disk(files, temp) if files else ()),
            *(word for number, disk in enumerate(disks) for word in (
                "-drive", f"if=none,id=extra{number},format=raw,file={disk}",
                "-device", f"virtio-blk-pci,drive=extra{number}")),
        ]  # fmt: skip
        start = time.monotonic()
        process = subprocess.Popen(args, stdin=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
        moments = []
        watcher = threading.Thread(target=first_write, args=(port, moments), daemon=True)
        watcher.start()
        try:
            ready = wait_ready(listener, process, start, timeout)
            used = cpu_ms(process.pid)
            # The guest goes on reporting, and would wait for us at every line if nobody answered.
            listener.close()
            output = wait_output(port, process, start, timeout)
            watcher.join()
            waits, output = without_marks(output)
            state, _, output = output.partition("\n")
            first = (moments[0] - start) * 1000
            said = console.read_text(errors="replace")
            return Result((ready - start) * 1000, used, first, waits, state, output, said)
        except BootFailed as error:
            detail = process.stderr.read() if process.poll() is not None else ""
            tail = console.read_text(errors="replace")[-3000:]
            raise BootFailed(f"{error}\n{detail}\n{tail}") from None
        finally:
            process.kill()
            process.wait()
