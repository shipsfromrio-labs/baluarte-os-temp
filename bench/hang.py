"""Throwaway: why does a boot in a few hundred never report that it is ready?

Usage: hang.py <minutes> <number>

Boots over and over. A service inside, which waits for nothing, says after 25 seconds what the boot waits for.
"""

import random
import sys
import time
from collections import Counter
from pathlib import Path

import vm

minutes, number = float(sys.argv[1]), sys.argv[2]
IMAGE = "image/out/baluarte.raw"
LINE = Path("image/out/cmdline").read_text().strip()
LATE = "org.baluarte.late"
SAY = """sleep 25
exec > /dev/virtio-ports/org.baluarte.late 2>&1
cat /proc/uptime
timeout 5 systemctl show --property=FinishTimestampMonotonic,SystemState,NJobs,StatusText
timeout 5 systemctl list-jobs --no-pager
timeout 5 systemctl --failed --no-pager
for p in /proc/[0-9]*; do echo "$(cut -d' ' -f1-4 $p/stat) $(cat $p/wchan)"; done
cat /proc/interrupts
timeout 10 journalctl -b --no-pager -o short-monotonic | tail -n 400
echo LATE-END
"""
UNIT = f"""[Unit]
DefaultDependencies=no
[Service]
Type=exec
ExecStart=/bin/sh -c 'eval "$(echo {vm.base64.b64encode(SAY.encode()).decode()} | base64 -d)"'
"""
here = {}


def more(_, temp):
    here["late"], here["port"] = temp / "late", temp / "port"
    here["late"].touch()
    return [
        "-chardev", f"file,id=late,path={here['late']}",
        "-device", f"virtserialport,chardev=late,name={LATE}",
        *vm.credential("systemd.extra-unit.baluarte-late.service", UNIT),
        *vm.credential("systemd.unit-dropin.sysinit.target", "[Unit]\nWants=baluarte-late.service\n"),
    ]  # fmt: skip


def wait_ready(listener, process, start, timeout):
    # As in vm.py, but with a note of every message: one that came and was not understood is the bench's fault.
    notes = []
    while time.monotonic() - start < timeout:
        if process.poll() is not None:
            raise vm.BootFailed(f"the virtual machine stopped with code {process.returncode}")
        try:
            peer, _ = listener.accept()
        except TimeoutError:
            continue
        with peer:
            moment = time.monotonic()
            peer.settimeout(5)
            try:
                text = peer.recv(4096).decode(errors="replace")
                while here["wait"] and text and (part := peer.recv(4096)):
                    text += part.decode(errors="replace")
            except OSError as error:
                text = f"ERROR {error!r}"
            notes.append(f"{moment - start:.3f} {text!r}")
            if "READY=1" in text.split("\n"):
                return moment
    before = vm.cpu_ms(process.pid)
    time.sleep(2)
    now = vm.cpu_ms(process.pid)
    said = here["late"].read_text(errors="replace"), here["port"].read_text(errors="replace")
    raise vm.BootFailed(
        f"never ready; CPU {now:.0f} ms, {now - before:.0f} in the last 2 s\n--- late\n{said[0]}\n--- port\n{said[1]}"
        "\n--- messages\n" + "\n".join(notes)
    )


vm.wait_ready, vm.second_disk = wait_ready, more
loud = LINE.replace(" quiet", "")
KINDS = {
    "firmware": None,
    "main": ("kernels/main/vmlinuz", LINE),
    "main-loud": ("kernels/main/vmlinuz", loud),
    "dbg": ("kernels/dbg/vmlinuz", LINE),
}
good, bad, times = Counter(), Counter(), []
end = time.monotonic() + minutes * 60
while time.monotonic() < end:
    kind = random.choice(list(KINDS))
    memory = random.choice((1024, 4096))
    # The same bench, hanging up at once as today, or only when the guest has hung up.
    here["wait"] = random.random() < 0.5
    name = "wait" if here["wait"] else "at once"
    try:
        times.append(vm.boot(IMAGE, "true", memory=memory, timeout=60, kernel=KINDS[kind], files=True).ready_ms)
        good[name] += 1
    except vm.BootFailed as error:
        bad[name] += 1
        print(f"STUCK {name}, {kind} {memory} after {good.total()} good ones: {error}\nSTUCK-END", flush=True)
times.sort()
slow = [round(times[int(len(times) * part)]) for part in (0.5, 0.99, 0.999)] + [round(times[-1])]
print(f"TOTAL {number}: good {dict(good)}, stuck {dict(bad)}, ready ms at half, 99%, 99.9% and worst {slow}", flush=True)
