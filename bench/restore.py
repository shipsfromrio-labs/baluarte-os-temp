"""Times the first command in a machine that boots, and in machines that start from the memory of a booted one.

Usage: restore.py <image> [--clones 20] [--memory 1024]

One machine boots with its memory in a file, and is frozen when it is ready. Every clone maps that file
privately: it reads the same pages as the others and copies only those it writes. Nothing is read in advance,
so a clone is a process start and a few device registers. The time runs until the answer to a first command.

A clone must not share secrets with its brothers. Each one is asked for random bytes, for the hour and for its
number: equal bytes, or an hour that stopped, make this program fail.
"""

import argparse
import contextlib
import json
import random
import socket
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

import vm

COMMANDS_PORT = 5000
SOCKET = f"[Socket]\nListenStream=vsock::{COMMANDS_PORT}\nAccept=yes\n"
SERVICE = """[Unit]
DefaultDependencies=no
Wants=clock.service
After=clock.service
CollectMode=inactive-or-failed
[Service]
ExecStart=/bin/sh
StandardInput=socket
StandardOutput=socket
"""
ASK = b"head -c 16 /dev/urandom | od -An -tx1 | tr -d ' '; date +%s.%N; exit\n"


def arguments(image, memory, folder, ram, shared, cid, notify, extra):
    nodes = vm.firmware(folder)
    return [
        "qemu-system-x86_64", "-name", "baluarte-lab", "-machine", "q35,accel=kvm,memory-backend=ram", "-cpu", "host",
        "-object", f"memory-backend-file,id=ram,size={memory}M,mem-path={ram},share={'on' if shared else 'off'}",
        "-m", str(memory), "-smp", "2", "-nodefaults", "-no-user-config", "-display", "none", *nodes,
        "-drive", f"if=none,id=disk,format=raw,snapshot=on,file={image}",
        "-device", "virtio-blk-pci,drive=disk,bootindex=1",
        "-device", "virtio-rng-pci", "-device", "vmgenid,guid=auto",
        "-device", f"vhost-vsock-pci,guest-cid={cid}", "-rtc", "base=utc,clock=host",
        "-qmp", f"unix:{folder}/qmp,server=on,wait=off",
        *vm.credential("vmm.notify_socket", f"vsock-stream:{vm.HOST_CID}:{notify}"),
        *vm.credential("systemd.extra-unit.commands.socket", SOCKET),
        *vm.credential("systemd.extra-unit.commands@.service", SERVICE),
        *vm.credential("systemd.unit-dropin.sockets.target", "[Unit]\nWants=commands.socket\n"),
        *extra,
    ]  # fmt: skip


class Monitor:
    """QEMU's control socket."""

    def __init__(self, folder):
        self.socket = socket.socket(socket.AF_UNIX)
        wait_for(lambda: self.socket.connect(f"{folder}/qmp"))
        self.lines = self.socket.makefile("r")
        self.lines.readline()
        self.run("qmp_capabilities")

    def run(self, command, **arguments):
        self.socket.sendall(json.dumps({"execute": command, "arguments": arguments}).encode())
        while "return" not in (answer := json.loads(self.lines.readline())):
            if "error" in answer:
                raise vm.BootFailed(f"{command}: {answer['error']['desc']}")
        return answer["return"]


def wait_for(action, timeout=60, pause=0.002):
    end = time.monotonic() + timeout
    while True:
        try:
            return action()
        except OSError:
            if time.monotonic() > end:
                raise
            time.sleep(pause)


def ask(cid):
    """The answer of the first command, tried again until the guest listens."""

    def attempt():
        with socket.socket(socket.AF_VSOCK, socket.SOCK_STREAM) as peer:
            peer.settimeout(5)
            peer.connect((cid, COMMANDS_PORT))
            peer.sendall(ASK)
            answer = b""
            while block := peer.recv(4096):
                answer += block
            if answer.count(b"\n") < 2:
                raise ConnectionError("no whole answer")
            return answer.decode().split()

    return wait_for(attempt)


def take_reports(listener, ready):
    # systemd reports over vsock while it starts, and waits at every line until somebody takes it.
    while not ready.is_set():
        try:
            peer, _ = listener.accept()
        except TimeoutError:
            continue
        with peer:
            peer.settimeout(5)
            if b"READY=1" in peer.recv(4096).split(b"\n"):
                ready.set()


@contextlib.contextmanager
def machine(args):
    process = subprocess.Popen(args, stdin=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
    try:
        yield process
    except Exception as error:
        process.kill()
        raise vm.BootFailed(f"{type(error).__name__}: {error}\n{process.stderr.read()}") from error
    finally:
        process.kill()
        process.wait()


def private_mib(process):
    """The memory that only this machine uses: what one more clone costs the host."""
    lines = Path(f"/proc/{process.pid}/smaps_rollup").read_text().splitlines()
    return sum(int(line.split()[1]) for line in lines if line.startswith(("Private_Dirty", "Private_Clean"))) / 1024


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("image", type=Path)
    parser.add_argument("--clones", type=int, default=20)
    parser.add_argument("--memory", type=int, default=1024)
    options = parser.parse_args()
    capability = [{"capability": "x-ignore-shared", "state": True}]

    listener = socket.socket(socket.AF_VSOCK, socket.SOCK_STREAM)
    listener.bind((socket.VMADDR_CID_ANY, socket.VMADDR_PORT_ANY))
    listener.listen()
    listener.settimeout(0.5)
    notify = listener.getsockname()[1]

    with tempfile.TemporaryDirectory() as folder, listener:
        folder = Path(folder)
        ram, state = folder / "ram", folder / "state"

        def args(shared, cid, extra=()):
            return arguments(options.image, options.memory, folder, ram, shared, cid, notify, extra)

        ready = threading.Event()
        threading.Thread(target=take_reports, args=(listener, ready), daemon=True).start()
        first = random.randrange(10_000, 2**30)
        start = time.monotonic()
        with machine(args(True, first)) as process:
            answers = [ask(first)]
            print(f"boot to first command: {(time.monotonic() - start) * 1000:.0f} ms", flush=True)
            if not ready.wait(120):
                raise vm.BootFailed("the system never reported that it was ready")
            time.sleep(3)  # The last services settle once, here, and not in every clone.
            monitor = Monitor(folder)
            monitor.run("stop")
            monitor.run("migrate-set-capabilities", capabilities=capability)
            monitor.run("migrate", uri=f"exec:cat > {state}")
            while (status := monitor.run("query-migrate")["status"]) != "completed":
                if status in ("failed", "cancelled"):
                    raise vm.BootFailed(f"saving the machine: {status}")
                time.sleep(0.05)
            monitor.run("quit")
            process.wait()
        print(f"state without memory: {state.stat().st_size / 1024:.0f} KiB", flush=True)

        times, memory, drift = [], [], []
        for number in range(options.clones):
            time.sleep(1)
            cid = first + 1 + number
            start = time.monotonic()
            with machine(args(False, cid, ["-incoming", "defer"])) as process:
                monitor = Monitor(folder)
                monitor.run("migrate-set-capabilities", capabilities=capability)
                monitor.run("migrate-incoming", uri=f"exec:cat {state}")
                while monitor.run("query-status")["status"] == "inmigrate":
                    time.sleep(0.001)
                monitor.run("cont")
                answers.append(ask(cid))
                times.append((time.monotonic() - start) * 1000)
                memory.append(private_mib(process))
                drift.append(abs(time.time() - float(answers[-1][1])))

    times.sort()
    print(f"clone to first command: median {statistics.median(times):.0f} ms, {times[0]:.0f} to {times[-1]:.0f}")
    print(f"memory of one more clone: {statistics.median(memory):.0f} MiB")
    repeated = len(answers) - len({answer[0] for answer in answers})
    print(f"clones with the same random bytes as another: {repeated}")
    print(f"clock of a clone, at worst: {max(drift) * 1000:.0f} ms wrong")
    return 1 if repeated or max(drift) > 0.25 else 0


if __name__ == "__main__":
    sys.exit(main())
